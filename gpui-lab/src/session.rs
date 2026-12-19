//! The live tail is a replacement, not a series of deltas. Only pages the user
//! approaches extend it. A fresh watch invalidates previous pointers.
use crate::history;
use crate::wire::*;
use std::collections::{BTreeMap, HashSet};

#[derive(Default)]
pub struct Thread {
    pub tail: State,
    pub older: Option<HistoryCursor>,
    pub rows: Vec<Message>,
    start: usize,
    reading: bool,
    pub clipped: bool,
    pub answers: BTreeMap<String, Vec<String>>,
    pub settings: Vec<Setting>,
    pub deferred: Option<(String, String)>,
    pub open: HashSet<String>,
    pub detail: Option<(String, ToolDetail)>,
}

impl Thread {
    pub fn replace(&mut self, mut state: State) {
        let live = state.messages.first();
        let prefix = live.and_then(|m| m.prefix);
        let same = self.tail.chat == state.chat
            && self
                .tail
                .older
                .or_else(|| self.rows.get(self.start)?.prefix)
                .zip(state.older.or(prefix))
                .is_some_and(|(a, b)| history::same_view(a, b));
        let mut keep = same && self.reading;
        if keep && self.tail.older != state.older {
            // Bridge a sliding 100-row window only via a verified shared ID.
            let anchor = live.filter(|m| !m.id.starts_with("queued-"));
            if let Some(at) = anchor.and_then(|m| self.rows.iter().rposition(|r| r.id == m.id)) {
                for r in &mut self.rows[self.start.min(at)..at] {
                    if let Some(layout) = &mut r.tool_layout {
                        layout.watch = None;
                    }
                }
                self.start = at;
            } else {
                keep = false;
            }
        }
        // A growing/replaced live suffix cannot inherit fragments of an old
        // byte range. Unchanged snapshots, including a one-row chat, can.
        if keep
            && (prefix.is_some()
                || self
                    .rows
                    .get(self.start)
                    .is_some_and(|m| m.prefix.is_some()))
        {
            keep = live
                .zip(self.rows.get(self.start))
                .is_some_and(|(a, b)| a.id == b.id && a.prefix == b.prefix && a.text == b.text);
        }
        if !keep {
            self.start = 0;
            self.older = state.older;
            self.reading = false;
            self.clipped = state.truncated && state.older.is_none() && prefix.is_none();
        }
        self.rows.truncate(self.start);
        self.rows.append(&mut state.messages);
        if self.request_id() != state.requests.first().map(prompt_id) {
            self.answers.clear();
        }
        self.tail = state;
        if self
            .detail
            .as_ref()
            .is_some_and(|(id, _)| !self.rows[self.start..].iter().any(|m| m.id == *id))
        {
            self.detail = None;
        }
    }
    pub fn previous(&self) -> Option<HistoryCursor> {
        self.rows.first().and_then(|m| m.prefix).or(self.older)
    }
    pub fn prepend(&mut self, cursor: HistoryCursor, mut page: HistoryPage) -> bool {
        if self.previous() != Some(cursor) || !history::valid_page(cursor, &page) {
            return false;
        }
        if let Some(end) = cursor.text_end {
            let next = &self.rows[0];
            let part = &mut page.messages[0];
            if history::source(&next.id) != part.id
                || std::mem::discriminant(&next.role) != std::mem::discriminant(&part.role)
            {
                return false;
            }
            part.id = history::fragment_id(&part.id, end);
            part.streaming = false;
        } else {
            let ids: HashSet<_> = page.messages.iter().map(|m| &m.id).collect();
            if ids.len() != page.messages.len() || self.rows.iter().any(|m| ids.contains(&m.id)) {
                return false;
            }
            self.older = page.older;
            self.clipped |= page.clipped && !page.messages.iter().any(|m| m.prefix.is_some());
        }
        self.start += page.messages.len();
        self.reading = true;
        page.messages.append(&mut self.rows);
        self.rows = page.messages;
        true
    }
    pub fn request_id(&self) -> Option<&str> {
        self.tail.requests.first().map(prompt_id)
    }
    pub fn busy(&self) -> bool {
        self.tail.run_id.is_some()
    }
    pub fn idle(&self) -> bool {
        !self.busy() && self.tail.requests.is_empty()
    }
    pub fn options(&mut self, mut settings: Vec<Setting>) {
        settings.retain(|f| {
            matches!(f.id.as_str(), "model" | "reasoning_effort") && !f.options.is_empty()
        });
        self.settings = settings;
        if self
            .deferred
            .as_ref()
            .is_some_and(|(key, value)| !self.contains(key, value))
        {
            self.deferred = None;
        }
    }
    fn contains(&self, key: &str, value: &str) -> bool {
        self.settings
            .iter()
            .any(|s| s.id == key && s.value != value && s.options.iter().any(|c| c.value == value))
    }
    pub fn choose(&mut self, key: &str, value: &str) {
        self.deferred = self
            .contains(key, value)
            .then(|| (key.to_string(), value.to_string()));
    }
    pub fn selected<'a>(&'a self, field: &'a Setting) -> &'a str {
        self.deferred
            .as_ref()
            .filter(|(k, _)| k == &field.id)
            .map_or(field.value.as_str(), |(_, v)| v)
    }
    pub fn caption(&self) -> String {
        let mut parts = vec![];
        for key in ["model", "reasoning_effort"] {
            if let Some(field) = self.settings.iter().find(|f| f.id == key) {
                let selected = self.selected(field);
                if let Some(choice) = field.options.iter().find(|c| c.value == selected) {
                    parts.push(choice.name.as_str());
                }
            }
            if self.deferred.as_ref().is_some_and(|(k, _)| k == "model") {
                break;
            }
        }
        let caption = if parts.is_empty() {
            "Модель".to_owned()
        } else {
            parts.join(" · ")
        };
        if self.deferred.is_some() {
            format!("→ {caption}")
        } else {
            caption
        }
    }
    pub fn last_turn(&self) -> Option<&TurnInfo> {
        self.rows.iter().rev().find_map(|m| m.turn.as_ref())
    }
    pub fn answer(&self, end: usize) -> String {
        let start = self.rows[..=end]
            .iter()
            .rposition(|m| matches!(m.role, Role::User))
            .map_or(0, |i| i + 1);
        let mut text = String::new();
        let mut previous = None;
        for m in &self.rows[start..=end] {
            if matches!(m.role, Role::Assistant) {
                let source = history::source(&m.id);
                if previous.is_some_and(|id| id != source) {
                    text.push_str("\n\n");
                }
                text.push_str(&m.text);
                previous = Some(source);
            }
        }
        text
    }
    pub fn thinking(&self) -> bool {
        self.busy()
            && self.tail.requests.is_empty()
            && !self.rows[self.start..]
                .iter()
                .rev()
                .find(|m| !m.id.starts_with("queued-"))
                .is_some_and(|m| {
                    m.streaming && !m.text.is_empty() && matches!(m.role, Role::Assistant)
                })
    }
    /// Prepending can extend a collapsed chain, replacing its head but not
    /// the tool the reader had in view.
    pub fn find_row(&self, items: &[Row], id: &str) -> Option<usize> {
        items.iter().position(|row| match row {
            Row::Tools(range) => self.rows[range.clone()].iter().any(|m| m.id == id),
            _ => row.key(self) == id,
        })
    }
    pub fn display_rows(&self) -> Vec<Row> {
        let mut out = vec![];
        if self.previous().is_some() || self.clipped {
            out.push(Row::Earlier);
        }
        let mut at = 0;
        let mut activity = self.thinking();
        while at < self.rows.len() {
            let start = at;
            let row = &self.rows[at];
            at += 1;
            if activity && row.id.starts_with("queued-") {
                out.push(Row::Activity);
                activity = false;
            }
            if matches!(row.role, Role::Tool) {
                let chain = |i: usize| {
                    self.rows[i]
                        .tool_layout
                        .as_ref()
                        .and_then(|l| l.chain.as_deref())
                };
                if let Some(id) = chain(start) {
                    while at < self.rows.len()
                        && self.rows[at - 1].turn.is_none()
                        && chain(at) == Some(id)
                    {
                        at += 1;
                    }
                }
                out.push(Row::Tools(start..at));
            } else {
                out.push(Row::Message(start));
            }
        }
        if activity {
            out.push(Row::Activity)
        }
        out
    }
}

