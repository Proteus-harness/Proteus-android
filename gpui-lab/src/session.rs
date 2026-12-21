//! The live tail is a replacement, not a series of deltas. Only pages the user
//! approaches extend it. A fresh watch invalidates previous pointers.
use crate::draft::Draft;
use crate::history;
use crate::wire::*;
use std::collections::{BTreeMap, HashSet, VecDeque};

pub(crate) struct ReopeningInput {
    prompt: Prompt,
    answers: BTreeMap<String, Vec<String>>,
    drafts: BTreeMap<String, Draft>,
}

#[derive(Default)]
pub struct Thread {
    pub tail: State,
    pub older: Option<HistoryCursor>,
    pub rows: VecDeque<Message>,
    last_turn_index: Option<usize>,
    start: usize,
    reading: bool,
    pub clipped: bool,
    pub answers: BTreeMap<String, Vec<String>>,
    answer_drafts: BTreeMap<String, Draft>,
    reopening_input: Option<ReopeningInput>,
    pub settings: Vec<Setting>,
    pub deferred: Option<(String, String)>,
    options_revision: u64,
    pub open: HashSet<String>,
    pub detail: Option<(String, ToolDetail)>,
    pending_detail: Option<(uuid::Uuid, String)>,
}

impl Thread {
    fn reserve_rows(&mut self, additional: usize) {
        if self.rows.capacity() - self.rows.len() < additional {
            // Allow several prepends to reuse the allocation without doubling
            // retained capacity once a long history is already open.
            let spare = (self.rows.len() / 8).min(1024);
            self.rows.reserve_exact(additional + spare);
        }
    }

