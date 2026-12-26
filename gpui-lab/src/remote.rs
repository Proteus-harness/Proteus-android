//! The same authenticated transport as the stable client. All blocking operations
//! run off the GPUI thread. The UI never supplies URLs or free-form RPC payloads.
use crate::wire::*;
use proteus_phone::{Client, EndpointId, READ_BUFFER_BYTES, SecretKey, Stream};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    sync::Arc,
};
use uuid::Uuid;
use zeroize::Zeroizing;

mod prefetch;

const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const MAX_TEXT: usize = 32000;
const MAX_LINK: usize = 2048;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    Link,
    CoreUnavailable,
    Protocol,
    Pairing,
    Denied,
    Expired,
    Busy,
    Stale,
    TooLarge,
    Unsupported,
    Storage,
    Rejected,
}
pub type Result<T> = std::result::Result<T, Failure>;
impl Failure {
    fn from_remote_code(code: &str) -> Self {
        match code {
            "unavailable" => Self::CoreUnavailable,
            "unauthorized" => Self::Denied,
            "expired" => Self::Expired,
            "busy" => Self::Busy,
            "not_found" | "stale" => Self::Stale,
            "too_large" => Self::TooLarge,
            "unsupported" => Self::Unsupported,
            _ => Self::Rejected,
        }
    }

    pub fn send_delivery_uncertain(self) -> bool {
        // Desktop can return unavailable when Core accepted a send but its
        // response was lost. This alone does not mean the phone link is down.
        matches!(self, Self::Link | Self::Protocol | Self::CoreUnavailable)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Link => "Нет связи с компьютером",
            Self::CoreUnavailable => "Нет подтверждения от ядра Proteus",
            Self::Protocol => "Некорректный ответ Desktop",
            Self::Pairing => "Нужна ссылка из настроек Proteus Desktop → Телефон",
            Self::Denied => "Нет доступа. Проверьте привязку на компьютере",
            Self::Expired => "Код истёк. Создайте новый на компьютере",
            Self::Busy => "Компьютер занят. Повторите позже",
            Self::Stale => "Чат изменился. Обновите данные",
            Self::TooLarge => "Превышен размер сообщения или вложения",
            Self::Unsupported => "Завершите действие на компьютере",
            Self::Storage => "Не удалось открыть хранилище Android",
            Self::Rejected => "Desktop отклонил запрос",
        }
    }
}

