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

pub(crate) mod peers;
mod prefetch;
mod watch_state;

const MAX_FRAME: usize = 4 * 1024 * 1024;
pub const MAX_TEXT: usize = 32000;
pub(crate) const MAX_UPLOAD_BYTES: usize = 5 * 1024 * 1024;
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

    pub fn keeps_link(self) -> bool {
        matches!(self, Self::Stale | Self::CoreUnavailable | Self::Busy)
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
            Self::Pairing => "Нужна ссылка из настроек Proteus Desktop → Телефон и ПК",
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
    pub fn peer_id(&self) -> EndpointId { self.peer }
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
        #[serde(default)]
        summaries: bool,
    },
    Folders(Folders),
    Options {
        chat: String,
        settings: Vec<Setting>,
        #[serde(default)]
        blocked: bool,
        #[serde(default)]
        picker_supported: bool,
    },
    Providers {
        chat: String,
        catalog: PickerCatalog,
        settings: Vec<Setting>,
        blocked: bool,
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
    State(Box<State>),
    Ping,
    Error {
        code: String,
    },
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
}
const MAX_REPLY_ROWS: usize = 100;

fn valid_row(row: &Message) -> bool {
    valid(&row.id)
        && !row.child.as_ref().is_some_and(|c| {
            c.watch.is_nil() || c.id.is_nil() || !valid(&c.title)
        })
        && !row
            .turn
            .as_ref()
            .and_then(|t| t.tps)
            .is_some_and(|tps| !tps.is_finite() || tps < 0.)
}

