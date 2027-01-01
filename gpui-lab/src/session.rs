//! The live tail is a replacement, not a series of deltas. Only pages the user
//! approaches extend it. A fresh watch invalidates previous pointers.
use crate::draft::Draft;
use crate::history;
use crate::tool_members::ToolMembers;
use crate::tool_preview::ToolText;
use crate::wire::*;
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    hash::BuildHasher,
    sync::Arc,
};

/// The phone protocol before structured queue metadata sends a presentation
/// prefix only on Desktop-owned synthetic rows. Never interpret user content
/// as queue state, and never use this text to submit a server operation.
pub(crate) fn queued_text(m: &Message) -> Option<(&'static str, &str)> {
    if !matches!(m.role, Role::User) || !m.id.starts_with("queued-") {
        return None;
    }
    [("В очереди · ", "В очереди"), ("Черновик · ", "Черновик")]
        .into_iter()
        .find_map(|(prefix, status)| m.text.strip_prefix(prefix).map(|text| (status, text)))
}

pub(crate) struct ReopeningInput {
    prompt: Prompt,
    answers: BTreeMap<String, Vec<String>>,
    drafts: BTreeMap<String, Draft>,
    accepted: bool,
}

// The renderer and its copy button share the admitted detail until it is
// closed, instead of copying the full remote output on every repaint.
pub(crate) struct DisplayToolDetail {
    pub(crate) subject: ToolText,
    #[cfg(target_os = "android")]
    pub(crate) syntax: crate::shell_syntax::Cache,
    pub(crate) output: ToolText,
    pub(crate) truncated: bool,
}

impl From<ToolDetail> for DisplayToolDetail {
    fn from(mut detail: ToolDetail) -> Self {
        // Enforce the server's per-block limit locally as well. Even with
        // every live tool open, retained detail text stays under 8 MiB.
        const LIMIT: usize = 40_000;
        for text in [&mut detail.subject, &mut detail.output] {
            if text.len() > LIMIT {
                text.truncate(text.floor_char_boundary(LIMIT));
                detail.truncated = true;
            }
        }
        Self {
            subject: ToolText::new(detail.subject),
            #[cfg(target_os = "android")]
            syntax: Default::default(),
            output: ToolText::new(detail.output),
            truncated: detail.truncated,
        }
    }
}

#[cfg(target_os = "android")]
impl DisplayToolDetail {
    // Run on the RPC worker. Warm only the initially visible command branch,
    // using the same bounded, possibly CRLF-normalized text as tool_block.
    pub(crate) fn prepare(raw: ToolDetail, shell_expanded: Option<bool>) -> Self {
        let body = Self::from(raw);
        if let Some(expanded) = shell_expanded && !body.subject.is_empty() {
            let (text, preview) = if !body.subject.needs_preview() {
                (body.subject.original(), false)
            } else if expanded {
                (body.subject.expanded(), false)
            } else {
                (body.subject.preview().clone(), true)
            };
            let _ = body.syntax.spans(&text, preview);
        }
        body
    }
}

struct PendingDetail {
    watch: uuid::Uuid,
    row: String,
    // A replacement can invalidate an in-flight read without changing
    // either wire key. Keep its slot occupied until that read returns.
    stale: bool,
}

fn tool_watch(row: &Message) -> Option<uuid::Uuid> {
    if !matches!(row.role, Role::Tool) || row.child.is_some() {
        return None;
    }
    row.tool_layout.as_ref()?.watch.filter(|watch| !watch.is_nil())
}

#[derive(Default)]
struct CaptionCache {
    choices: [Option<usize>; 2],
    missing: [Option<String>; 2],
    pending: bool,
    text: Option<Arc<str>>,
}

/// A negative-only index: every possible match still compares the real
/// row ID. Use smaller buckets for ordinary paged sessions; keep full hashes
/// in exceptionally long archives where extra exact scans would add up.
const COMPACT_ARCHIVE_ROWS: usize = 128 * 1024;

// Only already-keyed fingerprints use this table hasher. RandomState
// still hashes raw (possibly untrusted) message IDs and is independently
// seeded for every index. Repeat compact bits before multiplying so both
// 32- and 64-bit hashbrown tags have entropy.
#[derive(Default)]
struct FingerprintHasher(u64);

impl std::hash::Hasher for FingerprintHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }

    fn write_u32(&mut self, value: u32) {
        let value = u64::from(value);
        self.write_u64((value << 32) | value);
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = self.0.rotate_left(19) ^ value.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

struct FingerprintIndex<K> {
    raw: std::hash::RandomState,
    values: HashSet<K, std::hash::BuildHasherDefault<FingerprintHasher>>,
}

impl<K: Eq + std::hash::Hash> FingerprintIndex<K> {
    fn with_capacity(rows: usize) -> Self {
        Self {
            raw: std::hash::RandomState::new(),
            values: HashSet::with_capacity_and_hasher(rows, Default::default()),
        }
    }
}

enum ArchiveIds {
    Compact(FingerprintIndex<u32>),
    Full(FingerprintIndex<u64>),
}

impl ArchiveIds {
    fn with_capacity(rows: usize) -> Self {
        if rows <= COMPACT_ARCHIVE_ROWS {
            Self::Compact(FingerprintIndex::with_capacity(rows))
        } else {
            Self::Full(FingerprintIndex::with_capacity(rows))
        }
    }

    fn build<'a>(rows: impl ExactSizeIterator<Item = &'a Message>, full: bool) -> Self {
        let mut index = if full {
            Self::Full(FingerprintIndex::with_capacity(rows.len()))
        } else {
            Self::with_capacity(rows.len())
        };
        let hash = index.hasher().clone();
        index.extend(rows.map(|row| hash.hash_one(row.id.as_str())));
        index
    }

    fn hasher(&self) -> &std::hash::RandomState {
        match self {
            Self::Compact(index) => &index.raw,
            Self::Full(index) => &index.raw,
        }
    }

    fn contains(&self, hash: u64) -> bool {
        match self {
            Self::Compact(index) => index.values.contains(&(hash as u32)),
            Self::Full(index) => index.values.contains(&hash),
        }
    }

    fn might_overlap(&self, ids: &HashSet<&str>) -> bool {
        match self {
            Self::Compact(index) => ids.iter().any(|id| index.values.contains(&(index.raw.hash_one(*id) as u32))),
            Self::Full(index) => ids.iter().any(|id| index.values.contains(&index.raw.hash_one(*id))),
        }
    }

    fn extend(&mut self, hashes: impl Iterator<Item = u64>) {
        match self {
            Self::Compact(index) => index.values.extend(hashes.map(|hash| hash as u32)),
            Self::Full(index) => index.values.extend(hashes),
        }
    }

    #[cfg(test)]
    fn insert(&mut self, hash: u64) {
        self.extend(std::iter::once(hash));
    }
}

#[cfg(test)]
mod archive_tests;

// Soft limits for speculation, not for pages the reader can navigate to.
// Bound both many small rows and a few very large answer fragments.
const PREFETCH_ARCHIVE_ROWS: usize = 4096;
const PREFETCH_ARCHIVE_BYTES: usize = 8 * 1024 * 1024;

#[cfg(test)]
#[test]
fn fingerprint_table_preserves_keyed_membership_and_compact_collisions() {
    for capacity in [20, COMPACT_ARCHIVE_ROWS + 1] {
        let mut index = ArchiveIds::with_capacity(capacity);
        let raw = index.hasher().clone();
        let full = capacity > COMPACT_ARCHIVE_ROWS;
        let present: Vec<_> = (0..1000).map(|i| format!("row-{i}")).collect();
        let hashes: HashSet<_> = present.iter().map(|id| raw.hash_one(id.as_str())).collect();
        index.extend(hashes.iter().copied());
        let compact: HashSet<_> = hashes.iter().map(|hash| *hash as u32).collect();
        for n in 0..2000 {
            let id = format!("row-{n}");
            let hash = raw.hash_one(id.as_str());
            let expected = if full { hashes.contains(&hash) } else { compact.contains(&(hash as u32)) };
            assert_eq!(index.contains(hash), expected);
            assert_eq!(index.might_overlap(&HashSet::from([id.as_str()])), expected);
        }
    }

    // A positive compact match is still only a candidate; the caller owns
    // the exact ID comparison and promotion to the full index.
    let mut compact = ArchiveIds::with_capacity(1);
    compact.insert(0x1234_5678_0000_0137);
    assert!(compact.contains(0x9876_5432_0000_0137));
    let mut full = ArchiveIds::with_capacity(COMPACT_ARCHIVE_ROWS + 1);
    full.insert(0x1234_5678_0000_0137);
    assert!(!full.contains(0x9876_5432_0000_0137));
}

// Only the existing warm, bounded history page admission uses this table.
// 0 denotes empty; 1..=100 denotes the input row index plus one.
fn page_id_slot(
    slots: &[u8; 256],
    fingerprints: &[u64],
    rows: &[Message],
    id: &str,
    hash: u64,
) -> Result<(), u8> {
    let mut slot = hash as u8;
    loop {
        let entry = slots[usize::from(slot)];
        if entry == 0 {
            return Err(slot);
        }
        let index = usize::from(entry) - 1;
        if fingerprints[index] == hash && rows[index].id == id {
            return Ok(());
        }
        slot = slot.wrapping_add(1);
    }
}

fn page_id_slots(
    rows: &[Message],
    fingerprints: &mut [u64],
    raw: &std::hash::RandomState,
) -> Option<[u8; 256]> {
    debug_assert!(rows.len() <= 100 && rows.len() == fingerprints.len());
    let mut slots = [0; 256];
    for (index, row) in rows.iter().enumerate() {
        let hash = raw.hash_one(row.id.as_str());
        let Err(slot) = page_id_slot(&slots, fingerprints, rows, &row.id, hash) else {
            return None;
        };
        fingerprints[index] = hash;
        slots[usize::from(slot)] = (index + 1) as u8;
    }
    Some(slots)
}

#[derive(Default)]
pub struct Thread {
    pub tail: State,
    pub older: Option<HistoryCursor>,
    pub rows: VecDeque<Message>,
    last_turn_index: Option<usize>,
    last_archived_turn: Option<usize>,
    // Last user boundary or assistant text in the stable archive. The
    // copy-button test can reach it without traversing a long tool turn.
    archived_answer_edge: Cell<ArchivedAnswerEdge>,
    last_active_offset: Option<usize>,
    start: usize,
    // Owned string capacities in rows[..start]. No charge for the live tail.
    archived_heap_bytes: usize,
    archived_ids: Option<ArchiveIds>,
    first_archived_queue: Option<usize>,
    reading: bool,
    pub clipped: bool,
    pub answers: BTreeMap<String, Vec<String>>,
    answer_drafts: BTreeMap<String, Draft>,
    reopening_input: Option<ReopeningInput>,
    input_revision: u64,
    input_answer_accepted: bool,
    pub settings: Vec<Setting>,
    pub deferred: Option<(String, String)>,
    options_revision: u64,
    caption_cache: RefCell<CaptionCache>,
    pub open: HashSet<String>,
    // Only the wire's live window (at most 100 rows) owns these entries.
    details: HashMap<String, DisplayToolDetail>,
    queued_details: VecDeque<(uuid::Uuid, String)>,
    pending_detail: Option<PendingDetail>,
    refresh_details: bool,
}

fn same_settings(current: &[Setting], incoming: &[Setting]) -> bool {
    fn choice(c: &SettingChoice) -> (Option<&str>, &str, &str, Option<&str>) {
        let SettingChoice {
            group,
            value,
            name,
            description,
        } = c;
        (group.as_deref(), value, name, description.as_deref())
    }
    // The effort field can change without touching the large model list
    // that precedes it. Reject a known header difference before comparing
    // that list, and keep the complete positional comparison otherwise.
    if let ([first, second], [next_first, next_second]) = (current, incoming)
        && first.options.len() >= 128
        && first.options.len() == next_first.options.len()
        && (second.id != next_second.id || second.name != next_second.name
            || second.value != next_second.value || second.options.len() != next_second.options.len())
    {
        return false;
    }
    current.len() == incoming.len()
        && current.iter().zip(incoming).all(|(a, b)| {
            let Setting {
                id,
                name,
                value,
                options,
            } = a;
            id == &b.id
                && name == &b.name
                && value == &b.value
                && options.iter().map(choice).eq(b.options.iter().map(choice))
        })
}

// Message equality covers the complete display payload, including child
// handles. A signed zero can also change the rendered turn metric.
fn same_row(a: &Message, b: &Message) -> bool {
    let tps = |m: &Message| m.turn.as_ref().and_then(|t| t.tps).map(f64::to_bits);
    // A completed or corrected footer can change without changing the
    // body. On wide rows, reject those exact metadata differences before
    // the byte-for-byte text comparison. A metadata match proves nothing
    // about the text or the other fields.
    if a.text.len() >= 16 * 1024
        && (a.timestamp_ms != b.timestamp_ms
            || a.turn.is_some() != b.turn.is_some()
            || tps(a) != tps(b))
    {
        return false;
    }
    a == b && tps(a) == tps(b)
}

pub(crate) struct SnapshotChange {
    pub(crate) same_request: bool,
    pub(crate) stable_rows: usize,
}

#[derive(Clone, Copy, Default)]
enum ArchivedAnswerEdge {
    #[default]
    Unchecked,
    Absent,
    Found { index: usize, answer: bool },
}

impl ArchivedAnswerEdge {
    fn scan<'a>(rows: impl ExactSizeIterator<Item = &'a Message> + DoubleEndedIterator) -> Self {
        rows.enumerate().rev()
            .find_map(|(index, row)| answer_edge(row).map(|answer| Self::Found { index, answer }))
            .unwrap_or(Self::Absent)
    }

    // Traverse at most the two physical slices of a wide archived prefix.
    // Only a user/assistant can end the probe; tools need no call to
    // answer_edge or Unicode normalization.
    #[inline(never)]
    fn scan_archive(rows: &VecDeque<Message>, end: usize) -> Self {
        let (front, back) = rows.as_slices();
        let seam = front.len().min(end);
        Self::scan_slice(&back[..end - seam], seam)
            .or_else(|| Self::scan_slice(&front[..seam], 0))
            .unwrap_or(Self::Absent)
    }

    fn scan_slice(rows: &[Message], start: usize) -> Option<Self> {
        let mut answer = false;
        let index = rows.iter().rposition(|row| match row.role {
            Role::User => {
                answer = false;
                true
            }
            Role::Assistant => {
                answer = answer_edge(row).is_some();
                answer
            }
            _ => false,
        })?;
        Some(Self::Found { index: start + index, answer })
    }
}

// Keep the role check on the scan's loop, so tool/system rows do not
// call out to the Unicode whitespace check.
#[inline(always)]
fn answer_edge(row: &Message) -> Option<bool> {
    match row.role {
        Role::User => Some(false),
        Role::Assistant if assistant_has_answer(&row.text) => Some(true),
        _ => None,
    }
}

#[inline(never)]
fn assistant_has_answer(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else { return false };
    if !first.is_whitespace() {
        return true;
    }
    // A visible trailing scalar proves the result without walking a wide
    // leading whitespace run. Both inspected edges are out of the iterator.
    if text.len() >= 4096 && chars.next_back().is_some_and(|last| !last.is_whitespace()) {
        return true;
    }
    chars.any(|ch| !ch.is_whitespace())
}

#[cfg(test)]
#[test]
fn wide_assistant_answer_visibility_keeps_unicode_blankness() {
    let blank = " \r\n\u{85}\u{3000}\x0b".repeat(1_048);
    assert!(!assistant_has_answer(&blank));
    for tail in ["x", "🪶", "x ", "x\x0b", "\0"] {
        assert!(assistant_has_answer(&format!("{blank}{tail}")));
    }
    for tail in [" ", "\x0b", "\u{85}", "\u{3000}"] {
        assert!(!assistant_has_answer(&format!("{blank}{tail}")));
    }
}

const MAX_STACK_CHOICES: usize = 256;

#[inline(never)]
fn different_choice_counts(before: &[Question], after: &[Question]) -> bool {
    // The caller has already checked the total number of questions.
    before.iter().zip(after).any(|(a, b)| a.options.len() != b.options.len())
}

fn first_free_answer(answers: &[String], options: &[Choice]) -> Option<usize> {
    let is_choice = |answer: &str| options.iter().any(|o| o.label == answer);
    if answers.len() < 16 || !(48..=MAX_STACK_CHOICES).contains(&options.len()) {
        return answers.iter().position(|text| !is_choice(text));
    }
    // Probe cheaply before paying to sort. A nonchoice near the front
    // or selected labels near the top of the form usually finish here.
    let mut checked = 0;
    for (i, answer) in answers.iter().enumerate() {
        let Some(found) = options.iter().position(|o| o.label == *answer) else {
            return Some(i);
        };
        checked += found + 1;
        let remaining = &answers[i + 1..];
        if checked >= 4 * options.len() && remaining.len() >= 8 {
            return first_unlisted(remaining, options).map(|offset| i + 1 + offset);
        }
    }
    None
}

#[inline(never)]
fn first_unlisted(answers: &[String], options: &[Choice]) -> Option<usize> {
    // Borrow and sort labels, not answers. This view is discarded on
    // return, allocates no heap and keeps answer order and duplicates.
    let mut labels = [""; MAX_STACK_CHOICES];
    let labels = &mut labels[..options.len()];
    for (label, choice) in labels.iter_mut().zip(options) {
        *label = choice.label.as_str();
    }
    labels.sort_unstable();
    answers.iter().position(|answer| labels.binary_search(&answer.as_str()).is_err())
}