/// The one-time code is never part of the persisted peer record or Debug logs.
pub struct Ticket {
    pub identity: Identity,
    pub code: Zeroizing<String>,
}
pub struct Identity {
    key: Zeroizing<[u8; 32]>,
    peer: EndpointId,
    relay: String,
}
fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
fn valid_relay(s: &str) -> bool {
    let Ok(url) = url::Url::parse(s) else {
        return false;
    };
    url.scheme() == "https"
        && !s.contains(['@', '\\'])
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.domain().is_some_and(|host| {
            [".iroh.network", ".iroh.link", ".iroh.computer"]
                .iter()
                .any(|zone| host.trim_end_matches('.').ends_with(zone))
        })
}
impl Identity {
    fn new(key: Zeroizing<[u8; 32]>, peer: &str, relay: String) -> Result<Self> {
        if !hex(peer) || relay.len() > MAX_LINK || !(relay.is_empty() || valid_relay(&relay)) {
            return Err(Failure::Pairing);
        }
        Ok(Self {
            key,
            peer: peer.parse().map_err(|_| Failure::Pairing)?,
            relay,
        })
    }
    pub fn encode(&self) -> Zeroizing<Vec<u8>> {
        let mut bytes = Zeroizing::new(Vec::with_capacity(96 + self.relay.len()));
        bytes.extend_from_slice(&*self.key);
        bytes.extend_from_slice(self.peer.to_string().as_bytes());
        bytes.extend_from_slice(self.relay.as_bytes());
        bytes
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if !(96..=96 + MAX_LINK).contains(&bytes.len()) {
            return Err(Failure::Storage);
        }
        let peer = std::str::from_utf8(&bytes[32..96]).map_err(|_| Failure::Storage)?;
        let relay = std::str::from_utf8(&bytes[96..]).map_err(|_| Failure::Storage)?;
        let mut key = Zeroizing::new([0; 32]);
        key.copy_from_slice(&bytes[..32]);
        Self::new(key, peer, relay.to_owned()).map_err(|_| Failure::Storage)
    }
}
impl Ticket {
    pub fn parse(text: &str) -> Result<Self> {
        use Failure::Pairing;
        if text.len() > MAX_LINK {
            return Err(Pairing);
        }
        let query = text.trim().strip_prefix("proteus://pair?").ok_or(Pairing)?;
        if query.contains('#') || query.chars().any(char::is_control) {
            return Err(Pairing);
        }
        let mut pairs = BTreeMap::new();
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').ok_or(Pairing)?;
            if !matches!(name, "peer" | "v" | "relay" | "code")
                || value.is_empty()
                || pairs.insert(name, value).is_some()
            {
                return Err(Pairing);
            }
        }
        if pairs.get("v") != Some(&"1") {
            return Err(Pairing);
        }
        let code = pairs.get("code").filter(|c| hex(c)).ok_or(Pairing)?;
        let mut key = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *key).map_err(|_| Failure::Storage)?;
        let relay = url::form_urlencoded::parse(query.as_bytes())
            .find(|(k, _)| k == "relay")
            .map(|(_, v)| v.into_owned())
            .unwrap_or_default();
        let identity = Identity::new(key, pairs.get("peer").ok_or(Pairing)?, relay)?;
        Ok(Self {
            identity,
            code: Zeroizing::new(code.to_string()),
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    Paired,
    Ok,
    Created {
        chat: String,
    },
    Chats {
        chats: Vec<Chat>,
        #[serde(default)]
        folders: bool,
    },
    Folders(Folders),
    Options {
        chat: String,
        settings: Vec<Setting>,
    },
    ToolDetail {
        chat: String,
        watch: Uuid,
        row: String,
        detail: ToolDetail,
    },
    History {
        chat: String,
        cursor: HistoryCursor,
        page: HistoryPage,
    },
    Child {
        chat: String,
        watch: Uuid,
        id: Uuid,
        before: Option<usize>,
        page: ChildPage,
    },
    State(State),
    Ping,
    Error {
        code: String,
    },
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
}
fn valid_rows(rows: &[Message]) -> bool {
    const LIMIT: usize = 100;
    if rows.len() > LIMIT {
        return false;
    }
    // Each slot stores a 1-based index into the current frame. The fixed
    // table can never be more than 100/256 full, and a hit still compares IDs.
    let mut ids = [0u8; 256];
    let hash = RandomState::new();
    for (index, row) in rows.iter().enumerate() {
        if !valid(&row.id)
            || row.child.as_ref().is_some_and(|c| {
                c.watch.is_nil() || c.id.is_nil() || !valid(&c.title)
            })
            || row
                .turn
                .as_ref()
                .and_then(|t| t.tps)
                .is_some_and(|tps| !tps.is_finite() || tps < 0.)
        {
            return false;
        }
        let mut slot = hash.hash_one(&row.id) as u8;
        loop {
            let prior = &mut ids[usize::from(slot)];
            if *prior == 0 {
                *prior = (index + 1) as u8;
                break;
            }
            if rows[usize::from(*prior) - 1].id == row.id {
                return false;
            }
            slot = slot.wrapping_add(1);
        }
    }
    true
}
fn parse(bytes: &[u8]) -> Result<Reply> {
    use Failure::*;
    if bytes.is_empty() || bytes.len() >= MAX_FRAME {
        return Err(Protocol);
    }
    let frame: Reply = serde_json::from_slice(bytes).map_err(|_| Protocol)?;
    match &frame {
        Reply::Error { code } => return Err(Failure::from_remote_code(code)),
        Reply::Chats { chats, .. } if !chats.iter().all(|c| valid(&c.id)) => return Err(Protocol),
        Reply::Created { chat } if !valid(chat) => return Err(Protocol),
        Reply::State(s)
            if !valid(&s.chat)
                || !valid_rows(&s.messages)
                || s.live_usage.as_ref().and_then(|u| u.tps)
                    .is_some_and(|n| !n.is_finite() || n < 0.)
                || s.older.is_some_and(|c| !crate::history::row_cursor(c))
                || !crate::history::valid_prefixes(&s.messages, s.older) =>
        {
            return Err(Protocol);
        }
        Reply::Child { chat, watch, id, before, page } => {
            if !valid(chat) || watch.is_nil() || id.is_nil() || !valid_rows(&page.messages)
                || page.older == Some(0)
                || before.is_some_and(|n| {
                    let start = page.older.unwrap_or(0);
                    n <= start || page.messages.len() > n - start
                })
                || page.messages.iter().any(|m| m.prefix.is_some()
                    || m.tool_layout.as_ref().is_some_and(|layout| layout.watch.is_some())
                    || m.child.as_ref().is_some_and(|c| c.watch != *watch))
            {
                return Err(Protocol);
            }
        }
        Reply::History { cursor, page, .. } => {
            if !valid_rows(&page.messages) || !crate::history::valid_page(*cursor, page) {
                return Err(Protocol);
            }
        }
        _ => {}
    }
    Ok(frame)
}

pub struct Upload {
    pub name: String,
    pub bytes: Vec<u8>,
}
// Let the composer reject an impossible send without disturbing its draft.
pub(crate) fn validate_send_size(text: &str, file: Option<&Upload>) -> Result<()> {
    if text.len() > MAX_TEXT
        || file.is_some_and(|f| f.bytes.is_empty() || f.bytes.len() > 5 * 1024 * 1024)
    {
        return Err(Failure::TooLarge);
    }
    Ok(())
}

pub enum Action {
    Send(String, Option<Arc<Upload>>),
    Cancel(String),
    Approve(String, bool),
    Answer(String, BTreeMap<String, Vec<String>>),
    Set(String, String),
    New(Option<Uuid>),
    Forget,
}
pub enum Query {
    List,
    Folders(Option<Uuid>),
    Options,
    History(HistoryCursor),
    Child(Uuid, Uuid, Option<usize>),
    Detail(Uuid, String),
    Do(Action),
}
struct EncodedQuery<'a> {
    header: Zeroizing<Vec<u8>>,
    payload: &'a [u8],
}