fn valid_rows(rows: &[Message]) -> bool {
    if rows.len() > MAX_REPLY_ROWS {
        return false;
    }
    if rows.len() <= 1 {
        return rows.iter().all(valid_row);
    }
    // Each slot stores a 1-based index into the current frame. The fixed
    // table can never be more than 100/256 full, and a hit still compares IDs.
    let mut ids = [0u8; 256];
    let hash = RandomState::new();
    for (index, row) in rows.iter().enumerate() {
        if !valid_row(row) {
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
    validate_reply(frame)
}

const MAX_DIRECT_WATCH_FRAME: usize = 256 * 1024;

fn parse_watch(bytes: &[u8], legacy: &mut bool) -> Result<Reply> {
    // Keep tiny heartbeats and large snapshots on the established path.
    // A future valid envelope can cost one speculative decode per watch,
    // not one on every streamed snapshot after the schema has changed.
    if !*legacy && (32..=MAX_DIRECT_WATCH_FRAME).contains(&bytes.len()) {
        if let Ok(watch_state::WatchState(state)) = serde_json::from_slice(bytes) {
            return validate_reply(Reply::State(Box::new(state)));
        }
        let frame = parse(bytes)?;
        if matches!(frame, Reply::State(_)) {
            *legacy = true;
        }
        return Ok(frame);
    }
    parse(bytes)
}

fn validate_reply(frame: Reply) -> Result<Reply> {
    use Failure::*;
    match &frame {
        Reply::Error { code } => return Err(Failure::from_remote_code(code)),
        Reply::Chats { chats, .. } if !chats.iter().all(|c| valid(&c.id)) => return Err(Protocol),
        Reply::Created { chat } if !valid(chat) => return Err(Protocol),
        Reply::Providers { chat, catalog, .. } => {
            if !valid(chat) || !valid_picker_revision(&catalog.revision) {
                return Err(Protocol);
            }
            let label = |s: &str| !s.is_empty() && !s.chars().any(char::is_control);
            let mut names = std::collections::HashSet::new();
            for group in &catalog.providers {
                if !label(&group.name) || !names.insert(&group.name) { return Err(Protocol); }
                let mut ids = std::collections::HashSet::new();
                for model in &group.models {
                    if !label(&model.id) || !ids.insert(&model.id)
                        || model.efforts.iter().any(|e| !label(&e.name)) { return Err(Protocol); }
                }
            }
        }
        Reply::State(s)
            if !valid(&s.chat)
                || !valid_rows(&s.messages)
                || s.queue_controls.len() > s.messages.len()
                || s.live_usage.as_ref().and_then(|u| u.tps)
                    .is_some_and(|n| !n.is_finite() || n < 0.)
                || s.cache.as_ref().is_some_and(|c| c.hits > c.input
                    || [c.mean, c.last, c.recent].iter().flatten().any(|r| !(0.0..=1.0).contains(r)))
                || s.older.is_some_and(|c| !crate::history::row_cursor(c))
                || !crate::history::valid_prefixes(&s.messages, s.older) =>
        {
            return Err(Protocol);
        }
        Reply::Child { chat, watch, id, before, page } => {
            if !valid(chat) || watch.is_nil() || id.is_nil() || !valid_rows(&page.messages)
                || !crate::history::valid_spans(&page.messages, page.older.unwrap_or(0), *before)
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
pub(crate) const MAX_ATTACHMENTS: usize = 4;

#[derive(Clone)]
pub(crate) struct Attachment {
    pub upload: Arc<Upload>,
    pub image: bool,
    #[cfg(target_os = "android")]
    pub preview: Option<Arc<gpui::Image>>,
}

impl Attachment {
    pub fn document(upload: Arc<Upload>) -> Self {
        Self {
            upload, image: false,
            #[cfg(target_os = "android")]
            preview: None,
        }
    }
}

// Mirror Desktop's remote/upload.rs and Core's image_mime_type. Never infer
// intent from the extension: a JPEG chosen as a project file stays a file.
fn validate_part(file: &Upload, image: bool) -> Result<()> {
    let name = file.name.as_str();
    if name.trim().is_empty() || name.len() > 200 || matches!(name, "." | "..")
        || name.chars().any(|c| c.is_control()
            || matches!(c, '/' | '\\' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err(Failure::Rejected);
    }
    let data = &file.bytes;
    if data.is_empty() || data.len() > MAX_UPLOAD_BYTES {
        return Err(Failure::TooLarge);
    }
    if image && !(data.starts_with(b"\x89PNG\r\n\x1a\n") || data.starts_with(b"\xff\xd8\xff")
        || data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")
        || (data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP")))
    {
        return Err(Failure::Unsupported);
    }
    Ok(())
}

#[derive(Default, Clone)]
pub(crate) struct Attachments(pub Vec<Attachment>);

impl Attachments {
    pub fn append(&mut self, incoming: Vec<Attachment>) -> Result<()> {
        if incoming.is_empty() { return Err(Failure::Rejected); }
        // Validate the entire picker transaction before modifying the draft.
        self.validate_with(&incoming)?;
        self.0.extend(incoming);
        Ok(())
    }

    fn validate_with(&self, incoming: &[Attachment]) -> Result<usize> {
        if self.0.len() + incoming.len() > MAX_ATTACHMENTS { return Err(Failure::TooLarge); }
        let mut size = 0;
        for part in self.0.iter().chain(incoming) {
            validate_part(&part.upload, part.image)?;
            size += part.upload.bytes.len();
            if size > MAX_UPLOAD_BYTES { return Err(Failure::TooLarge); }
        }
        Ok(size)
    }

    pub fn into_body(self) -> Option<Arc<dyn UploadBody>> {
        match self.0.as_slice() {
            [] => None,
            [part] if !part.image => Some(part.upload.clone()),
            _ => Some(Arc::new(Batch { parts: self, joined: Default::default() })),
        }
    }
}

// The transport takes one contiguous slice. Reuse a single upload directly;
// concatenate only multi-part bodies, on the RPC worker, in header order.
pub(crate) trait UploadBody: Send + Sync {
    fn prepare(&self) -> Result<(Vec<FileHeader<'_>>, &[u8])>;
}

impl UploadBody for Upload {
    fn prepare(&self) -> Result<(Vec<FileHeader<'_>>, &[u8])> {
        validate_part(self, false)?;
        Ok((vec![FileHeader { name: &self.name, size: self.bytes.len(), kind: "file" }], &self.bytes))
    }
}

struct Batch {
    parts: Attachments,
    joined: std::sync::OnceLock<Vec<u8>>,
}

impl UploadBody for Batch {
    fn prepare(&self) -> Result<(Vec<FileHeader<'_>>, &[u8])> {
        let size = self.parts.validate_with(&[])?;
        let parts = &self.parts.0;
        let headers = parts.iter().map(|part| FileHeader {
            name: &part.upload.name,
            size: part.upload.bytes.len(),
            kind: if part.image { "image" } else { "file" },
        }).collect();
        let bytes = if let [only] = parts.as_slice() {
            &only.upload.bytes
        } else {
            self.joined.get_or_init(|| {
                let mut bytes = Vec::with_capacity(size);
                for part in parts { bytes.extend_from_slice(&part.upload.bytes); }
                bytes
            })
        };
        Ok((headers, bytes))
    }
}

pub(crate) fn validate_send_size(text: &str, files: &Attachments) -> Result<()> {
    if text.trim().len() > MAX_TEXT { return Err(Failure::TooLarge); }
    files.validate_with(&[]).map(|_| ())
}

/// Ordinary small sends own their text; large drafts can share it with
/// the editor's recovery record without copying the String's allocation.
pub enum SendText {
    Owned(String),
    Shared(Arc<String>),
}

impl SendText {
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Owned(text) => text,
            Self::Shared(text) => text,
        }
    }
}

impl From<String> for SendText {
    fn from(text: String) -> Self {
        Self::Owned(text)
    }
}

impl From<&str> for SendText {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl std::ops::Deref for SendText {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

pub enum Action {
    Send(SendText, Option<Arc<dyn UploadBody>>),
    Cancel(String),
    Queue(Uuid, crate::wire::QueueOp),
    Approve(String, bool),
    Answer(String, BTreeMap<String, Vec<String>>),
    Set(String, String),
    SetPicker(PickerEdit),
    New(Option<Uuid>),
    Forget,
}
pub enum Query {
    List,
    Folders(Option<Uuid>),
    Options,
    Providers,
    History(HistoryCursor),
    Child(Uuid, Uuid, Option<usize>),
    Detail(Uuid, String),
    Do(Action),
}
struct EncodedQuery<'a> {
    header: Zeroizing<Vec<u8>>,
    payload: &'a [u8],
}

// Keep the request wire schema here, but borrow fields from the query. There
// is no need to build a temporary JSON tree before writing the header.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum QueryHeader<'a> {
    List,
    Folders {
        parent: Option<Uuid>,
    },
    Options {
        chat: &'a str,
    },
    Providers {
        chat: &'a str,
    },
    SetPicker {
        chat: &'a str,
        edit: &'a PickerEdit,
        id: Uuid,
    },
    History {
        chat: &'a str,
        cursor: &'a HistoryCursor,
    },
    Child {
        chat: &'a str,
        watch: Uuid,
        id: Uuid,
        before: Option<usize>,
    },
    ToolDetail {
        chat: &'a str,
        watch: Uuid,
        row: &'a str,
    },
    Forget,
    Queue {
        chat: &'a str,
        message_id: Uuid,
        command: crate::wire::QueueOp,
        id: Uuid,
    },
    Cancel {
        chat: &'a str,
        run_id: &'a str,
        id: Uuid,
    },
    Approve {
        chat: &'a str,
        request_id: &'a str,
        approved: bool,
        id: Uuid,
    },
    SetOption {
        chat: &'a str,
        setting: &'a str,
        value: &'a str,
        id: Uuid,
    },
    New {
        project: Option<Uuid>,
        id: Uuid,
    },
    Send {
        chat: &'a str,
        id: Uuid,
        text: &'a str,
    },
    SendFiles {
        chat: &'a str,
        id: Uuid,
        text: &'a str,
        files: Vec<FileHeader<'a>>,
    },
    Answer {
        chat: &'a str,
        id: Uuid,
        request_id: &'a str,
        answers: &'a BTreeMap<String, Vec<String>>,
    },
}

#[derive(Serialize)]
pub(crate) struct FileHeader<'a> {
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
    fn expects_small_reply(&self) -> bool {
        // Changing a model/effort is a write too, but returns the complete
        // option catalog rather than a small acknowledgement.
        matches!(self, Self::Do(
            Action::Send(..) | Action::Cancel(..) | Action::Queue(..) | Action::Approve(..)
            | Action::Answer(..) | Action::New(..) | Action::Forget
        ))
    }

    fn encode(&self, chat: &str) -> Result<EncodedQuery<'_>> {
        use Action::*;
        let data = match self {
            Self::Do(Send(text, file)) => {
                let text = text.trim();
                if text.len() > MAX_TEXT { return Err(Failure::TooLarge); }
                if let Some(file) = file {
                    let (files, payload) = file.prepare()?;
                    return encode_header(
                        &QueryHeader::SendFiles { chat, id: Uuid::new_v4(), text, files },
                        payload,
                    );
                }
                if text.is_empty() {
                    return Err(Failure::Rejected);
                }
                QueryHeader::Send {
                    chat,
                    id: Uuid::new_v4(),
                    text,
                }
            }
            Self::Do(Answer(request_id, answers)) => QueryHeader::Answer {
                chat,
                id: Uuid::new_v4(),
                request_id,
                answers,
            },
            Self::List => QueryHeader::List,
            Self::Folders(parent) => QueryHeader::Folders { parent: *parent },
            Self::Options => QueryHeader::Options { chat },
            Self::Providers => QueryHeader::Providers { chat },
            Self::Do(SetPicker(edit)) => {
                if !edit.valid() { return Err(Failure::Rejected); }
                QueryHeader::SetPicker { chat, edit, id: Uuid::new_v4() }
            }
            Self::History(cursor) => QueryHeader::History { chat, cursor },
            Self::Child(watch, id, before) => QueryHeader::Child {
                chat,
                watch: *watch,
                id: *id,
                before: *before,
            },
            Self::Detail(watch, row) => QueryHeader::ToolDetail {
                chat,
                watch: *watch,
                row,
            },
            Self::Do(Forget) => QueryHeader::Forget,
            Self::Do(Queue(message_id, command)) => QueryHeader::Queue {
                chat, message_id: *message_id, command: *command, id: Uuid::new_v4(),
            },
            Self::Do(Cancel(run_id)) => QueryHeader::Cancel {
                chat,
                run_id,
                id: Uuid::new_v4(),
            },
            Self::Do(Approve(request_id, approved)) => QueryHeader::Approve {
                chat,
                request_id,
                approved: *approved,
                id: Uuid::new_v4(),
            },
            Self::Do(Set(setting, value)) => {
                if !matches!(setting.as_str(), "model" | "reasoning_effort") {
                    return Err(Failure::Rejected);
                }
                QueryHeader::SetOption {
                    chat,
                    setting,
                    value,
                    id: Uuid::new_v4(),
                }
            }
            Self::Do(New(project)) => QueryHeader::New {
                project: *project,
                id: Uuid::new_v4(),
            },
        };
        encode_header(&data, &[])
    }

    fn decode(&self, chat: &str, bytes: &[u8]) -> Result<Reply> {
        let reply = match self {
            Self::History(_) => parse_history_rpc(bytes)?,
            Self::Child(..) => parse_child_rpc(bytes)?,
            Self::List if bytes.len() > MIN_DIRECT_CATALOG_BODY => parse_catalog_rpc(bytes)?,
            Self::Options | Self::Do(Action::Set(..))
                if bytes.len() > MIN_DIRECT_CATALOG_BODY => parse_options_rpc(bytes)?,
            _ => parse_rpc(bytes)?,
        };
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
            (Self::Providers | Self::Do(Action::SetPicker(_)), r) => {
                matches!(r, Reply::Providers { chat: id, .. } if id == chat)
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

fn read_rpc_bytes(read: impl FnMut(&mut [u8]) -> Result<usize>) -> Result<Vec<u8>> {
    // Bulk replies read into the response's own backing buffer.
    read_rpc_tail(read, vec![0; READ_BUFFER_BYTES], 0)
}

fn read_rpc_tail(
    mut read: impl FnMut(&mut [u8]) -> Result<usize>,
    mut bytes: Vec<u8>,
    mut len: usize,
) -> Result<Vec<u8>> {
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
                let mut first = [0];
                if read(&mut first)? == 0 {
                    break;
                }
                let eof = extend_rpc_boundary(&mut read, &mut bytes, next_len - len, first[0])?;
                len = bytes.len();
                if eof {
                    break;
                }
                continue;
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

// Only a partial block with confirmed EOF should use an exact growth.
// Filled blocks keep geometric growth, including at the frame limit;
// probing and requesting the block's remaining bytes works as before.
#[inline(never)]
fn extend_rpc_boundary(
    read: &mut impl FnMut(&mut [u8]) -> Result<usize>,
    bytes: &mut Vec<u8>,
    room: usize,
    first: u8,
) -> Result<bool> {
    let mut block = [0; READ_BUFFER_BYTES];
    block[0] = first;
    let mut got = 1;
    while got < room {
        let n = read(&mut block[got..room])?;
        if n == 0 {
            bytes.reserve_exact(got);
            bytes.extend_from_slice(&block[..got]);
            return Ok(true);
        }
        got += n;
    }
    bytes.extend_from_slice(&block[..got]);
    Ok(false)
}

#[cfg(test)]
#[test]
fn partial_last_rpc_chunk_does_not_double_the_response_capacity() {
    let length = 8 * READ_BUFFER_BYTES + 137;
    let mut at = 0;
    let mut probes = 0;
    let reply = read_rpc_bytes(|out| {
        probes += usize::from(out.len() == 1);
        let count = out.len().min(length - at);
        out[..count].fill(0x79);
        at += count;
        Ok(count)
    }).unwrap();
    assert_eq!(reply.len(), length);
    assert_eq!(reply.capacity(), length);
    assert_eq!(probes, 1);
    assert!(reply.iter().all(|&byte| byte == 0x79));
}

const INLINE_REPLY_BYTES: usize = 192;

enum SmallReplyBytes {
    Inline { bytes: [u8; INLINE_REPLY_BYTES + 1], len: usize },
    Spill(Vec<u8>),
}

impl std::ops::Deref for SmallReplyBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Inline { bytes, len } => &bytes[..*len],
            Self::Spill(bytes) => bytes,
        }
    }
}

fn read_small_rpc_bytes(mut read: impl FnMut(&mut [u8]) -> Result<usize>) -> Result<SmallReplyBytes> {
    // Keep one extra byte for the EOF check at the inline boundary. A
    // longer reply proves that it must spill without a separate probe.
    let mut bytes = [0; INLINE_REPLY_BYTES + 1];
    let mut len = 0;
    while len < bytes.len() {
        let got = read(&mut bytes[len..])?;
        if got == 0 {
            return Ok(SmallReplyBytes::Inline { bytes, len });
        }
        len += got;
    }
    read_small_rpc_spill(read, &bytes)
}

// Just over the inline threshold is still a small acknowledgement. Probe
// one more bounded block and reserve only the bytes it actually contained.
#[cold]
#[inline(never)]
fn read_small_rpc_spill(
    mut read: impl FnMut(&mut [u8]) -> Result<usize>,
    prefix: &[u8; INLINE_REPLY_BYTES + 1],
) -> Result<SmallReplyBytes> {
    const SMALL_SPILL_BYTES: usize = 1024;
    let mut scratch = [0; SMALL_SPILL_BYTES + 1];
    let mut len = prefix.len();
    scratch[..len].copy_from_slice(prefix);
    while len < scratch.len() {
        let got = read(&mut scratch[len..])?;
        if got == 0 {
            return Ok(SmallReplyBytes::Spill(scratch[..len].to_vec()));
        }
        len += got;
    }

    let mut spill = Vec::with_capacity(READ_BUFFER_BYTES);
    spill.extend_from_slice(&scratch);
    spill.resize(READ_BUFFER_BYTES, 0);
    read_rpc_tail(read, spill, len).map(SmallReplyBytes::Spill)
}

#[cfg(test)]
#[test]
fn finished_small_rpc_spills_keep_only_the_received_bytes() {
    for size in [193, 320, 1024, 1025, 8_192] {
        for chunk in [1, 31, 8_192] {
            let mut left = size;
            let reply = read_small_rpc_bytes(|out| {
                let n = out.len().min(chunk).min(left);
                out[..n].fill(0x61);
                left -= n;
                Ok(n)
            }).unwrap();
            let SmallReplyBytes::Spill(bytes) = reply else { panic!() };
            assert_eq!(bytes.len(), size);
            assert!(bytes.iter().all(|&b| b == 0x61));
            assert_eq!(bytes.capacity(), if size <= 1024 { size } else { READ_BUFFER_BYTES });
        }
    }
}

fn parse_rpc(bytes: &[u8]) -> Result<Reply> {
    parse(bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?)
}

const MAX_DIRECT_HISTORY_FRAME: usize = 256 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum HistoryReplyKind {
    History,
}

#[derive(Deserialize)]
struct DirectHistoryReply<const DROP_TEXT: bool> {
    #[serde(rename = "type")]
    _kind: HistoryReplyKind,
    chat: String,
    cursor: HistoryCursor,
    page: DirectHistoryPage<DROP_TEXT>,
    // Flatten keeps Serde's old Content validation for unrecognized fields
    // without making a new Desktop field retry the entire page decode.
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct DirectHistoryPage<const DROP_TEXT: bool> {
    #[serde(deserialize_with = "decode_history_rows::<_, DROP_TEXT>")]
    messages: Vec<Message>,
    older: Option<HistoryCursor>,
    clipped: bool,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

fn decode_history_rows<'de, D: serde::Deserializer<'de>, const DROP_TEXT: bool>(
    de: D,
) -> std::result::Result<Vec<Message>, D::Error> {
    decode_buffered_rows::<D, Message, MAX_REPLY_ROWS>(de, |mut row| {
        if DROP_TEXT {
            // Cursor-only speculation still decodes the entire row. Only
            // its verified text allocation need not survive the next row.
            row.text = String::new();
        }
        row
    })
}

fn decode_catalog_rows<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Vec<Chat>, D::Error> {
    #[derive(Deserialize)]
    struct CatalogChat {
        #[serde(default)]
        archived: bool,
        id: String,
        title: String,
        workspace: String,
        project: Uuid,
        running: bool,
        pending: usize,
        updated_at_ms: u64,
        // As with direct model choices, keep Content validation for
        // unrecognized fields, without staging the known scalar fields.
        #[serde(flatten)]
        _extra: BTreeMap<String, serde::de::IgnoredAny>,
    }

    let mut rows = decode_projected_rows::<D, CatalogChat, Chat, _, 0, { usize::MAX }>(
        de, |c| Chat {
            archived: c.archived,
            id: c.id,
            title: c.title,
            workspace: c.workspace,
            project: c.project,
            running: c.running,
            pending: c.pending,
            updated_at_ms: c.updated_at_ms,
        },
    )?;
    // Keep the tagged decoder's final row capacities.
    rows.shrink_to_fit();
    Ok(rows)
}

fn decode_buffered_rows<'de, D, T, const COMPACT_LIMIT: usize>(
    de: D, mut project: impl FnMut(T) -> T,
) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    // Keep the generic parser's Serde Content checks on each row and its
    // nested fields, including unknown values. Don't hold everyone's
    // intermediate tree until the last row has been read.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum BufferedRow<T> {
        Value(T),
    }

    decode_projected_rows::<D, BufferedRow<T>, T, _, COMPACT_LIMIT, { usize::MAX }>(
        de, |BufferedRow::Value(row)| project(row),
    )
}

fn decode_projected_rows<'de, D, W, T, F, const LIMIT: usize, const STEP: usize>(
    de: D, project: F,
) -> std::result::Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    W: Deserialize<'de>,
    F: FnMut(W) -> T,
{
    struct Rows<W, T, F, const LIMIT: usize, const STEP: usize>(F, std::marker::PhantomData<fn(W) -> T>);
    impl<'de, W, T, F, const LIMIT: usize, const STEP: usize> serde::de::Visitor<'de> for Rows<W, T, F, LIMIT, STEP>
    where
        W: Deserialize<'de>,
        F: FnMut(W) -> T,
    {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("reply rows")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(mut self, mut seq: A) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = seq.next_element::<W>()? {
                // JSON doesn't report the length. Fixed-budget history pages
                // needn't reserve 128 entries for 100 rows. Catalogs, which
                // have no fixed row budget, keep normal geometric growth.
                if rows.len() == rows.capacity() && rows.len() < LIMIT {
                    let initial = if STEP == usize::MAX { 4 } else { 2 };
                    let capacity = (2 * rows.len()).max(initial)
                        .min(rows.len().saturating_add(STEP)).min(LIMIT);
                    rows.reserve_exact(capacity - rows.len());
                }
                rows.push((self.0)(row));
            }
            Ok(rows)
        }
    }
    de.deserialize_seq(Rows::<W, T, F, LIMIT, STEP>(project, std::marker::PhantomData))
}

// Including its required trailing newline, a body of this size or larger
// is worth decoding one row at a time. Small catalogs skip speculation.
const MIN_DIRECT_CATALOG_BODY: usize = 8 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum CatalogReplyKind {
    Chats,
}

#[derive(Deserialize)]
struct DirectCatalogReply {
    #[serde(rename = "type")]
    _kind: CatalogReplyKind,
    #[serde(deserialize_with = "decode_catalog_rows")]
    chats: Vec<Chat>,
    #[serde(default)]
    folders: bool,
    #[serde(default)]
    summaries: bool,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

fn parse_catalog_rpc(bytes: &[u8]) -> Result<Reply> {
    let bytes = bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?;
    // A large catalog does not need both the complete JSON tree and the
    // decoded rows resident at once. Preserve the maximum frame bound and
    // the established parser for other replies or shapes.
    if bytes.len() < MAX_FRAME
        && let Ok(DirectCatalogReply { chats, folders, summaries, .. }) = serde_json::from_slice(bytes)
    {
        return validate_reply(Reply::Chats { chats, folders, summaries });
    }
    parse(bytes)
}

#[cfg(test)]
#[test]
fn direct_catalog_keeps_tagged_row_bytes_capacity_and_unknown_field_checks() {
    fn signature(reply: Result<Reply>) -> Option<(Vec<u8>, usize, Vec<[usize; 3]>)> {
        let Reply::Chats { chats, folders, summaries } = reply.ok()? else { return None };
        let bytes = serde_json::to_vec(&(&chats, folders, summaries)).unwrap();
        let capacities = chats.iter().map(|c| [c.id.capacity(), c.title.capacity(), c.workspace.capacity()]).collect();
        Some((bytes, chats.capacity(), capacities))
    }
    let rows: Vec<_> = (0..81).map(|i| serde_json::json!({
        "id": format!("opaque-{i}"),
        "title": format!("Диалог \"{i}\"\n🦀"),
        "workspace": "/home/Proteus/проект",
        "project": Uuid::from_u128(i as u128 + 1),
        "running": i % 2 == 0,
        "pending": i,
        "updated_at_ms": 123456789_u64 + i as u64,
        "unknown": {"rows": [{"number": 42}]},
    })).collect();
    let mut bytes = serde_json::to_vec(&serde_json::json!({
        "type": "chats", "chats": rows, "folders": true, "summaries": true,
    })).unwrap();
    bytes.push(b'\n');
    assert!(bytes.len() > MIN_DIRECT_CATALOG_BODY);
    assert_eq!(signature(parse_rpc(&bytes)), signature(parse_catalog_rpc(&bytes)));

    let row = r#"{"id":"abc","title":"t","workspace":"w","project":"00000000-0000-0000-0000-000000000001","running":false,"pending":0,"updated_at_ms":0}"#;
    for extra in [
        r#""unknown":[{"x":1,"x":2}]"#,
        r#""unknown":{"number":1e999}"#,
        r#""unknown":"\uD800""#,
        r#""unknown":null,"unknown":false"#,
        r#""pending":1"#,
        r#""project":null"#,
    ] {
        let changed = format!(r#"{{"type":"chats","chats":[{row_without_close},{extra}}}]}}"#, row_without_close = &row[..row.len()-1]) + "\n";
        assert_eq!(signature(parse_rpc(changed.as_bytes())), signature(parse_catalog_rpc(changed.as_bytes())));
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OptionsReplyKind {
    Options,
}

#[derive(Deserialize)]
struct DirectOptionsReply {
    #[serde(rename = "type")]
    _kind: OptionsReplyKind,
    chat: String,
    settings: Vec<DirectSetting>,
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    picker_supported: bool,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct DirectSetting {
    id: String,
    name: String,
    value: String,
    #[serde(deserialize_with = "decode_model_choices")]
    options: Vec<SettingChoice>,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

fn decode_model_choices<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Vec<SettingChoice>, D::Error> {
    #[derive(Deserialize)]
    struct Choice {
        group: Option<String>,
        value: String,
        name: String,
        description: Option<String>,
        // Like the tagged decoder, validate unknown field contents even
        // though they never become part of the displayed choice. Decode
        // known strings directly so escaped labels only become owned once.
        #[serde(flatten)]
        _extra: BTreeMap<String, serde::de::IgnoredAny>,
    }

    let mut rows = decode_projected_rows::<D, Choice, SettingChoice, _, 0, { usize::MAX }>(de, |c| SettingChoice {
        group: c.group,
        value: c.value,
        name: c.name,
        description: c.description,
    })?;
    rows.shrink_to_fit();
    Ok(rows)
}

fn parse_options_rpc(bytes: &[u8]) -> Result<Reply> {
    let bytes = bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?;
    // Transported model descriptors are nested inside one setting. Keep
    // only one descriptor's intermediate tree, not the complete catalog.
    // Larger frames, errors and shapes outside the direct codec keep the
    // original parser. Query::accepts still binds the reply to this chat.
    const MAX_DIRECT_OPTIONS_BODY: usize = MAX_FRAME / 2;
    // Below this count, Serde's tagged decoder preallocates all output
    // slots at once. Keep its exact final capacities in the direct path.
    const MAX_DIRECT_OPTION_ROWS: usize = 8192;
    if bytes.len() <= MAX_DIRECT_OPTIONS_BODY
        && let Ok(DirectOptionsReply { chat, settings, blocked, picker_supported, .. }) = serde_json::from_slice(bytes)
        && settings.len() <= MAX_DIRECT_OPTION_ROWS
        && settings.iter().all(|setting| setting.options.len() <= MAX_DIRECT_OPTION_ROWS)
    {
        let mut settings: Vec<_> = settings.into_iter().map(|s| Setting {
            id: s.id,
            name: s.name,
            value: s.value,
            options: s.options,
        }).collect();
        settings.shrink_to_fit();
        return validate_reply(Reply::Options { chat, settings, blocked, picker_supported });
    }
    parse(bytes)
}

#[cfg(test)]
#[test]
fn direct_model_options_keeps_original_choice_order_bytes_and_capacities() {
    let choices: Vec<_> = (0..81).map(|row| SettingChoice {
        group: Some("Group я".into()),
        value: format!("route:{row:064x}"),
        name: format!("Model 🦀 {row}"),
        description: (row % 3 != 0).then(|| "line 1\nline 2".into()),
    }).collect();
    let settings = vec![Setting {
        id: "model".into(), name: "Модель".into(),
        value: choices[4].value.clone(), options: choices,
    }];
    let mut bytes = serde_json::to_vec(&serde_json::json!({
        "type": "options", "chat": "current", "settings": settings, "blocked":true, "picker_supported":true,
    })).unwrap();
    bytes.push(b'\n');
    assert!(bytes.len() > MIN_DIRECT_CATALOG_BODY);
    let Reply::Options { settings: old, .. } = parse_rpc(&bytes).unwrap() else { panic!() };
    let Reply::Options { settings: new, blocked:true, picker_supported:true, .. } = Query::Options.decode("current", &bytes).unwrap() else { panic!() };
    assert_eq!(serde_json::to_vec(&old).unwrap(), serde_json::to_vec(&new).unwrap());
    assert_eq!(old.capacity(), new.capacity());
    assert_eq!(old[0].options.capacity(), new[0].options.capacity());
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChildReplyKind {
    Child,
}

#[derive(Deserialize)]
struct DirectChildReply {
    #[serde(rename = "type")]
    _kind: ChildReplyKind,
    chat: String,
    watch: Uuid,
    id: Uuid,
    before: Option<usize>,
    page: DirectChildPage,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct DirectChildPage {
    #[serde(deserialize_with = "decode_child_rows")]
    messages: Vec<Message>,
    older: Option<usize>,
    active: bool,
    clipped: bool,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

// Keep the direct child and cursor projection on one row schema without
// changing the established child decoder's concrete type and allocation path.
macro_rules! direct_row {
    ($row:ident, $text:ty) => {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Metadata<T> { Value(T) }
        impl<T> Metadata<T> {
            fn value(self) -> T { let Self::Value(value) = self; value }
        }

        #[derive(Deserialize)]
        struct $row {
            id: String,
            role: Role,
            text: $text,
            streaming: bool,
            #[serde(default)]
            outside_context: bool,
            prefix: Option<Metadata<HistoryCursor>>,
            child: Option<Metadata<ChildLink>>,
            timestamp_ms: Option<i64>,
            tool_name: Option<String>,
            tool_status: Option<String>,
            tool_layout: Option<Metadata<ToolLayout>>,
            tool_span: Option<Metadata<std::ops::Range<usize>>>,
            turn: Option<Metadata<TurnInfo>>,
            #[serde(flatten)]
            _extra: BTreeMap<String, serde::de::IgnoredAny>,
        }
    };
}

macro_rules! project_direct_row {
    ($row:ident, $text:expr) => {
        Message {
            id: $row.id,
            role: $row.role,
            text: $text,
            streaming: $row.streaming,
            outside_context: $row.outside_context,
            prefix: $row.prefix.map(Metadata::value),
            child: $row.child.map(Metadata::value),
            timestamp_ms: $row.timestamp_ms,
            tool_name: $row.tool_name,
            tool_status: $row.tool_status,
            tool_layout: $row.tool_layout.map(Metadata::value),
            tool_span: $row.tool_span.map(Metadata::value),
            turn: $row.turn.map(Metadata::value),
        }
    };
}

fn decode_child_rows<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Vec<Message>, D::Error> {
    // Decode known display text straight into its final owner. Metadata
    // still uses the old Content checks for nested fields we don't display.
    direct_row!(OwnedRow, String);
    // Leave at most three spare slots per page rather than rounding an
    // ordinary archive page up to the next geometric allocation.
    let mut rows = decode_projected_rows::<D, OwnedRow, Message, _, MAX_REPLY_ROWS, 4>(
        de, |row| project_direct_row!(row, row.text),
    )?;
    rows.shrink_to_fit();
    Ok(rows)
}

struct DiscardedText;
impl<'de> Deserialize<'de> for DiscardedText {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Self, D::Error> {
        struct Text;
        impl<'de> serde::de::Visitor<'de> for Text {
            type Value = DiscardedText;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("message text")
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> std::result::Result<Self::Value, E> {
                Ok(DiscardedText)
            }
        }
        de.deserialize_str(Text)
    }
}

fn decode_cursor_rows<'de, D: serde::Deserializer<'de>>(de: D) -> std::result::Result<Vec<Message>, D::Error> {
    direct_row!(CursorRow, DiscardedText);
    decode_projected_rows::<D, CursorRow, Message, _, MAX_REPLY_ROWS, { usize::MAX }>(
        de, |row| project_direct_row!(row, String::new()),
    )
}

#[derive(Deserialize)]
struct WideHistoryReply {
    #[serde(rename = "type")]
    _kind: HistoryReplyKind,
    chat: String,
    cursor: HistoryCursor,
    page: WideHistoryPage,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct WideHistoryPage {
    #[serde(deserialize_with = "decode_cursor_rows")]
    messages: Vec<Message>,
    older: Option<HistoryCursor>,
    clipped: bool,
    #[serde(flatten)]
    _extra: BTreeMap<String, serde::de::IgnoredAny>,
}

fn parse_wide_cursor_history(bytes: &[u8]) -> Result<Reply> {
    let body = bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?;
    if (MAX_DIRECT_HISTORY_FRAME + 1..MAX_FRAME).contains(&body.len())
        && let Ok(WideHistoryReply { chat, cursor, page, .. }) = serde_json::from_slice(body)
        && cursor.text_end.is_none()
    {
        return validate_reply(Reply::History {
            chat,
            cursor,
            page: HistoryPage { messages: page.messages, older: page.older, clipped: page.clipped },
        });
    }
    parse(body)
}


fn parse_child_rpc(bytes: &[u8]) -> Result<Reply> {
    let bytes = bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?;
    const MIN_DIRECT_CHILD_BODY: usize = 8 * 1024;
    // Opening or polling a saved child is another bounded message page.
    // Project just one message at a time instead of keeping the page's
    // whole staging tree. Keep the same child validation and binding.
    if (MIN_DIRECT_CHILD_BODY..=MAX_DIRECT_HISTORY_FRAME).contains(&bytes.len())
        && let Ok(DirectChildReply { chat, watch, id, before, page, .. }) = serde_json::from_slice(bytes)
    {
        return validate_reply(Reply::Child {
            chat, watch, id, before,
            page: ChildPage { messages: page.messages, older: page.older, active: page.active, clipped: page.clipped },
        });
    }
    parse(bytes)
}

#[cfg(test)]
#[test]
fn recent_child_pages_match_bulk_decoding_and_keep_their_exact_row_slots() {
    let watch = Uuid::from_u128(1);
    let id = Uuid::from_u128(2);
    let rows: Vec<_> = (0..43).map(|row| serde_json::json!({
        "id": format!("reply-{row}"),
        "role": "tool",
        "tool_span": {"start": 200 + row, "end": 201 + row},
        "text": "tool result: \"code\"\nфайл отчёта\t".repeat(37),
        "streaming": false,
        "annotation": {"display": true},
    })).collect();
    let mut bytes = serde_json::to_vec(&serde_json::json!({
        "type": "child", "chat":"current", "watch":watch, "id":id,
        "page":{"messages":rows, "older":200, "active":true, "clipped":false},
    })).unwrap();
    bytes.push(b'\n');
    let Reply::Child { page: bulk, .. } = parse_rpc(&bytes).unwrap() else { panic!() };
    let Reply::Child { page: compact, .. } = Query::Child(watch, id, None)
        .decode("current", &bytes).unwrap() else { panic!() };
    assert_eq!(serde_json::to_vec(&bulk).unwrap(), serde_json::to_vec(&compact).unwrap());
    assert_eq!(bulk.messages.capacity(), compact.messages.capacity());
}

fn parse_history_rpc(bytes: &[u8]) -> Result<Reply> {
    parse_history_rows::<false>(bytes)
}

fn parse_history_rows<const DROP_TEXT: bool>(bytes: &[u8]) -> Result<Reply> {
    let bytes = bytes.strip_suffix(b"\n").ok_or(Failure::Protocol)?;
    // Decode the page envelope directly. Only a single row needs to be
    // buffered at once instead of staging all rows in the tagged Reply.
    // Other reply types, incompatible envelopes and large frames still go
    // through the established decoder.
    if (32..=MAX_DIRECT_HISTORY_FRAME).contains(&bytes.len())
        && let Ok(DirectHistoryReply::<DROP_TEXT> { chat, cursor, page, .. }) =
            serde_json::from_slice(bytes)
        // Text-fragment validation uses the actual fragment length.
        && (!DROP_TEXT || cursor.text_end.is_none())
    {
        return validate_reply(Reply::History {
            chat,
            cursor,
            page: HistoryPage { messages: page.messages, older: page.older, clipped: page.clipped },
        });
    }
    parse(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HistoryContinuation {
    older: Option<HistoryCursor>,
    prefix: Option<HistoryCursor>,
}

impl HistoryContinuation {
    fn from_page(page: &HistoryPage) -> Self {
        Self { older: page.older, prefix: page.messages.first().and_then(|row| row.prefix) }
    }
}

// Speculation only returns cursors, never the text-cleared Reply. Foreground
// delivery still decodes the untouched bytes with the ordinary Query path.
fn prefetch_history_continuation(
    query: &Query, chat: &str, bytes: &[u8],
) -> Result<HistoryContinuation> {
    let reply = match query {
        Query::History(cursor) if cursor.text_end.is_none() => {
            if bytes.len() > MAX_DIRECT_HISTORY_FRAME + 1 {
                parse_wide_cursor_history(bytes)?
            } else {
                parse_history_rows::<true>(bytes)?
            }
        },
        _ => query.decode(chat, bytes)?,
    };
    if !query.accepts(chat, &reply) {
        return Err(Failure::Protocol);
    }
    let Reply::History { page, .. } = reply else { return Err(Failure::Protocol); };
    Ok(HistoryContinuation::from_page(&page))
}

fn rpc(stream: &Stream, header: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
    stream.send_with_payload(header, payload).map_err(|_| Failure::Link)?;
    read_rpc_bytes(|buffer| stream.read_into(buffer).map_err(|_| Failure::Link))
}

fn rpc_small(stream: &Stream, header: &[u8], payload: &[u8]) -> Result<SmallReplyBytes> {
    stream.send_with_payload(header, payload).map_err(|_| Failure::Link)?;
    read_small_rpc_bytes(|buffer| stream.read_into(buffer).map_err(|_| Failure::Link))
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
            if !matches!(parse_rpc(&rpc_small(&stream, data.as_bytes(), &[])?)?, Reply::Paired) {
                return Err(Failure::Protocol);
            }
        }
        Ok(link)
    }
    pub fn query(&self, chat: &str, query: &Query) -> Result<Reply> {
        let request = query.encode(chat)?;
        if query.expects_small_reply() {
            return self.ahead.foreground_with(chat, query, || {
                let stream = self.client.stream().map_err(|_| Failure::Link)?;
                rpc_small(&stream, &request.header, request.payload)
            });
        }
        self.ahead.foreground(chat, query, || {
            let stream = self.client.stream().map_err(|_| Failure::Link)?;
            rpc(&stream, &request.header, request.payload)
        })
    }

    pub(crate) fn request_stream(&self) -> Result<Arc<Stream>> {
        self.client.stream().map(Arc::new).map_err(|_| Failure::Link)
    }

    pub(crate) fn read_child(
        &self, stream: &Stream, chat: &str, watch: Uuid, id: Uuid, before: Option<usize>,
    ) -> Result<Reply> {
        let query = Query::Child(watch, id, before);
        let request = query.encode(chat)?;
        self.ahead.foreground(chat, &query, || {
            rpc(stream, &request.header, request.payload)
        })
    }
    pub fn on_disconnect(&self, notify: impl FnOnce() + Send + 'static) -> Result<()> {
        self.client.on_disconnect(notify).map_err(|_| Failure::Link)
    }

    pub fn cancel(&self) {
        self.stop_prefetch();
        self.client.cancel()
    }
    /// Obtain the handle before sending. Navigation can cancel the watch
    /// even while the remote is still accepting its first request.
    pub fn watch_stream(&self) -> Result<Arc<Stream>> {
        self.stop_prefetch();
        self.request_stream()
    }

    // Older hosts reject unknown request fields, even if they are false.
    fn watch_header(chat: &str, summaries: bool) -> String {
        let mut header = json!({"op":"watch","chat":chat});
        if summaries {
            header["summaries"] = true.into();
        }
        header.to_string()
    }

    pub fn start_watch(stream: &Stream, chat: &str, summaries: bool) -> Result<()> {
        stream
            .send(Self::watch_header(chat, summaries).as_bytes())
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
    legacy_state: bool,
    // This completed frame would have grown scratch to MAX_FRAME. Keep
    // its old retirement watermark while retaining much less backing.
    bounded_final_growth: bool,
}
impl Frames {
    #[cold]
    #[inline(never)]
    fn reserve_completed_frame(&mut self, suffix_len: usize) {
        const BLOCK: usize = 256 * 1024;
        let wanted = (self.bytes.len() + suffix_len).next_multiple_of(BLOCK);
        if wanted < MAX_FRAME {
            self.bytes.reserve_exact(wanted - self.bytes.len());
            self.bounded_final_growth = true;
        }
    }

    pub fn feed(
        &mut self,
        chunk: &[u8],
        chat: &str,
        mut send: impl FnMut(State) -> Result<()>,
    ) -> Result<()> {
        if chunk.is_empty() {
            return Err(Failure::Link);
        }
        let mut start = 0;
        // The transport lends up to 64 KiB. Search long partial lines in
        // byte batches, but pass the same inclusive slices to the framer.
        for end in memchr::memchr_iter(b'\n', chunk)
            .map(|newline| newline + 1)
            .chain(std::iter::once(chunk.len()))
        {
            if end == start {
                break; // A terminal newline has no trailing empty part.
            }
            let part = &chunk[start..end];
            start = end;
            let frame_len = self.bytes.len() + part.len();
            if frame_len > MAX_FRAME {
                return Err(Failure::TooLarge);
            }
            let Some(line) = part.strip_suffix(b"\n") else {
                append_frame_part(&mut self.bytes, part);
                continue;
            };
            let contained = self.bytes.is_empty();
            let reply = if contained {
                // A line already contained in the transport chunk needs no scratch copy.
                parse_watch(line, &mut self.legacy_state)?
            } else {
                let capacity = self.bytes.capacity();
                if capacity >= MAX_FRAME / 2 && capacity - self.bytes.len() < line.len()
                    && !self.bounded_final_growth
                {
                    // Only a complete line proves how much growth is enough.
                    // A subsequent growth can still reserve the full limit.
                    self.reserve_completed_frame(line.len());
                }
                append_frame_part(&mut self.bytes, line);
                parse_watch(&self.bytes, &mut self.legacy_state)?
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
                self.bounded_final_growth = false;
                self.smaller_frames = 0;
            } else if ping {
                // Heartbeats are not samples of the snapshot size.
            } else if (capacity > 256 * 1024 || contained && capacity > READ_BUFFER_BYTES)
                && (frame_len <= capacity / 4
                    || self.bounded_final_growth && frame_len <= MAX_FRAME / 4)
            {
                // Three actual smaller snapshots establish the new size.
                // A medium buffer was not used at all when their complete
                // frames already fit in the incoming chunk.
                self.smaller_frames += 1;
                if self.smaller_frames == 3 {
                    if capacity <= 256 * 1024 {
                        self.bytes = Vec::new();
                    } else {
                        self.bytes.shrink_to(frame_len.next_power_of_two());
                    }
                    self.bounded_final_growth = false;
                    self.smaller_frames = 0;
                }
            } else {
                self.smaller_frames = 0;
            }
            match reply {
                Reply::Ping => {}
                Reply::State(s) if s.chat == chat => send(*s)?,
                _ => return Err(Failure::Protocol),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn completed_large_watch_frame_bounds_scratch_but_keeps_retirement_threshold() {
    let snapshot = |len| format!(
        r#"{{"type":"state","chat":"a","title":"","requests":[],"truncated":false,"messages":[{{"id":"row","role":"assistant","streaming":false,"text":"{}"}}]}}"#,
        "x".repeat(len),
    ) + "\n";
    let mut watch = Frames::default();
    let large = snapshot(MAX_FRAME / 2 + 32 * 1024);
    let medium = snapshot(800 * 1024);
    let mut snapshots = 0;
    for frame in [&large, &medium, &medium, &medium] {
        for chunk in frame.as_bytes().chunks(READ_BUFFER_BYTES) {
            watch.feed(chunk, "a", |_| { snapshots += 1; Ok(()) }).unwrap();
        }
        match snapshots {
            1..=3 => assert_eq!(watch.bytes.capacity(), MAX_FRAME / 2 + 256 * 1024),
            4 => assert_eq!(watch.bytes.capacity(), 1024 * 1024),
            _ => panic!("expected one snapshot per line"),
        }
    }
}

#[cfg(test)]
#[test]
fn three_small_contained_snapshots_retire_medium_watch_scratch() {
    const SMALL: &[u8] = br#"{"type":"state","chat":"a","title":"","requests":[],"truncated":false,"messages":[]}"#;
    let snapshot = format!(
        r#"{{"type":"state","chat":"a","title":"","requests":[],"truncated":false,"messages":[{{"id":"row","role":"assistant","streaming":false,"text":"{}"}}]}}"#,
        "x".repeat(96 * 1024),
    ) + "\n";
    let mut watch = Frames::default();
    for part in snapshot.as_bytes().chunks(READ_BUFFER_BYTES) {
        watch.feed(part, "a", |_| Ok(())).unwrap();
    }
    let cap = watch.bytes.capacity();
    assert!(cap > READ_BUFFER_BYTES && cap <= 256 * 1024);
    let small = [SMALL, b"\n"].concat();
    for _ in 0..2 {
        watch.feed(&small, "a", |_| Ok(())).unwrap();
        assert_eq!(watch.bytes.capacity(), cap);
    }
    watch.feed(&small, "a", |_| Ok(())).unwrap();
    assert_eq!(watch.bytes.capacity(), 0);
}

#[cfg(test)]
#[test]
fn watch_handles_a_split_line_and_multiple_terminators_in_one_chunk() {
    const STATE: &[u8] = br#"{"type":"state","chat":"a","title":"","requests":[],"truncated":false,"messages":[]}"#;
    const PING: &[u8] = br#"{"type":"ping"}"#;
    let mut frames = Frames::default();
    let mut states = 0;
    let mut consume = |_| { states += 1; Ok(()) };
    let split = STATE.len() / 2;
    frames.feed(&STATE[..split], "a", &mut consume).unwrap();
    assert_eq!(frames.bytes, &STATE[..split]);
    // Finish one state, receive a heartbeat and another complete state,
    // then leave the beginning of a third state buffered.
    let combined = [&STATE[split..], b"\n", PING, b"\n", STATE, b"\n", &STATE[..split]].concat();
    frames.feed(&combined, "a", &mut consume).unwrap();
    assert_eq!(frames.bytes, &STATE[..split]);
    frames.feed(&STATE[split..], "a", &mut consume).unwrap();
    frames.feed(b"\n", "a", &mut consume).unwrap();
    assert!(frames.bytes.is_empty());
    assert_eq!(states, 3);
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod attachment_tests {
    use super::*;

    fn photo(bytes: &[u8]) -> Attachment {
        let mut item = Attachment::document(Arc::new(Upload {
            name: "фото.png".into(), bytes: bytes.to_vec(),
        }));
        item.image = true;
        item
    }

    #[test]
    fn send_files_preserves_order_duplicates_binary_boundaries_and_explicit_intent() {
        let data = b"\x89PNG\r\n\x1a\n\x00\xff";
        let mut doc = photo(data);
        doc.image = false;
        let mut files = Attachments::default();
        files.append(vec![photo(data), doc]).unwrap();
        files.append(vec![photo(b"GIF89a\n"), photo(data)]).unwrap();
        let query = Query::Do(Action::Send(" \n".into(), files.into_body()));
        let request = query.encode("chat").unwrap();
        let header: serde_json::Value = serde_json::from_slice(request.header.strip_suffix(b"\n").unwrap()).unwrap();
        assert_eq!(header["op"], "send_files");
        assert_eq!(header["text"], "");
        let mut tail = request.payload;
        for (i, (kind, bytes)) in [("image", data.as_slice()), ("file", data.as_slice()),
            ("image", b"GIF89a\n".as_slice()), ("image", data.as_slice())].into_iter().enumerate()
        {
            let entry = &header["files"][i];
            assert_eq!(entry["kind"], kind);
            assert_eq!(entry["name"], "фото.png");
            assert_eq!(entry["size"], bytes.len());
            tail = tail.strip_prefix(bytes).unwrap();
        }
        assert!(tail.is_empty());
    }

    #[test]
    fn failed_selections_are_atomic_and_limits_are_inclusive() {
        let mut files = Attachments::default();
        files.append(vec![photo(b"GIF87a")]).unwrap();
        let first = files.0[0].upload.clone();
        for invalid in [b"".as_slice(), b"not actually a png"] {
            assert!(files.append(vec![photo(b"GIF89a"), photo(invalid)]).is_err());
        }
        for bad in ["..", " ", "a/b", "a\\b", "\u{202e}txt", "\u{2066}photo"] {
            let mut file = photo(b"GIF89a");
            Arc::get_mut(&mut file.upload).unwrap().name = bad.into();
            assert!(files.append(vec![file]).is_err());
        }
        assert_eq!(files.append(vec![photo(b"GIF89a"); 4]), Err(Failure::TooLarge));
        assert_eq!(files.0.len(), 1);
        assert!(Arc::ptr_eq(&first, &files.0[0].upload));
        let mut big = photo(b"\xff\xd8\xff");
        Arc::get_mut(&mut big.upload).unwrap().bytes.resize(MAX_UPLOAD_BYTES - first.bytes.len(), 0);
        files.append(vec![big]).unwrap();
        assert_eq!(files.append(vec![photo(b"GIF89a")]), Err(Failure::TooLarge));
        assert_eq!(files.0.len(), 2);
        let q = Query::Do(Action::Send("".into(), files.into_body()));
        assert_eq!(q.encode("chat").unwrap().payload.len(), MAX_UPLOAD_BYTES);
    }
}