impl Thread {
    /// A List may race a watch, and a reconnect may retain the last transcript.
    /// Only a ready watch for this selection outranks the current catalog.
    pub(crate) fn selected_title<'a, T: AsRef<str>>(
        &'a self, active: Option<&str>, ready: bool, cards: &'a [crate::session_catalog::SessionEntry<T>],
    ) -> &'a str {
        let Some(id) = active else { return "" };
        if ready && self.tail.chat == id && !self.tail.title.trim().is_empty() {
            return &self.tail.title;
        }
        cards.iter().find(|card| card.id.as_ref() == id)
            .map(|card| card.title.as_ref())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_default()
    }

    fn reserve_rows(&mut self, additional: usize) {
        if self.rows.capacity() - self.rows.len() < additional {
            // Allow several prepends to reuse the allocation without doubling
            // retained capacity once a long history is already open.
            let spare = (self.rows.len() / 8).min(1024);
            self.rows.reserve_exact(additional + spare);
        }
    }

    // A short transcript may have no cursor. In that case the row's own
    // watch still fences its detail, but history cannot be spliced.
    fn same_history_view(&self, incoming: &State) -> Option<bool> {
        let old = self.tail.older.or_else(|| self.rows.get(self.start)?.prefix)?;
        let new = incoming.older.or_else(|| incoming.messages.first()?.prefix)?;
        Some(history::same_view(old, new))
    }

    #[cfg(test)]
    pub fn identical_live_prefix(&self, incoming: &State) -> usize {
        self.measure_live_prefix(incoming, self.same_history_view(incoming))
    }

    /// The wire sends full snapshots, not deltas. Reuse measured rows only
    /// through the first unequal display payload (including child handles,
    /// disclosure state, footer metrics and context markers). Never scan the
    /// archived prefix: the live window is bounded by the wire protocol.
    fn measure_live_prefix(&self, incoming: &State, view: Option<bool>) -> usize {
        if self.tail.chat != incoming.chat || self.refresh_details
            || (!self.details.is_empty() && view == Some(false))
        {
            return 0;
        }
        self.rows.range(self.start..).zip(&incoming.messages)
            .take_while(|(old, new)| same_row(old, new)).count()
    }

    #[cfg(test)]
    pub fn replace(&mut self, state: State) -> SnapshotChange {
        self.replace_and_measure(state, true)
    }

    /// Returns whether the pending form remains the same and the unchanged
    /// row prefix (including retained history) safe to reuse for measurement.
    pub(crate) fn replace_and_measure(&mut self, mut state: State, measure_rows: bool) -> SnapshotChange {
        let previous_start = self.start;
        // Rendering and live details need the same exact prefix. On a reset
        // without any detail owners there is no reason to compare old rows.
        let tracked = !self.open.is_empty() || !self.details.is_empty()
            || self.pending_detail.is_some() || !self.queued_details.is_empty();
        let view = self.same_history_view(&state);
        // A moved row cursor revokes display and archive-prefix reuse.
        // Tracked tool details still need their original equality proof.
        let identical = if tracked || (measure_rows && self.tail.older == state.older) {
            self.measure_live_prefix(&state, view)
        } else {
            0
        };
        if self.tail.chat != state.chat {
            self.open.clear();
            self.cancel_tool_detail();
        }
        let live = state.messages.first();
        let prefix = live.and_then(|m| m.prefix);
        let same = self.tail.chat == state.chat && view == Some(true);
        self.reconcile_tool_details(&state.messages, view == Some(false), identical);
        let mut keep = same && self.reading;
        let mut shared_archive = identical;
        let mut rewound = false;
        if keep && self.tail.older != state.older {
            // Recheck all IDs when the cursor may have moved the seam.
            shared_archive = 0;
            // Bridge a sliding 100-row window only via a verified shared ID.
            let anchor = live.filter(|m| !m.id.starts_with("queued-"));
            if let Some(at) = anchor.and_then(|m| self.live_window_anchor(&m.id)) {
                let old_start = self.start.min(at);
                let mut answer_marker = self.archived_answer_edge.get();
                for (offset, r) in self.rows.range_mut(old_start..at).enumerate() {
                    self.archived_heap_bytes += r.heap_bytes();
                    if self.first_archived_queue.is_none() && r.id.starts_with("queued-") {
                        self.first_archived_queue = Some(old_start + offset);
                    }
                    if r.turn.is_some() {
                        self.last_archived_turn = Some(old_start + offset);
                    }
                    if !matches!(answer_marker, ArchivedAnswerEdge::Unchecked)
                        && let Some(answer) = answer_edge(r)
                    {
                        answer_marker = ArchivedAnswerEdge::Found { index: old_start + offset, answer };
                    }
                    if let Some(layout) = &mut r.tool_layout {
                        layout.watch = None;
                    }
                }
                if at < self.start {
                    rewound = true;
                    // Count the shorter side before the old suffix is replaced.
                    if at < self.start - at {
                        self.archived_heap_bytes = self.rows.range(..at).map(Message::heap_bytes).sum();
                    } else {
                        self.archived_heap_bytes -= self.rows.range(at..self.start)
                            .map(Message::heap_bytes).sum::<usize>();
                    }
                    self.archived_ids = None;
                    self.first_archived_queue = self.first_archived_queue.filter(|&row| row < at);
                    if self.last_archived_turn.is_some_and(|row| row >= at) {
                        self.last_archived_turn = self.rows.range(..at).rposition(|row| row.turn.is_some());
                    }
                    if matches!(answer_marker, ArchivedAnswerEdge::Found { index, .. } if index >= at) {
                        answer_marker = ArchivedAnswerEdge::Unchecked;
                    }
                } else if let Some(index) = &mut self.archived_ids {
                    let hash = index.hasher().clone();
                    index.extend(
                        self.rows
                            .range(self.start..at)
                            .map(|row| hash.hash_one(row.id.as_str())),
                    );
                }
                self.archived_answer_edge.set(answer_marker);
                self.start = at;
            } else {
                keep = false;
            }
        }
        // A growing/replaced live suffix cannot inherit fragments of an old
        // byte range. A measured first live row already proves text
        // equality; cursor moves revoke that proof above.
        if keep
            && (prefix.is_some()
                || self
                    .rows
                    .get(self.start)
                    .is_some_and(|m| m.prefix.is_some()))
        {
            keep = live
                .zip(self.rows.get(self.start))
                .is_some_and(|(a, b)| {
                    a.id == b.id && a.prefix == b.prefix
                        && (shared_archive != 0 || a.text == b.text)
                });
        }
        // A replacement can reuse the cursor while moving a live row back
        // into the archived range. Never splice across an overlapping ID:
        // a repeated row would also give two GPUI elements the same key.
        if keep && self.start > 0 {
            keep = self.archive_accepts_suffix(&state.messages, shared_archive);
        }
        let stable_archive = if keep { previous_start.min(self.start) } else { 0 };
        let stable_live = if self.start == previous_start
            && (keep || self.start == 0) && self.tail.older == state.older
        {
            identical
        } else {
            0
        };
        let mut messages = std::mem::take(&mut state.messages);
        // Both markers belong to this live snapshot. Keep the activity
        // marker relative to the live tail so prepending history or
        // returning to live never needs to adjust it.
        let (live_turn, last_active) = self.live_snapshot_markers(&messages, stable_live);
        self.last_active_offset = last_active;
        if keep {
            // Replacing a missing live footer must not scan old pages.
            self.last_turn_index = live_turn.map(|at| self.start + at).or(self.last_archived_turn);
            if stable_live >= 32 && messages.len() - stable_live <= 8
                && messages.len() <= self.rows.capacity() - self.start
            {
                // The same measured live prefix can stay in the deque.
                // Drop the duplicate records from this snapshot instead
                // of moving them all back across the archive seam.
                self.rows.truncate(self.start + stable_live);
                self.rows.extend(messages.drain(stable_live..));
            } else {
                self.rows.truncate(self.start);
                self.reserve_rows(messages.len());
                self.rows.extend(messages);
            }
            // An unusual backwards window can retire most of a long
            // history without changing its watch. Release that buffer,
            // but keep normal tail updates and small rewinds allocation-free.
            if rewound && self.rows.capacity() > self.rows.len().saturating_mul(2).max(1024) {
                self.rows.shrink_to_fit();
            }
        } else {
            self.last_turn_index = live_turn;
            self.last_archived_turn = None;
            self.archived_answer_edge.set(ArchivedAnswerEdge::Unchecked);
            self.start = 0;
            self.archived_heap_bytes = 0;
            self.archived_ids = None;
            self.first_archived_queue = None;
            self.older = state.older;
            self.reading = false;
            self.clipped = state.truncated && state.older.is_none() && prefix.is_none();
            // Take the fresh tail's allocation instead of keeping space for
            // a retired, potentially much larger display history.
            self.rows = messages.into();
        }
        // Row, group and the two independent subject/result disclosures.
        // Keep modest slack so rolling live snapshots need not sweep on
        // every token, but cannot accumulate retired keys indefinitely.
        let disclosures_budget = self.rows.len().saturating_mul(4).saturating_add(32);
        if self.open.len() > disclosures_budget {
            self.retain_visible_tool_disclosures();
        }
        if self.open.capacity() > disclosures_budget.saturating_mul(2) {
            self.open.shrink_to_fit();
        }
        let same_request = self.request_matches(state.requests.first());
        if !same_request {
            self.input_revision = self.input_revision.wrapping_add(1);
            self.input_answer_accepted = false;
        }
        if let Some(reopening) = self.reopening_input.take() {
            if same_request {
                self.answers = reopening.answers;
                self.answer_drafts = reopening.drafts;
                self.input_answer_accepted = reopening.accepted;
            }
        } else if !same_request {
            self.answers.clear();
            self.answer_drafts.clear();
        }
        self.tail = state;
        SnapshotChange { same_request, stable_rows: stable_archive + stable_live }
    }
    fn live_snapshot_markers(
        &self, messages: &[Message], stable: usize,
    ) -> (Option<usize>, Option<usize>) {
        // A long verified prefix belongs to the same live window. If
        // its last footer is known (including absence), don't search
        // through all those tool rows again on each trailing token.
        if stable >= 32 && messages.len() - stable <= 8 {
            let turn = self.last_turn_index.and_then(|index| index.checked_sub(self.start));
            if turn.is_none_or(|offset| offset < stable) {
                return suffix_live_markers(messages, stable, turn, self.last_active_offset);
            }
        }
        scan_live_markers(messages)
    }

    #[inline(never)]
    fn archive_accepts_suffix(&mut self, messages: &[Message], shared: usize) -> bool {
        // An empty suffix cannot overlap the archive. Exactly matching live
        // rows already belonged to this archive.
        let incoming = &messages[shared..];
        if incoming.is_empty()
            || self.rows.range(self.start + shared..).map(|m| &m.id)
                .eq(incoming.iter().map(|m| &m.id))
        {
            return true;
        }
        let ids: HashSet<_> = incoming.iter().map(|m| m.id.as_str()).collect();
        !self.duplicates_archived_rows(&ids)
    }

    fn live_window_anchor(&self, id: &str) -> Option<usize> {
        let matches_id = |row: &Message| row.id == id;
        if let Some(offset) = self.rows.range(self.start..).rposition(matches_id) {
            return Some(self.start + offset);
        }
        // The already-built index can prove an anchor is absent without
        // visiting archived rows. A hit still needs an exact match.
        if self.archived_ids.as_ref().is_some_and(|index| {
            !index.contains(index.hasher().hash_one(id))
        }) {
            return None;
        }
        self.rows.range(..self.start).rposition(matches_id)
    }

    fn reconcile_tool_details(&mut self, next: &[Message], changed_view: bool, identical: usize) {
        let reset = std::mem::take(&mut self.refresh_details) || changed_view;
        if self.open.is_empty() && self.details.is_empty() && self.pending_detail.is_none()
            && self.queued_details.is_empty()
        {
            return;
        }
        // In a normal token update only a trailing assistant row changes.
        // If every watched tool is in the verified prefix, none can have
        // changed ownership or display data. Already admitted details stay
        // owned by those same rows; closing only retires queue/pending intent.
        if !reset
            && self.rows.range(self.start + identical..).all(|row| tool_watch(row).is_none())
            && next[identical..].iter().all(|row| tool_watch(row).is_none())
        {
            self.queued_details.retain(|(_, id)| self.open.contains(id));
            if let Some(pending) = &mut self.pending_detail {
                pending.stale |= !self.open.contains(&pending.row) && !self.details.contains_key(&pending.row);
            }
            return;
        }
        // Compare only detail-bearing fields, not unrelated turn metrics,
        // context badges or the position of this row in a sliding window.
        let mut unchanged = HashSet::new();
        let mut recheck = [0; 8];
        let mut count = 0;
        let mut scan_all = reset;
        if !reset {
            for (offset, row) in next.iter().enumerate() {
                if tool_watch(row).is_none() {
                    continue;
                }
                let open = self.open.contains(&row.id);
                if !open && !self.details.contains_key(&row.id) {
                    continue;
                }
                if offset < identical || self.same_tool_details(row, offset) {
                    unchanged.insert(row.id.as_str());
                } else if open && !scan_all {
                    if let Some(slot) = recheck.get_mut(count) {
                        *slot = offset;
                        count += 1;
                    } else {
                        scan_all = true;
                    }
                }
            }
        }
        self.details.retain(|id, _| unchanged.contains(id.as_str()));
        self.queued_details.retain(|(_, id)| unchanged.contains(id.as_str()) && self.open.contains(id));
        if let Some(pending) = &mut self.pending_detail {
            pending.stale |= !unchanged.contains(pending.row.as_str());
        }
        // A missing result alone is NOT a retry signal. On an unchanged
        // snapshot a failed read waits for a new explicit disclosure.
        let mut queue_if_changed = |row: &Message| {
            if let Some(watch) = tool_watch(row)
                && self.open.contains(&row.id) && !unchanged.contains(row.id.as_str())
            {
                self.queued_details.push_back((watch, row.id.clone()));
            }
        };
        if scan_all {
            next.iter().for_each(queue_if_changed);
        } else {
            // Recheck against the complete unchanged set. A later row with
            // that ID may still suppress requeueing, just as in a full scan.
            for &offset in &recheck[..count] {
                queue_if_changed(&next[offset]);
            }
        }
    }

    fn same_tool_details(&self, row: &Message, offset: usize) -> bool {
        self.rows.get(self.start + offset).filter(|old| old.id == row.id)
            .or_else(|| self.rows.range(self.start..).find(|old| old.id == row.id))
            .is_some_and(|old| {
                tool_watch(old).is_some() && old.tool_layout == row.tool_layout
                    && old.tool_name == row.tool_name && old.streaming == row.streaming
                    && old.tool_status == row.tool_status && old.text == row.text
            })
    }

    // Older history rows can display previews, but only the current live
    // window owns a detail RPC. A delayed click must not traverse the archive.
    pub fn open_live_tool_detail(&self, watch: uuid::Uuid, row: &str) -> bool {
        self.open.contains(row) && self.rows.range(self.start..).rev().any(|m| {
            m.id == row && tool_watch(m) == Some(watch)
        })
    }

    pub(crate) fn live_detail_owner(&self, row: &str) -> Option<&Message> {
        self.rows.range(self.start..).rev().find(|m| m.id == row && tool_watch(m).is_some())
    }

    pub(crate) fn missing_tool_body(&self, row: &str) -> bool {
        self.live_detail_owner(row).is_some_and(|m| !inline_tool_body(m))
            && self.tool_detail_body(row).is_none()
    }

    pub(crate) fn tool_detail_pending(&self, row: &str) -> bool {
        self.open.contains(row) && (
            self.pending_detail.as_ref().is_some_and(|p| !p.stale && p.row == row)
                || self.queued_details.iter().any(|(_, id)| id == row)
        )
    }

    pub(crate) fn queue_tool_detail(&mut self, watch: uuid::Uuid, row: &str) {
        if self.open_live_tool_detail(watch, row) && !self.details.contains_key(row)
            && !self.tool_detail_pending(row)
        {
            self.queued_details.push_back((watch, row.to_owned()));
        }
    }

    pub(crate) fn next_tool_detail(&mut self) -> Option<(uuid::Uuid, String)> {
        if self.pending_detail.is_some() {
            return None;
        }
        while let Some((watch, row)) = self.queued_details.pop_front() {
            if self.open_live_tool_detail(watch, &row) {
                self.pending_detail = Some(PendingDetail { watch, row: row.clone(), stale: false });
                return Some((watch, row));
            }
        }
        None
    }

    pub(crate) fn finish_tool_detail(
        &mut self, watch: uuid::Uuid, row: &str, detail: Option<ToolDetail>,
    ) -> bool {
        self.finish_prepared_tool_detail(watch, row, detail.map(Into::into))
    }

    pub(crate) fn finish_prepared_tool_detail(
        &mut self, watch: uuid::Uuid, row: &str, detail: Option<DisplayToolDetail>,
    ) -> bool {
        let Some(pending) = self.pending_detail.take_if(|p| p.watch == watch && p.row == row) else {
            return false;
        };
        if pending.stale || !self.open_live_tool_detail(watch, row) {
            return false;
        }
        if let Some(detail) = detail {
            self.details.insert(pending.row, detail);
        }
        true
    }

    pub fn cancel_tool_detail(&mut self) {
        self.pending_detail = None;
        self.queued_details.clear();
        self.details.clear();
        self.refresh_details = true;
    }

    pub(crate) fn tool_detail(&self, row: &str) -> Option<&DisplayToolDetail> {
        self.details.get(row)
    }

    pub(crate) fn tool_detail_body(&self, row: &str) -> Option<&DisplayToolDetail> {
        self.tool_detail(row).filter(|d| !d.subject.is_empty() || !d.output.is_empty() || d.truncated)
    }

    pub fn release_closed_tool_detail(&mut self, mut animating: impl FnMut(&str) -> bool) {
        self.queued_details.retain(|(_, id)| self.open.contains(id));
        self.details.retain(|id, _| self.open.contains(id) || animating(id));
    }

    /// A gesture can precede the first history response. Keep the old left
    /// edge if the live window slides in the meantime. replace_and_measure
    /// still requires the same watch, epoch and a verified overlapping ID.
    pub(crate) fn begin_reading(&mut self) {
        if self.previous().is_some() {
            self.reading = true;
        }
    }

    pub fn previous(&self) -> Option<HistoryCursor> {
        self.rows.front().and_then(|m| m.prefix).or(self.older)
    }

    /// Background read-ahead and unprompted viewport fill only. Scrolls,
    /// taps and validation of outstanding reads always use `previous`.
    pub(crate) fn prefetch_cursor(&self) -> Option<HistoryCursor> {
        let bytes = self.archived_heap_bytes + self.start * std::mem::size_of::<Message>();
        if self.start >= PREFETCH_ARCHIVE_ROWS || bytes >= PREFETCH_ARCHIVE_BYTES {
            return None;
        }
        self.previous()
    }

    fn duplicates_live_rows(&self, ids: &HashSet<&str>) -> bool {
        self.rows.range(self.start..).any(|m| ids.contains(m.id.as_str()))
    }

    fn duplicates_retained_rows(&mut self, ids: &HashSet<&str>) -> bool {
        self.duplicates_live_rows(ids) || self.duplicates_archived_rows(ids)
    }

    fn duplicates_archived_rows(&mut self, ids: &HashSet<&str>) -> bool {
        let has_id = |m: &Message| ids.contains(m.id.as_str());
        const MIN_ARCHIVED_ROWS: usize = 512;
        if self.start < MIN_ARCHIVED_ROWS {
            return self.rows.range(..self.start).any(has_id);
        }

        // Archived rows do not change on ordinary live updates. Index only
        // their fingerprints instead of cloning all the strings. A hit still
        // requires exact equality, so a collision cannot hide history.
        // Rebuild when an incrementally grown compact index crosses the cap.
        if self.start > COMPACT_ARCHIVE_ROWS
            && matches!(self.archived_ids, Some(ArchiveIds::Compact(_)))
        {
            self.archived_ids = None;
        }
        let index = self.archived_ids.get_or_insert_with(|| {
            ArchiveIds::build(self.rows.range(..self.start), false)
        });
        if !index.might_overlap(ids) {
            return false;
        }
        if self.rows.range(..self.start).any(has_id) {
            return true;
        }
        if matches!(index, ArchiveIds::Compact(_)) {
            // The exact scan disproved a compact hit. Switch this view to
            // full-width keys so sliding windows cannot pay for it again.
            self.archived_ids = None;
            self.archived_ids = Some(ArchiveIds::build(self.rows.range(..self.start), true));
        }
        false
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
        } else if (16..=Self::PREHASHED_PAGE_ROWS).contains(&page.messages.len())
            && self.archived_ids.is_some()
            // Let the regular path upgrade a compact index that crossed its cap.
            && !(self.start > COMPACT_ARCHIVE_ROWS
                && matches!(self.archived_ids, Some(ArchiveIds::Compact(_))))
        {
            return self.prepend_indexed_page(page);
        } else {
            let ids: HashSet<_> = page.messages.iter().map(|m| m.id.as_str()).collect();
            if ids.len() != page.messages.len() || self.duplicates_retained_rows(&ids) {
                return false;
            }
        }
        self.commit_prepend(page, cursor.text_end.is_none(), None)
    }

    // Only bounds the temporary stack array, not which pages are valid.
    const PREHASHED_PAGE_ROWS: usize = 100;

    // A normal page already checks every incoming ID against the warm
    // archive index. Keep those fingerprints just until this prepend is
    // committed rather than hashing all the IDs again to insert them.
    #[inline(never)]
    fn prepend_indexed_page(&mut self, page: HistoryPage) -> bool {
        let count = page.messages.len();
        let index = self.archived_ids.as_ref().expect("initialized archive index");
        let mut fingerprints = [0; Self::PREHASHED_PAGE_ROWS];
        let fingerprints = &mut fingerprints[..count];
        let Some(slots) = page_id_slots(&page.messages, fingerprints, index.hasher()) else {
            return false;
        };
        if self.rows.range(self.start..).any(|row| {
            let hash = index.hasher().hash_one(row.id.as_str());
            page_id_slot(&slots, fingerprints, &page.messages, &row.id, hash).is_ok()
        }) {
            return false;
        }
        let seen = fingerprints.iter().any(|&hash| index.contains(hash));
        // The negative path uses only stack storage. Positive fingerprints
        // still require the existing exact comparison and possible rekey.
        if seen {
            let ids: HashSet<_> = page.messages.iter().map(|m| m.id.as_str()).collect();
            if self.duplicates_archived_rows(&ids) {
                return false;
            }
        }
        self.commit_prepend(page, true, (!seen).then_some(fingerprints))
    }

    fn commit_prepend(&mut self, mut page: HistoryPage, whole_rows: bool, fingerprints: Option<&[u64]>) -> bool {
        if whole_rows {
            // The cursor and the page's disjoint IDs have both been verified.
            if let Some((cursor, head)) = self.older.zip(self.rows.front()) {
                // Old peers expose only local keys. Never guess across a
                // typed boundary, even when just one side has a span.
                if head.tool_span.is_none() && page.messages.last().is_some_and(|m| m.tool_span.is_none()) {
                    stitch_archive_chain(&mut page.messages, cursor.before, head);
                }
            }
            self.older = page.older;
            self.clipped |= page.clipped && !page.messages.iter().any(|m| m.prefix.is_some());
        }
        let count = page.messages.len();
        self.first_archived_queue = page
            .messages
            .iter()
            .position(|row| row.id.starts_with("queued-"))
            .or_else(|| self.first_archived_queue.map(|row| row + count));
        self.last_archived_turn = self
            .last_archived_turn
            .map(|at| at + count)
            .or_else(|| page.messages.iter().rposition(|row| row.turn.is_some()));
        use ArchivedAnswerEdge::*;
        self.archived_answer_edge.set(match self.archived_answer_edge.get() {
            // Unopened footers add no scan to page intake. If we already
            // checked an empty archive, only the new page can add an edge.
            Unchecked => Unchecked,
            Absent => ArchivedAnswerEdge::scan(page.messages.iter()),
            Found { index, answer } => Found { index: index + count, answer },
        });
        self.last_turn_index = self.last_turn_index.map(|at| at + count).or(self.last_archived_turn);
        self.archived_heap_bytes += page.messages.iter().map(Message::heap_bytes).sum::<usize>();
        self.start += count;
        self.reading = true;
        // Keep the existing history in place. Only the new prefix moves
        // here unless the deque needs more backing storage.
        self.reserve_rows(page.messages.len());
        if let Some(index) = &mut self.archived_ids {
            if let Some(fingerprints) = fingerprints {
                index.extend(fingerprints.iter().copied());
            } else {
                let hash = index.hasher().clone();
                index.extend(page.messages.iter().map(|row| hash.hash_one(row.id.as_str())));
            }
        }
        if (16..=Self::PREHASHED_PAGE_ROWS).contains(&count) && count <= self.rows.len() {
            self.prepend_display_page(page.messages);
        } else {
            for mut row in page.messages.into_iter().rev() {
                // History can render inline text, never a live detail handle.
                if let Some(layout) = &mut row.tool_layout {
                    layout.watch = None;
                }
                self.rows.push_front(row);
            }
        }
        true
    }

    #[inline(never)]
    fn prepend_display_page(&mut self, mut messages: Vec<Message>) {
        for row in &mut messages {
            if let Some(layout) = &mut row.tool_layout {
                layout.watch = None;
            }
        }
        // Capacity is already reserved, and the new suffix is no larger
        // than the existing deque. Bulk-copy that suffix, then rotate only
        // those new rows to the front; the older backing storage stays put.
        let count = messages.len();
        self.rows.extend(messages);
        self.rows.rotate_right(count);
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
            let pos = first_free_answer(answers, &next.options)?;
            Some(answers.remove(pos))
        });
        if let Some(parked) = self.answer_drafts.remove(&next.id) {
            *draft = parked;
        } else if let Some(text) = committed {
            // The empty editor can take the submitted buffer directly.
            draft.paste(text);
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
            accepted: self.input_answer_accepted,
        })
    }

    pub(crate) fn reopen_input(&mut self, input: Option<ReopeningInput>) -> bool {
        self.reopening_input = input;
        self.reopening_input.is_some()
    }

    fn request_matches(&self, next: Option<&Prompt>) -> bool {
        let current = self.reopening_input.as_ref()
            .map(|input| &input.prompt)
            .or_else(|| self.tail.requests.first());
        if !matches!(current, Some(Prompt::Input { .. }))
            && !matches!(next, Some(Prompt::Input { .. }))
        {
            return current.map(prompt_id) == next.map(prompt_id);
        }
        // Input drafts belong to the displayed form, not just its ID.
        // A changed form during a live watch needs the same reset as one
        // seen on reconnect, including choices already accepted locally.
        let (
            Some(Prompt::Input { id, title, questions }),
            Some(Prompt::Input { id: next_id, title: next_title, questions: next_questions }),
        ) = (current, next) else {
            return false;
        };
        if id != next_id || title != next_title || questions.len() != next_questions.len() {
            return false;
        }
        // Imported forms can attach many choices to every question. When
        // the first question is already wide, reject any changed option
        // count before rereading the earlier labels and descriptions.
        if questions.len() > 1
            && questions[0].options.len() >= 32
            && different_choice_counts(questions, next_questions)
        {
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

    pub(crate) fn pending_input_revision(&self, request: &str) -> Option<u64> {
        match self.tail.requests.first() {
            Some(Prompt::Input { id, .. }) if id == request && !self.input_answer_accepted => {
                Some(self.input_revision)
            }
            _ => None,
        }
    }

    pub(crate) fn acknowledge_input_answer(&mut self, revision: u64) {
        // An acknowledgement can lag behind a replacement watch snapshot.
        // Apply it only to the exact form this send owned.
        if revision == self.input_revision
            && matches!(self.tail.requests.first(), Some(Prompt::Input { .. }))
        {
            self.input_answer_accepted = true;
        }
    }

    pub(crate) fn input_answer_accepted(&self) -> bool {
        self.input_answer_accepted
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

    /// New activity goes before the first queued row, wherever it occurs.
    /// Only the archived prefix is tracked; a larger boundary is not proven.
    pub(crate) fn activity_may_precede(&self, stable: usize) -> bool {
        self.activity_not_before() < stable
    }

    pub(crate) fn activity_not_before(&self) -> usize {
        self.first_archived_queue.unwrap_or(self.start)
    }

    pub fn idle(&self) -> bool {
        !self.busy() && self.tail.requests.is_empty()
    }
    fn retain_visible_tool_disclosures(&mut self) {
        let Some(key) = self.open.iter().next() else {
            return;
        };
        if self.open.len() == 1 {
            // Returning to live with one expanded tool or group only needs
            // one membership check, not indexes for the entire live tail.
            let chain = key.strip_prefix("chain:");
            if !self.rows.iter().any(|row| {
                matches!(row.role, Role::Tool | Role::Reasoning)
                    && (row.id == disclosure_owner(key) || chain == Some(tool_chain(row)))
            }) {
                self.open.clear();
                self.open.shrink_to_fit();
            }
            return;
        }
        if self.open.len() <= 4 {
            // A few open cards can check the bounded live tail directly
            // instead of indexing every tool and group before closing them.
            let before = self.open.len();
            let tool = |row: &Message| matches!(row.role, Role::Tool | Role::Reasoning);
            if let Some(first) = self.rows.iter().position(tool) {
                // Do not rescan all the prose before and after the tools.
                let last = self.rows.iter().rposition(tool).unwrap_or(first);
                let rows = self.rows.range(first..=last);
                self.open.retain(|key| {
                    let owner = disclosure_owner(key);
                    let chain = key.strip_prefix("chain:");
                    rows.clone().any(|row| {
                        tool(row) && (row.id == owner || chain == Some(tool_chain(row)))
                    })
                });
            } else {
                self.open.clear();
            }
            if self.open.len() < before {
                self.open.shrink_to_fit();
            }
            return;
        }
        let mut tools = HashSet::new();
        let mut groups = HashSet::new();
        let rows = self.rows.iter().filter(|row| matches!(row.role, Role::Tool | Role::Reasoning));
        if self.open.len() <= self.rows.len() / 16 {
            // A long history with few open disclosures does not need an
            // index of every tool and group. Record only requested matches.
            let wanted_tools: HashSet<_> =
                self.open.iter().map(|key| disclosure_owner(key)).collect();
            let wanted_groups: HashSet<_> = self.open.iter()
                .filter_map(|key| key.strip_prefix("chain:"))
                .collect();
            for row in rows {
                let id = row.id.as_str();
                if wanted_tools.contains(id) {
                    tools.insert(id);
                }
                if !wanted_groups.is_empty() {
                    let chain = tool_chain(row);
                    if wanted_groups.contains(chain) {
                        groups.insert(chain);
                    }
                }
                if tools.len() == wanted_tools.len() && groups.len() == wanted_groups.len() {
                    break;
                }
            }
        } else {
            for row in rows {
                tools.insert(row.id.as_str());
                groups.insert(tool_chain(row));
            }
        }
        let before = self.open.len();
        self.open.retain(|key| {
            tools.contains(disclosure_owner(key))
                || key.strip_prefix("chain:").is_some_and(|id| groups.contains(id))
        });
        if self.open.len() < before {
            self.open.shrink_to_fit();
        }
    }

    // A resumed view only keeps the bounded live tail. Probe the possible
    // live disclosure keys rather than hashing thousands of retired keys.
    // Keep the old path for unusual long labels so scratch stays bounded.
    #[cold]
    #[inline(never)]
    fn retain_disclosures_from_live_keys(&mut self) -> bool {
        const LABEL_BYTES: usize = 256;
        let rows = self.rows.iter().filter(|row| matches!(row.role, Role::Tool | Role::Reasoning));
        if rows.clone().any(|row| row.id.len() > LABEL_BYTES || tool_chain(row).len() > LABEL_BYTES) {
            return false;
        }
        let retired = &mut self.open;
        let mut kept = HashSet::with_hasher(retired.hasher().clone());
        let mut take = |key: &str| {
            if let Some(key) = retired.take(key) {
                kept.insert(key);
            }
        };
        let mut key = String::new();
        for row in rows {
            // A literal ID beginning with a nested-disclosure prefix is
            // not a raw owner. Its prefixes are still exact valid keys.
            if disclosure_owner(&row.id).len() == row.id.len() {
                take(&row.id);
            }
            for (prefix, owner) in [
                ("subject:", row.id.as_str()),
                ("output:", row.id.as_str()),
                ("chain:", tool_chain(row)),
            ] {
                key.clear();
                key.push_str(prefix);
                key.push_str(owner);
                take(&key);
            }
        }
        kept.shrink_to_fit();
        *retired = kept;
        true
    }

    pub fn release_reading(&mut self) -> bool {
        if !self.reading {
            return false;
        }
        // An empty page can enter reading mode without adding archived rows.
        // Only detach the live tail when there is an archive to release.
        let retired_archive = self.start != 0;
        if retired_archive {
            self.last_turn_index = self.last_turn_index.and_then(|at| at.checked_sub(self.start));
            self.rows = self.rows.split_off(self.start);
        }
        if !retired_archive
            || self.open.len() < 512
            || self.rows.len() > 128
            || self.open.len() < self.rows.len() * 8
            || !self.retain_disclosures_from_live_keys()
        {
            self.retain_visible_tool_disclosures();
        }
        self.last_archived_turn = None;
        self.archived_answer_edge.set(ArchivedAnswerEdge::Unchecked);
        self.start = 0;
        self.archived_heap_bytes = 0;
        self.archived_ids = None;
        self.first_archived_queue = None;
        self.reading = false;
        self.older = self.tail.older;
        self.clipped = self.tail.truncated
            && self.older.is_none()
            && (self.rows.is_empty() || self.rows[0].prefix.is_none());
        self.details.retain(|id, _| self.open.contains(id));
        true
    }
    pub fn options(&mut self, mut settings: Vec<Setting>) {
        settings.retain(|f| {
            matches!(f.id.as_str(), "model" | "reasoning_effort") && !f.options.is_empty()
        });
        // The revision fences interactions with the rendered catalog, not
        // requests. An identical refresh must not cancel a finger already
        // dragging the effort slider.
        if !same_settings(&self.settings, &settings) {
            self.settings = settings;
            *self.caption_cache.get_mut() = CaptionCache::default();
            self.options_revision = self.options_revision.wrapping_add(1);
        }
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
    // The caller verifies the rendered catalog revision before using the
    // row index. Keep only the value across any later catalog refresh.
    pub(crate) fn choose_at(&mut self, key: &str, index: usize, demo: bool) -> bool {
        let Some(field) = self.settings.iter_mut().find(|field| field.id == key) else {
            return false;
        };
        let Some(choice) = field.options.get(index) else {
            return false;
        };
        if demo {
            field.value.clone_from(&choice.value);
        } else if field.value != choice.value {
            self.deferred = Some((key.to_owned(), choice.value.clone()));
        } else if self.deferred.as_ref().is_some_and(|(id, _)| id == key) {
            // Returning to the applied value only undoes this field's choice.
            self.deferred = None;
        }
        true
    }
    pub fn selected<'a>(&'a self, field: &'a Setting) -> &'a str {
        self.deferred
            .as_ref()
            .filter(|(k, _)| k == &field.id)
            .map_or(field.value.as_str(), |(_, v)| v)
    }
    pub(crate) fn model_menu_label<'a>(&self, field: &'a Setting) -> Option<&'a str> {
        // The menu passes the same current model field used by caption().
        let selected = self.selected(field);
        if field.options.len() >= 128 {
            let cache = self.caption_cache.borrow();
            if cache.missing[0].as_deref() == Some(selected) {
                return None;
            }
            if let Some(choice) = cache.choices[0].and_then(|index| field.options.get(index))
                && choice.value == selected
            {
                return Some(choice.name.as_str());
            }
        }
        field.options.iter().find(|choice| choice.value == selected).map(|choice| choice.name.as_str())
    }

    pub fn caption(&self) -> Arc<str> {
        let mut cache = self.caption_cache.borrow_mut();
        let mut choices = [None; 2];
        let mut labels = [None; 2];
        let pending = self.deferred.is_some();
        for (slot, key) in ["model", "reasoning_effort"].into_iter().enumerate() {
            if let Some(field) = self.settings.iter().find(|f| f.id == key) {
                let selected = self.selected(field);
                // A demo edit or deferred choice can change the value
                // without replacing the catalog; always verify the slot.
                // A provider can omit the applied value from its catalog.
                // Remember the exact miss until the value or catalog changes.
                if cache.missing[slot].as_deref() != Some(selected) {
                    choices[slot] = cache.choices[slot]
                        .filter(|&i| field.options.get(i).is_some_and(|c| c.value == selected))
                        .or_else(|| field.options.iter().position(|c| c.value == selected));
                    cache.missing[slot] =
                        (choices[slot].is_none() && selected.len() <= 1024).then(|| selected.to_owned());
                }
                labels[slot] = choices[slot].map(|i| field.options[i].name.as_str());
            }
            if self.deferred.as_ref().is_some_and(|(k, _)| k == "model") {
                break;
            }
        }
        if cache.choices == choices && cache.pending == pending
            && let Some(text) = &cache.text
        {
            return text.clone();
        }

        let prefix = if pending { "→ " } else { "" };
        let text: Arc<str> = match labels {
            [Some(model), Some(effort)] => format!("{prefix}{model} · {effort}").into(),
            [a, b] => {
                let label = a.or(b).unwrap_or("Модель");
                if pending { format!("{prefix}{label}").into() } else { label.into() }
            }
        };
        // A catalog may contain unusual labels. Retain at most one small
        // caption per chat instead of keeping a second copy of a large label.
        cache.choices = choices;
        cache.pending = pending;
        cache.text = (text.len() <= 1024).then(|| text.clone());
        text
    }
    pub fn last_turn(&self) -> Option<&TurnInfo> {
        self.rows.get(self.last_turn_index?)?.turn.as_ref()
    }
    /// Projected Tool/Reasoning rows cannot contain an answer edge. For a
    /// long, fully archived run before the cached edge, skip it rather than
    /// rescanning every member on each paint of the footer.
    pub(crate) fn tools_footer_has_answer(&self, range: &std::ops::Range<usize>) -> bool {
        let end = range.end - 1;
        if range.len() >= 128
            && range.end <= self.start
            && matches!(self.archived_answer_edge.get(), ArchivedAnswerEdge::Found { index, .. } if index > end)
        {
            return range.start.checked_sub(1).is_some_and(|before| self.has_answer(before));
        }
        self.has_answer(end)
    }

    /// The copy action is only useful when this particular block contains
    /// answer text. Never walk back into a previous turn or allocate a copy.
    pub fn has_answer(&self, end: usize) -> bool {
        if end >= self.start {
            if let Some(answer) = self.rows.range(self.start..=end).rev().find_map(answer_edge) {
                return answer;
            }
            if self.start == 0 {
                return false;
            }
        }
        use ArchivedAnswerEdge::*;
        let edge = match self.archived_answer_edge.get() {
            Unchecked => {
                // A visible old footer can prove its own answer without
                // scanning newer archived tools or certifying their edge.
                if self.start.saturating_sub(end) >= 512
                    && let Some(answer) = self.nearby_answer_edge(end)
                {
                    return answer;
                }
                let checked = if self.start >= 512 {
                    ArchivedAnswerEdge::scan_archive(&self.rows, self.start)
                } else {
                    ArchivedAnswerEdge::scan(self.rows.range(..self.start))
                };
                self.archived_answer_edge.set(checked);
                checked
            }
            edge => edge,
        };
        match edge {
            Unchecked | Absent => false,
            Found { index, answer } if index <= end => answer,
            // An older footer predates the latest archived turn boundary.
            Found { .. } => self.rows.range(..=end).rev().find_map(answer_edge).unwrap_or(false),
        }
    }

    #[cold]
    #[inline(never)]
    fn nearby_answer_edge(&self, end: usize) -> Option<bool> {
        const ROWS: usize = 16;
        const TEXT_BYTES: usize = 64;
        for row in self.rows.range(end.saturating_sub(ROWS - 1)..=end).rev() {
            if matches!(row.role, Role::Assistant) && row.text.len() > TEXT_BYTES {
                // Avoid scanning a wide whitespace run just for the probe.
                // Don't walk past an undecided row: the old path resolves it.
                return row.text.chars().next().filter(|ch| !ch.is_whitespace()).map(|_| true);
            }
            if let Some(answer) = answer_edge(row) {
                return Some(answer);
            }
        }
        None
    }

    pub fn answer_with_coverage<'a>(&'a self, end: usize) -> (String, bool) {
        // Common turns only need the same eight recent raw indices. Hand
        // off the already-advanced iterator on the ninth text row.
        let mut recent = [0; 8];
        let mut count = 0;
        let mut bytes = 0;
        let mut next = None;
        let mut ninth = None;
        let mut rows = self.rows.range(..=end).enumerate();
        let start = rows.rposition(|(index, row)| {
            if has_answer_text(row) {
                let Some(slot) = recent.get_mut(count) else {
                    ninth = Some((index, row));
                    return true;
                };
                *slot = index;
                count += 1;
                measure_answer_part(row, &mut bytes, &mut next);
            }
            matches!(row.role, Role::User)
        }).map_or(0, |i| i + 1);
        if let Some(first) = ninth {
            return self.copy_fragmented_answer(rows, first, recent, bytes, next);
        }
        let partial = start == 0 && (self.previous().is_some() || self.clipped);
        let mut text = String::with_capacity(bytes);
        let mut previous = None;
        for &i in recent[..count].iter().rev() {
            append_answer_part(&self.rows[i], &mut text, &mut previous);
        }
        (text, partial)
    }

    // Reserve the range plan only for a fragmented answer. A fully
    // recorded range has no non-answer rows to check during the copy.
    #[inline(never)]
    fn copy_fragmented_answer<'a>(
        &'a self,
        mut rows: std::iter::Enumerate<std::collections::vec_deque::Iter<'a, Message>>,
        first: (usize, &'a Message),
        recent: [usize; 8],
        mut bytes: usize,
        mut next: Option<&'a str>,
    ) -> (String, bool) {
        let mut runs = [(0, 0); 16];
        runs[0] = (first.0, first.0 + 1);
        let mut used = 1;
        let mut unrecorded = None;
        measure_answer_part(first.1, &mut bytes, &mut next);
        let start = rows.rposition(|(index, row)| {
            if has_answer_text(row) {
                if unrecorded.is_none() {
                    if runs[used - 1].0 == index + 1 {
                        runs[used - 1].0 = index;
                    } else if let Some(slot) = runs.get_mut(used) {
                        *slot = (index, index + 1);
                        used += 1;
                    } else {
                        unrecorded = Some(index);
                    }
                }
                measure_answer_part(row, &mut bytes, &mut next);
            }
            matches!(row.role, Role::User)
        }).map_or(0, |i| i + 1);
        let partial = start == 0 && (self.previous().is_some() || self.clipped);
        let mut text = String::with_capacity(bytes);
        let mut previous = None;
        let mut append = |row: &'a Message| append_answer_part(row, &mut text, &mut previous);
        if let Some(last) = unrecorded {
            // When the inline plan fills, only the unrecorded older portion
            // needs a second scan. The recorded suffix is already known.
            self.rows.range(start..=last).filter(|m| has_answer_text(m)).for_each(&mut append);
        }
        for &(a, b) in runs[..used].iter().rev() {
            if b - a == 1 {
                append(&self.rows[a]);
            } else {
                self.rows.range(a..b).for_each(&mut append);
            }
        }
        for &i in recent.iter().rev() {
            append(&self.rows[i]);
        }
        (text, partial)
    }

    #[cfg(test)]
    pub fn answer(&self, end: usize) -> String {
        self.answer_with_coverage(end).0
    }
    pub(crate) fn live_answer(&self) -> Option<&Message> {
        self.last_active_offset
            .and_then(|offset| self.rows.get(self.start + offset))
            .filter(|m| m.streaming && !m.text.is_empty() && matches!(m.role, Role::Assistant))
    }
    // No actions for archive rows or legacy servers. Never infer a right to
    // mutate the queue from display text, a row index, or a localized label.
    pub(crate) fn queue_entry(&self, index: usize) -> Option<(uuid::Uuid, crate::wire::QueueControl, &str)> {
        if index < self.start { return None; }
        let row = self.rows.get(index)?;
        let id = uuid::Uuid::parse_str(row.id.strip_prefix("queued-")?).ok()?;
        let control = *self.tail.queue_controls.get(&id)?;
        let (_, text) = queued_text(row)?;
        Some((id, control, text))
    }

    /// Only the live suffix is authoritative; never walk archived pages on a tap.
    pub(crate) fn queue_command(&self, id: uuid::Uuid, op: crate::wire::QueueOp) -> Option<&str> {
        use crate::wire::QueueOp;
        let (_, control, text) = (self.start..self.rows.len()).rev()
            .filter_map(|i| self.queue_entry(i)).find(|entry| entry.0 == id)?;
        match op {
            QueueOp::Edit { bytes } if !control.editable || text.len() != bytes => None,
            QueueOp::Resend if !control.retained || self.tail.run_id.is_some() => None,
            _ => Some(text),
        }
    }

    pub fn thinking(&self) -> bool {
        self.busy() && self.tail.requests.is_empty() && self.live_answer().is_none()
    }
    /// Find the reader's row in the current projection or a suffix of it.
    /// Prepending can change a collapsed chain's visible head without
    /// changing the matching raw tool.
    pub fn find_row(&self, items: &[Row], id: &str) -> Option<usize> {
        if items.len() >= 4096 && !matches!(id, "@earlier" | "@activity") {
            // Small shifts of the reading position can match immediately.
            const HEAD: usize = 16;
            let (head, rest) = items.split_at(HEAD);
            if let Some(index) = self.find_row_in_projection(head, id) {
                return Some(index);
            }
            return self.find_wide_row(rest, id).map(|index| HEAD + index);
        }
        self.find_row_in_projection(items, id)
    }

    /// The current projection (or any of its contiguous suffixes) covers
    /// one ordered raw range. An ordinary ID can only come from that range,
    /// regardless of how many synthetic rows or compact groups surround it.
    #[inline(never)]
    fn find_wide_row(&self, items: &[Row], id: &str) -> Option<usize> {
        let start = items.iter().find_map(Row::first_raw)?;
        let end = items.iter().rev().find_map(|row| match row {
            Row::Message(raw) => Some(*raw + 1),
            Row::Tools(range, _) => Some(range.end),
            Row::Earlier | Row::Activity => None,
        })?;
        let key = id.as_bytes();
        let offset = if let Some((head, tail)) = key.split_last_chunk::<8>() {
            // Compare a known-width end before invoking a variable-length
            // comparison. Equal ends still require every byte of the ID.
            self.rows.range(start..end).position(|row| {
                let bytes = row.id.as_bytes();
                bytes.len() == key.len()
                    && bytes.split_last_chunk::<8>()
                        .is_some_and(|(other_head, other_tail)| other_tail == tail && other_head == head)
            })
        } else {
            self.rows.range(start..end).position(|row| row.id == id)
        }?;
        self.find_projected_row(items, start + offset, id)
            .or_else(|| self.find_row_in_projection(items, id))
    }

    fn find_row_in_projection(&self, items: &[Row], id: &str) -> Option<usize> {
        items.iter().position(|row| match row {
            Row::Tools(range, _) => self.rows.range(range.clone()).any(|m| m.id == id),
            Row::Message(raw) => self.rows[*raw].id == id,
            Row::Earlier => id == "@earlier",
            Row::Activity => id == "@activity",
        })
    }

    /// Verify a raw-position hint against the opaque ID before looking up
    /// its projected row. Grouping can change without moving the raw row.
    pub(crate) fn find_projected_row(&self, items: &[Row], raw: usize, id: &str) -> Option<usize> {
        if self.rows.get(raw)?.id != id {
            return None;
        }
        let (mut lo, mut hi) = (0, items.len());
        while lo < hi {
            let at = lo + (hi - lo) / 2;
            let (start, end) = match &items[at] {
                Row::Earlier => (0, 0),
                Row::Activity => {
                    // Activity precedes the first queued message, or is
                    // the final row. Give it an empty range at that point.
                    let next = items.get(at + 1).and_then(Row::first_raw).unwrap_or(self.rows.len());
                    (next, next)
                },
                Row::Message(raw) => (*raw, *raw + 1),
                Row::Tools(range, _) => (range.start, range.end),
            };
            if raw < start {
                hi = at;
            } else if raw >= end {
                lo = at + 1;
            } else {
                return Some(at);
            }
        }
        None
    }

    pub fn find_live_tool_row(&self, items: &[Row], target: &str) -> Option<usize> {
        for (index, row) in items.iter().enumerate().rev() {
            let range = match row {
                Row::Tools(range, _) if range.end > self.start => range,
                Row::Tools(..) => break,
                Row::Message(raw) if *raw < self.start => break,
                _ => continue,
            };
            // The displayed group can cross the live boundary. Its index
            // still owns the detail, but archived members have no live RPC.
            if self.rows.range(range.start.max(self.start)..range.end).any(|m| m.id == target) {
                return Some(index);
            }
        }
        None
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
        self.for_each_display_row_from(0, self.thinking(), true, None, emit);
    }

    pub fn for_each_display_row_from(
        &self, mut at: usize, activity: bool, compact_tools: bool, mut preserved_tool_end: Option<usize>,
        mut emit: impl FnMut(Row),
    ) {
        let end = self.rows.len();
        if end.saturating_sub(at) >= 4_096
            && self.rows.get(at).is_some_and(|row| !matches!(row.role, Role::Tool | Role::Reasoning))
        {
            // The normal projector cannot emit Activity before this proof.
            // Stop at that position, or earlier when a tool needs grouping.
            let plain_end = if activity {
                self.first_archived_queue.unwrap_or(self.start).max(at).min(end)
            } else {
                end
            };
            if plain_end - at >= 4_096 {
                if at == 0 && self.has_earlier_row() {
                    emit(Row::Earlier);
                }
                at = self.emit_plain_prefix(at, plain_end, &mut emit);
                // The first row is already known non-tool and consumed the
                // old first-row hint just as in the unbatched projector.
                preserved_tool_end = None;
            }
        }
        self.for_each_display_row_until(at, end, activity, compact_tools, preserved_tool_end, emit);
    }

    #[inline(never)]
    fn emit_plain_prefix(&self, mut at: usize, end: usize, emit: &mut impl FnMut(Row)) -> usize {
        for next in self.rows.range(at..end) {
            if matches!(next.role, Role::Tool | Role::Reasoning) {
                break;
            }
            emit(Row::Message(at));
            at += 1;
        }
        at
    }

    /// A successful prepend inserted exactly `added` raw rows. Reuse the
    /// already projected suffix if no tool chain or activity moves at the seam.
    pub(crate) fn prepend_projected_rows(
        &self, items: &mut Vec<Row>, added: usize, compact_tools: bool,
    ) -> bool {
        if added == 0 || added >= self.rows.len() {
            return false;
        }
        // A prepend leaves the live run unchanged. But a queued row in the
        // new prefix can move the existing activity row ahead of the seam.
        let thinking = self.thinking();
        if thinking && self.first_archived_queue.is_some_and(|row| row < added) {
            return false;
        }
        let previous_earlier = usize::from(matches!(items.first(), Some(Row::Earlier)));
        let leading_activity = usize::from(matches!(items.get(previous_earlier), Some(Row::Activity)));
        if (leading_activity != 0 && !thinking)
            || items.get(previous_earlier + leading_activity).and_then(Row::first_raw) != Some(0)
        {
            return false;
        }
        let mut prefix = Vec::new();
        self.for_each_display_row_until(0, added, false, compact_tools, None, |row| prefix.push(row));
        if compact_tools
            && let Some(Row::Tools(range, _)) = prefix.last()
            && self.rows[added - 1].turn.is_none()
            && (self.rows[added - 1].continues_tool_run(&self.rows[added])
                || (self.rows[added - 1].tool_span.is_none() && self.rows[added].tool_span.is_none()
                    && run_key(&self.rows[range.start]) == run_key(&self.rows[added])))
        {
            return false;
        }
        for item in &mut items[previous_earlier..] {
            match item {
                Row::Message(raw) => *raw += added,
                Row::Tools(range, _) => {
                    range.start += added;
                    range.end += added;
                }
                // Earlier is replaced below. Activity stays at the same
                // point within the old suffix and has no raw index to shift.
                Row::Earlier | Row::Activity => {}
            }
        }
        items.splice(..previous_earlier, prefix);
        true
    }

    fn for_each_display_row_until(
        &self, mut at: usize, end: usize, mut activity: bool, compact_tools: bool,
        mut preserved_tool_end: Option<usize>,
        mut emit: impl FnMut(Row),
    ) {
        if at == 0 && self.has_earlier_row() {
            emit(Row::Earlier);
        }
        // The archive already records its first queued row on admission.
        // Until then we need not inspect text keys merely to place Activity.
        let mut queue_from = if activity {
            self.first_archived_queue.unwrap_or(self.start).max(at)
        } else {
            end
        };
        while at < end {
            let start = at;
            let tool_end = preserved_tool_end.take();
            let row = &self.rows[at];
            at += 1;
            if start >= queue_from && row.id.starts_with("queued-") {
                emit(Row::Activity);
                activity = false;
                queue_from = end;
            }
            if matches!(row.role, Role::Tool | Role::Reasoning) {
                if compact_tools && row.tool_span.is_some() {
                    // The stored projection is valid only through the unchanged
                    // prefix. Recheck the seam on every live tail replacement.
                    at = tool_end.unwrap_or(at).clamp(at, end);
                    while at < end && self.rows[at - 1].continues_tool_run(&self.rows[at]) {
                        at += 1;
                    }
                    // Summaries alone are not a disclosure. A clipped summary
                    // with an authoritative chain key has a call off screen.
                    if at > start + 1 && !self.rows.range(start..at).any(|member| {
                        matches!(member.role, Role::Tool)
                            || member.tool_layout.as_ref().is_some_and(|layout| layout.chain.is_some())
                    }) {
                        for n in start..at {
                            emit(Row::tools(n..n + 1));
                        }
                        continue;
                    }
                } else if compact_tools
                    && let Some(id) = run_key(row)
                {
                    // The preceding projection certified these first members
                    // inside the unchanged archive. Test the live seam anew.
                    let certified = tool_end.unwrap_or(at).clamp(at, end);
                    let last = if certified == at { row } else { &self.rows[certified - 1] };
                    at = certified;
                    let same_chain = |next: &Message| next.tool_span.is_none() && run_key(next).as_ref() == Some(&id);
                    if at < end && last.turn.is_none() {
                        let next = &self.rows[at];
                        if same_chain(next) {
                            at += 1;
                            // Singletons and two-member groups need no range
                            // setup. Walk longer groups through the deque's
                            // slices, without repeatedly indexing the row just
                            // consumed or redoing its wraparound calculation.
                            if at < end && next.turn.is_none() {
                                for next in self.rows.range(at..end) {
                                    if !same_chain(next) {
                                        break;
                                    }
                                    at += 1;
                                    if next.turn.is_some() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                emit(Row::tools(start..at));
            } else {
                emit(Row::Message(start));
            }
        }
        if activity {
            emit(Row::Activity)
        }
    }
}

fn scan_live_markers(messages: &[Message]) -> (Option<usize>, Option<usize>) {
    let mut live_turn = None;
    let mut last_active = None;
    for (offset, row) in messages.iter().enumerate().rev() {
        if live_turn.is_none() && row.turn.is_some() {
            live_turn = Some(offset);
        }
        if last_active.is_none() && !row.id.starts_with("queued-") {
            last_active = Some(offset);
        }
        if live_turn.is_some() && last_active.is_some() {
            break;
        }
    }
    (live_turn, last_active)
}

#[inline(never)]
fn suffix_live_markers(
    messages: &[Message], stable: usize, turn: Option<usize>, active: Option<usize>,
) -> (Option<usize>, Option<usize>) {
    let (live_turn, last_active) = scan_live_markers(&messages[stable..]);
    let live_turn = live_turn.map(|offset| stable + offset);
    let last_active = last_active.map(|offset| stable + offset);
    let last_active = last_active.or_else(|| {
        if active.is_none_or(|offset| offset < stable) {
            active
        } else {
            // A once-active row can become queued in the changed tail.
            // Only then is the prior active marker no longer a proof.
            messages[..stable].iter().rposition(|row| !row.id.starts_with("queued-"))
        }
    });
    (live_turn.or(turn), last_active)
}

fn has_answer_text(row: &Message) -> bool {
    matches!(row.role, Role::Assistant) && !row.text.is_empty()
}

fn measure_answer_part<'a>(row: &'a Message, bytes: &mut usize, next: &mut Option<&'a str>) {
    let source = history::source(&row.id);
    if next.is_some_and(|id| id != source) {
        *bytes += 2;
    }
    *bytes += row.text.len();
    *next = Some(source);
}

fn append_answer_part<'a>(row: &'a Message, text: &mut String, previous: &mut Option<&'a str>) {
    let source = history::source(&row.id);
    if previous.is_some_and(|id| id != source) {
        text.push_str("\n\n");
    }
    text.push_str(&row.text);
    *previous = Some(source);
}

fn disclosure_owner(key: &str) -> &str {
    key.strip_prefix("subject:").or_else(|| key.strip_prefix("output:")).unwrap_or(key)
}

/// Prefer the exact tool ID; old snapshots may only have a status line.
pub(crate) fn tool_label(m: &Message) -> &str {
    m.tool_name.as_deref().unwrap_or_else(|| {
        m.text.split_once(" · ").map_or(m.text.as_str(), |(name, _)| name)
    })
}

/// A Desktop status label isn't an extra output block. Older clients may
/// still supply useful inline text instead of a detail handle.
pub(crate) fn inline_tool_body(m: &Message) -> bool {
    if m.text.is_empty() { return false; }
    let Some(name) = m.tool_name.as_deref() else {
        // An unbound lifecycle card has a status but no details to fetch.
        return !m.text.rsplit_once(" · ").is_some_and(|(_, status)| {
            m.tool_status.as_deref() == Some(status)
        });
    };
    const SEPARATOR: &str = " · ";
    m.text != name && !m.tool_status.as_deref().is_some_and(|status| {
        // A status label must account for the whole text. Do not search
        // through a possibly long inline tool result to find its separator.
        m.text.len().checked_sub(status.len()) == Some(name.len().saturating_add(SEPARATOR.len()))
            && m.text.strip_prefix(name).and_then(|tail| tail.strip_prefix(SEPARATOR)) == Some(status)
            && !name.contains(SEPARATOR)
    })
}

/// Compatibility only: older Desktops fold each saved page using its first
/// available call as the chain key. At an exact archive seam, alias only
/// the incoming suffix to the already visible disclosure. Keep the actual
/// row IDs, parents, detail handles and live snapshot untouched.
fn stitch_archive_chain(older: &mut [Message], before: usize, head: &Message) {
    fn ordinal(id: &str, prefix: &str) -> Option<usize> {
        id.strip_prefix(prefix)?.parse().ok()
    }
    fn member(row: &Message) -> bool {
        matches!(row.role, Role::Tool | Role::Reasoning) && row.prefix.is_none()
    }
    let Some(last) = older.last() else { return };
    if !member(last) || last.turn.is_some() || !member(head)
        || ordinal(&last.id, "saved-").and_then(|i| i.checked_add(1)) != Some(before)
        || (ordinal(&head.id, "saved-") != Some(before) && ordinal(&head.id, "row-").is_none())
    {
        return;
    }
    let source = last.tool_layout.as_ref().and_then(|l| l.chain.as_deref());
    let target = head.tool_layout.as_ref().and_then(|l| l.chain.as_deref());
    // Only recognize the two Desktop key spaces, never infer a link between
    // opaque third-party groups or legacy links belonging to another watch.
    if source.is_some_and(|id| ordinal(id, "saved-").is_none())
        || target.is_some_and(|id| ordinal(id, "saved-").or_else(|| ordinal(id, "row-")).is_none())
        || matches!(run_key(head), Some(RunKey::LinkedChildren(_)))
        || matches!(run_key(last), Some(RunKey::LinkedChildren(_)))
        || (source.is_none() && target.is_none()
            && matches!((&last.role, &head.role), (Role::Reasoning, Role::Reasoning)))
    {
        return;
    }
    let count = older.iter().rev().take_while(|m| {
        m.tool_span.is_none() && member(m) && m.turn.is_none()
            && m.tool_layout.as_ref().and_then(|l| l.chain.as_deref()) == source
    }).count();
    let key = target.unwrap_or(&head.id);
    for row in older.iter_mut().rev().take(count) {
        row.tool_layout.get_or_insert_with(Default::default).chain = Some(key.to_owned());
    }
}

/// Desktop before 2187869 exposed standalone child links but skipped these
/// cards when assigning a tool layout. Only infer adjacency for those typed
/// links, never for a role name, an ordinary tool, or across different watches.
#[derive(PartialEq, Eq)]
enum RunKey<'a> {
    Desktop(&'a str),
    LinkedChildren(uuid::Uuid),
}

fn run_key(row: &Message) -> Option<RunKey<'_>> {
    if !matches!(row.role, Role::Tool | Role::Reasoning) {
        return None;
    }
    if row.tool_layout.is_none() && matches!(row.role, Role::Tool) && row.tool_name.is_none()
        && let Some(link) = row.child.as_ref().filter(|link| !link.watch.is_nil())
    {
        return Some(RunKey::LinkedChildren(link.watch));
    }
    // A one-member page has no layout key. Its unique ID can still own a
    // continuation prepended from the archive, without touching the live row.
    Some(RunKey::Desktop(tool_chain(row)))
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolStatus {
    #[default]
    Done,
    Interrupted,
    Failed,
    WaitingApproval,
    Running,
}
impl ToolStatus {
    pub(crate) fn for_message(row: &Message) -> Self {
        // Older hosts only gave child cards a lifecycle suffix. The suffix
        // is a display hint, never an authority to open a document.
        let status = row.tool_status.as_deref().or_else(|| {
            row.child.as_ref()?;
            row.text.rsplit_once(" · ").map(|(_, status)| status)
        });
        match status {
            Some("failed" | "denied" | "errored") => Self::Failed,
            Some("running" | "pending" | "approved") => Self::Running,
            Some("waiting_approval" | "waiting_input") => Self::WaitingApproval,
            Some("cancelled" | "canceled" | "interrupted") => Self::Interrupted,
            _ if row.streaming => Self::Running,
            Some("done" | "completed" | "success") | None => Self::Done,
            _ => Self::Interrupted,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ToolGroup {
    pub status: ToolStatus,
    pub reasoning: usize,
    // The header only distinguishes none, some and all. Don't store a
    // machine-word count in every projected row just for those two tests.
    included: bool,
    excluded: bool,
}

impl ToolGroup {
    pub(crate) fn has_excluded(self) -> bool {
        self.excluded
    }

    pub(crate) fn all_excluded(self) -> bool {
        self.excluded && !self.included
    }

    // The projected range already supplies the visible length. Keep only
    // the summary count in each row's cached digest.
    pub(crate) fn members(self, visible: usize) -> ToolMembers {
        ToolMembers { visible, summaries: self.reasoning }
    }

    fn collect<'a>(rows: impl ExactSizeIterator<Item = &'a Message>) -> Self {
        Self::default().extend(rows)
    }

    fn extend<'a>(mut self, rows: impl Iterator<Item = &'a Message>) -> Self {
        // Even after finding a running tool the counts must cover the rest
        // of this range. The immutable archive prefix is memoized below.
        let mut members = ToolMembers::default();
        for row in rows {
            self.included |= !row.outside_context;
            self.excluded |= row.outside_context;
            let summary = matches!(row.role, Role::Reasoning);
            members.push(summary);
            if !summary && self.status != ToolStatus::Running {
                self.status = self.status.max(ToolStatus::for_message(row));
            }
        }
        self.reasoning += members.summaries;
        self
    }
}

/// Cache the immutable crossing prefix and one recently observed completed
/// archive group, not one digest for every transcript row.
#[derive(Default)]
pub(crate) struct ArchivedToolStatus(
    std::cell::Cell<Option<(usize, usize, ToolGroup)>>,
    std::cell::Cell<Option<(usize, usize, ToolGroup)>>,
);

impl ArchivedToolStatus {
    pub(crate) fn retain_prefix(&self, stable: usize) {
        for memo in [&self.0, &self.1] {
            if stable == 0 || memo.get().is_some_and(|(_, end, _)| end > stable) {
                memo.set(None);
            }
        }
    }

    /// A successful history prepend adds rows before the entire old window;
    /// it doesn't edit the old archived rows that this digest represents.
    pub(crate) fn shift_after_prepend(&self, added: usize, archive_end: usize) {
        for memo in [&self.0, &self.1] {
            memo.set(memo.get().and_then(|(start, end, status)| {
                let shifted_end = end.checked_add(added)?;
                (shifted_end <= archive_end).then_some((start + added, shifted_end, status))
            }));
        }
    }

    #[inline(never)]
    fn completed(&self, thread: &Thread, range: std::ops::Range<usize>) -> ToolGroup {
        let digest = match self.1.get() {
            Some((start, end, mut status)) if range.start <= start && end <= range.end => {
                if range.start < start {
                    status = status.extend(thread.rows.range(range.start..start));
                }
                if end < range.end {
                    status = status.extend(thread.rows.range(end..range.end));
                }
                status
            }
            _ => ToolGroup::collect(thread.rows.range(range.clone())),
        };
        self.1.set(Some((range.start, range.end, digest)));
        digest
    }

    pub(crate) fn status(&self, thread: &Thread, range: std::ops::Range<usize>) -> ToolGroup {
        let boundary = thread.retained_history_rows();
        if range.start >= boundary || range.end <= boundary {
            // Only the oldest projected group can grow repeatedly at the
            // prepend seam. Other archived groups keep the ordinary route.
            if range.start == 0 && range.end <= boundary && range.len() >= 128 {
                return self.completed(thread, range);
            }
            return ToolGroup::collect(thread.rows.range(range));
        }
        let archived = match self.0.get() {
            // A newly prepended page can extend the compact chain at the
            // front. Status priority and context flags combine regardless
            // of order, but only reuse a digest wholly inside this prefix.
            Some((start, end, mut status)) if range.start <= start && end <= boundary => {
                if range.start < start {
                    status = status.extend(thread.rows.range(range.start..start));
                }
                status.extend(thread.rows.range(end..boundary))
            }
            _ => ToolGroup::collect(thread.rows.range(range.start..boundary)),
        };
        self.0.set(Some((range.start, boundary, archived)));
        archived.extend(thread.rows.range(boundary..range.end))
    }
}

#[derive(Clone, Debug)]
pub enum Row {
    Earlier,
    Message(usize),
    Tools(std::ops::Range<usize>, OnceCell<ToolGroup>),
    Activity,
}
impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Earlier, Self::Earlier) | (Self::Activity, Self::Activity) => true,
            (Self::Message(a), Self::Message(b)) => a == b,
            // A row is reused only when the projector proves its raw range
            // is stable. The lazily cached presentation is not row identity.
            (Self::Tools(a, _), Self::Tools(b, _)) => a == b,
            _ => false,
        }
    }
}
impl Row {
    fn tools(range: std::ops::Range<usize>) -> Self {
        Self::Tools(range, OnceCell::new())
    }