// User content can be large. Serialize it by reference rather than
// building a temporary serde_json::Value with a second copy of the text.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum MessageHeader<'a> {
    Send {
        chat: &'a str,
        id: Uuid,
        text: &'a str,
    },
    SendFiles {
        chat: &'a str,
        id: Uuid,
        text: &'a str,
        files: [FileHeader<'a>; 1],
    },
    Answer {
        chat: &'a str,
        id: Uuid,
        request_id: &'a str,
        answers: &'a BTreeMap<String, Vec<String>>,
    },
}

#[derive(Serialize)]
struct FileHeader<'a> {
    name: &'a str,
    size: usize,
    kind: &'static str,
}

fn encode_header<'a>(header: &impl Serialize, payload: &'a [u8]) -> Result<EncodedQuery<'a>> {
    let mut header = Zeroizing::new(serde_json::to_vec(header).map_err(|_| Failure::Protocol)?);
    if header.len() > 65536 {
        return Err(Failure::TooLarge);
    }
    if !payload.is_empty() {
        header.push(b'\n');
    }
    Ok(EncodedQuery { header, payload })
}

impl Query {
    fn encode(&self, chat: &str) -> Result<EncodedQuery<'_>> {
        use Action::*;
        let data = match self {
            Self::Do(Send(text, file)) => {
                validate_send_size(text, file.as_deref())?;
                if let Some(file) = file {
                    return encode_header(
                        &MessageHeader::SendFiles {
                            chat,
                            id: Uuid::new_v4(),
                            text,
                            files: [FileHeader {
                                name: &file.name,
                                size: file.bytes.len(),
                                kind: "file",
                            }],
                        },
                        &file.bytes,
                    );
                }
                if text.trim().is_empty() {
                    return Err(Failure::Rejected);
                }
                return encode_header(
                    &MessageHeader::Send {
                        chat,
                        id: Uuid::new_v4(),
                        text,
                    },
                    &[],
                );
            }
            Self::Do(Answer(request_id, answers)) => {
                return encode_header(
                    &MessageHeader::Answer {
                        chat,
                        id: Uuid::new_v4(),
                        request_id,
                        answers,
                    },
                    &[],
                );
            }

            Self::List => json!({"op":"list"}),
            Self::Folders(parent) => json!({"op":"folders","parent":parent}),
            Self::Options => json!({"op":"options","chat":chat}),
            Self::History(cursor) => json!({"op":"history","chat":chat,"cursor":cursor}),
            Self::Child(watch, id, before) => {
                json!({"op":"child","chat":chat,"watch":watch,"id":id,"before":before})
            }
            Self::Detail(watch, row) => {
                json!({"op":"tool_detail","chat":chat,"watch":watch,"row":row})
            }
            Self::Do(Forget) => json!({"op":"forget"}),
            Self::Do(op) => {
                let mut v = match op {
                    Cancel(run) => json!({"op":"cancel","chat":chat,"run_id":run}),
                    Approve(request, approved) => {
                        json!({"op":"approve","chat":chat,"request_id":request,"approved":approved})
                    }
                    Set(key, value) if matches!(key.as_str(), "model" | "reasoning_effort") => {
                        json!({"op":"set_option","chat":chat,"setting":key,"value":value})
                    }
                    New(project) => json!({"op":"new","project":project}),
                    _ => return Err(Failure::Rejected),
                };
                v["id"] = json!(Uuid::new_v4());
                v
            }
        };
        encode_header(&data, &[])
    }
    fn decode(&self, chat: &str, bytes: &[u8]) -> Result<Reply> {
        let reply = parse_rpc(bytes)?;
        if !self.accepts(chat, &reply) {
            return Err(Failure::Protocol);
        }
        Ok(reply)
    }
    fn accepts(&self, chat: &str, reply: &Reply) -> bool {
        match (self, reply) {
            (Self::List, Reply::Chats { .. }) => true,
            (Self::Folders(parent), Reply::Folders(f)) => {
                f.current.as_ref().map(|f| f.id) == *parent
            }
            (Self::Options, Reply::Options { chat: id, .. }) => chat == id,
            (Self::Do(Action::Set(..)), r) => matches!(r,Reply::Options{chat:id,..} if id==chat),
            (
                Self::History(c),
                Reply::History {
                    chat: id, cursor, ..
                },
            ) => chat == id && c == cursor,
            (
                Self::Detail(w, r),
                Reply::ToolDetail {
                    chat: id,
                    watch,
                    row,
                    ..
                },
            ) => chat == id && w == watch && r == row,
            (Self::Child(w, i, b), Reply::Child { chat: c, watch, id, before, .. }) => {
                chat == c && w == watch && i == id && b == before
            }
            (Self::Do(Action::New(_)), r) => matches!(r, Reply::Created { .. }),
            (Self::Do(_), Reply::Ok) => true,
            _ => false,
        }
    }
}