pub fn prompt_id(p: &Prompt) -> &str {
    match p {
        Prompt::Desktop { id, .. } | Prompt::Approval { id, .. } | Prompt::Input { id, .. } => id,
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Earlier,
    Message(usize),
    Tools(std::ops::Range<usize>),
    Activity,
}
impl Row {
    pub fn key<'a>(&self, thread: &'a Thread) -> &'a str {
        match self {
            Self::Earlier => "@earlier",
            Self::Activity => "@activity",
            Self::Message(n) => &thread.rows[*n].id,
            Self::Tools(r) => &thread.rows[r.start].id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    fn cursor(i: usize) -> HistoryCursor {
        HistoryCursor {
            watch: Uuid::from_u128(1),
            epoch: Uuid::from_u128(2),
            before: i,
            text_end: None,
        }
    }
    fn page(i: usize) -> State {
        State {
            chat: "a".into(),
            messages: (i..i + 100)
                .map(|n| Message {
                    id: format!("row-{n}"),
                    role: Role::Tool,
                    text: "shell".into(),
                    streaming: false,
                    prefix: None,
                    timestamp_ms: None,
                    tool_name: None,
                    tool_status: None,
                    tool_layout: Some(ToolLayout {
                        chain: Some("one".into()),
                        ..Default::default()
                    }),
                    turn: None,
                })
                .collect(),
            older: Some(cursor(i)),
            ..Default::default()
        }
    }
    #[test]
    fn tail_slides_during_reading_but_never_leaks_into_a_new_watch() {
        let mut s = Thread::default();
        s.replace(page(101));
        assert_eq!(s.rows.len(), 100);
        assert!(s.prepend(
            cursor(101),
            HistoryPage {
                messages: page(1).messages,
                older: Some(cursor(1)),
                clipped: false
            }
        ));
        s.replace(page(104));
        assert_eq!(s.rows.len(), 203);
        assert_eq!(s.older, Some(cursor(1)));
        assert_eq!(s.display_rows(), vec![Row::Earlier, Row::Tools(0..203)]);
        s.replace(page(100));
        assert_eq!(s.rows.len(), 199);
        let mut fresh = page(102);
        fresh.older.as_mut().unwrap().watch = Uuid::from_u128(3);
        s.replace(fresh);
        assert_eq!(s.rows.len(), 100);
        assert!(!s.prepend(
            cursor(1),
            HistoryPage {
                messages: vec![],
                older: None,
                clipped: false
            }
        ));
    }
    fn text(id: &str, role: Role, text: &str) -> Message {
        Message {
            id: id.into(),
            role,
            text: text.into(),
            streaming: false,
            prefix: None,
            timestamp_ms: None,
            tool_name: None,
            tool_status: None,
            tool_layout: None,
            turn: None,
        }
    }
    fn prefix(before: usize, end: usize) -> HistoryCursor {
        HistoryCursor {
            text_end: Some(end),
            ..cursor(before)
        }
    }
    fn fragment(id: &str, part: &str, more: Option<HistoryCursor>) -> HistoryPage {
        let mut msg = text(id, Role::Assistant, part);
        msg.prefix = more;
        HistoryPage {
            messages: vec![msg],
            older: None,
            clipped: more.is_some(),
        }
    }
    #[test]
    fn multi_page_utf8_answer_keeps_the_older_cursor_and_copies_without_seams() {
        let mut s = Thread::default();
        let a = "界🙂";
        let b = "привет ";
        let first = prefix(11, a.len() + b.len());
        let next = prefix(11, a.len());
        let state = || State {
            chat: "a".into(),
            older: Some(cursor(9)),
            truncated: true,
            messages: fragment("row-11", "end", Some(first)).messages,
            ..Default::default()
        };
        s.replace(state());
        assert_eq!(s.previous(), Some(first));
        assert!(!s.prepend(first, fragment("row-11", b, Some(first))));
        assert!(!s.prepend(first, fragment("another", b, Some(next))));
        assert!(!s.prepend(
            first,
            fragment("row-11", b, Some(prefix(11, a.chars().count())))
        ));
        assert!(s.prepend(first, fragment("row-11", b, Some(next))));
        s.replace(state());
        assert_eq!(s.previous(), Some(next));
        assert!(s.prepend(next, fragment("row-11", a, None)));
        assert_eq!(s.previous(), Some(cursor(9)));
        assert!(!s.prepend(next, fragment("row-11", a, None)));
        assert!(s.prepend(
            cursor(9),
            HistoryPage {
                messages: vec![text("row-9", Role::User, "question")],
                older: None,
                clipped: false,
            }
        ));
        s.replace(state());
        assert_eq!(s.answer(3), format!("{a}{b}end"));
        assert_eq!(s.previous(), None);
        assert!(!s.clipped);
        let mut edited = state();
        edited.messages[0].text = "new".into();
        s.replace(edited);
        assert_eq!(s.previous(), Some(first));
        assert_eq!(s.answer(0), "new");
    }
    #[test]
    fn thinking_is_between_the_active_row_and_queue_not_on_top_of_a_stream_or_prompt() {
        let mut s = Thread::default();
        let mut state = State {
            chat: "a".into(),
            run_id: Some("running".into()),
            messages: vec![
                text("r", Role::Assistant, ""),
                text("queued-1", Role::User, "later"),
            ],
            ..Default::default()
        };
        state.messages[0].streaming = true;
        s.replace(state);
        assert_eq!(
            s.display_rows(),
            [Row::Message(0), Row::Activity, Row::Message(1)]
        );
        s.rows[0].text = "hello".into();
        assert!(!s.thinking());
        s.rows[0].streaming = false;
        assert!(s.thinking());
        s.tail.requests.push(Prompt::Desktop {
            id: "q".into(),
            title: "request".into(),
        });
        assert!(!s.thinking());
        s.tail.requests.clear();
        s.tail.run_id = None;
        assert!(!s.thinking());
    }
    #[test]
    fn collapsed_page_keeps_an_anchor_inside_the_chain_and_crosses_hidden_rows() {
        let mut s = Thread::default();
        s.replace(page(200));
        let key = s.display_rows()[1].key(&s).to_string();
        assert!(s.prepend(
            cursor(200),
            HistoryPage {
                messages: page(100).messages,
                older: Some(cursor(100)),
                clipped: false
            }
        ));
        assert_eq!(s.find_row(&s.display_rows(), &key), Some(1));
        assert!(s.prepend(
            cursor(100),
            HistoryPage {
                messages: vec![],
                older: None,
                clipped: false
            }
        ));
        assert_eq!(s.find_row(&s.display_rows(), &key), Some(0));
        assert_eq!(s.display_rows(), [Row::Tools(0..200)]);
    }
    #[test]
    fn selection_uses_opaque_ids_not_titles_and_can_be_undone() {
        let mut s = Thread::default();
        s.options(vec![Setting {
            id: "model".into(),
            name: "Модель".into(),
            value: "work-a".into(),
            options: ["work-a", "home-a"]
                .map(|id| SettingChoice {
                    group: Some(id.into()),
                    name: "a".into(),
                    value: id.into(),
                    description: None,
                })
                .into(),
        }]);
        s.choose("model", "home-a");
        assert_eq!(s.selected(&s.settings[0]), "home-a");
        assert_eq!(s.caption(), "→ a");
        s.choose("model", "work-a");
        assert!(s.deferred.is_none());
        s.choose("model", "stale");
        assert!(s.deferred.is_none());
    }
}