    pub(crate) fn first_raw(&self) -> Option<usize> {
        match self {
            Self::Message(raw) => Some(*raw),
            Self::Tools(range, _) => Some(range.start),
            Self::Earlier | Self::Activity => None,
        }
    }

    pub fn key<'a>(&self, thread: &'a Thread) -> &'a str {
        match self {
            Self::Earlier => "@earlier",
            Self::Activity => "@activity",
            Self::Message(n) => &thread.rows[*n].id,
            Self::Tools(range, _) => &thread.rows[range.start].id,
        }
    }
}

#[cfg(test)]
#[test]
fn return_to_a_large_form_moves_only_the_first_committed_nonchoice() {
    let choice = |n| Choice {
        label: format!("Вариант {n:03} 🦀"),
        description: String::new(),
    };
    let options = (0..128).map(choice).collect::<Vec<_>>();
    let mut selected = (0..64).rev().map(|n| choice(n).label).collect::<Vec<_>>();
    let custom = "Точный свободный ответ".to_owned();
    let buffer = custom.as_ptr();
    selected.insert(31, custom);
    selected.push(choice(1).label); // preserve a repeated checked label
    selected.push("Другой текст".into());
    let expected = selected.iter().enumerate().filter_map(|(i, label)| {
        (i != 31).then(|| label.clone())
    }).collect::<Vec<_>>();
    let question = |id: &str, options| Question {
        id: id.into(),
        header: String::new(),
        question: "Уточнение".into(),
        multi_select: true,
        is_other: true,
        options,
    };
    let mut thread = Thread::default();
    thread.replace(State {
        requests: vec![Prompt::Input {
            id: "request".into(),
            title: "Сведения".into(),
            questions: vec![question("large", options), question("next", Vec::new())],
        }],
        ..Default::default()
    });
    thread.answers.insert("large".into(), selected);

    let mut draft = Draft::default();
    thread.move_answer_draft(1, 0, &mut draft);
    assert_eq!(draft.text, "Точный свободный ответ");
    assert_eq!(draft.text.as_ptr(), buffer);
    assert_eq!(thread.answers["large"], expected);
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;
    #[test]
    fn selected_title_never_borrows_another_watch_or_overwrites_a_live_rename() {
        let cards = [crate::session_catalog::SessionEntry {
            id: "b".to_owned(), title: "Из каталога".to_owned(), workspace: "Проект".to_owned(), updated_at_ms: 0,
            project: Uuid::from_u128(1), archived: false, running: false, pending: 0,
        }];
        let mut thread = Thread::default();
        thread.tail.chat = "a".into();
        thread.tail.title = "Старый чат".into();
        assert_eq!(thread.selected_title(Some("b"), true, &cards), "Из каталога");
        assert_eq!(thread.selected_title(Some("c"), false, &cards), "");
        assert_eq!(thread.selected_title(Some("a"), false, &cards), "");
        assert_eq!(thread.selected_title(None, true, &cards), "");
        thread.tail.chat = "b".into();
        thread.tail.title = "Моё имя".into();
        assert_eq!(thread.selected_title(Some("b"), false, &cards), "Из каталога");
        assert_eq!(thread.selected_title(Some("b"), true, &cards), "Моё имя");
        thread.tail.title.clear();
        assert_eq!(thread.selected_title(Some("b"), true, &cards), "Из каталога");
    }

    #[test]
    fn wide_footer_difference_does_not_certify_any_row_equality() {
        let mut row = page(500).messages.remove(0);
        row.role = Role::Assistant;
        row.text = "текст abc. ".repeat(2400);
        row.turn = Some(TurnInfo {
            input_tokens: Some(54),
            cached_input_tokens: None,
            output_tokens: Some(18),
            tps: Some(0.0),
            model: "test".into(),
        });
        assert!(same_row(&row, &row.clone()));
        let mut changed = row.clone();
        changed.turn.as_mut().unwrap().tps = Some(-0.0);
        assert!(!same_row(&row, &changed));
        changed = row.clone();
        changed.turn = None;
        assert!(!same_row(&row, &changed));
        changed = row.clone();
        changed.timestamp_ms = Some(row.timestamp_ms.unwrap_or(0).wrapping_add(1));
        assert!(!same_row(&row, &changed));
        changed = row.clone();
        changed.text.push(' ');
        assert!(!same_row(&row, &changed));
    }

    #[test]
    fn long_plain_projection_keeps_tools_and_activity_at_the_raw_seams() {
        let mut thread = Thread::default();
        for i in (0..5500).step_by(100) {
            thread.rows.extend(page(i).messages);
        }
        let shift = thread.rows.capacity() - 96;
        for _ in 0..shift {
            let first = thread.rows.pop_front().unwrap();
            thread.rows.push_back(first);
        }
        assert_eq!(thread.rows.as_slices().0.len(), 96);
        for (i, row) in thread.rows.iter_mut().enumerate() {
            if !(4350..4353).contains(&i) && !(5020..5022).contains(&i) {
                row.role = Role::Assistant;
                row.tool_layout = None;
            }
            if (4350..4353).contains(&i) || (5020..5022).contains(&i) {
                row.turn = None;
            }
        }
        thread.rows[4800].id = "queued-visible".into();
        thread.start = 5300;
        thread.first_archived_queue = Some(4800);
        thread.clipped = true;
        let mut projected = Vec::new();
        thread.for_each_display_row_from(0, true, true, None, |row| projected.push(row));
        let mut expected = vec![Row::Earlier];
        expected.extend((0..4350).map(Row::Message));
        expected.push(Row::tools(4350..4353));
        expected.extend((4353..4800).map(Row::Message));
        expected.push(Row::Activity);
        expected.extend((4800..5020).map(Row::Message));
        expected.push(Row::tools(5020..5022));
        expected.extend((5022..5500).map(Row::Message));
        assert_eq!(projected, expected);
        projected.clear();
        thread.for_each_display_row_from(0, true, true, Some(80), |row| projected.push(row));
        assert_eq!(projected, expected);
    }

    #[test]
    fn compact_tool_projection_crosses_ring_seam_but_stops_at_turn_footer() {
        let mut thread = Thread::default();
        for row in page(0).messages {
            thread.rows.push_back(row);
        }
        // Keep the same grouping after the deque wraps. IDs are opaque and
        // only the verified first group may skip its already measured prefix.
        let shift = thread.rows.capacity() - thread.rows.len() + 4;
        for _ in 0..shift {
            let first = thread.rows.pop_front().unwrap();
            thread.rows.push_back(first);
        }
        let seam = thread.rows.as_slices().0.len();
        assert!(seam < thread.rows.len() - 2);
        thread.rows[seam + 1].turn = Some(TurnInfo {
            input_tokens: Some(32),
            cached_input_tokens: None,
            output_tokens: None,
            tps: None,
            model: String::new(),
        });
        let mut projected = Vec::new();
        thread.for_each_display_row_from(seam - 4, true, true, Some(seam), |row| projected.push(row));
        assert_eq!(projected, [
            Row::tools(seam - 4..seam + 2),
            Row::tools(seam + 2..thread.rows.len()),
            Row::Activity,
        ]);
    }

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
                    outside_context: false,
                    child: None,
                    tool_status: None,
                    tool_span: None, tool_layout: Some(ToolLayout {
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
    fn stable_live_measurements_stop_at_the_first_visible_change() {
        let mut thread = Thread::default();
        let mut snapshot = page(101);
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 0);
        snapshot.title = "updated title".into();
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 100);

        for index in [99, 52, 0] {
            snapshot.messages[index].text.push('🛠');
            assert_eq!(thread.replace(snapshot.clone()).stable_rows, index);
        }
        snapshot.messages[71].outside_context = true;
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 71);
        snapshot.messages[71].tool_layout.as_mut().unwrap().watch = Some(Uuid::from_u128(7));
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 71);
        snapshot.messages[71].turn = Some(TurnInfo {
            input_tokens: Some(8),
            cached_input_tokens: Some(4),
            output_tokens: Some(3),
            tps: Some(0.0),
            model: "A".into(),
        });
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 71);
        snapshot.messages[71].turn.as_mut().unwrap().tps = Some(-0.0);
        assert_eq!(thread.replace(snapshot.clone()).stable_rows, 71);
        snapshot.messages.swap(95, 96);
        assert_eq!(thread.replace(snapshot).stable_rows, 95);
    }

    #[test]
    fn reading_keeps_the_measured_live_prefix_and_replaces_only_the_new_tail() {
        let mut thread = Thread::default();
        let mut snapshot = page(301);
        thread.replace(snapshot.clone());
        for at in [201, 101, 1] {
            assert!(thread.prepend(cursor(at + 100), ordinary_page(at)));
        }
        let live = thread.start;
        let cap = thread.rows.capacity();
        let original = thread.rows[live].text.as_ptr();
        snapshot.messages[99].text.push_str(" дальше");
        let incoming = snapshot.messages[99].text.as_ptr();
        assert_eq!(thread.replace(snapshot).stable_rows, live + 99);
        assert_eq!(thread.rows[live].text.as_ptr(), original);
        assert_eq!(thread.rows[live + 99].text.as_ptr(), incoming);
        assert_eq!(thread.rows[live + 99].text, "shell дальше");
        assert_eq!(thread.rows.capacity(), cap);
        assert_eq!(thread.previous(), Some(cursor(1)));
    }

    #[test]
    fn moving_a_live_window_does_not_certify_newly_archived_rows() {
        let mut thread = Thread::default();
        let mut snapshot = page(301);
        snapshot.messages[0].tool_layout.as_mut().unwrap().watch = Some(Uuid::from_u128(7));
        thread.replace(snapshot.clone());
        for start in [201, 101, 1] {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }
        assert_eq!(thread.retained_history_rows(), 300);
        assert_eq!(thread.replace(snapshot).stable_rows, 400);
        let moved = thread.replace(page(303));
        assert_eq!(thread.retained_history_rows(), 302);
        assert_eq!(moved.stable_rows, 300);
        assert!(thread.rows[300].tool_layout.as_ref().unwrap().watch.is_none());

        let mut reopened = page(303);
        reopened.older.as_mut().unwrap().watch = Uuid::from_u128(3);
        assert_eq!(thread.replace(reopened).stable_rows, 0);
        assert_eq!(thread.retained_history_rows(), 0);
    }

    #[test]
    fn live_remeasurement_starts_at_the_first_changed_row_not_the_first_visible_row() {
        let mut thread = Thread::default();
        let mut next = page(25);
        thread.replace(next.clone());
        next.context = Some(ContextUsage { used: 1000, max: Some(5000), trigger: None, breakdown: None });
        assert_eq!(thread.identical_live_prefix(&next), 100);
        next.messages[99].text.push_str(" more");
        assert_eq!(thread.identical_live_prefix(&next), 99);
        next.messages[42].outside_context = true;
        assert_eq!(thread.identical_live_prefix(&next), 42);
        next.messages[10].tool_layout.as_mut().unwrap().calls = Some(2);
        assert_eq!(thread.identical_live_prefix(&next), 10);
        next.chat = "another".into();
        assert_eq!(thread.identical_live_prefix(&next), 0);
    }

    fn watched_page(watch: Uuid) -> State {
        let mut state = page(101);
        for row in &mut state.messages[..3] {
            row.tool_layout.as_mut().unwrap().watch = Some(watch);
        }
        state
    }

    fn output(text: &str) -> Option<ToolDetail> {
        Some(ToolDetail { output: text.into(), ..Default::default() })
    }

    #[test]
    fn remote_body_starts_on_admission_not_tap_and_never_replays_on_refresh() {
        use crate::animation::{Disclosures, SLOW};
        use std::time::Instant;

        let watch = Uuid::from_u128(5);
        let id = "row-101";
        let mut state = watched_page(watch);
        state.messages[0].tool_name = Some("shell".into()); // label only
        let mut thread = Thread::default();
        thread.replace(state.clone());
        thread.open.extend([id.to_owned(), "chain:one".to_owned()]);
        let mut d = Disclosures::default();
        assert!(d.defer_tool(&thread, id, true));
        assert!(!d.defer_tool(&thread, "row-102", true)); // inline body
        thread.queue_tool_detail(watch, id);
        assert!(thread.tool_detail_pending(id));
        assert_eq!(thread.next_tool_detail(), Some((watch, id.into())));
        d.sync_tool_details(&thread);
        assert!(thread.tool_detail_pending(id));
        let arrival = Instant::now() + SLOW * 3;
        assert!(!d.advance(arrival, true));
        assert!(!d.needs_remeasure());
        assert!(thread.finish_tool_detail(watch, id, output("first")));
        assert!(!thread.tool_detail_pending(id));
        let items = thread.display_rows();
        let row = d.tool_detail_arrived(&thread, &items, id, true, arrival).unwrap();
        assert_eq!(d.progress(id, true, arrival), Some(0.));
        let middle = arrival + SLOW / 3;
        let height = d.progress(id, true, middle).unwrap();
        assert!((0.6..0.8).contains(&height));
        thread.open.remove(id);
        assert!(!d.defer_tool(&thread, id, true)); // cached body reverses normally
        d.toggle_at(id, false, middle, row, true);
        assert_eq!(d.progress(id, false, middle), Some(height));
        thread.open.insert(id.into());
        d.toggle_at(id, true, middle, row, true);

        state.messages[0].tool_status = Some("completed".into());
        thread.replace(state);
        d.sync_tool_details(&thread);
        assert!(!d.active()); // no clock on a now-empty body
        assert_eq!(thread.next_tool_detail(), Some((watch, id.into())));
        assert!(thread.finish_tool_detail(watch, id, output("refresh")));
        assert_eq!(d.tool_detail_arrived(&thread, &items, id, true, middle), Some(row));
        assert!(!d.active());
    }

    #[test]
    fn closing_a_pending_tool_has_no_reverse_clock_or_late_body() {
        let watch = Uuid::from_u128(5);
        let id = "row-101";
        let mut state = watched_page(watch);
        state.messages[0].text.clear();
        let mut thread = Thread::default();
        thread.replace(state);
        let mut d = crate::animation::Disclosures::default();
        for sent in [false, true] {
            thread.open.insert(id.into());
            assert!(d.defer_tool(&thread, id, true));
            thread.queue_tool_detail(watch, id);
            if sent {
                assert_eq!(thread.next_tool_detail(), Some((watch, id.into())));
            }
            thread.open.remove(id);
            assert!(d.defer_tool(&thread, id, true));
            thread.release_closed_tool_detail(|_| false);
            assert!(!thread.tool_detail_pending(id));
            assert!(!thread.finish_tool_detail(watch, id, output("late")));
            assert!(thread.tool_detail(id).is_none());
            assert!(thread.next_tool_detail().is_none());
            assert!(!d.needs_remeasure());
        }
    }

    #[test]
    fn folded_group_disabled_motion_and_empty_replies_consume_the_tap() {
        let watch = Uuid::from_u128(5);
        let id = "row-101";
        let mut state = watched_page(watch);
        state.messages[0].text.clear();
        let mut thread = Thread::default();
        thread.replace(state);
        let items = thread.display_rows();
        let mut d = crate::animation::Disclosures::default();
        for (visible, on_tap, on_reply, body) in [
            (false, true, true, "hidden"),
            (true, false, true, "off at tap"),
            (true, true, false, "off during read"),
            (true, true, true, ""),
        ] {
            thread.open.extend([id.to_owned(), "chain:one".to_owned()]);
            assert!(d.defer_tool(&thread, id, on_tap));
            thread.queue_tool_detail(watch, id);
            assert_eq!(thread.next_tool_detail(), Some((watch, id.into())));
            if !visible {
                thread.open.remove("chain:one");
            }
            assert!(thread.finish_tool_detail(watch, id, output(body)));
            let now = std::time::Instant::now();
            let row = d.tool_detail_arrived(&thread, &items, id, on_reply, now);
            assert_eq!(row.is_some(), visible);
            assert_eq!(thread.tool_detail_body(id).is_none(), body.is_empty());
            assert!(!d.needs_remeasure());
            thread.open.remove(id);
            thread.release_closed_tool_detail(|_| false);
            assert!(thread.tool_detail(id).is_none());
        }
    }

    #[test]
    fn each_retained_detail_block_is_bounded_on_utf8_boundaries() {
        let detail = DisplayToolDetail::from(ToolDetail {
            subject: "a".repeat(40_000 - 1) + "界",
            output: "b".repeat(40_001),
            truncated: false,
        });
        assert_eq!(detail.subject.original().len(), 40_000 - 1);
        assert_eq!(detail.output.original().len(), 40_000);
        assert!(detail.truncated);
    }

    #[test]
    fn live_tool_detail_requeue_keeps_order_and_later_unchanged_duplicate_proof() {
        for case in 0..5 {
            let mut thread = Thread::default();
            let mut state = page(201);
            state.messages.truncate(18);
            for (i, row) in state.messages.iter_mut().enumerate() {
                row.tool_layout.as_mut().unwrap().watch = Some(Uuid::from_u128(1000 + i as u128));
            }
            thread.replace(state.clone());
            thread.open.extend(state.messages.iter().map(|row| row.id.clone()));

            let changed: Vec<usize> = match case {
                0 => {
                    state.messages[0].outside_context = true;
                    vec![]
                }
                1 => vec![0, 3, 10],
                2 => (0..11).collect(),
                3 => vec![17],
                4 => {
                    state.older.as_mut().unwrap().epoch = Uuid::from_u128(55);
                    (0..18).collect()
                }
                _ => unreachable!(),
            };
            if case != 4 {
                for &i in &changed {
                    state.messages[i].text.push_str(" changed output");
                }
            }
            let expected: Vec<_> = changed.iter().map(|&i| {
                let row = &state.messages[i];
                (tool_watch(row).unwrap(), row.id.clone())
            }).collect();
            if case == 3 {
                let mut earlier = state.messages[0].clone();
                earlier.text.push_str(" differs before the unchanged duplicate");
                state.messages.insert(0, earlier);
            }

            thread.replace(state);
            let mut actual = Vec::new();
            while let Some((watch, row)) = thread.next_tool_detail() {
                assert!(thread.finish_tool_detail(watch, &row, None));
                actual.push((watch, row));
            }
            assert_eq!(actual, expected, "case {case}");
        }
    }


    #[test]
    fn live_details_are_serial_independent_and_retained_through_each_close() {
        let watch = Uuid::from_u128(5);
        let mut thread = Thread::default();
        thread.replace(watched_page(watch));
        let (a, b, c) = ("row-101", "row-102", "row-103");
        thread.open.insert(a.into());
        thread.queue_tool_detail(watch, a);
        assert_eq!(thread.next_tool_detail(), Some((watch, a.into())));
        for id in [b, c, b, a] {
            thread.open.insert(id.into());
            thread.queue_tool_detail(watch, id);
        }
        assert!(thread.next_tool_detail().is_none());
        assert!(!thread.finish_tool_detail(watch, b, output("wrong")));
        assert!(thread.finish_tool_detail(watch, a, output("first")));
        thread.open.remove(c);
        assert_eq!(thread.next_tool_detail(), Some((watch, b.into())));
        assert!(thread.finish_tool_detail(watch, b, output("second")));
        assert!(thread.next_tool_detail().is_none());
        assert_eq!(thread.tool_detail(a).unwrap().output.original().as_ref(), "first");
        assert_eq!(thread.tool_detail(b).unwrap().output.original().as_ref(), "second");

        thread.open.remove(a);
        thread.open.remove(b);
        thread.release_closed_tool_detail(|id| id == a);
        assert!(thread.tool_detail(b).is_none());
        thread.open.insert(a.into());
        thread.queue_tool_detail(watch, a);
        assert!(thread.next_tool_detail().is_none());
        assert!(thread.tool_detail(a).is_some());
        thread.open.remove(a);
        thread.release_closed_tool_detail(|_| false);
        assert!(thread.details.is_empty());
    }

    #[test]
    fn changed_rows_reject_old_reads_and_refresh_once_without_retrying_errors() {
        let watch = Uuid::from_u128(5);
        let mut state = watched_page(watch);
        let mut thread = Thread::default();
        thread.replace(state.clone());
        let (a, b, c) = ("row-101", "row-102", "row-103");
        for id in [a, b, c] {
            thread.open.insert(id.into());
            thread.queue_tool_detail(watch, id);
        }
        for id in [a, b] {
            assert_eq!(thread.next_tool_detail(), Some((watch, id.into())));
            assert!(thread.finish_tool_detail(watch, id, output(id)));
        }
        assert_eq!(thread.next_tool_detail(), Some((watch, c.into())));
        state.messages[0].tool_status = Some("done".into());
        state.messages[1].outside_context = true;
        state.messages[2].streaming = true;
        thread.replace(state.clone());
        thread.replace(state.clone());
        assert!(thread.tool_detail(a).is_none());
        assert!(thread.tool_detail(b).is_some());
        assert!(thread.next_tool_detail().is_none());
        assert!(!thread.finish_tool_detail(watch, c, output("old")));
        assert_eq!(thread.next_tool_detail(), Some((watch, a.into())));
        assert!(thread.finish_tool_detail(watch, a, None));
        state.messages[90].text.push('!');
        thread.replace(state.clone());
        assert_eq!(thread.next_tool_detail(), Some((watch, c.into())));
        thread.open.remove(c);
        assert!(!thread.finish_tool_detail(watch, c, output("closed")));
        thread.replace(state);
        assert!(thread.next_tool_detail().is_none());
        assert_eq!(thread.details.len(), 1);
        thread.open.remove(a);
        thread.open.insert(a.into());
        thread.queue_tool_detail(watch, a);
        assert_eq!(thread.next_tool_detail(), Some((watch, a.into())));
    }

    #[test]
    fn token_only_reconcile_preserves_details_but_never_revives_a_closed_pending_read() {
        let watch = Uuid::from_u128(5);
        let mut state = watched_page(watch);
        state.messages.last_mut().unwrap().role = Role::Assistant;
        let mut thread = Thread::default();
        thread.replace(state.clone());
        let (a, b, c) = ("row-101", "row-102", "row-103");
        for id in [a, b, c] {
            thread.open.insert(id.into());
            thread.queue_tool_detail(watch, id);
        }
        assert_eq!(thread.next_tool_detail(), Some((watch, a.into())));
        assert!(thread.finish_tool_detail(watch, a, output("already rendered")));
        assert_eq!(thread.next_tool_detail(), Some((watch, b.into())));
        // Close pending B with no cached detail and queued C while A
        // still has its closing animation's cached result.
        thread.open.clear();
        state.messages.last_mut().unwrap().text.push('!');
        assert_eq!(thread.replace_and_measure(state.clone(), true).stable_rows, 99);
        assert_eq!(thread.tool_detail(a).unwrap().output.original().as_ref(), "already rendered");
        assert!(thread.queued_details.is_empty());
        thread.open.insert(b.into());
        thread.queue_tool_detail(watch, b);
        assert!(!thread.finish_tool_detail(watch, b, output("old result")));
        assert_eq!(thread.next_tool_detail(), Some((watch, b.into())));
        assert!(thread.finish_tool_detail(watch, b, output("reopened result")));

        // A watched suffix mutation must go through the original detail
        // field checks even when it does not change the transport key.
        state.messages[1].tool_status = Some("done".into());
        assert_eq!(thread.replace_and_measure(state, true).stable_rows, 1);
        assert!(thread.tool_detail(b).is_none());
        assert_eq!(thread.next_tool_detail(), Some((watch, b.into())));
    }

    #[test]
    fn only_open_watched_rows_reconnect_not_group_or_preview_disclosures() {
        let (old, new) = (Uuid::from_u128(5), Uuid::from_u128(6));
        let mut thread = Thread::default();
        thread.replace(watched_page(old));
        let a = "row-101";
        for key in [a, "chain:one", "subject:row-102", "output:row-103", "row-104"] {
            thread.open.insert(key.into());
            thread.queue_tool_detail(old, key);
        }
        assert_eq!(thread.next_tool_detail(), Some((old, a.into())));
        let mut state = watched_page(new);
        thread.replace(state.clone());
        assert!(!thread.finish_tool_detail(old, a, output("old watch")));
        assert_eq!(thread.next_tool_detail(), Some((new, a.into())));
        assert!(thread.finish_tool_detail(new, a, output("fresh")));
        assert!(thread.next_tool_detail().is_none());
        state.older.as_mut().unwrap().epoch = Uuid::from_u128(30);
        assert_eq!(thread.identical_live_prefix(&state), 0);
        thread.replace(state.clone());
        assert!(thread.tool_detail(a).is_none());
        assert_eq!(thread.next_tool_detail(), Some((new, a.into())));
        thread.cancel_tool_detail();
        thread.replace(state.clone());
        assert_eq!(thread.next_tool_detail(), Some((new, a.into())));
        assert!(thread.finish_tool_detail(new, a, output("resumed")));
        assert!(thread.next_tool_detail().is_none());
        state.chat = "other".into();
        thread.replace(state);
        assert!(thread.details.is_empty());
        assert!(thread.open.is_empty());
        assert!(thread.next_tool_detail().is_none());
    }

    #[test]
    fn detail_target_follows_the_live_boundary_not_open_archived_rows() {
        const TOTAL: usize = 301;
        let watch = Uuid::from_u128(5);
        let mut state = page(TOTAL);
        state.messages[0].tool_layout.as_mut().unwrap().watch = Some(watch);
        let mut thread = Thread::default();
        thread.replace(state);
        for start in (1..TOTAL).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }
        let retired = format!("row-{TOTAL}");
        thread.open.insert(retired.clone());
        assert!(thread.open_live_tool_detail(watch, &retired));
        thread.queue_tool_detail(watch, &retired);
        assert_eq!(thread.next_tool_detail(), Some((watch, retired.clone())));
        assert!(thread.finish_tool_detail(watch, &retired, output("retiring")));
        assert!(!thread.open_live_tool_detail(Uuid::from_u128(6), &retired));

        let next_id = format!("row-{}", TOTAL + 1);
        let mut next = page(TOTAL + 1);
        next.messages[0].tool_layout.as_mut().unwrap().watch = Some(watch);
        thread.open.insert(next_id.clone());
        thread.replace(next);
        assert!(thread.open.contains(&retired));
        assert_eq!(thread.retained_history_rows(), TOTAL);
        assert!(!thread.open_live_tool_detail(watch, &retired));
        assert!(thread.tool_detail(&retired).is_none());
        thread.queue_tool_detail(watch, &retired);
        assert_eq!(thread.next_tool_detail(), Some((watch, next_id.clone())));
        assert!(thread.finish_tool_detail(watch, &next_id, output("live")));
        assert!(thread.next_tool_detail().is_none());
        assert!(thread.open_live_tool_detail(watch, &next_id));
        thread.open.remove(&next_id);
        assert!(!thread.open_live_tool_detail(watch, &next_id));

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
    fn acknowledged_answer_cannot_be_submitted_while_the_same_form_remains_visible() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        let revision = thread.pending_input_revision("request-a").unwrap();
        assert!(!thread.input_answer_accepted());
        // An error or missing receipt leaves the answer retryable.
        assert_eq!(thread.pending_input_revision("request-a"), Some(revision));
        thread.acknowledge_input_answer(revision);
        thread.replace(questions("request-a"));
        assert!(thread.input_answer_accepted());
        assert!(thread.pending_input_revision("request-a").is_none());
    }

    #[test]
    fn late_acknowledgement_cannot_block_an_updated_form_with_the_same_id() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        let revision = thread.pending_input_revision("request-a").unwrap();
        let mut updated = questions("request-a");
        let Prompt::Input { questions, .. } = &mut updated.requests[0] else {
            unreachable!()
        };
        questions[0].options[0].label = "remote".into();
        thread.replace(updated);
        thread.acknowledge_input_answer(revision);
        assert!(!thread.input_answer_accepted());
        assert!(thread.pending_input_revision("request-a").is_some());
        assert!(thread.pending_input_revision("request-b").is_none());
    }

    #[test]
    fn reconnect_keeps_the_acknowledgement_only_for_the_same_form() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        thread.acknowledge_input_answer(thread.pending_input_revision("request-a").unwrap());

        let input = thread.take_reopening_input();
        let mut reopened = Thread::default();
        assert!(reopened.reopen_input(input));
        reopened.replace(questions("request-a"));
        assert!(reopened.pending_input_revision("request-a").is_none());

        let input = reopened.take_reopening_input();
        let mut reopened = Thread::default();
        assert!(reopened.reopen_input(input));
        reopened.replace(questions("request-b"));
        assert!(reopened.pending_input_revision("request-b").is_some());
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
    fn a_changed_live_form_with_the_same_id_never_keeps_old_answers() {
        let mut thread = Thread::default();
        thread.replace(questions("request-a"));
        thread.answers.insert("target".into(), vec!["local".into()]);
        let mut draft = Draft::default();
        thread.move_answer_draft(0, 1, &mut draft);
        draft.edit(None, "unsent old notes", false, None);
        thread.move_answer_draft(1, 0, &mut draft);
        assert!(thread.request_matches(questions("request-a").requests.first()));

        // The same pending input can now offer a different set of choices.
        let mut updated = questions("request-a");
        let Prompt::Input { questions, .. } = &mut updated.requests[0] else {
            unreachable!()
        };
        questions[0].options[0].label = "remote".into();
        assert!(!thread.request_matches(updated.requests.first()));
        thread.replace(updated);
        assert_eq!(thread.request_id(), Some("request-a"));
        assert!(thread.answers.is_empty());
        thread.move_answer_draft(0, 1, &mut draft);
        assert!(draft.text.is_empty());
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
    fn revisiting_large_custom_answer_reuses_its_owned_buffer_and_keeps_selected_choices() {
        let mut state = questions("request-a");
        let Prompt::Input { questions, .. } = &mut state.requests[0] else {
            unreachable!();
        };
        questions[1].is_other = true;
        questions[1].options.push(Choice {
            label: "Keep me".into(),
            description: String::new(),
        });
        let mut thread = Thread::default();
        thread.replace(state);
        let text = "Я🦀".repeat(65_536);
        let bytes = text.len();
        let address = text.as_ptr();
        thread.answers.insert("notes".into(), vec!["Keep me".into(), text]);

        let mut draft = Draft::default();
        thread.move_answer_draft(0, 1, &mut draft);
        assert_eq!(thread.answers["notes"], ["Keep me"]);
        assert_eq!(draft.text.len(), bytes);
        assert!(draft.text.starts_with("Я🦀") && draft.text.ends_with("Я🦀"));
        assert_eq!(draft.selection, bytes..bytes);
        assert_eq!(draft.marked, None);
        assert_eq!(draft.text_revision(), 1);
        assert_eq!(draft.text.as_ptr(), address);
    }

    fn mark_footer(row: &mut Message, label: &str) {
        row.turn = Some(TurnInfo {
            model: label.into(),
            tps: None,
            input_tokens: None,
            output_tokens: None,
            cached_input_tokens: None,
        });
    }

    #[test]
    fn footer_follows_archive_at_prepend_slide_rewind_and_release() {
        let mut thread = Thread::default();
        let mut tail = page(201);
        mark_footer(&mut tail.messages[0], "sliding footer");
        thread.replace(tail);
        let mut archive = ordinary_page(101);
        mark_footer(&mut archive.messages[2], "older footer");
        assert!(thread.prepend(cursor(201), archive));
        assert!(thread.prepend(cursor(101), ordinary_page(1)));
        assert_eq!(thread.last_turn().unwrap().model, "sliding footer");
        thread.replace(page(203));
        assert_eq!(thread.last_turn().unwrap().model, "sliding footer");
        thread.replace(page(200));
        assert_eq!(thread.last_turn().unwrap().model, "older footer");
        assert!(thread.release_reading());
        assert!(thread.last_turn().is_none());

        let mut fresh = page(300);
        fresh.older.as_mut().unwrap().epoch = Uuid::from_u128(77);
        thread.replace(fresh);
        assert!(thread.last_turn().is_none());
    }

    #[test]
    fn distant_footer_uses_its_local_answer_without_certifying_a_later_edge() {
        let make = |i| text(&format!("row-{i}"), Role::Tool, "");
        let mut t = Thread {
            rows: (0..1200).map(make).collect(),
            start: 1190,
            ..Thread::default()
        };
        t.rows[20] = text("user", Role::User, "question");
        t.rows[21] = text("answer", Role::Assistant, "answer");
        t.rows[1180] = text("new-user", Role::User, "new question");
        assert!(t.has_answer(22));
        assert!(matches!(t.archived_answer_edge.get(), ArchivedAnswerEdge::Unchecked));

        // Neither a wide unknown edge nor a blank assistant can hide a
        // more recent answer from the ordinary reverse scan.
        let wide = " ".repeat(70) + "answer";
        t.rows[19] = text("wide", Role::Assistant, &wide);
        assert!(t.has_answer(19));
        assert!(matches!(t.archived_answer_edge.get(), ArchivedAnswerEdge::Found { index: 1180, answer: false }));
        assert!(!t.has_answer(20));
        assert!(!t.has_answer(1180));
    }

    #[test]
    fn wide_tool_footer_preserves_answer_and_cached_edge_across_the_ring_seam() {
        fn cached(edge: ArchivedAnswerEdge) -> (usize, bool) {
            match edge {
                ArchivedAnswerEdge::Unchecked => (usize::MAX, false),
                ArchivedAnswerEdge::Absent => (usize::MAX, true),
                ArchivedAnswerEdge::Found { index, answer } => (index, answer),
            }
        }

        for (first, answer_role, answer, warm, start) in [
            (6, Role::Assistant, " \u{2003} reply", true, 49_500),
            (6, Role::Assistant, "\u{2003}", true, 49_500),
            (6, Role::User, "next question", true, 49_500),
            (0, Role::Tool, "", true, 49_500),
            (6, Role::Assistant, "reply", false, 49_500),
            (6, Role::Assistant, "reply", true, 500),
        ] {
            let mut rows: VecDeque<_> = (0..50_000)
                .map(|i| {
                    let role = if i % 2 == 0 { Role::Tool } else { Role::Reasoning };
                    text(&format!("tool-{i}"), role, "")
                })
                .collect();
            for _ in 0..9000 {
                let row = rows.pop_front().unwrap();
                rows.push_back(row);
            }
            if first != 0 {
                rows[3] = text("user", Role::User, "question");
                rows[5] = text("reply", answer_role, answer);
            }
            rows[49_400] = text("later", Role::User, "new question");
            let thread = Thread { rows, start, ..Thread::default() };
            if warm {
                thread.has_answer(start - 1);
            }
            for len in [1, 127, 128, 1000, 10_000] {
                let range = first..first + len;
                let before = thread.archived_answer_edge.get();
                let expected = thread.has_answer(range.end - 1);
                let expected_edge = cached(thread.archived_answer_edge.get());
                thread.archived_answer_edge.set(before);
                assert_eq!(thread.tools_footer_has_answer(&range), expected, "{first} {len} {start}");
                assert_eq!(cached(thread.archived_answer_edge.get()), expected_edge);
                thread.archived_answer_edge.set(before);
            }
        }
    }

    #[test]
    fn historical_footer_uses_only_its_own_prefix_across_the_ring_seam() {
        for (count, wrap) in [(24, 0), (560, 0), (560, 101), (8192, 1007)] {
            let mut rows = VecDeque::with_capacity(count);
            for i in 0..count {
                rows.push_back(text(&format!("tool-{i}"), Role::Tool, "completed"));
            }
            for _ in 0..wrap {
                let first = rows.pop_front().unwrap();
                rows.push_back(first);
            }
            let start = count - 4;
            rows[1] = text("first", Role::Assistant, "\u{2003}");
            rows[3] = text("user", Role::User, "question");
            rows[5] = text("answer", Role::Assistant, " \u{2003} reply");
            rows[start / 2] = text("second-empty", Role::Assistant, "\n\t");
            rows[start - 3] = text("new-user", Role::User, "new question");
            rows[start + 1] = text("live-answer", Role::Assistant, "new answer");
            let thread = Thread { rows, start, ..Thread::default() };
            assert!(!thread.has_answer(start - 1));
            assert!(matches!(thread.archived_answer_edge.get(),
                ArchivedAnswerEdge::Found { index, answer: false } if index == start - 3));

            for end in 0..count {
                let expected = thread.rows.iter().take(end + 1).rev().find_map(answer_edge);
                assert_eq!(thread.has_answer(end), expected.unwrap_or(false), "{count} {wrap} {end}");
            }
            assert!(matches!(thread.archived_answer_edge.get(),
                ArchivedAnswerEdge::Found { index, answer: false } if index == start - 3));
        }
    }

    #[test]
    fn answer_visibility_matches_the_full_scan_across_archive_changes() {
        fn compare(thread: &Thread) {
            for end in 0..thread.rows.len() {
                let expected = thread.rows.range(..=end).rev()
                    .take_while(|row| !matches!(row.role, Role::User))
                    .any(|row| matches!(row.role, Role::Assistant) && !row.text.trim_start().is_empty());
                assert_eq!(thread.has_answer(end), expected, "row {}", thread.rows[end].id);
            }
        }
        fn as_message(row: &mut Message, role: Role, text: &str) {
            row.role = role;
            row.text = text.into();
            row.tool_layout = None;
        }

        let mut thread = Thread::default();
        let mut live = page(301);
        as_message(&mut live.messages[2], Role::Assistant, "первый ответ");
        as_message(&mut live.messages[3], Role::User, "новый вопрос");
        thread.replace(live);
        compare(&thread);

        assert!(thread.prepend(cursor(301), ordinary_page(201)));
        compare(&thread);
        let mut older = ordinary_page(101);
        as_message(&mut older.messages[7], Role::User, "вопрос");
        as_message(&mut older.messages[8], Role::Assistant, "   🦀");
        as_message(&mut older.messages[9], Role::User, "следующий вопрос");
        as_message(&mut older.messages[10], Role::Assistant, " \u{2003}\t");
        compare(&thread);
        assert!(thread.prepend(cursor(201), older));
        compare(&thread);
        let mut oldest = ordinary_page(1);
        as_message(&mut oldest.messages[0], Role::Assistant, "старый ответ");
        assert!(thread.prepend(cursor(101), oldest));
        compare(&thread);
        assert!(thread.has_answer(108));
        assert!(!thread.has_answer(300));

        // The old live reply and user boundary enter the stable archive.
        thread.replace(page(306));
        assert_eq!(thread.retained_history_rows(), 305);
        compare(&thread);
        assert!(thread.has_answer(302));
        assert!(!thread.has_answer(399));

        // Rewind across the last answer and user boundary, then across
        // another turn; remove exactly the marker that was retired.
        thread.replace(page(110));
        assert_eq!(thread.retained_history_rows(), 109);
        compare(&thread);
        assert!(thread.has_answer(120));
        thread.replace(page(108));
        assert_eq!(thread.retained_history_rows(), 107);
        compare(&thread);
        assert!(thread.release_reading());
        compare(&thread);
        assert!(!thread.has_answer(99));

        // Reopen a different watch; no answer state can carry over.
        let mut replaced = page(500);
        replaced.older.as_mut().unwrap().epoch = Uuid::from_u128(999);
        thread.replace(replaced);
        compare(&thread);
        assert!(!thread.has_answer(99));
    }

    #[test]
    fn scroll_keeps_the_first_visible_row_while_the_page_is_in_flight() {
        let mut t = Thread::default();
        t.replace(page(101));
        t.begin_reading();
        t.replace(page(109));
        assert_eq!(t.previous(), Some(cursor(101)));
        assert_eq!(t.rows.front().unwrap().id, "row-101");
        assert!(t.prepend(cursor(101), HistoryPage {
            messages: page(1).messages, older: Some(cursor(1)), clipped: false,
        }));
        assert_eq!(t.rows[100].id, "row-101");
        assert_eq!(t.retained_history_rows(), 108);
        assert!(t.release_reading());
        assert_eq!(t.rows.front().unwrap().id, "row-109");
        t.begin_reading();
        let mut other = page(110);
        other.older.as_mut().unwrap().epoch = Uuid::from_u128(999);
        t.replace(other);
        assert_eq!(t.retained_history_rows(), 0);
        assert_eq!(t.rows.front().unwrap().id, "row-110");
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
        assert_eq!(s.display_rows(), vec![Row::Earlier, Row::tools(0..203)]);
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
    fn rewinding_a_live_window_releases_a_retired_long_tail() {
        let mut thread = Thread::default();
        thread.replace(page(12_001));
        for start in (1..12_001).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }

        // A replacement with the same watch and epoch can point to a
        // previously archived ID after the visible tail moves backwards.
        assert_eq!(thread.rows.len(), 12_100);
        let capacity = thread.rows.capacity();
        thread.replace(page(100));
        assert_eq!(thread.rows.len(), 199);
        assert_eq!(thread.retained_history_rows(), 99);
        assert_eq!(thread.previous(), Some(cursor(1)));
        assert!(thread.rows.iter().map(|row| &row.id)
            .zip(1..=199)
            .all(|(id, n)| *id == format!("row-{n}")));
        assert!(thread.rows.capacity() < capacity / 8,
            "retained {} slots after rewinding from {capacity}", thread.rows.capacity());
        let smaller = thread.rows.capacity();
        thread.replace(page(100));
        assert_eq!(thread.rows.capacity(), smaller);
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
    fn ordinary_page(start: usize) -> HistoryPage {
        HistoryPage {
            messages: page(start).messages,
            older: (start != 0).then(|| cursor(start)),
            clipped: false,
        }
    }

    #[test]
    fn bulk_prepend_keeps_live_rows_in_place_and_retires_historical_handles() {
        let mut thread = Thread::default();
        thread.replace(page(201));
        thread.reserve_rows(100);
        let before = &thread.rows[0] as *const Message;
        let capacity = thread.rows.capacity();
        let mut page = ordinary_page(101);
        for row in &mut page.messages {
            row.tool_layout.as_mut().unwrap().watch = Some(Uuid::from_u128(9));
        }
        assert!(thread.prepend(cursor(201), page));
        assert!(std::ptr::eq(&thread.rows[100], before));
        assert_eq!(thread.rows.capacity(), capacity);
        assert_eq!(thread.rows[0].id, "row-101");
        assert_eq!(thread.rows[99].id, "row-200");
        assert!(thread.rows.range(..100).all(|r| tool_watch(r).is_none()));
        assert_eq!(thread.previous(), Some(cursor(101)));
    }

    #[test]
    fn warm_prepend_indexes_accepted_rows_before_next_duplicate_check() {
        let mut thread = Thread::default();
        thread.replace(page(1001));
        for at in (3..10).rev().map(|n| n * 100 + 1) {
            assert!(thread.prepend(cursor(at + 100), ordinary_page(at)));
        }
        assert!(thread.archived_ids.is_some());
        assert!(thread.prepend(cursor(301), ordinary_page(201)));
        let mut duplicate = ordinary_page(101);
        duplicate.messages[17].id = "row-201".into();
        assert!(!thread.prepend(cursor(201), duplicate));
        assert_eq!(thread.previous(), Some(cursor(201)));
        assert_eq!(thread.rows.len(), 900);
        // Model a false positive by inserting an extra index entry, without
        // changing the actual archived rows or compromising exact checks.
        let index = thread.archived_ids.as_mut().unwrap();
        index.insert(index.hasher().hash_one("row-105"));
        assert!(thread.prepend(cursor(201), ordinary_page(101)));
        assert_eq!(thread.rows[0].id, "row-101");
    }

    #[test]
    fn reused_live_markers_do_not_promote_archived_or_replaced_footers() {
        let mut thread = Thread::default();
        let mut live = page(201);
        for i in 97..100 {
            live.messages[i].id = format!("queued-{i}");
        }
        let turn = |name: &str| TurnInfo {
            input_tokens: None, cached_input_tokens: None, output_tokens: None,
            tps: None, model: name.into(),
        };
        thread.replace(live.clone());
        let mut archived = ordinary_page(101);
        archived.messages[80].turn = Some(turn("archived"));
        assert!(thread.prepend(cursor(201), archived));
        assert_eq!(thread.start, 100);

        // An archived footer is not part of the previously known live
        // prefix. Advancing only the final queued row leaves it archived.
        live.messages[99].text.push('a');
        assert_eq!(thread.replace(live.clone()).stable_rows, 199);
        assert_eq!(thread.last_turn().unwrap().model, "archived");
        assert_eq!(thread.last_active_offset, Some(96));

        // A fresh footer and active row in the mutable tail take over.
        live.messages[99].id = "row-300".into();
        live.messages[99].turn = Some(turn("live"));
        assert_eq!(thread.replace(live.clone()).stable_rows, 199);
        assert_eq!(thread.last_turn().unwrap().model, "live");
        assert_eq!(thread.last_active_offset, Some(99));

        // Retiring that footer and active row removes the old proof.
        live.messages[99].id = "queued-99".into();
        live.messages[99].turn = None;
        assert_eq!(thread.replace(live.clone()).stable_rows, 199);
        assert_eq!(thread.last_turn().unwrap().model, "archived");
        assert_eq!(thread.last_active_offset, Some(96));

        assert!(thread.release_reading());
        live.messages[99].text.push('b');
        assert_eq!(thread.replace(live).stable_rows, 99);
        assert!(thread.last_turn().is_none());
        assert_eq!(thread.last_active_offset, Some(96));
    }

    #[test]
    fn archived_queue_boundary_tracks_shift_prepend_rewind_and_release() {
        let mut thread = Thread::default();
        let mut live = page(201);
        // Put a synthetic queued row in the old live suffix; it must not
        // affect an archived-prefix decision until the live window slides.
        live.messages[2].id = "queued-old".into();
        thread.replace(live);
        assert!(thread.prepend(cursor(201), ordinary_page(101)));
        assert!(!thread.activity_may_precede(100));
        thread.replace(page(251));
        assert_eq!(thread.retained_history_rows(), 150);
        assert!(!thread.activity_may_precede(102));
        assert!(thread.activity_may_precede(103));

        assert!(thread.prepend(cursor(101), ordinary_page(1)));
        assert!(!thread.activity_may_precede(202));
        assert!(thread.activity_may_precede(203));
        thread.replace(page(202));
        assert_eq!(thread.retained_history_rows(), 201);
        assert!(!thread.activity_may_precede(201));
        assert!(thread.release_reading());
        assert!(!thread.activity_may_precede(0));
    }

    #[test]
    fn retiring_many_disclosures_matches_the_original_key_rules() {
        for wide in [false, true] {
            let mut t = Thread { reading: true, start: 2, ..Thread::default() };
            t.rows.push_back(text("archived-visible", Role::Tool, "old"));
            t.rows.push_back(text("other-old", Role::Tool, "old"));
            let long = "界".repeat(if wide { 99 } else { 5 });
            for (id, chain) in [
                ("x", Some("shared")),
                ("subject:x", Some("")),
                ("output:尾", None),
                ("chain:other", Some("shared")),
                ("subject:", Some("subjects")),
                ("", None),
                ("tool", Some(long.as_str())),
            ] {
                let mut row = text(id, Role::Tool, "body");
                row.tool_layout = Some(ToolLayout {
                    chain: chain.map(str::to_owned),
                    ..Default::default()
                });
                t.rows.push_back(row);
            }
            let mut assistant = text("non-tool", Role::Assistant, "body");
            assistant.tool_layout = Some(ToolLayout { chain: Some("non-tool".into()), ..Default::default() });
            t.rows.push_back(assistant);
            for n in 0..1024 {
                t.open.insert(format!("stale-{n:04}"));
            }
            for row in &t.rows {
                for prefix in ["", "subject:", "output:", "chain:"] {
                    t.open.insert(format!("{prefix}{}", row.id));
                }
                t.open.insert(format!("chain:{}", tool_chain(row)));
            }
            for id in ["x", "archived-visible"] {
                t.details.insert(id.into(), ToolDetail {
                    subject: "same".into(), output: "same".into(), truncated: false,
                }.into());
            }
            let visible = t.rows.range(t.start..).filter(|row| matches!(row.role, Role::Tool));
            let owners: HashSet<_> = visible.clone().map(|row| row.id.as_str()).collect();
            let groups: HashSet<_> = visible.map(tool_chain).collect();
            let expected: HashSet<_> = t.open.iter().filter(|key| {
                owners.contains(disclosure_owner(key))
                    || key.strip_prefix("chain:").is_some_and(|id| groups.contains(id))
            }).cloned().collect();
            assert!(t.release_reading());
            assert_eq!(t.open, expected);
            assert!(t.open.contains("subject:subject:x"));
            assert!(!t.open.contains("output:尾"));
            assert!(t.open.contains("subject:output:尾"));
            assert!(!t.open.contains("chain:non-tool"));
            assert!(t.details.contains_key("x"));
            assert!(!t.details.contains_key("archived-visible"));
            assert_eq!(t.rows.len(), 8);
        }
    }


    #[test]
    fn returning_to_live_retains_sparse_tool_owners_and_chain_keys() {
        let mut visible = text("visible", Role::Tool, "result");
        visible.tool_layout = Some(ToolLayout {chain: Some("visible-group".into()), ..Default::default()});
        let mut thread = Thread {
            rows: [
                text("archive-only", Role::Tool, "old"),
                visible,
                text("non-tool", Role::User, "question"),
                text("chain:literal-id", Role::Tool, "result"),
            ].into(),
            open: ["subject:visible", "chain:visible-group", "chain:literal-id", "output:archive-only"]
                .into_iter().map(str::to_owned).collect(),
            start: 1,
            reading: true,
            ..Default::default()
        };
        assert!(thread.release_reading());
        assert_eq!(thread.open, ["subject:visible", "chain:visible-group", "chain:literal-id"]
            .into_iter().map(str::to_owned).collect());
        assert_eq!(thread.rows.len(), 3);
        assert_eq!(thread.retained_history_rows(), 0);
    }

    #[test]
    fn bounded_page_fingerprints_verify_raw_ids_even_with_colliding_hashes() {
        let raw = std::hash::RandomState::new();
        let mut rows = [
            text("first", Role::User, ""),
            text("second", Role::User, ""),
        ];
        let mut fingerprints = [0; 2];
        let slots = page_id_slots(&rows, &mut fingerprints, &raw).unwrap();
        for (row, &hash) in rows.iter().zip(&fingerprints) {
            assert_eq!(page_id_slot(&slots, &fingerprints, &rows, &row.id, hash), Ok(()));
        }
        assert_eq!(fingerprints[0], raw.hash_one("first"));
        assert_eq!(fingerprints[1], raw.hash_one("second"));

        let colliding = [7, 7];
        let mut slots = [0u8; 256];
        slots[7] = 1;
        // A full hash collision of distinct raw IDs must not reject the page.
        assert_eq!(page_id_slot(&slots, &colliding, &rows, "second", 7), Err(8));
        slots[8] = 2;
        assert_eq!(page_id_slot(&slots, &colliding, &rows, "second", 7), Ok(()));
        assert_eq!(page_id_slot(&slots, &colliding, &rows, "absent", 7), Err(9));

        rows[1].id = rows[0].id.clone();
        assert!(page_id_slots(&rows, &mut fingerprints, &raw).is_none());
    }

    #[test]
    fn long_history_rejects_duplicates_in_archive_and_live_tail() {
        let mut thread = Thread::default();
        thread.replace(page(1200));
        for start in (300..1200).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }
        let before = thread.rows.len();
        for duplicate in ["row-501", "row-1201"] {
            let mut candidate = ordinary_page(200);
            candidate.messages[0].id = duplicate.into();
            assert!(!thread.prepend(cursor(300), candidate));
            assert_eq!(thread.rows.len(), before);
            assert_eq!(thread.previous(), Some(cursor(300)));
        }
        assert!(thread.prepend(cursor(300), ordinary_page(200)));
        assert_eq!(thread.rows.len(), before + 100);

        // A sliding live window promotes some former live rows into history.
        thread.replace(page(1250));
        let mut duplicate = ordinary_page(100);
        duplicate.messages[0].id = "row-1201".into();
        assert!(!thread.prepend(cursor(200), duplicate));
        assert!(thread.prepend(cursor(200), ordinary_page(100)));
        assert!(thread.release_reading());
        assert_eq!(thread.rows.len(), 100);
        // The discarded archive must not block a fresh read.
        for start in (150..1250).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }
    }

    #[test]
    fn a_sliding_snapshot_keeps_exact_anchor_semantics_with_an_archive_index() {
        fn reading_thread() -> Thread {
            let mut thread = Thread::default();
            thread.replace(page(1000));
            for start in (200..1000).step_by(100).rev() {
                assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
            }
            assert!(thread.archived_ids.is_some());
            thread
        }

        let mut thread = reading_thread();
        thread.replace(page(1050));
        assert_eq!(thread.retained_history_rows(), 850);
        thread.replace(page(500));
        assert_eq!(thread.retained_history_rows(), 300);

        let mut thread = reading_thread();
        let index = thread.archived_ids.as_mut().unwrap();
        index.insert(index.hasher().hash_one("row-1200"));
        thread.replace(page(1200));
        assert_eq!(thread.retained_history_rows(), 0);
        assert_eq!(thread.rows.front().unwrap().id, "row-1200");
    }

    #[test]
    fn long_history_fingerprint_hits_still_require_an_exact_id() {
        let mut thread = Thread::default();
        thread.replace(page(1000));
        for start in (200..1000).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), ordinary_page(start)));
        }
        let index = thread
            .archived_ids
            .as_mut()
            .expect("built by the previous pages");
        // An artificial collision at the compact width is not a duplicate
        // row. Inject a positive whose upper bits differ from the new ID.
        let hash = index.hasher().hash_one("row-100");
        index.insert(hash ^ (1 << 63));
        assert!(index.contains(hash));
        assert!(thread.prepend(cursor(200), ordinary_page(100)));
        assert!(matches!(thread.archived_ids, Some(ArchiveIds::Full(_))));
        assert_eq!(thread.rows.front().unwrap().id, "row-100");
        assert!(thread.release_reading());
        assert!(thread.archived_ids.is_none());
    }

    #[test]
    fn archived_index_uses_full_keys_after_the_compact_cap() {
        let mut small = ArchiveIds::with_capacity(COMPACT_ARCHIVE_ROWS);
        let mut large = ArchiveIds::with_capacity(COMPACT_ARCHIVE_ROWS + 1);
        let hash = 9u64;
        small.insert(hash);
        large.insert(hash);
        assert!(small.contains(hash ^ (1 << 63)));
        assert!(!large.contains(hash ^ (1 << 63)));
        assert!(small.contains(hash));
        assert!(large.contains(hash));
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
        assert_eq!(s.display_rows(), [Row::Earlier, Row::tools(0..200)]);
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
            outside_context: false,
            child: None,
            tool_status: None,
            tool_span: None, tool_layout: None,
            turn: None,
        }
    }
    #[test]
    fn queue_label_is_separate_and_only_applies_to_server_rows() {
        let mut m = text("queued-1", Role::User, "В очереди · Черновик · hello");
        assert_eq!(queued_text(&m), Some(("В очереди", "Черновик · hello")));
        m.text = "Черновик · раз".into();
        assert_eq!(queued_text(&m), Some(("Черновик", "раз")));
        m.id = "row-1".into();
        assert_eq!(queued_text(&m), None);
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
    fn live_fragment_reuses_only_the_measured_first_row_at_the_same_cursor() {
        for case in 0..6 {
            let mut t = Thread::default();
            let mut state = page(50);
            let prefix = HistoryCursor { text_end: Some(32), ..cursor(51) };
            let source = "Ответ 🦀\n".repeat(4096);
            let mut answer = text("live-answer", Role::Assistant, &source);
            answer.prefix = Some(prefix);
            state.messages = vec![answer, text("newest", Role::Assistant, "old")];
            t.replace(state.clone());
            let older = text("live-answer", Role::Assistant, &"a".repeat(32));
            assert!(t.prepend(prefix, HistoryPage { messages: vec![older], older: None, clipped: false }));
            assert_eq!(t.start, 1);
            let archived_key = t.rows.front().unwrap().id.clone();
            assert_ne!(archived_key, "live-answer");

            // Keep new streaming text and the retained fragment separate.
            // A position change revokes the previously measured prefix.
            // Unmeasured updates and metadata-only edits use the original
            // narrower proof of the fragment itself.
            state.messages[1].text.push_str(" reply");
            match case {
                2 => state.messages[0].outside_context = true,
                3 => state.older = Some(cursor(49)),
                4 => state.messages[0].text.push('!'),
                5 => state.messages[0].prefix = Some(HistoryCursor { text_end: Some(33), ..prefix }),
                _ => {},
            }
            let expected = state.messages.clone();
            let changed = t.replace_and_measure(state, case != 1 && case != 4);
            let retained = usize::from(case < 4);
            assert_eq!(t.start, retained);
            assert_eq!(t.rows.back().unwrap().text, "old reply");
            assert!(t.rows.range(t.start..).eq(expected.iter()), "live rows changed in case {case}");
            if retained == 1 {
                assert_eq!(t.rows.front().unwrap().id, archived_key);
                assert_eq!(t.rows.front().unwrap().text, "a".repeat(32));
            }
            assert_eq!(changed.stable_rows, if case == 0 { 2 } else { retained });
        }
    }


    #[test]
    fn copying_a_turn_does_not_treat_empty_assistant_rows_as_paragraphs() {
        let mut s = Thread::default();
        let turn = |first, last| State {
            messages: vec![
                text("user", Role::User, "question"),
                text("first", Role::Assistant, first),
                text("tool", Role::Tool, "tool output"),
                text("placeholder", Role::Assistant, ""),
                text("last", Role::Assistant, last),
            ],
            ..Default::default()
        };
        s.replace(turn("", ""));
        assert_eq!(s.answer_with_coverage(4), (String::new(), false));
        s.replace(turn("first text", "last text"));
        assert_eq!(
            s.answer_with_coverage(4),
            ("first text\n\nlast text".into(), false),
        );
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
        assert_eq!(s.answer_with_coverage(1), (format!("{b}end"), true));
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
        assert_eq!(s.answer_with_coverage(3), (format!("{a}{b}end"), false));
        assert_eq!(s.previous(), None);
        assert!(!s.clipped);
        let mut edited = state();
        edited.messages[0].text = "new".into();
        s.replace(edited);
        assert_eq!(s.previous(), Some(first));
        assert_eq!(s.answer(0), "new");
    }
    #[test]
    fn queue_controls_belong_only_to_the_current_live_message() {
        let id = uuid::Uuid::from_u128(9);
        let mut thread = Thread::default();
        let mut state = State::default();
        state.messages.push(text(&format!("queued-{id}"), Role::User, "В очереди · Черновик · ✦"));
        thread.replace(state.clone());
        assert!(thread.queue_entry(0).is_none());
        let control = crate::wire::QueueControl { retained: false, editable: true };
        state.queue_controls.insert(id, control);
        thread.replace(state);
        assert_eq!(thread.queue_entry(0), Some((id, control, "Черновик · ✦")));
        use crate::wire::QueueOp::*;
        let text = "Черновик · ✦";
        let edit = Edit { bytes: text.len() };
        assert_eq!(thread.queue_command(id, edit), Some(text));
        assert_eq!(thread.queue_command(id, Edit { bytes: 1 }), None);
        assert_eq!(thread.queue_command(id, Resend), None);
        assert_eq!(thread.queue_command(id, Discard), Some(text));
        let control = thread.tail.queue_controls.get_mut(&id).unwrap();
        control.editable = false;
        control.retained = true;
        assert_eq!(thread.queue_command(id, edit), None);
        assert_eq!(thread.queue_command(id, Resend), Some(text));
        thread.tail.run_id = Some("new".into());
        assert_eq!(thread.queue_command(id, Resend), None);
        assert_eq!(thread.queue_command(uuid::Uuid::from_u128(10), Discard), None);
        thread.start = 1;
        assert!(thread.queue_entry(0).is_none());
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
    fn activity_ignores_archived_rows_on_both_sides_of_return_to_live() {
        let mut thread = Thread::default();
        let mut live = page(301);
        live.run_id = Some("running".into());
        live.messages = vec![
            text("stream", Role::Assistant, "partial"),
            text("queued-next", Role::User, "later"),
        ];
        live.messages[0].streaming = true;
        thread.replace(live);
        assert!(!thread.thinking());
        assert!(thread.prepend(cursor(301), ordinary_page(201)));
        assert!(!thread.thinking());
        assert!(thread.release_reading());
        assert!(!thread.thinking());
    }
    #[test]
    fn same_cursor_replacement_cannot_duplicate_a_retained_line() {
        let mut t = Thread::default();
        let mut state = page(301);
        t.replace(state.clone());
        let page = ordinary_page(201);
        let id = page.messages.last().unwrap().id.clone();
        assert!(t.prepend(cursor(301), page));
        state.messages[0].id = id.clone();
        t.replace(state);
        assert_eq!(t.rows.iter().filter(|m| m.id == id).count(), 1);
    }

    #[test]
    fn compact_chain_combines_context_coverage_across_the_archive_and_live_seam() {
        let mut t = Thread::default();
        let mut live = page(301);
        live.messages[0].tool_status = Some("failed".into());
        for row in &mut live.messages {
            row.outside_context = true;
        }
        t.replace(live.clone());
        let mut archive = ordinary_page(201);
        for row in &mut archive.messages {
            row.outside_context = true;
        }
        assert!(t.prepend(cursor(301), archive));
        let cache = ArchivedToolStatus::default();
        let whole = cache.status(&t, 0..t.rows.len());
        assert_eq!(whole.status, ToolStatus::Failed);
        assert!(whole.has_excluded() && whole.all_excluded());

        live.messages[3].outside_context = false;
        t.replace(live.clone());
        let mixed = cache.status(&t, 0..t.rows.len());
        assert_eq!(mixed.status, ToolStatus::Failed);
        assert!(mixed.has_excluded() && !mixed.all_excluded());
        assert!(t.release_reading());
        cache.retain_prefix(0);
        for row in &mut live.messages {
            row.outside_context = false;
        }
        t.replace(live);
        let none = cache.status(&t, 0..t.rows.len());
        assert_eq!(none.status, ToolStatus::Failed);
        assert!(!none.has_excluded() && !none.all_excluded());
        assert!(!ToolGroup::default().all_excluded());
    }

    #[test]
    fn archived_tool_status_survives_live_flicker_and_resets_with_prefix() {
        let mut thread = Thread::default();
        thread.replace(page(301));
        let mut older = ordinary_page(201);
        older.messages[2].tool_status = Some("pending".into());
        assert!(thread.prepend(cursor(301), older));
        assert!(thread.prepend(cursor(201), ordinary_page(101)));
        assert!(thread.prepend(cursor(101), ordinary_page(1)));

        let memo = ArchivedToolStatus::default();
        fn badge(thread: &Thread, memo: &ArchivedToolStatus) -> ToolStatus {
            let range = 0..thread.rows.len();
            let got = memo.status(thread, range.clone());
            assert_eq!(got, ToolGroup::collect(thread.rows.range(range)));
            got.status
        }
        assert_eq!(badge(&thread, &memo), ToolStatus::Running);
        let mut live = page(301);
        live.messages[3].tool_status = Some("failed".into());
        thread.replace(live);
        memo.retain_prefix(300);
        assert_eq!(badge(&thread, &memo), ToolStatus::Running); // archived pending call
        thread.replace(page(301));
        memo.retain_prefix(300);
        assert_eq!(badge(&thread, &memo), ToolStatus::Running);

        thread.replace(page(100));
        memo.retain_prefix(99);
        assert_eq!(badge(&thread, &memo), ToolStatus::Done);
        thread.release_reading();
        memo.retain_prefix(0);
        assert_eq!(badge(&thread, &memo), ToolStatus::Done);
    }

    #[test]
    fn archived_tool_status_reuses_only_a_contained_prefix_after_prepend() {
        let mut thread = Thread::default();
        thread.replace(page(301));
        let mut older = ordinary_page(201);
        older.messages[0].tool_status = Some("failed".into());
        assert!(thread.prepend(cursor(301), older));

        let memo = ArchivedToolStatus::default();
        assert_eq!(memo.status(&thread, 0..200).status, ToolStatus::Failed);
        let mut front = ordinary_page(101);
        front.messages[1].outside_context = true;
        assert!(thread.prepend(cursor(201), front));
        memo.shift_after_prepend(100, thread.retained_history_rows());
        assert_eq!(memo.0.get().map(|(a, b, _)| (a, b)), Some((100, 200)));

        let merged = memo.status(&thread, 0..300);
        assert_eq!(merged, ToolGroup::collect(thread.rows.range(..)));
        assert!(merged.has_excluded() && !merged.all_excluded());

        // A different range dropping the failing archived row must not
        // inherit the old digest even though its right boundary matches.
        let smaller = memo.status(&thread, 101..300);
        assert_eq!(smaller, ToolGroup::collect(thread.rows.range(101..300)));
        assert_eq!(smaller.status, ToolStatus::Done);
        assert!(!smaller.has_excluded());
        memo.retain_prefix(199);
        assert_eq!(memo.0.get(), None);
    }

    #[test]
    fn preview_groups_child_and_unbound_status_has_no_duplicate_body() {
        let mut t = Thread::default();
        t.replace(serde_json::from_str(include_str!("preview.json")).unwrap());
        let rows = t.display_rows();
        assert!(matches!(&rows[1], Row::Tools(r, _) if r == &(1..5)));
        assert!(t.rows[4].child.is_some());
        assert_eq!(ArchivedToolStatus::default().status(&t, 1..5).reasoning, 1);
        let mut card = text("child", Role::Tool, "explore · running");
        card.tool_status = Some("running".into());
        assert!(!inline_tool_body(&card));
        card.text = "old inline payload".into();
        assert!(inline_tool_body(&card));
    }

    #[test]
    fn editor_and_public_summaries_keep_the_same_chain_and_answer_boundary() {
        let mut t = Thread::default();
        let mut state: State = serde_json::from_str(include_str!("preview.json")).unwrap();
        let mut editor = text("editor", Role::Tool, "editor · completed");
        editor.tool_status = Some("completed".into());
        editor.tool_layout = state.messages[1].tool_layout.clone();
        state.messages.insert(3, editor);
        state.messages[2].streaming = true;
        t.replace(state);
        let rows = t.display_rows();
        assert!(matches!(&rows[..], [Row::Message(0), Row::Tools(r, _), Row::Message(6)] if r == &(1..6)));
        let summary = ArchivedToolStatus::default().status(&t, 1..6);
        assert_eq!(summary.reasoning, 1);
        assert_eq!(summary.status, ToolStatus::Done);
        let mut singles = Vec::new();
        t.for_each_display_row_from(0, false, false, None, |row| singles.push(row));
        assert_eq!(singles.len(), 7);
        assert!(matches!(&singles[2], Row::Tools(range, _) if range == &(2..3)));
        t.open.insert(t.rows[2].id.clone());
        t.retain_visible_tool_disclosures();
        assert!(t.open.contains(&t.rows[2].id));
    }

    fn linked_child(n: u128) -> Message {
        let mut card = text(&format!("row-{n}"), Role::Tool, "editor · completed");
        card.child = Some(crate::wire::ChildLink {
            id: Uuid::from_u128(n),
            watch: Uuid::from_u128(90),
            title: if n % 2 == 0 { "editor" } else { "explore" }.into(),
        });
        card
    }

    #[test]
    fn projected_summaries_keep_their_header_but_do_not_supply_call_status() {
        let mut thread = Thread::default();
        for id in ["summary-1", "summary-2"] {
            let mut row = text(id, Role::Reasoning, "step");
            row.tool_layout = Some(ToolLayout { chain: Some("clipped".into()), ..Default::default() });
            row.streaming = true;
            thread.rows.push_back(row);
        }
        let rows = thread.display_rows();
        let [Row::Tools(range, _)] = rows.as_slice() else { panic!("split projected chain") };
        assert_eq!(crate::transcript_actions::tool_header(&thread, range), Some("clipped"));
        let prefix = ToolGroup::collect(thread.rows.iter());
        let members = prefix.members(range.len());
        assert_eq!((members.calls(), members.summaries), (0, 2));
        assert_eq!(prefix.status, ToolStatus::Done);

        let child = linked_child(3);
        let combined = prefix.extend(std::iter::once(&child)).members(range.len() + 1);
        assert_eq!((combined.calls(), combined.summaries), (1, 2));
    }

    #[test]
    fn linked_children_without_layout_keep_one_disclosure_across_live_and_prepend() {
        let mut t = Thread::default();
        t.rows.extend((2..=11).map(linked_child));
        let mut old = t.display_rows();
        t.rows.push_front(linked_child(1));
        assert!(!t.prepend_projected_rows(&mut old, 1, true));
        assert_eq!(t.display_rows(), [Row::tools(0..11)]);
        let mut live = Vec::new();
        t.for_each_display_row_from(0, true, true, Some(9), |r| live.push(r));
        assert_eq!(live, [Row::tools(0..11), Row::Activity]);
        assert_eq!(crate::transcript_actions::tool_header(&t, &(0..11)), Some("row-1"));
        let mut singles = Vec::new();
        t.for_each_display_row_from(0, false, false, None, |r| singles.push(r));
        assert_eq!(singles, (0..11).map(|i| Row::tools(i..i+1)).collect::<Vec<_>>());
    }

    #[test]
    fn inferred_children_never_swallow_turns_unlinked_tools_or_explicit_groups() {
        let mut t = Thread::default();
        t.rows.extend((1..=11).map(linked_child));
        mark_footer(&mut t.rows[1], "boundary");
        t.rows[3].child.as_mut().unwrap().watch = Uuid::from_u128(999);
        t.rows[4].child = None;
        t.rows[5].tool_name = Some("editor".into());
        for i in 6..=7 {
            t.rows[i].tool_layout = Some(crate::wire::ToolLayout {
                chain: Some("explicit".into()), ..Default::default()
            });
        }
        t.rows[8].tool_layout = Some(Default::default());
        assert_eq!(t.display_rows(), [
            Row::tools(0..2), Row::tools(2..3), Row::tools(3..4), Row::tools(4..5),
            Row::tools(5..6), Row::tools(6..8), Row::tools(8..9), Row::tools(9..11),
        ]);
    }

    #[test]
    fn child_in_the_middle_uses_one_chain_and_desktop_status_priority() {
        let mut thread = Thread::default();
        let mut live = page(201);
        live.messages.truncate(3);
        live.messages[0].tool_status = Some("failed".into());
        let child = &mut live.messages[1];
        child.tool_name = None;
        child.child = Some(crate::wire::ChildLink {
            id: uuid::Uuid::from_u128(1), watch: uuid::Uuid::from_u128(2), title: "explore".into(),
        });
        child.tool_status = None;
        child.text = "explore · running".into();
        assert_eq!(ToolStatus::for_message(child), ToolStatus::Running);
        for (status, own, group) in [
            ("waiting_approval", ToolStatus::WaitingApproval, ToolStatus::WaitingApproval),
            ("running", ToolStatus::Running, ToolStatus::Running),
            ("interrupted", ToolStatus::Interrupted, ToolStatus::Failed),
            ("errored", ToolStatus::Failed, ToolStatus::Failed),
            ("completed", ToolStatus::Done, ToolStatus::Failed),
        ] {
            live.messages[1].tool_status = Some(status.into());
            thread.replace(live.clone());
            assert_eq!(ToolStatus::for_message(&thread.rows[1]), own);
            let rows = thread.display_rows();
            let [Row::Earlier, Row::Tools(range, _)] = rows.as_slice() else { panic!("split chain") };
            assert_eq!(*range, 0..3);
            assert_eq!(ToolGroup::collect(thread.rows.iter()).status, group);
        }
    }

    #[test]
    fn running_tool_group_still_finds_the_last_missing_context_flag() {
        for excluded in [false, true] {
            let mut rows = (0..200).map(|i| {
                let mut row = text(&format!("tool-{i}"), Role::Tool, "");
                row.tool_status = Some(if i == 1 { "approved" } else { "completed" }.into());
                row.outside_context = excluded;
                row
            }).collect::<VecDeque<_>>();
            let same = ToolGroup::collect(rows.iter());
            assert_eq!(same.status, ToolStatus::Running);
            assert_eq!(same.has_excluded(), excluded);
            assert_eq!(same.all_excluded(), excluded);
            rows.back_mut().unwrap().outside_context = !excluded;
            let mixed = ToolGroup::collect(rows.iter());
            assert_eq!(mixed.status, ToolStatus::Running);
            assert!(mixed.has_excluded());
            assert!(!mixed.all_excluded());

            // The archived part's running status and coverage carry over through
            // a later append, even when the appended rows all ran.
            let prior = ToolGroup::collect(rows.range(..199));
            assert_eq!(prior.extend(rows.range(199..)), mixed);
        }
    }

    #[test]
    fn compact_tool_group_memoizes_priority_only_after_observation() {
        let mut thread = Thread::default();
        let mut state = page(100);
        state.messages[0].streaming = true;
        state.messages[99].tool_status = Some("denied".into());
        thread.replace(state);

        let rows = thread.display_rows();
        let [Row::Earlier, Row::Tools(range, status)] = rows.as_slice() else {
            panic!("expected one compact group");
        };
        assert_eq!(status.get(), None);
        assert_eq!(
            status.get_or_init(|| ToolGroup::collect(thread.rows.range(range.clone()))).status,
            ToolStatus::Running
        );
        assert_eq!(status.get().map(|group| group.status), Some(ToolStatus::Running));

        let mut next = page(100);
        next.messages[50].tool_status = Some("pending".into());
        thread.replace(next);
        let rows = thread.display_rows();
        let [Row::Earlier, Row::Tools(range, status)] = rows.as_slice() else {
            panic!("expected one replacement compact group");
        };
        assert_eq!(status.get(), None);
        assert_eq!(
            status.get_or_init(|| ToolGroup::collect(thread.rows.range(range.clone()))).status,
            ToolStatus::Running
        );
    }

    #[test]
    fn prepended_anchor_handles_activity_and_a_regrouped_tool_head() {
        let mut thread = Thread::default();
        let mut tail = page(101);
        tail.run_id = Some("run".into());
        tail.messages[1] = text("queued-test", Role::User, "queued");
        thread.replace(tail);
        let anchor = thread.rows[0].id.clone();
        assert!(thread.prepend(cursor(101), ordinary_page(1)));
        let items = thread.display_rows();
        assert!(items.iter().any(|row| matches!(row, Row::Earlier)));
        assert!(items.iter().any(|row| matches!(row, Row::Activity)));
        assert_eq!(thread.find_projected_row(&items, 100, &anchor), thread.find_row(&items, &anchor));
        assert_eq!(thread.find_projected_row(&items, 101, "queued-test"), thread.find_row(&items, "queued-test"));
        assert_eq!(thread.find_projected_row(&items, 99, &anchor), None);
        for (raw, message) in thread.rows.iter().enumerate() {
            assert_eq!(thread.find_projected_row(&items, raw, &message.id), thread.find_row(&items, &message.id));
        }
    }

    fn saved_run(start: usize, calls: usize, summaries: usize) -> Vec<Message> {
        (0..calls + summaries).map(|i| {
            let role = if i % 2 == 1 && i / 2 < summaries { Role::Reasoning } else { Role::Tool };
            let mut row = text(&format!("saved-{}", start + i), role, "step");
            row.tool_layout = Some(ToolLayout {
                chain: Some(format!("saved-{start}")), ..Default::default()
            });
            row
        }).collect()
    }

    #[test]
    fn archived_completed_tool_digest_reuses_prepended_pages_and_invalidates() {
        let mut thread = Thread::default();
        let mut tail = page(300);
        tail.messages = vec![text("row-1", Role::Assistant, "done")];
        thread.replace(tail);
        let memo = ArchivedToolStatus::default();
        for (start, end) in [(200, 300), (100, 200), (0, 100)] {
            let mut messages = saved_run(start, 75, 25);
            messages[0].tool_status = Some(if start == 100 { "failed" } else { "done" }.into());
            messages[1].outside_context = start == 0;
            assert!(thread.prepend(cursor(end), HistoryPage {
                messages, older: (start != 0).then(|| cursor(start)), clipped: false,
            }));
            memo.shift_after_prepend(100, thread.retained_history_rows());
            let range = 0..300 - start;
            assert_eq!(memo.status(&thread, range.clone()),
                ToolGroup::collect(thread.rows.range(range)));
        }
        assert_eq!(thread.display_rows(), [Row::tools(0..300), Row::Message(300)]);
        // A smaller subset must not reuse the larger aggregate.
        let range = 101..229;
        assert_eq!(memo.status(&thread, range.clone()),
            ToolGroup::collect(thread.rows.range(range)));
        memo.retain_prefix(100);
        assert!(memo.1.get().is_none());
        memo.retain_prefix(0);
        assert!(memo.0.get().is_none());
    }

    #[test]
    fn archived_chain_split_between_pages_keeps_one_open_header_and_all_counts() {
        let mut thread = Thread::default();
        let mut tail = page(136);
        tail.messages = vec![text("row-1", Role::Assistant, "done")];
        thread.replace(tail);
        let newer = saved_run(72, 32, 32);
        assert!(thread.prepend(cursor(136), HistoryPage {
            messages: newer.clone(), older: Some(cursor(72)), clipped: false,
        }));
        let mut items = thread.display_rows();
        thread.open.insert("chain:saved-72".into());
        let mut older = saved_run(0, 38, 34);
        older[0].outside_context = true;
        assert!(thread.prepend(cursor(72), HistoryPage { messages: older, older: None, clipped: false }));
        assert!(!thread.prepend_projected_rows(&mut items, 72, true));
        assert_eq!(thread.display_rows(), [Row::tools(0..136), Row::Message(136)]);
        let key = crate::transcript_actions::tool_header(&thread, &(0..136)).unwrap();
        assert_eq!(key, "saved-72");
        assert!(thread.open.contains(&format!("chain:{key}")));
        assert!(thread.rows.range(72..136).eq(&newer));
        let group = ArchivedToolStatus::default().status(&thread, 0..136);
        assert_eq!((136 - group.reasoning, group.reasoning), (70, 66));
        assert!(group.has_excluded() && !group.all_excluded());
        let mut singles = vec![];
        thread.for_each_display_row_from(0, false, false, None, |row| singles.push(row));
        assert_eq!(singles.len(), 137);
        assert!(thread.release_reading());
        assert_eq!(thread.display_rows(), [Row::Earlier, Row::Message(0)]);
    }

    #[test]
    fn archived_pages_extend_a_live_singleton_without_changing_its_detail_handle() {
        let mut thread = Thread::default();
        let mut state = page(6);
        state.messages.truncate(1);
        state.messages[0].tool_layout = Some(ToolLayout { watch: Some(cursor(6).watch), ..Default::default() });
        thread.replace(state.clone());
        for at in [6, 3] {
            let mut incoming = saved_run(at - 3, 2, 1);
            incoming[0].tool_layout.as_mut().unwrap().watch = Some(cursor(6).watch);
            assert!(thread.prepend(cursor(at), HistoryPage {
                messages: incoming, older: (at == 6).then(|| cursor(3)), clipped: false,
            }));
        }
        assert_eq!(thread.display_rows(), [Row::tools(0..7)]);
        assert!(thread.rows.range(0..6).all(|m| m.tool_layout.as_ref().unwrap().watch.is_none()));
        assert!(thread.rows.back() == state.messages.first());
        thread.replace(state.clone());
        assert_eq!(thread.display_rows(), [Row::tools(0..7)]);
        assert_eq!(thread.find_live_tool_row(&thread.display_rows(), "row-6"), Some(0));
        let mut other = state;
        other.older.as_mut().unwrap().epoch = Uuid::from_u128(999);
        thread.replace(other);
        assert_eq!(thread.retained_history_rows(), 0);
    }

    #[test]
    fn archive_stitch_requires_contiguous_desktop_tool_rows_without_a_footer() {
        for case in 0..6 {
            let mut before = saved_run(0, 2, 1);
            let mut next = saved_run(3, 2, 1).remove(0);
            match case {
                0 => mark_footer(&mut before[2], "done"),
                1 => next.role = Role::Assistant,
                2 => before[2].role = Role::User,
                3 => next.id = "saved-4".into(),
                4 => next.tool_layout.as_mut().unwrap().chain = Some("other".into()),
                _ => before[2].id = "row-2".into(),
            }
            let expected = before.clone();
            stitch_archive_chain(&mut before, 3, &next);
            assert!(before == expected, "case {case}");
        }
        let mut before = saved_run(0, 3, 0);
        mark_footer(&mut before[0], "earlier");
        stitch_archive_chain(&mut before, 3, &saved_run(3, 2, 0)[0]);
        assert_eq!(tool_chain(&before[0]), "saved-0");
        assert_eq!(tool_chain(&before[1]), "saved-3");
    }

    #[test]
    fn prepend_keeps_projected_groups_or_falls_back_at_a_changed_seam() {
        let mut thread = Thread::default();
        thread.replace(page(201));
        let mut items = thread.display_rows();
        assert!(thread.prepend(cursor(201), ordinary_page(101)));
        assert!(!thread.prepend_projected_rows(&mut items, 100, true));
        items = thread.display_rows();
        let mut before = ordinary_page(1);
        for row in &mut before.messages {
            row.role = Role::Assistant;
            row.tool_layout = None;
        }
        assert!(thread.prepend(cursor(101), before));
        assert!(thread.prepend_projected_rows(&mut items, 100, true));
        assert_eq!(items, thread.display_rows());
    }

    #[test]
    fn prepending_during_thinking_keeps_the_activity_position_in_the_old_suffix() {
        for queued in [None, Some(0), Some(77)] {
            let mut thread = Thread::default();
            let mut live = page(201);
            live.run_id = Some("run".into());
            for (i, row) in live.messages.iter_mut().enumerate() {
                *row = if Some(i) == queued {
                    text("queued-live", Role::User, "queued")
                } else {
                    text(&format!("live-{i}"), Role::Assistant, "old reply")
                };
            }
            thread.replace(live);
            assert!(thread.thinking());
            let mut items = thread.display_rows();
            let mut earlier = ordinary_page(101);
            earlier.messages.last_mut().unwrap().role = Role::User;
            assert!(thread.prepend(cursor(201), earlier));
            assert!(thread.prepend_projected_rows(&mut items, 100, true));
            assert_eq!(items, thread.display_rows());

            let mut queued_page = ordinary_page(1);
            queued_page.messages[3] = text("queued-older", Role::User, "queued in older view");
            assert!(thread.prepend(cursor(101), queued_page));
            assert!(!thread.prepend_projected_rows(&mut items, 100, true));
            let fresh = thread.display_rows();
            let activity = fresh.iter().position(|row| matches!(row, Row::Activity)).unwrap();
            let first_queued = fresh[activity + 1].first_raw().unwrap();
            assert_eq!(thread.rows[first_queued].id, "queued-older");
        }
    }

    #[test]
    fn activity_projection_keeps_visible_queue_order_after_prepend_and_release() {
        let mut thread = Thread::default();
        let mut live = page(201);
        live.run_id = Some("run".into());
        live.messages[4] = text("queued-live", Role::User, "tail");
        thread.replace(live);
        let mut older = ordinary_page(101);
        older.messages[6].id = "queued-inside-tool-group".into();
        older.messages[37] = text("queued-visible", Role::User, "archive");
        assert!(thread.prepend(cursor(201), older));
        assert_eq!(thread.first_archived_queue, Some(6));
        assert!(thread.thinking());

        let before = |thread: &Thread, at, compact| {
            let mut rows = Vec::new();
            thread.for_each_display_row_from(at, true, compact, None, |row| rows.push(row));
            let activity = rows.iter().position(|r| matches!(r, Row::Activity)).unwrap();
            rows.get(activity + 1).and_then(Row::first_raw)
        };
        assert_eq!(before(&thread, 0, false), Some(6));
        assert_eq!(before(&thread, 0, true), Some(37));
        assert_eq!(before(&thread, 38, true), Some(104));
        assert!(thread.release_reading());
        assert_eq!(thread.first_archived_queue, None);
        assert_eq!(before(&thread, 0, true), Some(4));
    }

    #[test]
    fn matched_live_rows_do_not_hide_a_new_archive_overlap() {
        let mut thread = Thread::default();
        thread.replace(page(201));
        assert!(thread.prepend(cursor(201), ordinary_page(101)));
        let mut short = page(201);
        short.messages.truncate(99);
        assert_eq!(thread.replace_and_measure(short, true).stable_rows, 199);
        assert_eq!(thread.retained_history_rows(), 100);

        let mut overlapping = page(201);
        overlapping.messages[99].id = "row-150".to_owned();
        assert_eq!(thread.replace_and_measure(overlapping, true).stable_rows, 0);
        assert_eq!(thread.retained_history_rows(), 0);
        assert_eq!(thread.rows.len(), 100);
    }

    #[test]
    fn a_tool_group_crossing_the_live_boundary_keeps_its_display_index() {
        let mut thread = Thread::default();
        thread.replace(page(100));
        assert!(thread.prepend(cursor(100), ordinary_page(0)));
        let rows = thread.display_rows();
        assert_eq!(rows, [Row::tools(0..200)]);
        assert_eq!(thread.find_live_tool_row(&rows, "row-25"), None);
        assert_eq!(thread.find_live_tool_row(&rows, "row-130"), Some(0));
        // An ordinary reading anchor may still refer to an archived member.
        assert_eq!(thread.find_row(&rows, "row-25"), Some(0));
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
        assert_eq!(s.display_rows(), [Row::tools(0..200)]);
    }
    fn effort_catalog() -> Vec<Setting> {
        vec![Setting {
            id: "reasoning_effort".into(),
            name: "Effort".into(),
            value: "low".into(),
            options: ["low", "high"]
                .map(|value| SettingChoice {
                    group: Some("Reasoning".into()),
                    name: value.into(),
                    value: value.into(),
                    description: Some("A model setting".into()),
                })
                .into(),
        }]
    }

    #[test]
    fn equal_options_refresh_preserves_drag_revision_and_deferred_choice() {
        let mut thread = Thread::default();
        thread.options(effort_catalog());
        let drag_revision = thread.options_revision();
        assert_ne!(drag_revision, 0);
        let original = thread.settings[0].options.as_ptr();
        assert!(thread.choose_at("reasoning_effort", 1, false));

        let mut refreshed = effort_catalog();
        refreshed.push(Setting {
            id: "unrelated".into(),
            ..effort_catalog().pop().unwrap()
        });
        thread.options(refreshed);
        assert_eq!(thread.options_revision(), drag_revision);
        assert_eq!(thread.settings[0].options.as_ptr(), original);
        assert_eq!(
            thread.deferred,
            Some(("reasoning_effort".into(), "high".into()))
        );
    }

    #[test]
    fn changed_option_semantics_retire_the_old_drag_revision() {
        type Change = fn(&mut Setting);
        let changes: [Change; 8] = [
            |field| field.id = "model".into(),
            |field| field.name.push('!'),
            |field| field.value = "high".into(),
            |field| field.options.reverse(),
            |field| field.options[1].name.push('!'),
            |field| field.options[1].value.push('!'),
            |field| field.options[1].group = None,
            |field| field.options[1].description = None,
        ];
        for change in changes {
            let mut thread = Thread::default();
            thread.options(effort_catalog());
            let original = thread.options_revision();
            let mut updated = effort_catalog();
            change(&mut updated[0]);
            thread.options(updated);
            assert_ne!(thread.options_revision(), original);
        }

        let mut thread = Thread::default();
        thread.options(effort_catalog());
        assert!(thread.choose_at("reasoning_effort", 1, false));
        let mut without_high = effort_catalog();
        without_high[0].options.pop();
        thread.options(without_high);
        assert!(thread.deferred.is_none());
    }

    #[test]
    fn badge_caption_uses_the_current_catalog_and_choice() {
        let mut model = effort_catalog().pop().unwrap();
        model.id = "model".into();
        model.options[0].name = "Alpha".into();
        model.options[1].name = "Beta".into();
        let mut thread = Thread::default();
        thread.options(vec![model.clone()]);
        assert_eq!(thread.caption().as_ref(), "Alpha");
        assert_eq!(thread.caption_cache.borrow().choices, [Some(0), None]);

        // The demo edits the applied value without replacing the catalog.
        assert!(thread.choose_at("model", 1, true));
        assert_eq!(thread.caption().as_ref(), "Beta");
        assert!(thread.choose_at("model", 0, false));
        assert_eq!(thread.caption().as_ref(), "→ Alpha");
        assert!(thread.choose_at("model", 1, false));
        assert_eq!(thread.caption().as_ref(), "Beta");

        // An earlier occurrence of an opaque value remains authoritative.
        model.value = "high".into();
        model.options[0].value = "high".into();
        model.options[0].name = "New first match".into();
        thread.options(vec![model]);
        assert_eq!(thread.caption().as_ref(), "New first match");
    }

    #[test]
    fn menu_caption_hint_uses_the_current_model_and_first_duplicate() {
        let mut model = effort_catalog().pop().unwrap();
        model.id = "model".into();
        model.options = (0..160).map(|i| SettingChoice {
            name: format!("Model {i}"),
            value: format!("m-{i}"),
            group: None,
            description: None,
        }).collect();
        model.value = "m-159".into();
        let mut thread = Thread::default();
        thread.options(vec![model.clone()]);
        assert_eq!(thread.caption().as_ref(), "Model 159");
        assert_eq!(thread.model_menu_label(&thread.settings[0]), Some("Model 159"));

        assert!(thread.choose_at("model", 1, false));
        assert_eq!(thread.model_menu_label(&thread.settings[0]), Some("Model 1"));

        model.value = "omitted".into();
        thread.options(vec![model.clone()]);
        thread.deferred = None;
        let _ = thread.caption();
        assert_eq!(thread.model_menu_label(&thread.settings[0]), None);

        model.value = "m-159".into();
        model.options[0].value = "m-159".into();
        model.options[0].name = "First match".into();
        thread.options(vec![model]);
        assert_eq!(thread.model_menu_label(&thread.settings[0]), Some("First match"));
        assert_eq!(thread.caption().as_ref(), "First match");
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
        assert!(s.choose_at("model", 1, false));
        assert_eq!(s.selected(&s.settings[0]), "home-a");
        assert_eq!(s.caption().as_ref(), "→ a");
        assert!(s.choose_at("model", 0, false));
        assert!(s.deferred.is_none());
        assert!(!s.choose_at("model", 2, false));
        assert!(s.deferred.is_none());
    }
    #[test]
    fn an_empty_live_suffix_does_not_build_the_archive_index() {
        let mut thread = Thread::default();
        thread.rows.extend((0..700).map(|i| text(&format!("archived-{i}"), Role::Assistant, "reply")));
        thread.start = thread.rows.len();
        thread.rows.push_back(text("live-old", Role::Assistant, "tail"));

        assert!(thread.archive_accepts_suffix(&[], 0));
        assert!(thread.archived_ids.is_none());
        assert_eq!(thread.rows.len(), 701);

        let overlapping = [text("archived-699", Role::Assistant, "replaced live tail")];
        assert!(!thread.archive_accepts_suffix(&overlapping, 0));
        assert!(thread.archived_ids.is_some());
    }

    #[test]
    fn returning_to_live_after_an_empty_page_keeps_the_existing_tail() {
        let mut thread = Thread::default();
        thread.replace(page(100));
        let before = thread.rows.front().unwrap() as *const Message;
        assert!(thread.prepend(
            cursor(100),
            HistoryPage {
                messages: vec![],
                older: None,
                clipped: false,
            },
        ));
        assert!(thread.release_reading());
        assert_eq!(thread.previous(), Some(cursor(100)));
        assert_eq!(thread.rows.len(), 100);
        assert_eq!(thread.rows.front().unwrap() as *const Message, before);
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
        thread.details.insert("row-1".into(), ToolDetail::default().into());
        assert!(thread.release_reading());
        assert!(!thread.release_reading());
        assert_eq!(thread.previous(), Some(cursor(501)));
        assert_eq!(thread.rows.len(), 100);
        assert_eq!(thread.rows.capacity(), 100);
        assert_eq!(thread.rows[0].id, "row-501");
        assert!(thread.details.is_empty());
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


#[cfg(test)]
mod sparse_clipboard_tests {
    use super::*;

    fn row(id: String, role: &str, text: &str) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": id, "role": role, "text": text, "streaming": false
        })).unwrap()
    }

    #[test]
    fn terminal_tool_labels_keep_the_reported_name() {
        let mut tool = row("call".into(), "tool", "shell · completed");
        assert_eq!(tool_label(&tool), "shell");
        for name in ["exec_command", "shell", "write_stdin"] {
            tool.tool_name = Some(name.into());
            assert_eq!(tool_label(&tool), name);
        }
    }

    #[test]
    fn tool_only_block_has_no_copy_action_or_duplicate_status() {
        let mut thread = Thread::default();
        thread.rows.push_back(row("last".into(), "assistant", "earlier"));
        thread.rows.push_back(row("ask".into(), "user", "question"));
        thread.rows.push_back(row("placeholder".into(), "assistant", "  "));
        let mut tool = row("call".into(), "tool", "shell · completed");
        tool.tool_name = Some("shell".into());
        tool.tool_status = Some("completed".into());
        assert!(!super::inline_tool_body(&tool));
        tool.text.push_str("\nactual output");
        assert!(super::inline_tool_body(&tool));
        thread.rows.push_back(tool);
        assert!(!thread.has_answer(3));
        thread.rows[2].text = "done".into();
        assert!(thread.has_answer(3));
    }

    #[test]
    fn inline_tool_output_requires_more_than_the_exact_status_label() {
        let mut tool = row("call".into(), "tool", "shell · completed");
        tool.tool_name = Some("shell".into());
        tool.tool_status = Some("completed".into());
        assert!(!super::inline_tool_body(&tool));

        tool.text = "x".repeat(64 * 1024);
        tool.text.push_str(" · completed");
        assert!(super::inline_tool_body(&tool));

        tool.tool_name = Some("shell · nested".into());
        tool.text = "shell · nested · completed".into();
        assert!(super::inline_tool_body(&tool));

        tool.tool_name = Some("shell".into());
        tool.tool_status = Some("nested · completed".into());
        assert!(!super::inline_tool_body(&tool));
    }

    #[test]
    fn sparse_tool_heavy_turn_preserves_fragments_and_excludes_prior_answers() {
        let mut thread = Thread::default();
        thread.rows.push_back(row("older".into(), "assistant", "wrong"));
        thread.rows.push_back(row("ask".into(), "user", "question"));
        thread.rows.push_back(row(history::fragment_id("first", 4), "assistant", "Зд"));
        for i in 0..50_000 {
            thread.rows.push_back(row(format!("tool-{i}"), "tool", ""));
        }
        thread.rows.push_back(row("first".into(), "assistant", "равствуй"));
        thread.rows.push_back(row("second".into(), "assistant", "🌎"));
        thread.rows.push_back(row("footer".into(), "system", ""));
        let end = thread.rows.len() - 1;
        assert_eq!(thread.answer_with_coverage(end), ("Здравствуй\n\n🌎".into(), false));
    }

    #[test]
    fn clipboard_joins_older_fragment_runs_and_ignores_intervening_tools() {
        // Both the bounded plan and its overflow fallback must retain the
        // same user boundary and separators between distinct responses.
        for groups in [19, 27] {
            let mut thread = Thread::default();
            thread.rows.push_back(row("prior".into(), "assistant", "NOT IN THIS ANSWER"));
            thread.rows.push_back(row("ask".into(), "user", "Start here."));
            let mut expected = Vec::new();
            for group in 0..groups {
                let id = format!("response-{group}");
                thread.rows.push_back(row(history::fragment_id(&id, 4), "assistant", "часть "));
                thread.rows.push_back(row(id, "assistant", "🌎"));
                for tool in 0..23 {
                    thread.rows.push_back(row(format!("tool-{group}-{tool}"), "tool", "NOT COPYABLE"));
                }
                expected.push("часть 🌎");
            }
            assert_eq!(
                thread.answer_with_coverage(thread.rows.len() - 1),
                (expected.join("\n\n"), false),
            );
        }
    }

    #[test]
    fn dense_turn_still_copies_all_entries_and_marks_a_clipped_prefix() {
        let mut thread = Thread::default();
        thread.clipped = true;
        for i in 0..12 {
            thread.rows.push_back(row(format!("part-{i}"), "assistant", "🙂"));
        }
        thread.rows.push_back(row("footer".into(), "system", ""));
        let end = thread.rows.len() - 1;
        assert_eq!(thread.answer_with_coverage(end), (vec!["🙂"; 12].join("\n\n"), true));
    }
}