fn read_rpc_bytes(mut read: impl FnMut(&mut [u8]) -> Result<usize>) -> Result<Vec<u8>> {
    // Read into the response's own backing buffer. Ordinary one-chunk
    // replies no longer need a second allocation and copy.
    let mut bytes = vec![0; READ_BUFFER_BYTES];
    let mut len = 0;
    loop {
        if len == bytes.len() {
            if len == MAX_FRAME {
                // Exact-limit replies still need EOF. Do not grow the
                // response just to test for one byte beyond the limit.
                if read(&mut [0])? != 0 {
                    return Err(Failure::TooLarge);
                }
                break;
            }
            let next_len = (len + READ_BUFFER_BYTES).min(MAX_FRAME);
            if len >= 512 * 1024 && next_len > bytes.capacity() {
                // Large replies can end exactly at the allocation boundary.
                // Probe EOF before doubling their backing buffer. Small replies
                // and reads within already reserved space keep the bulk path.
                let mut first = [0];
                if read(&mut first)? == 0 {
                    break;
                }
                bytes.resize(next_len, 0);
                bytes[len] = first[0];
                len += 1;
            } else {
                bytes.resize(next_len, 0);
            }
        }
        let n = read(&mut bytes[len..])?;
        if n == 0 {
            break;
        }
        len += n;
    }
    bytes.truncate(len);
    Ok(bytes)
}

fn parse_rpc(bytes: &[u8]) -> Result<Reply> {
    parse(bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?)
}

fn rpc(stream: &Stream, header: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    stream.send_with_payload(header, payload).map_err(|_| Failure::Link)?;
    read_rpc_bytes(|buffer| stream.read_into(buffer).map_err(|_| Failure::Link))
}

