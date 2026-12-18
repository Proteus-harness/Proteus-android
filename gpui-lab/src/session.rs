//! The live tail is a replacement, not a series of deltas. Only pages the user
//! explicitly requested extend it. A fresh watch invalidates previous pointers.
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
        let same = self.tail.chat == state.chat
            && self
                .tail
                .older
                .zip(state.older)
                .is_some_and(|(a, b)| a.watch == b.watch && a.epoch == b.epoch);
        if !same || !self.reading {
            self.start = 0;
            self.older = state.older;
            self.reading = false;
            self.clipped = state.truncated && state.older.is_none();
        } else if self.tail.older != state.older {
            // Bridge a sliding 100-row window only via a verified shared ID.
            let anchor = state.messages.iter().find(|m| !m.id.starts_with("queued-"));
            if let Some(at) = anchor.and_then(|m| self.rows.iter().rposition(|r| r.id == m.id)) {
                for r in &mut self.rows[self.start.min(at)..at] {
                    if let Some(layout) = &mut r.tool_layout {
                        layout.watch = None;
                    }
                }
                self.start = at;
            } else {
                self.start = 0;
                self.older = state.older;
                self.reading = false;
            }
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
    pub fn prepend(&mut self, cursor: HistoryCursor, mut page: HistoryPage) -> bool {
        if self.older != Some(cursor) {
            return false;
        }
        self.older = page.older;
        self.clipped |= page.clipped;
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
        self.rows[start..end + 1]
            .iter()
            .filter(|m| matches!(m.role, Role::Assistant))
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
    pub fn display_rows(&self) -> Vec<Row> {
        let mut out = vec![];
        if self.older.is_some() || self.clipped {
            out.push(Row::Earlier);
        }
        let mut at = 0;
        let mut activity =
            self.busy() && self.tail.requests.is_empty() && !self.rows.iter().any(|m| m.streaming);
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