#[cfg(test)]
#[test]
fn restoring_wide_projected_suffix_keeps_exact_anchor_order_across_the_ring() {
    let mut thread = Thread::default();
    thread.tail.run_id = Some("run".into());
    thread.clipped = true;
    thread.rows = VecDeque::with_capacity(8400);
    let message = |raw: usize| Message {
        id: match raw {
            17 | 6322 => "duplicate-model-row".into(),
            2200 => "@earlier".into(),
            6330 => "@activity".into(),
            8340 => "queued-final".into(),
            _ => format!("turn-{raw:06}-common-ending"),
        },
        role: if raw % 13 < 3 { Role::Tool } else { Role::Assistant },
        text: "sample".into(),
        streaming: false,
        outside_context: false,
        prefix: None,
        child: None,
        timestamp_ms: None,
        tool_name: None,
        tool_status: None,
        tool_span: None, tool_layout: (raw % 13 < 3).then(|| ToolLayout {
            chain: Some(format!("tools-{}", raw / 13)),
            ..Default::default()
        }),
        turn: None,
    };
    for _ in 4200..8400 {
        thread.rows.push_back(message(0));
    }
    for raw in 0..4200 {
        thread.rows.push_back(message(raw));
    }
    for raw in 4200..8400 {
        thread.rows.pop_front();
        thread.rows.push_back(message(raw));
    }
    assert_eq!(thread.rows.as_slices().0.len(), 4200);
    assert_eq!(thread.rows.as_slices().1.len(), 4200);

    for compact in [false, true] {
        let mut all = Vec::new();
        thread.for_each_display_row_from(0, true, compact, None, |row| all.push(row));
        assert!(all.iter().any(|row| matches!(row, Row::Activity)));
        for count in [all.len(), all.len() - 19, 4103, 4096, 4095, 31, 1, 0] {
            let items = &all[all.len() - count..];
            for key in [0, 2, 17, 2199, 2200, 4199, 4200, 4201, 4202, 6322, 6330, 6340, 8340, 8399]
                .into_iter().map(|raw| thread.rows[raw].id.as_str())
                .chain(["absent-with-common-ending", "absent", "@earlier", "@activity", ""])
            {
                let expected = items.iter().position(|row| match row {
                    Row::Tools(range, _) => thread.rows.range(range.clone()).any(|row| row.id == key),
                    _ => row.key(&thread) == key,
                });
                assert_eq!(thread.find_row(items, key), expected, "{key}, {count}, {compact}");
            }
        }
    }
}