pub struct Link {
    client: Client,
    ahead: prefetch::ReadAhead,
}
impl Drop for Link {
    fn drop(&mut self) {
        let client = std::mem::take(&mut self.client);
        client.cancel();
        std::thread::spawn(move || {
            let _ = client.shutdown();
        });
    }
}
impl Link {
    pub fn connect(identity: &Identity, code: Option<&str>, port: u16) -> Result<Self> {
        let link = Self {
            client: Client::default(),
            ahead: prefetch::ReadAhead::default(),
        };
        link.client
            .connect(
                SecretKey::from_bytes(&identity.key),
                identity.peer,
                &identity.relay,
                port,
            )
            .map_err(|_| Failure::Link)?;
        if let Some(code) = code {
            if !hex(code) {
                return Err(Failure::Pairing);
            }
            let data = Zeroizing::new(format!(
                r#"{{"op":"pair","code":"{code}","name":"Proteus GPUI"}}"#
            ));
            let stream = link.client.stream().map_err(|_| Failure::Link)?;
            if !matches!(parse_rpc(&rpc(&stream, data.as_bytes(), &[])?)?, Reply::Paired) {
                return Err(Failure::Protocol);
            }
        }
        Ok(link)
    }
    pub fn query(&self, chat: &str, query: &Query) -> Result<Reply> {
        let request = query.encode(chat)?;
        self.ahead.foreground(chat, query, || {
            let stream = self.client.stream().map_err(|_| Failure::Link)?;
            rpc(&stream, &request.header, request.payload)
        })
    }
    pub fn cancel(&self) {
        self.stop_prefetch();
        self.client.cancel()
    }
    /// Obtain the handle before sending. Navigation can cancel the watch
    /// even while the remote is still accepting its first request.
    pub fn watch_stream(&self) -> Result<Arc<Stream>> {
        self.stop_prefetch();
        self.client.stream().map(Arc::new).map_err(|_| Failure::Link)
    }

    pub fn start_watch(stream: &Stream, chat: &str) -> Result<()> {
        stream
            .send(json!({"op":"watch","chat":chat}).to_string().as_bytes())
            .map_err(|_| Failure::Link)
    }
}

fn append_frame_part(bytes: &mut Vec<u8>, part: &[u8]) {
    if bytes.capacity() > MAX_FRAME / 2 && bytes.capacity() - bytes.len() < part.len() {
        // The frame limit was checked before appending. Ordinary doubling
        // here could allocate nearly two complete frames of storage.
        bytes.reserve_exact(MAX_FRAME - bytes.len());
    }
    bytes.extend_from_slice(part);
}

#[derive(Default)]
pub struct Frames {
    bytes: Vec<u8>,
    smaller_frames: u8,
    idle_pings: u8,
}
impl Frames {
    pub fn feed(
        &mut self,
        chunk: &[u8],
        chat: &str,
        mut send: impl FnMut(State) -> Result<()>,
    ) -> Result<()> {
        if chunk.is_empty() {
            return Err(Failure::Link);
        }
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            let frame_len = self.bytes.len() + part.len();
            if frame_len > MAX_FRAME {
                return Err(Failure::TooLarge);
            }
            let Some(line) = part.strip_suffix(b"\n") else {
                append_frame_part(&mut self.bytes, part);
                continue;
            };
            let reply = if self.bytes.is_empty() {
                // A line already contained in the transport chunk needs no scratch copy.
                parse(line)?
            } else {
                append_frame_part(&mut self.bytes, line);
                parse(&self.bytes)?
            };
            self.bytes.clear();
            let capacity = self.bytes.capacity();
            let ping = matches!(reply, Reply::Ping);
            if ping {
                // A lone heartbeat between large snapshots does not
                // indicate that the watch has settled. Three consecutive
                // heartbeats still retire the scratch on an idle watch.
                self.idle_pings = self.idle_pings.saturating_add(1).min(3);
            } else {
                self.idle_pings = 0;
            }
            if capacity > 256 * 1024
                && ((!ping && frame_len <= READ_BUFFER_BYTES) || self.idle_pings == 3)
            {
                self.bytes = Vec::new();
                self.smaller_frames = 0;
            } else if ping {
                // Heartbeats are not samples of the snapshot size.
            } else if capacity > 256 * 1024 && frame_len <= capacity / 4 {
                // A resumed long chat can settle on medium snapshots rather
                // than one-chunk heartbeats. Wait for a sustained decrease
                // before dropping a burst-sized buffer.
                self.smaller_frames += 1;
                if self.smaller_frames == 3 {
                    self.bytes.shrink_to(frame_len.next_power_of_two());
                    self.smaller_frames = 0;
                }
            } else {
                self.smaller_frames = 0;
            }
            match reply {
                Reply::Ping => {}
                Reply::State(s) if s.chat == chat => send(s)?,
                _ => return Err(Failure::Protocol),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