    pub fn replace(&mut self, mut state: State) {
        if self
            .detail
            .as_ref()
            .is_some_and(|(id, _)| !self.same_tool_view(id, &state.messages))
        {
            self.detail = None;
        }
        if self
            .pending_detail
            .as_ref()
            .is_some_and(|(_, id)| !self.same_tool_view(id, &state.messages))
        {
            self.pending_detail = None;
        }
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
                for r in self.rows.range_mut(self.start.min(at)..at) {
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
        let messages = std::mem::take(&mut state.messages);
        let live_turn = messages.iter().rposition(|row| row.turn.is_some());
        if keep {
            // A new live turn takes precedence. Rescan old rows only when
            // the previously newest turn was in a suffix we now discard.
            self.last_turn_index = live_turn.map(|at| self.start + at).or_else(|| {
                let old = self.last_turn_index?;
                if old < self.start {
                    Some(old)
                } else {
                    self.rows.range(..self.start).rposition(|row| row.turn.is_some())
                }
            });
            self.rows.truncate(self.start);
            self.reserve_rows(messages.len());
            self.rows.extend(messages);
        } else {
            self.last_turn_index = live_turn;
            self.start = 0;
            self.older = state.older;
            self.reading = false;
            self.clipped = state.truncated && state.older.is_none() && prefix.is_none();
            // Take the fresh tail's allocation instead of keeping space for
            // a retired, potentially much larger display history.
            self.rows = messages.into();
        }
        // A displayed tool can own at most one row key and one group key.
        // Keep modest slack so rolling live snapshots need not sweep on
        // every token, but cannot accumulate retired keys indefinitely.
        let disclosures_budget = self.rows.len().saturating_mul(2).saturating_add(32);
        if self.open.len() > disclosures_budget {
            self.retain_visible_tool_disclosures();
        }
        if self.open.capacity() > disclosures_budget.saturating_mul(2) {
            self.open.shrink_to_fit();
        }
        let same_request = self.request_matches(state.requests.first());
        if let Some(reopening) = self.reopening_input.take() {
            if same_request {
                self.answers = reopening.answers;
                self.answer_drafts = reopening.drafts;
            }
        } else if !same_request {
            self.answers.clear();
            self.answer_drafts.clear();
        }
        self.tail = state;
    }
    fn same_tool_view(&self, id: &str, next: &[Message]) -> bool {
        self.rows
            .iter()
            .skip(self.start)
            .find(|m| m.id == id)
            .zip(next.iter().find(|m| m.id == id))
            .is_some_and(|(old, new)| {
                let watch = old.tool_layout.as_ref().and_then(|l| l.watch);
                watch.is_some()
                    && watch == new.tool_layout.as_ref().and_then(|l| l.watch)
                    && matches!((&old.role, &new.role), (Role::Tool, Role::Tool))
                    && old.streaming == new.streaming
                    && old.tool_status == new.tool_status
                    && old.text == new.text
            })
    }

    pub fn begin_tool_detail(&mut self, watch: uuid::Uuid, row: &str) {
        self.pending_detail = Some((watch, row.to_owned()));
    }
    pub fn finish_tool_detail(&mut self, watch: uuid::Uuid, row: &str) -> bool {
        self.pending_detail
            .take()
            .is_some_and(|(current, id)| current == watch && id == row)
    }
    pub fn cancel_tool_detail(&mut self) {
        self.pending_detail = None;
    }

    pub fn previous(&self) -> Option<HistoryCursor> {
        self.rows.front().and_then(|m| m.prefix).or(self.older)
    }
    pub fn prepend(&mut self, cursor: HistoryCursor, mut page: HistoryPage) -> bool {
        if self.previous() != Some(cursor) || !history::valid_page(cursor, &page) {
            return false;
        }
        if page.messages.is_empty() {
            // A validated empty page can only advance history metadata.
            // There is nothing to deduplicate or prepend to the rows.
            self.older = page.older;
            self.clipped |= page.clipped;
            self.reading = true;
            return true;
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
        let count = page.messages.len();
        self.last_turn_index = self
            .last_turn_index
            .map(|at| at + count)
            .or_else(|| page.messages.iter().rposition(|row| row.turn.is_some()));
        self.start += count;
        self.reading = true;
        // Keep the existing history in place. Only the new prefix moves
        // here unless the deque needs more backing storage.
        self.reserve_rows(page.messages.len());
        for row in page.messages.into_iter().rev() {
            self.rows.push_front(row);
        }
        true
    }
    pub fn move_answer_draft(&mut self, from: usize, to: usize, draft: &mut Draft) {
        let Some(Prompt::Input { questions, .. }) = self.tail.requests.first() else {
            return;
        };
        let Some(next) = questions.get(to) else {
            return;
        };
        let mut leaving = std::mem::take(draft);
        if to < from
            && !leaving.text.is_empty()
            && let Some(previous) = questions.get(from)
            && (previous.is_other || previous.options.is_empty())
        {
            // Back is not a submission. Retain the editor without adding its
            // unchecked text to the answers sent by the final button.
            leaving.marked = None;
            self.answer_drafts.insert(previous.id.clone(), leaving);
        }
        let committed = self.answers.get_mut(&next.id).and_then(|answers| {
            let pos = answers
                .iter()
                .position(|text| !next.options.iter().any(|o| o.label == *text))?;
            Some(answers.remove(pos))
        });
        if let Some(parked) = self.answer_drafts.remove(&next.id) {
            *draft = parked;
        } else if let Some(text) = committed {
            draft.edit(None, &text, false, None);
        }
    }
    pub(crate) fn take_reopening_input(&mut self) -> Option<ReopeningInput> {
        if let Some(input) = self.reopening_input.take() {
            return Some(input);
        }
        if !matches!(self.tail.requests.first(), Some(Prompt::Input { .. })) {
            return None;
        }
        // Move the form and drafts, not the history. Nothing is displayed or
        // sent until a fresh snapshot confirms the exact same form.
        Some(ReopeningInput {
            prompt: self.tail.requests.remove(0),
            answers: std::mem::take(&mut self.answers),
            drafts: std::mem::take(&mut self.answer_drafts),
        })
    }

    pub(crate) fn reopen_input(&mut self, input: Option<ReopeningInput>) -> bool {
        self.reopening_input = input;
        self.reopening_input.is_some()
    }

    pub(crate) fn request_matches(&self, next: Option<&Prompt>) -> bool {
        let Some(input) = &self.reopening_input else {
            return self.request_id() == next.map(prompt_id);
        };
        let (
            Prompt::Input { id, title, questions },
            Some(Prompt::Input { id: next_id, title: next_title, questions: next_questions }),
        ) = (&input.prompt, next) else {
            return false;
        };
        if id != next_id || title != next_title || questions.len() != next_questions.len() {
            return false;
        }
        questions.iter().zip(next_questions).all(|(a, b)| {
            fn shape(q: &Question) -> (&str, &str, &str, bool, bool) {
                let Question { id, header, question, multi_select, is_other, options: _ } = q;
                (id, header, question, *multi_select, *is_other)
            }
            shape(a) == shape(b)
                && a.options.iter().map(|Choice { label, description }| (label, description))
                    .eq(b.options.iter().map(|Choice { label, description }| (label, description)))
        })
    }

    pub fn request_id(&self) -> Option<&str> {
        self.tail.requests.first().map(prompt_id)
    }
    pub fn busy(&self) -> bool {
        self.tail.run_id.is_some()
    }
    pub fn retained_history_rows(&self) -> usize {
        self.start
    }

    pub fn idle(&self) -> bool {
        !self.busy() && self.tail.requests.is_empty()
    }
    fn retain_visible_tool_disclosures(&mut self) {
        if self.open.is_empty() {
            return;
        }
        let mut tools = HashSet::new();
        let mut groups = HashSet::new();
        for row in self.rows.iter().filter(|row| matches!(row.role, Role::Tool)) {
            tools.insert(row.id.as_str());
            groups.insert(tool_chain(row));
        }
        let before = self.open.len();
        self.open.retain(|key| {
            tools.contains(key.as_str())
                || key.strip_prefix("chain:").is_some_and(|id| groups.contains(id))
        });
        if self.open.len() < before {
            self.open.shrink_to_fit();
        }
    }

    pub fn release_reading(&mut self) -> bool {
        if !self.reading {
            return false;
        }
        // Keep just the current snapshot on an explicit return to live.
        // split_off gives the small tail its own backing allocation.
        self.last_turn_index = self.last_turn_index.and_then(|at| at.checked_sub(self.start));
        self.rows = self.rows.split_off(self.start);
        self.retain_visible_tool_disclosures();
        self.start = 0;
        self.reading = false;
        self.older = self.tail.older;
        self.clipped = self.tail.truncated
            && self.older.is_none()
            && (self.rows.is_empty() || self.rows[0].prefix.is_none());
        if self
            .detail
            .as_ref()
            .is_some_and(|(id, _)| !self.rows.iter().any(|m| m.id == *id))
        {
            self.detail = None;
        }
        true
    }
    pub fn options(&mut self, mut settings: Vec<Setting>) {
        settings.retain(|f| {
            matches!(f.id.as_str(), "model" | "reasoning_effort") && !f.options.is_empty()
        });
        self.settings = settings;
        self.options_revision = self.options_revision.wrapping_add(1);
        if self
            .deferred
            .as_ref()
            .is_some_and(|(key, value)| {
                self.current_for_choice(key, value)
                    .is_none_or(|current| current == value)
            })
        {
            self.deferred = None;
        }
    }
    pub fn options_revision(&self) -> u64 {
        self.options_revision
    }
    fn current_for_choice(&self, key: &str, value: &str) -> Option<&str> {
        self.settings
            .iter()
            .find(|s| s.id == key && s.options.iter().any(|c| c.value == value))
            .map(|field| field.value.as_str())
    }
    pub fn choose(&mut self, key: &str, value: &str) {
        let Some(current) = self.current_for_choice(key, value) else {
            return;
        };
        if current != value {
            self.deferred = Some((key.to_string(), value.to_string()));
        } else if self.deferred.as_ref().is_some_and(|(id, _)| id == key) {
            // Returning to the applied value only undoes this field's choice.
            self.deferred = None;
        }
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
        self.rows.get(self.last_turn_index?)?.turn.as_ref()
    }
    pub fn answer_with_coverage(&self, end: usize) -> (String, bool) {
        let start = self.rows
            .range(..=end)
            .rposition(|m| matches!(m.role, Role::User))
            .map_or(0, |i| i + 1);
        // If we did not see the User boundary, an earlier page may contain
        // the start of this same answer (even when individual rows are whole).
        let partial = start == 0 && (self.previous().is_some() || self.clipped);
        let mut text = String::new();
        let mut previous = None;
        for m in self.rows.range(start..=end) {
            if matches!(m.role, Role::Assistant) {
                let source = history::source(&m.id);
                if previous.is_some_and(|id| id != source) {
                    text.push_str("\n\n");
                }
                text.push_str(&m.text);
                previous = Some(source);
            }
        }
        (text, partial)
    }

    #[cfg(test)]
    pub fn answer(&self, end: usize) -> String {
        self.answer_with_coverage(end).0
    }
    pub fn thinking(&self) -> bool {
        self.busy()
            && self.tail.requests.is_empty()
            && !self.rows
                .range(self.start..)
                .rev()
                .find(|m| !m.id.starts_with("queued-"))
                .is_some_and(|m| {
                    m.streaming && !m.text.is_empty() && matches!(m.role, Role::Assistant)
                })
    }
    /// Prepending can extend a collapsed chain, replacing its head but not
    /// the tool the reader had in view.
    pub fn find_row(&self, items: &[Row], id: &str) -> Option<usize> {
        self.find_rows(items, [Some(id)])[0]
    }

    pub fn find_rows<const N: usize>(
        &self, items: &[Row], mut missing: [Option<&str>; N],
    ) -> [Option<usize>; N] {
        let mut found = [None; N];
        let mut remaining = missing.iter().flatten().count();
        if remaining == 0 {
            return found;
        }
        for (index, row) in items.iter().enumerate() {
            let mut note = |id: &str| {
                for (target, position) in missing.iter_mut().zip(&mut found) {
                    if *target == Some(id) {
                        *position = Some(index);
                        *target = None;
                        remaining -= 1;
                    }
                }
                remaining == 0
            };
            let done = match row {
                Row::Tools(range) => self.rows.range(range.clone()).any(|m| note(&m.id)),
                _ => note(row.key(self)),
            };
            if done {
                break;
            }
        }
        found
    }
    pub fn display_rows(&self) -> Vec<Row> {
        let mut out = vec![];
        self.for_each_display_row(|row| out.push(row));
        out
    }

    pub fn has_earlier_row(&self) -> bool {
        self.previous().is_some() || self.clipped
    }

    pub fn for_each_display_row(&self, emit: impl FnMut(Row)) {
        self.for_each_display_row_from(0, self.thinking(), emit);
    }

    pub fn for_each_display_row_from(
        &self, mut at: usize, mut activity: bool, mut emit: impl FnMut(Row),
    ) {
        if at == 0 && self.has_earlier_row() {
            emit(Row::Earlier);
        }
        while at < self.rows.len() {
            let start = at;
            let row = &self.rows[at];
            at += 1;
            if activity && row.id.starts_with("queued-") {
                emit(Row::Activity);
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
                emit(Row::Tools(start..at));
            } else {
                emit(Row::Message(start));
            }
        }
        if activity {
            emit(Row::Activity)
        }
    }
}

pub(crate) fn tool_chain(first: &Message) -> &str {
    first
        .tool_layout
        .as_ref()
        .and_then(|layout| layout.chain.as_deref())
        .unwrap_or(&first.id)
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
    fn questions(id: &str) -> State {
        let question = |id: &str, options: Vec<Choice>| Question {
            id: id.into(),
            header: String::new(),
            question: id.into(),
            multi_select: false,
            is_other: options.is_empty(),
            options,
        };
        State {
            chat: "a".into(),
            requests: vec![Prompt::Input {
                id: id.into(),
                title: "Setup".into(),
                questions: vec![
                    question(
                        "target",
                        vec![Choice {
                            label: "local".into(),
                            description: String::new(),
                        }],
                    ),
                    question("notes", vec![]),
                ],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn back_preserves_unsubmitted_answer_and_caret_without_committing_it() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        let mut draft = Draft::default();
        thread.answers.insert("target".into(), vec!["local".into()]);
        thread.move_answer_draft(0, 1, &mut draft);
        draft.edit(None, "пример 🦀", true, Some(6..6));

        thread.move_answer_draft(1, 0, &mut draft);
        assert!(draft.text.is_empty());
        assert_eq!(thread.answers["target"], ["local"]);
        assert!(!thread.answers.contains_key("notes"));

        // Another snapshot of the same question does not discard the draft.
        thread.replace(questions("request-a"));
        thread.move_answer_draft(0, 1, &mut draft);
        assert_eq!(draft.text, "пример 🦀");
        assert_eq!(draft.utf16(draft.selection.clone()), 6..6);
        assert!(draft.marked.is_none());
        assert!(!thread.answers.contains_key("notes"));

        // Composition was retired with the old keyboard focus.
        draft.edit(None, "!", false, None);
        assert_eq!(draft.text, "пример! 🦀");
    }

    #[test]
    fn a_new_request_never_inherits_a_parked_answer() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        let mut draft = Draft::default();
        draft.edit(None, "first prompt only", false, None);
        thread.move_answer_draft(1, 0, &mut draft);
        thread.replace(questions("request-b"));
        thread.move_answer_draft(0, 1, &mut draft);
        assert!(draft.text.is_empty());
        assert!(thread.answers.is_empty());
    }

    #[test]
    fn revisiting_a_submitted_custom_choice_preserves_existing_edit_semantics() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        let mut draft = Draft::default();
        thread
            .answers
            .insert("notes".into(), vec!["accepted".into()]);
        thread.move_answer_draft(0, 1, &mut draft);
        assert_eq!(draft.text, "accepted");
        assert!(thread.answers["notes"].is_empty());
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
    fn replacing_the_history_epoch_retires_its_row_allocation() {
        let mut s = Thread::default();
        s.replace(page(501));
        assert_eq!(s.tail.messages.capacity(), 0);
        for first in [401, 301, 201, 101, 1] {
            assert!(s.prepend(
                cursor(first + 100),
                HistoryPage {
                    messages: page(first).messages,
                    older: Some(cursor(first)),
                    clipped: false,
                },
            ));
        }
        s.replace(page(501));
        assert_eq!(s.rows.len(), 600);
        assert_eq!(s.previous(), Some(cursor(1)));
        assert_eq!(s.tail.messages.capacity(), 0);
        let mut fresh = page(501);
        fresh.older.as_mut().unwrap().epoch = Uuid::from_u128(3);
        let incoming_capacity = fresh.messages.capacity();
        let incoming_cursor = fresh.older;
        s.replace(fresh);
        assert_eq!(s.rows.len(), 100);
        assert_eq!(s.rows.capacity(), incoming_capacity);
        assert_eq!(s.tail.messages.capacity(), 0);
        assert_eq!(s.previous(), incoming_cursor);
        assert_eq!(s.rows.front().unwrap().id, "row-501");
    }
    #[test]
    fn prepending_into_free_slots_keeps_current_rows_in_place() {
        let mut s = Thread::default();
        let mut live = page(101);
        live.messages.reserve_exact(100);
        s.replace(live);
        let original_address = &s.rows[0] as *const Message;
        assert!(s.prepend(
            cursor(101),
            HistoryPage {
                messages: page(1).messages,
                older: Some(cursor(1)),
                clipped: false,
            },
        ));
        assert_eq!(s.rows.len(), 200);
        assert_eq!(s.rows[0].id, "row-1");
        assert_eq!(s.rows[100].id, "row-101");
        assert_eq!(&s.rows[100] as *const Message, original_address);
        assert_eq!(s.display_rows(), [Row::Earlier, Row::Tools(0..200)]);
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
    #[test]
    fn returning_to_live_releases_reading_and_restores_the_snapshot_cursor() {
        let mut thread = Thread::default();
        thread.replace(page(501));
        for first in [401, 301, 201, 101, 1] {
            assert!(thread.prepend(
                cursor(first + 100),
                HistoryPage {
                    messages: page(first).messages,
                    older: Some(cursor(first)),
                    clipped: false,
                },
            ));
        }
        assert_eq!(thread.previous(), Some(cursor(1)));
        assert_eq!(thread.rows.len(), 600);
        thread.detail = Some(("row-1".into(), ToolDetail::default()));
        assert!(thread.release_reading());
        assert!(!thread.release_reading());
        assert_eq!(thread.previous(), Some(cursor(501)));
        assert_eq!(thread.rows.len(), 100);
        assert_eq!(thread.rows.capacity(), 100);
        assert_eq!(thread.rows[0].id, "row-501");
        assert!(thread.detail.is_none());
        thread.replace(page(502));
        assert_eq!(thread.rows.len(), 100);
        assert_eq!(thread.rows[0].id, "row-502");
        assert!(thread.prepend(
            cursor(502),
            HistoryPage {
                messages: page(402).messages,
                older: Some(cursor(402)),
                clipped: false,
            },
        ));
        assert_eq!(thread.rows.len(), 200);
    }
}