#[cfg(test)]
#[test]
fn moved_history_cursor_retires_only_the_unusable_display_prefix() {
    let cursor = |epoch: u128, before| HistoryCursor {
        watch: uuid::Uuid::from_u128(123),
        epoch: uuid::Uuid::from_u128(epoch),
        before,
        text_end: None,
    };
    let message = |id: &str, role, text: &str| Message {
        id: id.into(), role, text: text.into(), streaming: false, outside_context: false,
        prefix: None, child: None, timestamp_ms: None, tool_name: None, tool_status: None,
        tool_span: None, tool_layout: None, turn: None,
    };
    let mut state = State {
        chat: "same-chat".into(),
        older: Some(cursor(4, 100)),
        messages: vec![message("live", Role::Assistant, &"visible 🧪".repeat(10_000))],
        ..Default::default()
    };
    let mut thread = Thread::default();
    thread.replace(state.clone());
    assert!(thread.prepend(cursor(4, 100), HistoryPage {
        messages: vec![message("older", Role::Assistant, "retained previous answer")],
        older: Some(cursor(4, 99)), clipped: false,
    }));
    state.older = Some(cursor(4, 101));
    let shifted = thread.replace(state.clone());
    assert_eq!(shifted.stable_rows, 1);
    assert_eq!(thread.rows[0].id, "older");
    assert_eq!(thread.previous(), Some(cursor(4, 99)));
    assert_eq!(thread.replace(state.clone()).stable_rows, 2);
    state.older = Some(cursor(5, 101));
    assert_eq!(thread.replace(state.clone()).stable_rows, 0);
    assert_eq!(thread.retained_history_rows(), 0);
    assert_eq!(thread.previous(), state.older);
    assert!(thread.rows.iter().eq(&state.messages));

    let mut tool = message("tool", Role::Tool, "Build");
    let watch = uuid::Uuid::from_u128(700);
    tool.tool_layout = Some(ToolLayout { watch: Some(watch), ..Default::default() });
    state.messages.insert(0, tool);
    thread.replace(state.clone());
    thread.open.insert("tool".into());
    thread.queue_tool_detail(watch, "tool");
    assert!(thread.next_tool_detail().is_some());
    assert!(thread.finish_tool_detail(watch, "tool", Some(ToolDetail {
        subject: "Build".into(), output: "passed".into(), truncated: false,
    })));
    state.older = Some(cursor(5, 102));
    assert_eq!(thread.replace(state.clone()).stable_rows, 0);
    assert!(thread.tool_detail("tool").is_some());
    assert!(thread.next_tool_detail().is_none());
    state.older = Some(cursor(6, 102));
    assert_eq!(thread.replace(state).stable_rows, 0);
    assert!(thread.tool_detail("tool").is_none());
    assert_eq!(thread.next_tool_detail(), Some((watch, "tool".into())));
}


