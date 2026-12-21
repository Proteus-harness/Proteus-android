//! The same authenticated transport as the stable client. All blocking operations
//! run off the GPUI thread. The UI never supplies URLs or free-form RPC payloads.
use crate::wire::*;
use proteus_phone::{Client, EndpointId, READ_BUFFER_BYTES, SecretKey, Stream};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};
use uuid::Uuid;
use zeroize::Zeroizing;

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
    rows.len() <= 100
        && rows.iter().map(|m| &m.id).collect::<HashSet<_>>().len() == rows.len()
        && rows.iter().all(|r| {
            valid(&r.id)
                && r.turn
                    .as_ref()
                    .and_then(|t| t.tps)
                    .is_none_or(|n| n.is_finite() && n >= 0.)
        })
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
                || s.older.is_some_and(|c| !crate::history::row_cursor(c))
                || !crate::history::valid_prefixes(&s.messages, s.older) =>
        {
            return Err(Protocol);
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
    Detail(Uuid, String),
    Do(Action),
}
impl Query {
    fn encode(&self, chat: &str) -> Result<Zeroizing<Vec<u8>>> {
        use Action::*;
        let data = match self {
            Self::List => json!({"op":"list"}),
            Self::Folders(parent) => json!({"op":"folders","parent":parent}),
            Self::Options => json!({"op":"options","chat":chat}),
            Self::History(cursor) => json!({"op":"history","chat":chat,"cursor":cursor}),
            Self::Detail(watch, row) => {
                json!({"op":"tool_detail","chat":chat,"watch":watch,"row":row})
            }
            Self::Do(Forget) => json!({"op":"forget"}),
            Self::Do(op) => {
                let mut v = match op {
                    Send(text, file) => {
                        validate_send_size(text, file.as_deref())?;
                        if let Some(file) = file {
                            json!({"op":"send_files","chat":chat,"text":text,"files":[{"name":file.name,"size":file.bytes.len(),"kind":"file"}]})
                        } else {
                            if text.trim().is_empty() {
                                return Err(Failure::Rejected);
                            }
                            json!({"op":"send","chat":chat,"text":text})
                        }
                    }
                    Cancel(run) => json!({"op":"cancel","chat":chat,"run_id":run}),
                    Approve(request, approved) => {
                        json!({"op":"approve","chat":chat,"request_id":request,"approved":approved})
                    }
                    Answer(request, answers) => {
                        json!({"op":"answer","chat":chat,"request_id":request,"answers":answers})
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
        let mut bytes = Zeroizing::new(serde_json::to_vec(&data).map_err(|_| Failure::Protocol)?);
        if bytes.len() > 65536 {
            return Err(Failure::TooLarge);
        }
        if let Self::Do(Send(_, Some(file))) = self {
            bytes.push(b'\n');
            bytes.extend_from_slice(&file.bytes);
        }
        Ok(bytes)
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
            (Self::Do(Action::New(_)), r) => matches!(r, Reply::Created { .. }),
            (Self::Do(_), Reply::Ok) => true,
            _ => false,
        }
    }
}

pub struct Link(Client);
impl Drop for Link {
    fn drop(&mut self) {
        let client = std::mem::take(&mut self.0);
        client.cancel();
        std::thread::spawn(move || {
            let _ = client.shutdown();
        });
    }
}
impl Link {
    pub fn connect(identity: &Identity, code: Option<&str>, port: u16) -> Result<Self> {
        let link = Self(Client::default());
        link.0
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
            if !matches!(link.rpc(data.as_bytes())?, Reply::Paired) {
                return Err(Failure::Protocol);
            }
        }
        Ok(link)
    }
    fn open(&self, data: &[u8]) -> Result<Stream> {
        let stream = self.0.stream().map_err(|_| Failure::Link)?;
        stream.send(data).map_err(|_| Failure::Link)?;
        Ok(stream)
    }
    fn rpc(&self, data: &[u8]) -> Result<Reply> {
        let s = self.open(data)?;
        let mut bytes = Vec::new();
        let mut chunk = vec![0; READ_BUFFER_BYTES];
        loop {
            let count = s.read_into(&mut chunk).map_err(|_| Failure::Link)?;
            if count == 0 {
                break;
            }
            if bytes.len() + count > MAX_FRAME {
                return Err(Failure::TooLarge);
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        parse(bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?)
    }
    pub fn query(&self, chat: &str, query: &Query) -> Result<Reply> {
        let reply = self.rpc(&query.encode(chat)?)?;
        if !query.accepts(chat, &reply) {
            return Err(Failure::Protocol);
        }
        Ok(reply)
    }
    pub fn cancel(&self) {
        self.0.cancel()
    }
    /// Obtain the handle before sending. Navigation can cancel the watch
    /// even while the remote is still accepting its first request.
    pub fn watch_stream(&self) -> Result<Arc<Stream>> {
        self.0.stream().map(Arc::new).map_err(|_| Failure::Link)
    }

    pub fn start_watch(stream: &Stream, chat: &str) -> Result<()> {
        stream
            .send(json!({"op":"watch","chat":chat}).to_string().as_bytes())
            .map_err(|_| Failure::Link)
    }
}

#[derive(Default)]
pub struct Frames(Vec<u8>);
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
            let frame_len = self.0.len() + part.len();
            if frame_len > MAX_FRAME {
                return Err(Failure::TooLarge);
            }
            let Some(line) = part.strip_suffix(b"\n") else {
                self.0.extend_from_slice(part);
                continue;
            };
            let reply = if self.0.is_empty() {
                // A line already contained in the transport chunk needs no scratch copy.
                parse(line)?
            } else {
                self.0.extend_from_slice(line);
                parse(&self.0)?
            };
            // Retain scratch for sustained large frames, but don't keep an
            // unusually large buffer after returning to a one-chunk frame.
            if frame_len <= 64 * 1024 && self.0.capacity() > 256 * 1024 {
                self.0 = Vec::new();
            } else {
                self.0.clear();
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