#[cfg(test)]
mod wide_settings_header_tests {
    use super::*;

    fn field(id: &str, n: usize) -> Setting {
        Setting {
            id: id.into(), name: id.into(), value: "current".into(),
            options: (0..n).map(|i| SettingChoice {
                group: (i % 2 == 0).then(|| "provider".into()),
                value: if i == 0 { "current".into() } else { format!("choice-{i}") },
                name: format!("option {i}"),
                description: (i % 3 == 0).then(|| format!("details {i}")),
            }).collect(),
        }
    }

    #[test]
    fn wide_model_catalog_still_uses_exact_reasoning_and_choice_equality() {
        let expected = |a: &[Setting], b: &[Setting]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| {
                a.id == b.id && a.name == b.name && a.value == b.value
                    && a.options.len() == b.options.len()
                    && a.options.iter().zip(&b.options).all(|(a, b)| {
                        a.group == b.group && a.value == b.value
                            && a.name == b.name && a.description == b.description
                    })
            })
        };
        for n in [1, 4, 127, 128, 129, 4100] {
            let old = vec![field("model", n), field("reasoning_effort", 6)];
            assert!(same_settings(&old, &old.clone()));
            for i in [0, 1] {
                for mutate in [
                    |f: &mut Setting| f.id.push('!'),
                    |f: &mut Setting| f.name.push('!'),
                    |f: &mut Setting| f.value.push('!'),
                    |f: &mut Setting| { f.options.pop(); },
                    |f: &mut Setting| f.options.push(field("extra", 1).options.remove(0)),
                    |f: &mut Setting| f.options.last_mut().unwrap().group = Some("new".into()),
                    |f: &mut Setting| f.options.last_mut().unwrap().description = Some("edited".into()),
                    |f: &mut Setting| f.options.last_mut().unwrap().value.push('!'),
                    |f: &mut Setting| f.options.last_mut().unwrap().name.push('!'),
                ] {
                    let mut next = old.clone();
                    mutate(&mut next[i]);
                    assert_eq!(same_settings(&old, &next), expected(&old, &next));
                }
            }
            let mut reordered = old.clone();
            reordered.swap(0, 1);
            assert!(!same_settings(&old, &reordered));
            assert!(!same_settings(&old, &old[..1]));

            let mut thread = Thread::default();
            thread.options(old.clone());
            let revision = thread.options_revision();
            thread.options(old.clone());
            assert_eq!(thread.options_revision(), revision);

            let mut next = old.clone();
            next[1].value = "choice-2".into();
            thread.deferred = Some(("reasoning_effort".into(), "choice-2".into()));
            thread.options(next.clone());
            assert_eq!(thread.options_revision(), revision.wrapping_add(1));
            assert!(thread.deferred.is_none());
            assert!(same_settings(&thread.settings, &next));
        }
    }
}
