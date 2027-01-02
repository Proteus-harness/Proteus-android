//! Presentation-owned catalog strings. Prepare them once when the catalog
//! changes, then share IDs, text and accessible names with the painted rows.
use crate::catalog::{SessionGroup, SessionSearch};
use crate::wire::{Chat, State};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    num::NonZeroUsize,
    rc::Rc,
};
use uuid::Uuid;

mod folds;
mod menu;
pub(crate) use menu::{DrawerAction, DrawerTarget};
#[cfg(target_os = "android")]
pub(crate) use menu::SessionMenu;
mod reveal;
pub(crate) use reveal::DrawerFrame;

// Only a matching watch can consume a saved place. A selection is tentative:
// the user may leave again before its first snapshot (or the watch may fail).
pub(crate) fn take_bookmark<T>(
    places: &mut VecDeque<(String, T)>, active: Option<&str>, owner: &str,
) -> Option<(T, u8)> {
    if active != Some(owner) { return None; }
    let index = places.iter().position(|(id, _)| id == owner)?;
    places.remove(index).map(|(_, anchor)| (anchor, 8))
}

pub(crate) fn save_bookmark<T>(
    places: &mut VecDeque<(String, T)>, owner: &str, place: Option<T>,
) {
    places.retain(|(id, _)| id != owner);
    if let Some(anchor) = place {
        places.push_front((owner.to_owned(), anchor));
        places.truncate(32);
    }
}

pub(crate) struct SessionEntry<T> {
    pub id: T,
    pub title: T,
    pub workspace: T,
    pub project: Uuid,
    pub updated_at_ms: u64,
    pub archived: bool,
    pub running: bool,
    pub pending: usize,
}

// Resolve addresses against the authenticated catalog, never by title or
// position. A deleted target must not silently open another conversation.
pub(crate) fn start_chat<T: AsRef<str>>(
    cards: &[SessionEntry<T>], target: crate::remote::peers::StartChat<'_>,
) -> Option<String> {
    use crate::remote::peers::StartChat;
    let card = match target {
        StartChat::Picker => None,
        StartChat::Id(id) => cards.iter().find(|card| card.id.as_ref() == id),
        StartChat::Recent => cards.iter().filter(|card| !card.archived)
            .min_by_key(|card| std::cmp::Reverse(card.updated_at_ms)),
    }?;
    Some(card.id.as_ref().to_owned())
}

impl<T: AsRef<str>> crate::catalog::SessionRow for SessionEntry<T> {
    fn project(&self) -> Uuid {
        self.project
    }

    fn labels(&self) -> (&str, &str) {
        (self.title.as_ref(), self.workspace.as_ref())
    }
}

impl<T: From<String>> From<Chat> for SessionEntry<T> {
    fn from(chat: Chat) -> Self {
        Self::with_workspace(chat, T::from)
    }
}

impl<T: From<String>> SessionEntry<T> {
    fn with_workspace(chat: Chat, workspace: impl FnOnce(String) -> T) -> Self {
        Self {
            id: chat.id.into(),
            title: chat.title.into(),
            workspace: workspace(chat.workspace),
            project: chat.project,
            updated_at_ms: chat.updated_at_ms,
            archived: chat.archived,
            running: chat.running,
            pending: chat.pending,
        }
    }
}

pub(crate) fn prepare_catalog<T>(chats: Vec<Chat>) -> Vec<SessionEntry<T>>
where
    T: From<String> + AsRef<str> + Clone,
{
    // A project usually repeats its workspace label in every session. Use
    // one allocation for identical values without interning IDs or retaining
    // a second lookup table. Same-project labels can legitimately differ.
    const PROJECTS: usize = 128;
    let mut workspaces = HashMap::<Uuid, T>::new();
    let mut previous: Option<(Uuid, T)> = None;
    chats
        .into_iter()
        .map(|chat| {
            let project = chat.project;
            // An identical adjacent caption is already the previous
            // entry. Reuse it without replacing that owner again.
            if let Some((last, workspace)) = &previous
                && *last == project && workspace.as_ref() == chat.workspace
            {
                return SessionEntry::with_workspace(chat, |_| workspace.clone());
            }
            // One uninterrupted run can reuse its first caption without a table.
            if workspaces.is_empty()
                && let Some((last, workspace)) = &previous
            {
                workspaces.insert(*last, workspace.clone());
            }
            let entry = SessionEntry::with_workspace(chat, |label| {
                if let Some(current) = workspaces.get(&project) {
                    if current.as_ref() == label {
                        return current.clone();
                    }
                    return T::from(label);
                }
                let label = T::from(label);
                if previous.is_some() && workspaces.len() < PROJECTS {
                    workspaces.insert(project, label.clone());
                }
                label
            });
            previous = Some((project, entry.workspace.clone()));
            entry
        })
        .collect()
}

/// A section always starts with its disclosure. For an unfiltered list we
/// address the existing project runs directly, even for very large histories.
struct Section {
    row: usize,
    group: usize,
    first: usize,
    hits_start: usize,
    more: Option<(usize, usize, bool)>,
    // Original catalog index and rank in the hidden tail. Keep the current
    // chat visible while More reveals the rows before and after it.
    extra: Option<(usize, usize)>,
    count: usize,
    open: bool,
}

#[derive(Default)]
pub(crate) struct SessionLayout {
    sections: Vec<Section>,
    hits: Vec<usize>,
    archive: Vec<usize>,
    archive_start: usize,
    pub len: usize,
    // Layout identity fences membership; a catalog/watch activity edge
    // separately retires the observations without rebuilding the search.
    wide_busy: RefCell<Vec<(usize, bool)>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SessionLine {
    Project {
        first: usize,
        count: usize,
        open: bool,
    },
    More { first: usize, hidden: usize, all: bool },
    Archive { count: usize, open: bool },
    Chat(usize),
}

impl SessionLayout {
    // Enter follows display order: open projects first, then the archive
    // only when it actually shows a matching row. Never open a folded hit.
    pub fn first_visible_hit(&self) -> Option<usize> {
        self.sections.iter().find(|section| section.open).map(|section| section.first)
            .or_else(|| self.archive.first().copied().filter(|_| self.len > self.archive_start + 1))
    }

    /// After a local reorder keep the affected row on screen. An unpinned
    /// chat may now be in the hidden tail; reveal the header, not the tail.
    pub fn position<T>(&self, cards: &[SessionEntry<T>], groups: &[SessionGroup],
        project: Uuid, chat: Option<usize>) -> Option<usize> {
        if let Some(i) = chat && cards.get(i)?.archived {
            return self.archive.iter().position(|&j| j == i)
                .map(|rank| (self.archive_start + 1 + rank).min(self.len - 1));
        }
        let section = self.sections.iter().find(|s| cards[s.first].project == project)?;
        if section.open && let Some(i) = chat {
            let end = section.more.map_or(section.row + 1 + section.count, |m| m.0);
            if let Some(row) = (section.row + 1..end).find(|&r| self.line(r, groups) == Some(SessionLine::Chat(i))) {
                return Some(row);
            }
        }
        Some(section.row)
    }

    // Inspect the visible folder only; activity changes do not rebuild the
    // layout. A search must not reveal a run outside its matching rows.
    pub(crate) fn folder_busy<T>(
        &self, row: usize, groups: &[SessionGroup], cards: &[SessionEntry<T>],
    ) -> bool {
        let Ok(index) = self.sections.binary_search_by_key(&row, |section| section.row) else {
            return false;
        };
        let section = &self.sections[index];
        if section.open { return false; }
        if section.count >= 256 {
            // A running first member already settles the badge, including
            // filtered/scattered groups. Don't consult a memo in that case.
            return cards[section.first].running
                || self.wide_folder_busy(section, groups, cards);
        }
        self.scan_folder_busy(section, groups, cards)
    }

    #[inline(never)]
    fn wide_folder_busy<T>(
        &self, section: &Section, groups: &[SessionGroup], cards: &[SessionEntry<T>],
    ) -> bool {
        const MAX_CACHED: usize = 32;
        let mut cache = self.wide_busy.borrow_mut();
        if let Some((_, running)) = cache.iter().find(|&&(row, _)| row == section.row) {
            return *running;
        }
        let running = self.scan_folder_busy(section, groups, cards);
        if cache.len() == MAX_CACHED {
            cache.remove(0);
        }
        cache.push((section.row, running));
        running
    }

    fn scan_folder_busy<T>(
        &self, section: &Section, groups: &[SessionGroup], cards: &[SessionEntry<T>],
    ) -> bool {
        if self.hits.is_empty() {
            groups[section.group].indexes().any(|i| cards[i].running)
        } else {
            self.hits[section.hits_start..section.hits_start + section.count]
                .iter().any(|&i| cards[i].running)
        }
    }

    pub fn line(&self, row: usize, groups: &[SessionGroup]) -> Option<SessionLine> {
        if row >= self.len {
            return None;
        }
        if row >= self.archive_start {
            return Some(if row == self.archive_start {
                SessionLine::Archive { count: self.archive.len(), open: self.len > row + 1 }
            } else {
                SessionLine::Chat(self.archive[row - self.archive_start - 1])
            });
        }
        let end = self.sections.partition_point(|s| s.row <= row);
        let section = &self.sections[end - 1];
        if row == section.row {
            return Some(SessionLine::Project {
                first: section.first,
                count: section.count,
                open: section.open,
            });
        }
        let offset = row - section.row - 1;
        if let Some((more, hidden, all)) = section.more {
            if row == more {
                return Some(SessionLine::More { first: section.first, hidden, all });
            }
            if !all && offset == PROJECT_ROWS {
                return section.extra.map(|(i, _)| SessionLine::Chat(i));
            }
        }
        let index = if self.hits.is_empty() {
            groups.get(section.group)?.index(offset)?
        } else {
            self.hits[section.hits_start + offset]
        };
        Some(SessionLine::Chat(index))
    }
}

// A read can be superseded by a new visit. A write must finish first.
// The offline example only dismisses the drawer; it never changes watches.
pub(crate) struct SessionActivity {
    pub busy: bool,
    pub selectable: bool,
}

impl SessionActivity {
    pub fn new(demo: bool, loading: bool, pending: bool) -> Self {
        Self { busy: !demo && (loading || pending), selectable: demo || !pending }
    }
}

/// Lives beside the catalog's search and activity invalidation points.
/// Selection, requests and drafts remain live; wide collapsed activity
/// observations are retired independently of the positional layout.
#[derive(Default)]
pub(crate) struct SessionDrawer {
    transition: Option<reveal::Transition>,
    expanded: HashSet<Uuid>,
    pinned_projects: HashSet<Uuid>,
    pinned_chats: HashSet<String>,
    selected: Option<String>,
    archived: bool,
    search: SessionSearch,
    query: String,
    search_preview: Option<SearchPreview>,
    search_collapsed: HashSet<Uuid>,
    search_archive_collapsed: bool,
    layout: Option<Rc<SessionLayout>>,
    // A fold retires row addresses immediately but leaves the exact
    // membership available until the next layout.
    refold: Option<Rc<SessionLayout>>,
    // A reset retires old disclosure callbacks even if the tree survives.
    pub(crate) controls_epoch: u64,
}

// Blank search still shows the normal five-row preview, but disclosure
// changes there are as temporary as those made with a non-empty query.
struct SearchPreview {
    collapsed: HashSet<Uuid>,
    expanded: HashSet<Uuid>,
    archive: bool,
}

const PROJECT_ROWS: usize = 5;

impl SessionDrawer {
    pub fn project_pinned(&self, id: Uuid) -> bool {
        self.pinned_projects.contains(&id)
    }

    pub fn chat_pinned(&self, id: &str) -> bool {
        self.pinned_chats.contains(id)
    }

    pub fn toggle_pin(&mut self, target: &DrawerTarget) {
        match target {
            DrawerTarget::Project(id) => {
                if !self.pinned_projects.remove(id) { self.pinned_projects.insert(*id); }
            }
            DrawerTarget::Chat(id) => {
                if !self.pinned_chats.remove(id) { self.pinned_chats.insert(id.clone()); }
            }
        }
        // Only the display order changes. Search bits still address the
        // original catalog and transient search disclosures stay transient.
        self.transition = None;
        self.refold = None;
        self.layout = None;
    }

    pub fn select(&mut self, id: Option<&str>) {
        if self.selected.as_deref() != id {
            self.transition = None;
            self.selected = id.map(str::to_owned);
            self.refold = None;
            self.layout = None;
        }
    }

    pub fn begin_search(&mut self, collapsed: &HashSet<Uuid>) {
        self.controls_epoch = self.controls_epoch.wrapping_add(1);
        self.search_preview = Some(SearchPreview {
            collapsed: collapsed.clone(), expanded: self.expanded.clone(), archive: self.archived,
        });
    }

    pub fn more(&mut self, project: Option<Uuid>) {
        if let Some(project) = project {
            if !self.query.is_empty() { return; }
            let expanded = self.search_preview.as_mut().map_or(&mut self.expanded, |p| &mut p.expanded);
            if !expanded.remove(&project) {
                expanded.insert(project);
            }
        } else if self.query.is_empty() {
            let archive = self.search_preview.as_mut().map_or(&mut self.archived, |p| &mut p.archive);
            *archive = !*archive;
        } else {
            self.search_archive_collapsed = !self.search_archive_collapsed;
        }
        self.layout = None;
        self.refold = None;
    }

    pub fn clear_search(&mut self) {
        self.transition = None;
        self.controls_epoch = self.controls_epoch.wrapping_add(1);
        // reset_panel also runs when a preview commits and on dismissal.
        // The ordinary tree already has the requested empty filter. Keep
        // its ranges (and its archive/selection indexes) across those frames.
        if self.search_preview.take().is_none() && self.query.is_empty() {
            return;
        }
        self.query.clear();
        self.search_collapsed.clear();
        self.search_archive_collapsed = false;
        self.invalidate();
    }

    pub fn invalidate(&mut self) {
        self.transition = None;
        self.search.invalidate();
        self.layout = None;
        self.refold = None;
    }

    pub(crate) fn invalidate_activity(&self) {
        if let Some(layout) = &self.layout {
            layout.wide_busy.borrow_mut().clear();
        }
    }

    pub fn current(&self, layout: &Rc<SessionLayout>) -> bool {
        self.layout.as_ref().is_some_and(|l| Rc::ptr_eq(l, layout))
    }

    pub fn toggle(&mut self, project: Uuid, collapsed: &mut HashSet<Uuid>) {
        let folds = if self.query.is_empty() {
            self.search_preview.as_mut().map_or(collapsed, |p| &mut p.collapsed)
        } else {
            &mut self.search_collapsed
        };
        if !folds.remove(&project) {
            folds.insert(project);
        }
        if let Some(layout) = self.layout.take() {
            self.refold = Some(layout);
        }
    }

    #[inline(never)]
    fn refold<T: AsRef<str>>(
        previous: &SessionLayout,
        cards: &[SessionEntry<T>],
        folds: &HashSet<Uuid>,
    ) -> SessionLayout {
        // A fold changes only the offset of each visible section. Preserve
        // its preview (including the selected row) and the archive suffix.
        let mut len = 0;
        let sections = previous.sections.iter().map(|s| {
            let open = !folds.contains(&cards[s.first].project);
            let row = len;
            let more = s.more.map(|(at, hidden, all)| (row + (at - s.row), hidden, all));
            len += if !open { 1 } else if let Some((at, _, _)) = more { at - row + 1 } else { 1 + s.count };
            Section { row, group: s.group, first: s.first, hits_start: s.hits_start,
                extra: s.extra, more, count: s.count, open }
        }).collect();
        let archive_start = len;
        len += previous.len - previous.archive_start;
        SessionLayout { sections, hits: previous.hits.clone(), archive: previous.archive.clone(),
            archive_start, len, wide_busy: Default::default() }
    }

    pub fn rows<T: AsRef<str>>(
        &mut self,
        cards: &[SessionEntry<T>],
        groups: &[SessionGroup],
        query: &str,
        collapsed: &HashSet<Uuid>,
    ) -> Rc<SessionLayout> {
        let query = query.trim();
        if self.query != query {
            self.transition = None;
            self.query = query.to_owned();
            self.search_collapsed.clear();
            if query.is_empty() {
                self.search_archive_collapsed = false;
            }
            self.layout = None;
            self.refold = None;
        }
        if let Some(layout) = &self.layout {
            return layout.clone();
        }
        let folds = if query.is_empty() {
            self.search_preview.as_ref().map_or(collapsed, |p| &p.collapsed)
        } else {
            &self.search_collapsed
        };
        if let Some(previous) = self.refold.take() {
            let layout = Rc::new(Self::refold(&previous, cards, folds));
            self.layout = Some(layout.clone());
            return layout;
        }
        let mut filter = self.search.filter(cards, groups, query);
        let mut layout = SessionLayout::default();
        // Keep original catalog positions for stale-tap validation. In the
        // common unfiltered case without an archive, retain the ranges only.
        let mixed = cards.iter().any(|card| card.archived);
        let mapped = mixed || !query.is_empty() || !self.pinned_chats.is_empty();
        // Stable partitions: preserve PC order within each tier. Never sort
        // cards or groups in place: the watch and search both use source IDs.
        let rank_chats = |indices: &mut [usize]| {
            if !self.pinned_chats.is_empty() {
                indices.sort_by_key(|&i| !self.pinned_chats.contains(cards[i].id.as_ref()));
            }
        };
        if mixed {
            layout.archive.extend((0..cards.len()).filter(|&i| cards[i].archived
                && (query.is_empty() || filter.includes(i, &cards[i]))));
            rank_chats(&mut layout.archive);
        }
        let mut order = Vec::new();
        if !self.pinned_projects.is_empty() {
            order.extend(0..groups.len());
            order.sort_by_key(|&g| !groups[g].index(0)
                .is_some_and(|i| self.pinned_projects.contains(&cards[i].project)));
        }
        for pos in 0..groups.len() {
            let group = order.get(pos).copied().unwrap_or(pos);
            let entries = &groups[group];
            let hits_start = layout.hits.len();
            let (first, count) = if !mapped {
                match entries {
                    SessionGroup::Contiguous(range) => (range.start, range.len()),
                    SessionGroup::Scattered(indices) => (indices[0], indices.len()),
                }
            } else {
                layout
                    .hits
                    .extend(entries.indexes().filter(|&i| !cards[i].archived && (query.is_empty() || filter.includes(i, &cards[i]))));
                rank_chats(&mut layout.hits[hits_start..]);
                let Some(&first) = layout.hits.get(hits_start) else {
                    continue;
                };
                (first, layout.hits.len() - hits_start)
            };
            let open = !folds.contains(&cards[first].project);
            let limited = query.is_empty() && count > PROJECT_ROWS;
            let expanded = self.search_preview.as_ref().map_or(&self.expanded, |p| &p.expanded);
            let all = expanded.contains(&cards[first].project);
            let extra = if limited && !all && let Some(active) = self.selected.as_deref() {
                let matches = |(rank, i): (usize, usize)| (cards[i].id.as_ref() == active).then_some((i, rank));
                if mapped {
                    layout.hits[hits_start + PROJECT_ROWS..].iter().copied().enumerate().find_map(matches)
                } else {
                    entries.indexes().skip(PROJECT_ROWS).enumerate().find_map(matches)
                }
            } else { None };
            let visible = if limited && !all {
                PROJECT_ROWS + usize::from(extra.is_some())
            } else { count };
            let more = (limited && (all || count > visible))
                .then_some((layout.len + 1 + visible, count - visible, all));
            layout.sections.push(Section {
                extra,
                more,
                row: layout.len,
                group,
                first,
                hits_start,
                count,
                open,
            });
            layout.len += if open { 1 + visible + usize::from(more.is_some()) } else { 1 };
        }
        layout.archive_start = layout.len;
        if !layout.archive.is_empty() {
            layout.len += 1;
            let open = if query.is_empty() {
                self.search_preview.as_ref().map_or(self.archived, |p| p.archive)
            } else { !self.search_archive_collapsed };
            if open {
                layout.len += layout.archive.len();
            }
        }
        let layout = Rc::new(layout);
        self.layout = Some(layout.clone());
        layout
    }
}

/// Desktop normally sends a basename, not a path. Never use a shortened
/// caption for grouping, filtering, or addressing a folder.
pub(crate) fn project_caption(workspace: &str) -> &str {
    let name = workspace.trim().trim_end_matches(['/', '\\']);
    if name.is_empty() {
        return "Проект";
    }
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// The caller keeps session grouping and search hits only while their
/// respective inputs (positions by project and display labels) stay valid.
pub(crate) fn refresh_session_cards<T>(
    cards: &mut [SessionEntry<T>],
    chats: Vec<Chat>,
    mut watch: Option<&State>,
) -> (bool, bool)
where
    T: AsRef<str> + Clone + Default + From<String> + for<'a> From<&'a str>,
{
    debug_assert_eq!(cards.len(), chats.len());
    let mut projects_changed = false;
    let mut labels_changed = false;
    let mut workspace = T::default();
    for (card, chat) in cards.iter_mut().zip(chats) {
        // A fresh list still owns the exact position, ID and project.
        // Reuse only equal immutable display strings, not a whole old row.
        if card.id.as_ref() != chat.id {
            labels_changed = true;
            card.id = chat.id.into();
        }
        projects_changed |= card.project != chat.project;
        card.project = chat.project;
        labels_changed |= card.archived != chat.archived;
        card.archived = chat.archived;
        card.updated_at_ms = chat.updated_at_ms;

        let old_workspace = card.workspace.as_ref();
        let previous_label = workspace.as_ref();
        let workspace_changed = old_workspace != chat.workspace;
        let same_label = std::ptr::eq(old_workspace, previous_label);
        if workspace_changed || !same_label {
            if same_label || previous_label != chat.workspace {
                workspace = if workspace_changed {
                    chat.workspace.into()
                } else {
                    card.workspace.clone()
                };
            }
            // Continue sharing consecutive workspace captions, including
            // when a changed catalog joins two runs with identical text.
            if workspace_changed || card.workspace.as_ref().as_ptr() != workspace.as_ref().as_ptr() {
                card.workspace = workspace.clone();
            }
        }
        labels_changed |= workspace_changed;

        let title = if let Some(state) = watch.filter(|state| card.id.as_ref() == state.chat) {
            // Match the same first selected row as apply_watch_summary.
            watch = None;
            card.running = state.run_id.is_some();
            card.pending = state.requests.len();
            state.title.as_str()
        } else {
            card.running = chat.running;
            card.pending = chat.pending;
            chat.title.as_str()
        };
        if card.title.as_ref() != title {
            card.title = title.into();
            labels_changed = true;
        }
    }
    (projects_changed, labels_changed)
}

/// Invalidate before replacing catalog rows, even for a badge-only refresh.
/// The watch is the only other writer of running flags.
#[derive(Default)]
pub(crate) struct SessionSummaryHint {
    // First exact occurrence of the watched opaque ID in this catalog.
    index: Option<NonZeroUsize>,
    layout: std::rc::Weak<SessionLayout>,
    busy: HashMap<usize, bool>,
}

#[derive(Default)]
pub(crate) struct SummaryChange {
    pub(crate) title_changed: bool,
    pub(crate) running_changed: bool,
}

impl SessionSummaryHint {
    // The local wide-folder memo sits below the drawer cache. Evict them
    // together, including for a reused layout after a badge-only refresh.
    fn clear_activity(&mut self) {
        if let Some(layout) = self.layout.upgrade() {
            layout.wide_busy.borrow_mut().clear();
        }
        self.busy.clear();
    }

    pub(crate) fn clear(&mut self) {
        self.clear_activity();
        *self = Self::default();
    }

    // A collapsed project can represent thousands of hidden chats. Scan it
    // once, not once per animation frame. A different layout (including a
    // search refinement) may map this row to a different set of matches.
    pub(crate) fn folder_busy<T>(
        &mut self, layout: &Rc<SessionLayout>, row: usize,
        groups: &[SessionGroup], cards: &[SessionEntry<T>],
    ) -> bool {
        if self.layout.as_ptr() != Rc::as_ptr(layout) {
            self.layout = Rc::downgrade(layout);
            self.busy.clear();
        }
        *self.busy.entry(row).or_insert_with(|| layout.folder_busy(row, groups, cards))
    }

    pub(crate) fn apply<T>(
        &mut self,
        chats: &mut [SessionEntry<T>],
        state: &State,
        previous: Option<&State>,
    ) -> SummaryChange
    where
        T: AsRef<str> + for<'a> From<&'a str>,
    {
        let running = state.run_id.is_some();
        let pending = state.requests.len();
        // Token-only snapshots already describe the same visible catalog row.
        if previous.is_some_and(|before| {
            before.chat == state.chat
                && before.title == state.title
                && before.run_id.is_some() == running
                && before.requests.len() == pending
        }) {
            return SummaryChange::default();
        }
        let summary = if chats.len() < 128 {
            chats.iter_mut().find(|s| s.id.as_ref() == state.chat)
        } else {
            let index = self.index.map(|slot| slot.get() - 1)
                .filter(|&i| chats.get(i).is_some_and(|s| s.id.as_ref() == state.chat))
                .or_else(|| chats.iter().position(|s| s.id.as_ref() == state.chat));
            self.index = index.and_then(|i| NonZeroUsize::new(i + 1));
            index.map(|i| &mut chats[i])
        };
        let Some(summary) = summary else { return SummaryChange::default() };
        let title_changed = summary.title.as_ref() != state.title;
        if title_changed {
            summary.title = T::from(state.title.as_str());
        }
        let running_changed = summary.running != running;
        if running_changed { self.clear_activity(); }
        summary.running = running;
        summary.pending = pending;
        SummaryChange { title_changed, running_changed }
    }
}

#[cfg(test)]
pub(crate) fn apply_watch_summary<T>(
    chats: &mut [SessionEntry<T>],
    state: &State,
    previous: Option<&State>,
) -> bool
where
    T: AsRef<str> + for<'a> From<&'a str>,
{
    SessionSummaryHint::default().apply(chats, state, previous).title_changed
}

#[cfg(test)]
mod drawer_tests {
    use super::*;
    use crate::catalog::session_groups;
    use SessionLine::{Chat as Item, Project};

    fn entry(i: usize, project: u128, title: &str) -> SessionEntry<String> {
        SessionEntry {
            id: format!("opaque-{i}"),
            title: title.into(),
            workspace: "same".into(),
            project: Uuid::from_u128(project),
            archived: false, running: false, updated_at_ms: 0,
            pending: 0,
        }
    }

    #[test]
    fn startup_uses_exact_catalog_membership_or_latest_live_chat_only_without_history() {
        use crate::remote::peers::StartChat::*;
        let mut cards = [entry(1, 1, "Same"), entry(2, 2, "Same"), entry(3, 3, "Same")];
        cards[0].updated_at_ms = 1;
        cards[1].updated_at_ms = 8;
        cards[2].updated_at_ms = 9;
        cards[2].archived = true;
        assert_eq!(start_chat(&cards, Picker), None);
        assert_eq!(start_chat(&cards, Id("deleted")), None);
        assert_eq!(start_chat(&cards, Id("opaque-1")), Some(cards[0].id.clone()));
        assert_eq!(start_chat(&cards, Id("opaque-3")), Some(cards[2].id.clone()));
        assert_eq!(start_chat(&cards, Recent), Some(cards[1].id.clone()));
        assert_eq!(start_chat(&cards[2..], Recent), None);
        assert_eq!(start_chat(&cards[..0], Recent), None);
    }

    #[test]
    fn rapid_switch_before_first_snapshot_preserves_each_owners_place() {
        let mut places = VecDeque::new();
        save_bookmark(&mut places, "B", Some(22));
        save_bookmark(&mut places, "A", Some(11));
        // A -> B -> A: neither an empty transcript nor B's late frame owns A.
        assert_eq!(take_bookmark(&mut places, Some("B"), ""), None);
        assert_eq!(take_bookmark(&mut places, Some("A"), "B"), None);
        assert_eq!(take_bookmark(&mut places, Some("A"), "A"), Some((11, 8)));
        assert_eq!(take_bookmark(&mut places, Some("A"), "A"), None);
        assert_eq!(take_bookmark(&mut places, Some("B"), "B"), Some((22, 8)));
        assert!(places.is_empty());
    }

    #[test]
    fn bookmarks_are_bounded_and_returning_to_tail_retires_the_old_place() {
        let mut places = VecDeque::new();
        for i in 0..33 { save_bookmark(&mut places, &i.to_string(), Some(i)); }
        assert_eq!(places.len(), 32);
        assert_eq!(take_bookmark(&mut places, Some("0"), "0"), None);
        save_bookmark(&mut places, "1", Some(99));
        assert_eq!(places.len(), 32);
        assert_eq!(take_bookmark(&mut places, Some("1"), "1"), Some((99, 8)));
        save_bookmark(&mut places, "2", None);
        assert_eq!(take_bookmark(&mut places, Some("2"), "2"), None);
    }

    #[test]
    fn folding_namesakes_and_search_results_keeps_original_session_indexes() {
        let cards = [entry(0, 1, "a"), entry(1, 2, "Чат"), entry(2, 1, "Чат")];
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds = HashSet::new();
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.line(2, &groups), Some(Item(2)));
        drawer.toggle(cards[0].project, &mut folds);
        assert!(!drawer.current(&rows));
        let closed = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(closed.len, 3);
        assert_eq!(
            closed.line(0, &groups),
            Some(Project {
                first: 0,
                count: 2,
                open: false
            })
        );
        assert_eq!(closed.line(2, &groups), Some(Item(1)));

        // Match a later row in the first scattered group and reveal it even
        // though the folder is folded in the ordinary drawer.
        let matches = drawer.rows(&cards, &groups, " ЧАТ ", &folds);
        assert_eq!(
            matches.line(0, &groups),
            Some(Project {
                first: 2,
                count: 1,
                open: true
            })
        );
        assert_eq!(matches.line(1, &groups), Some(Item(2)));
        assert_eq!(matches.line(3, &groups), Some(Item(1)));
        drawer.toggle(cards[1].project, &mut folds);
        assert_eq!(drawer.rows(&cards, &groups, "ЧАТ", &folds).len, 3);
        assert_eq!(drawer.rows(&cards, &groups, "same", &folds).len, 5);
        assert_eq!(drawer.rows(&cards, &groups, "none", &folds).len, 0);
        assert_eq!(
            drawer.rows(&cards, &groups, "  ", &folds).line(2, &groups),
            Some(Item(1))
        );
        assert_eq!(folds, HashSet::from([cards[0].project]));
    }

    #[test]
    fn folding_filtered_sections_reflows_only_current_membership() {
        let mut cards: Vec<_> = (0..5000).map(|i| entry(
            i, (i % 11 + 1) as u128, if i % 3 == 0 { "match" } else { "other" },
        )).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds = HashSet::new();
        let query = "match";
        let old = drawer.rows(&cards, &groups, query, &folds);
        let project = cards[0].project;
        drawer.toggle(project, &mut folds);
        assert!(!drawer.current(&old));
        let changed = drawer.rows(&cards, &groups, query, &folds);
        assert!(drawer.current(&changed));
        assert!(!drawer.current(&old));
        assert_eq!(changed.hits, old.hits);
        let mut fresh = SessionDrawer::default();
        let _ = fresh.rows(&cards, &groups, query, &folds);
        fresh.toggle(project, &mut folds);
        fresh.invalidate(); // force the full projection just like a catalog change
        let expected = fresh.rows(&cards, &groups, query, &folds);
        assert_eq!(changed.len, expected.len);
        for i in 0..=changed.len {
            assert_eq!(changed.line(i, &groups), expected.line(i, &groups));
        }
        // Multiple toggles before the next layout, then a query/catalog edge.
        drawer.toggle(project, &mut folds);
        drawer.toggle(project, &mut folds);
        cards[0].title = "new".into();
        drawer.invalidate();
        let renamed = drawer.rows(&cards, &groups, query, &folds);
        assert!(!renamed.hits.contains(&0));
        drawer.toggle(project, &mut folds);
        let other = drawer.rows(&cards, &groups, "other", &folds);
        assert!(other.hits.iter().all(|&i| cards[i].title == "other"));
        assert!(other.sections.iter().all(|s| s.open));
    }

    #[test]
    fn pins_precede_preview_limit_keep_selection_and_leave_archive_last() {
        let mut cards: Vec<_> = (0..12).map(|i| entry(i, 2, "hit")).collect();
        cards[0].project = Uuid::from_u128(1);
        cards[3].archived = true;
        cards[9].archived = true;
        let project = cards[1].project;
        let groups = session_groups(&cards);
        let closed = HashSet::new();
        let mut drawer = SessionDrawer::default();
        drawer.select(Some("opaque-10"));
        let original = drawer.rows(&cards, &groups, "", &closed);
        assert!(drawer.matches_query("  ") && !drawer.matches_query("hit"));
        assert_eq!(original.first_visible_hit(), Some(0));
        drawer.toggle_pin(&DrawerTarget::Project(project));
        assert!(!drawer.current(&original));
        let chat = DrawerTarget::Chat(cards[11].id.clone());
        drawer.toggle_pin(&chat);
        drawer.toggle_pin(&DrawerTarget::Chat(cards[9].id.clone()));
        drawer.more(None);
        for query in ["", "hit"] {
            let rows = drawer.rows(&cards, &groups, query, &closed);
            assert_eq!(rows.first_visible_hit(), Some(11));
            assert_eq!(rows.position(&cards, &groups, project, None), Some(0));
            assert_eq!(rows.position(&cards, &groups, project, Some(11)), Some(1));
            let visible: Vec<_> = (0..rows.len).filter_map(|r| match rows.line(r, &groups) {
                Some(Item(i)) => Some(i), _ => None,
            }).collect();
            if query.is_empty() {
                assert_eq!(visible, [11, 1, 2, 4, 5, 10, 0, 9, 3]);
                assert!(matches!(rows.line(7, &groups), Some(SessionLine::More { hidden: 3, .. })));
            } else {
                assert_eq!(visible, [11, 1, 2, 4, 5, 6, 7, 8, 10, 0, 9, 3]);
            }
            assert_eq!(rows.line(rows.len - 3, &groups), Some(SessionLine::Archive { count: 2, open: true }));
        }
        drawer.toggle_pin(&chat);
        let rows = drawer.rows(&cards, &groups, "", &closed);
        assert_eq!(rows.first_visible_hit(), Some(1));
        assert_eq!(rows.position(&cards, &groups, project, Some(11)), Some(0));
        drawer.toggle_pin(&DrawerTarget::Project(project));
        assert_eq!(drawer.rows(&cards, &groups, "", &closed).first_visible_hit(), Some(0));
    }

    #[test]
    fn menu_actions_follow_live_ids_after_relist_and_skip_archived_for_last() {
        use DrawerAction::*;
        let mut cards = [entry(0, 1, "same"), entry(1, 1, "same"), entry(2, 1, "same")];
        cards[1].updated_at_ms = 5;
        cards[2].updated_at_ms = 9;
        cards[2].archived = true;
        let folder = DrawerTarget::Project(cards[0].project);
        let chat = DrawerTarget::Chat(cards[0].id.clone());
        assert_eq!(folder.actions(false, true), [(Last, "Открыть последний чат"),
            (Pin, "Закрепить проект"), (New, "Новый чат")]);
        assert_eq!(folder.actions(true, false), [(Last, "Открыть последний чат"), (Pin, "Открепить проект")]);
        assert_eq!(chat.actions(false, false), [(Pin, "Закрепить сверху"), (Copy, "Копировать название")]);
        assert_eq!(chat.actions(true, true)[0], (Pin, "Открепить"));
        assert_eq!(folder.resolve(&cards), Some(1));
        cards.swap(0, 1);
        assert_eq!(chat.resolve(&cards), Some(1));
        assert_eq!(folder.resolve(&cards), Some(0));
        assert_eq!(chat.resolve(&cards[..1]), None);
        assert_eq!(folder.resolve(&cards[2..]), None);
    }

    #[test]
    fn archive_and_active_outside_preview_preserve_catalog_ids_and_search() {
        let mut cards: Vec<_> = (0..9).map(|i| entry(i, 1, "chat")).collect();
        cards[2].archived = true;
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::new();
        drawer.select(Some("opaque-8"));
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.len, 9);
        assert_eq!(rows.line(3, &groups), Some(Item(3)));
        assert_eq!(rows.line(6, &groups), Some(Item(8)));
        assert_eq!(rows.line(7, &groups), Some(super::SessionLine::More { first: 0, hidden: 2, all: false }));
        assert_eq!(rows.line(8, &groups), Some(super::SessionLine::Archive { count: 1, open: false }));
        let mut folds = folds;
        drawer.toggle(cards[0].project, &mut folds);
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.len, 2);
        drawer.toggle(cards[0].project, &mut folds);
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.len, 9);
        assert_eq!(rows.line(6, &groups), Some(Item(8)));
        drawer.more(None);
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.line(9, &groups), Some(Item(2)));
        assert!(matches!(rows.line(0, &groups), Some(Project { .. })));
        assert_eq!(rows.line(8, &groups), Some(SessionLine::Archive { count: 1, open: true }));
        let rows = drawer.rows(&cards, &groups, "chat", &folds);
        assert!(matches!(rows.line(0, &groups), Some(Project { .. })));
        assert_eq!(rows.line(9, &groups), Some(SessionLine::Archive { count: 1, open: true }));
        assert_eq!(rows.line(10, &groups), Some(Item(2)));
    }

    #[test]
    fn archive_search_fold_survives_refinement_but_not_clearing_the_query() {
        let mut cards = [entry(0, 1, "retired")];
        cards[0].archived = true;
        let groups = session_groups(&cards);
        let folds = HashSet::new();
        for persistent in [false, true] {
            let mut drawer = SessionDrawer::default();
            if persistent { drawer.more(None); }
            let hits = drawer.rows(&cards, &groups, "ret", &folds);
            assert_eq!(hits.line(1, &groups), Some(Item(0)));
            assert_eq!(hits.first_visible_hit(), Some(0));
            drawer.more(None);
            assert!(!drawer.current(&hits));
            for query in ["ret", "retired"] {
                let folded = drawer.rows(&cards, &groups, query, &folds);
                assert_eq!(folded.len, 1);
                assert_eq!(folded.line(0, &groups), Some(SessionLine::Archive { count: 1, open: false }));
                assert_eq!(folded.line(1, &groups), None);
                assert_eq!(folded.first_visible_hit(), None);
            }
            let base = drawer.rows(&cards, &groups, "  ", &folds);
            assert_eq!(base.line(0, &groups), Some(SessionLine::Archive { count: 1, open: persistent }));
            assert_eq!(drawer.rows(&cards, &groups, "ret", &folds).len, 2);
            drawer.more(None);
            drawer.clear_search();
            assert_eq!(drawer.rows(&cards, &groups, "ret", &folds).len, 2);
        }
    }

    #[test]
    fn enter_prefers_open_projects_and_skips_folded_hits() {
        let mut cards = [entry(0, 1, "hit"), entry(1, 2, "hit"), entry(2, 1, "hit")];
        cards[0].archived = true;
        let groups = session_groups(&cards);
        let mut folds = HashSet::new();
        let mut drawer = SessionDrawer::default();
        let hits = drawer.rows(&cards, &groups, "hit", &folds);
        assert_eq!(hits.first_visible_hit(), Some(2));
        drawer.toggle(cards[2].project, &mut folds);
        assert_eq!(drawer.rows(&cards, &groups, "hit", &folds).first_visible_hit(), Some(1));
        drawer.toggle(cards[1].project, &mut folds);
        let hits = drawer.rows(&cards, &groups, "hit", &folds);
        assert_eq!(hits.line(hits.len - 1, &groups), Some(Item(0)));
        assert_eq!(hits.first_visible_hit(), Some(0));
        assert!(folds.is_empty());
    }

    #[test]
    fn session_selection_remains_available_while_the_refresh_indicator_is_visible() {
        let refresh = SessionActivity::new(false, true, false);
        assert!(refresh.busy && refresh.selectable);
        for loading in [false, true] {
            let write = SessionActivity::new(false, loading, true);
            assert!(write.busy && !write.selectable);
            let demo = SessionActivity::new(true, loading, false);
            assert!(!demo.busy && demo.selectable);
        }
    }

    #[test]
    fn preview_commit_and_dismiss_reuse_the_unfiltered_tree() {
        // Count real ID comparisons, independent of host speed or build mode.
        // Each reset used to discard the tree and scan the entire hidden tail.
        use std::cell::Cell;
        struct Id(usize, Rc<Cell<usize>>);
        impl AsRef<str> for Id {
            fn as_ref(&self) -> &str {
                self.1.set(self.1.get() + 1);
                if self.0 == 9_999 { "selected" } else { "other" }
            }
        }
        let reads = Rc::new(Cell::new(0));
        let id = |i| Id(i, reads.clone());
        let cards: Vec<_> = (0..10_000).map(|i| SessionEntry {
            id: id(i), title: id(i), workspace: id(i), project: Uuid::nil(),
            archived: i == 0, running: false, pending: 0, updated_at_ms: 0,
        }).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::new();
        drawer.select(Some("selected"));
        // Baseline: the former clear_search invalidated on every reset.
        let scan = 10_000 - 1 - PROJECT_ROWS;
        for _ in 0..32 {
            drawer.invalidate();
            drawer.rows(&cards, &groups, "", &folds);
        }
        let before = reads.replace(0);
        assert_eq!(before, 32 * scan);
        let preview = drawer.rows(&cards, &groups, "", &folds);
        let epoch = drawer.controls_epoch;
        for _ in 0..32 {
            drawer.clear_search();
            drawer.select(Some("selected"));
            let rows = drawer.rows(&cards, &groups, "", &folds);
            assert_eq!(rows.line(6, &groups), Some(Item(9_999)));
            assert!(Rc::ptr_eq(&preview, &rows));
        }
        eprintln!("32 resets, 10,000 chats: {before} -> {} ID comparisons", reads.get());
        assert_eq!(reads.get(), 0);
        assert_ne!(drawer.controls_epoch, epoch);
        drawer.invalidate();
        assert!(!drawer.current(&preview));
        let refreshed = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(reads.get(), scan);
        drawer.select(None);
        assert!(!drawer.current(&refreshed));
    }

    #[test]
    fn more_and_collapse_animate_the_hidden_rows_without_duplicating_the_active_chat() {
        use crate::primitives::motion::SLOW;
        use std::time::Instant;
        let mut cards: Vec<_> = (0..13).map(|i| entry(i, 1, "chat")).collect();
        cards[1].archived = true;
        cards.push(entry(13, 2, "other"));
        let groups = session_groups(&cards);
        for active in [None, Some("opaque-6"), Some("opaque-9"), Some("opaque-12")] {
            let mut drawer = SessionDrawer::default();
            let folds = HashSet::new();
            drawer.select(active);
            for opening in [true, false] {
                let old = drawer.rows(&cards, &groups, "", &folds);
                let trigger = (0..old.len).find(|&i| matches!(old.line(i, &groups),
                    Some(SessionLine::More { .. }))).unwrap();
                drawer.more(Some(cards[0].project));
                let new = drawer.rows(&cards, &groups, "", &folds);
                let start = Instant::now();
                drawer.animate_change(&old, trigger, true, start);
                for step in 0..10 {
                    let f = drawer.frame(start + SLOW * step / 10, true, 50).unwrap();
                    let mut seen = HashSet::new();
                    let mut partial = 0;
                    for slot in 0..f.slots {
                        let (i, part, from) = f.row(slot);
                        assert!((f.top(slot + 1) - f.top(slot) - part).abs() < 0.00001);
                        if part < 1. { partial += 1; }
                        assert!(from.is_none() || !opening);
                        let layout = from.unwrap_or(&new);
                        if let Item(i) = layout.line(i, &groups).unwrap() {
                            assert!(seen.insert(&cards[i].id));
                        }
                    }
                    assert!(partial <= 1);
                    assert!(active.is_none_or(|id| seen.iter().any(|item| *item == id)));
                    assert!(seen.contains(&cards[13].id));
                    assert_eq!(f.top(f.slots), f.height());
                }
                assert!(drawer.frame(start + SLOW, true, 50).is_none());
            }
        }
    }

    #[test]
    fn archive_reverses_and_motion_stops_on_invalidation_or_reduced_motion() {
        use crate::primitives::motion::SLOW;
        use std::time::Instant;
        let mut cards: Vec<_> = (0..10_000).map(|i| entry(i, 1, "chat")).collect();
        for c in &mut cards { c.archived = true; }
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::new();
        let start = Instant::now();
        let half = start + SLOW / 2;
        let collapsed = drawer.rows(&cards, &groups, "", &folds);
        drawer.more(None);
        let full = drawer.rows(&cards, &groups, "", &folds);
        drawer.animate_change(&collapsed, 0, false, start);
        let before = drawer.frame(half, true, 20).unwrap().height();
        assert!(before > 1. && before < 21.);
        drawer.more(None);
        drawer.rows(&cards, &groups, "", &folds);
        drawer.animate_change(&full, 0, false, half);
        assert_eq!(drawer.frame(half, true, 20).unwrap().height(), before);
        assert!(drawer.frame(half, false, 20).is_none());
        assert!(drawer.frame(half, true, 20).is_none());
        drawer.more(None);
        drawer.rows(&cards, &groups, "", &folds);
        drawer.animate_change(&collapsed, 0, false, half);
        drawer.invalidate();
        assert!(drawer.frame(half, true, 20).is_none());
    }

    #[test]
    fn virtual_tail_and_badge_updates_reuse_the_single_project_run() {
        let mut cards: Vec<_> = (0..10_000).map(|i| entry(i, 1, "title")).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::new();
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.sections.len(), 1);
        assert!(rows.hits.is_empty());
        assert_eq!(rows.len, 7);
        drawer.more(Some(cards[0].project));
        let rows = drawer.rows(&cards, &groups, "", &folds);
        assert_eq!(rows.line(10_000, &groups), Some(Item(9_999)));
        assert_eq!(rows.line(10_002, &groups), None);
        cards[9_999].running = true;
        cards[9_999].pending = 3;
        assert!(Rc::ptr_eq(&rows, &drawer.rows(&cards, &groups, "", &folds)));
        let found = drawer.rows(&cards, &groups, "title", &folds);
        assert!(Rc::ptr_eq(
            &found,
            &drawer.rows(&cards, &groups, "title", &folds)
        ));
    }

    #[test]
    fn a_watch_rename_invalidates_a_cached_empty_result_but_not_the_groups() {
        let mut cards: Vec<_> = (0..80).map(|i| entry(i, 1, "old")).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::new();
        let rows = drawer.rows(&cards, &groups, "new", &folds);
        assert_eq!(rows.len, 0);
        let state = State {
            chat: "opaque-73".into(),
            title: "New".into(),
            ..Default::default()
        };
        assert!(apply_watch_summary(&mut cards, &state, None));
        drawer.invalidate();
        assert!(!drawer.current(&rows));
        assert_eq!(
            drawer.rows(&cards, &groups, "new", &folds).line(1, &groups),
            Some(Item(73))
        );
    }

    #[test]
    fn folded_activity_reuses_scans_until_watch_search_or_catalog_changes() {
        let mut cards: Vec<_> = (0..10_000).map(|i| entry(i, 1, "idle")).collect();
        cards[9_999].title = "last".into();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds = HashSet::from([cards[0].project]);
        let tree = drawer.rows(&cards, &groups, "", &folds);
        let mut hint = SessionSummaryHint::default();
        for _ in 0..60 {
            assert!(!hint.folder_busy(&tree, 0, &groups, &cards));
        }
        assert_eq!(hint.busy.len(), 1);
        let state = State {
            chat: "opaque-9999".into(), title: "last".into(), run_id: Some("run".into()),
            ..Default::default()
        };
        assert!(!hint.apply(&mut cards, &state, None).title_changed); // no rename
        assert!(hint.folder_busy(&tree, 0, &groups, &cards));
        drawer.rows(&cards, &groups, "idle", &folds);
        drawer.toggle(cards[0].project, &mut folds);
        let filtered = drawer.rows(&cards, &groups, "idle", &folds);
        assert!(!hint.folder_busy(&filtered, 0, &groups, &cards));
        hint.clear();
        cards[0].running = true;
        assert!(hint.folder_busy(&filtered, 0, &groups, &cards));
    }

    #[test]
    fn collapsed_labels_follow_live_activity_without_moving_rows_or_leaking_search_hits() {
        let mut cards = [entry(0, 1, "one"), entry(1, 2, "other"), entry(2, 1, "two")];
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds = HashSet::from([cards[0].project]);
        let layout = drawer.rows(&cards, &groups, "", &folds);
        assert!(!layout.folder_busy(0, &groups, &cards));
        cards[2].running = true;
        assert!(layout.folder_busy(0, &groups, &cards));
        assert!(drawer.current(&layout));
        assert_eq!(layout.line(2, &groups), Some(Item(1)));
        let filtered = drawer.rows(&cards, &groups, "one", &folds);
        assert!(!filtered.folder_busy(0, &groups, &cards));
        drawer.toggle(cards[0].project, &mut folds);
        let closed = drawer.rows(&cards, &groups, "one", &folds);
        assert!(!closed.folder_busy(0, &groups, &cards));
        cards[0].running = true;
        assert!(closed.folder_busy(0, &groups, &cards));
        cards[0].running = false;
        assert!(!closed.folder_busy(0, &groups, &cards));
    }


    // The UI updates activity independently of the layout's title/position
    // proof. A cached negative must not hide a new run, even after a list
    // refresh that retained the exact same layout.
    #[test]
    fn wide_collapsed_activity_memo_follows_watch_and_catalog_edges() {
        let mut cards: Vec<_> = (0..512).map(|i| entry(i, 1, "title")).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let folds = HashSet::from([cards[0].project]);
        let layout = drawer.rows(&cards, &groups, "", &folds);
        assert!(!layout.folder_busy(0, &groups, &cards));
        assert_eq!(*layout.wide_busy.borrow(), [(0, false)]);

        let start = State {
            chat: cards[511].id.clone(), title: cards[511].title.clone(),
            run_id: Some("run".into()), ..Default::default()
        };
        let mut hint = SessionSummaryHint::default();
        let change = hint.apply(&mut cards, &start, None);
        assert!(!change.title_changed && change.running_changed);
        drawer.invalidate_activity();
        assert!(layout.folder_busy(0, &groups, &cards));
        assert_eq!(*layout.wide_busy.borrow(), [(0, true)]);
        let same = hint.apply(&mut cards, &start, Some(&start));
        assert!(!same.title_changed && !same.running_changed);
        assert!(drawer.current(&layout));

        let finish = State { run_id: None, ..start.clone() };
        let change = hint.apply(&mut cards, &finish, Some(&start));
        assert!(!change.title_changed && change.running_changed);
        drawer.invalidate_activity();
        assert!(!layout.folder_busy(0, &groups, &cards));

        let list: Vec<_> = cards.iter().enumerate().map(|(i, card)| Chat {
            id: card.id.clone(), title: card.title.clone(), workspace: card.workspace.clone(),
            project: card.project, archived: card.archived, running: i == 510, pending: 0, updated_at_ms: 0,
        }).collect();
        assert_eq!(refresh_session_cards(&mut cards, list, None), (false, false));
        drawer.invalidate_activity();
        assert!(layout.folder_busy(0, &groups, &cards));
        assert!(Rc::ptr_eq(&layout, &drawer.rows(&cards, &groups, "", &folds)));
    }

    #[test]
    fn wide_filtered_activity_cache_respects_matching_scattered_members() {
        let mut cards: Vec<_> = (0..1200).map(|i| entry(
            i, 1 + (i % 2) as u128, if i % 4 == 0 { "match" } else { "other" },
        )).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds = HashSet::from([cards[0].project]);
        let ordinary = drawer.rows(&cards, &groups, "", &folds);
        assert!(!ordinary.folder_busy(0, &groups, &cards));
        let _ = drawer.rows(&cards, &groups, "match", &folds);
        drawer.toggle(cards[0].project, &mut folds);
        let filtered = drawer.rows(&cards, &groups, "match", &folds);
        assert!(!drawer.current(&ordinary));
        assert!(!filtered.folder_busy(0, &groups, &cards));
        cards[1198].running = true; // same folder, excluded by query
        drawer.invalidate_activity();
        assert!(!filtered.folder_busy(0, &groups, &cards));
        cards[1196].running = true; // same folder, included by query
        drawer.invalidate_activity();
        assert!(filtered.folder_busy(0, &groups, &cards));
        cards[1196].running = false;
        drawer.invalidate_activity();
        assert!(!filtered.folder_busy(0, &groups, &cards));
        assert!(drawer.rows(&cards, &groups, "", &folds).folder_busy(0, &groups, &cards));
    }

    #[test]
    fn collapsed_activity_cache_is_bounded_and_does_not_scan_the_open_folder() {
        let cards: Vec<_> = (0..40 * 256).map(|i| entry(i, (i / 256 + 1) as u128, "title")).collect();
        let groups = session_groups(&cards);
        let mut drawer = SessionDrawer::default();
        let mut folds: HashSet<_> = cards.iter().map(|card| card.project).collect();
        folds.remove(&cards[0].project);
        let layout = drawer.rows(&cards, &groups, "", &folds);
        assert!(!layout.folder_busy(0, &groups, &cards));
        assert!(layout.wide_busy.borrow().is_empty());
        assert_eq!(layout.sections[1].row, 7); // project + preview + More
        for row in layout.sections[1].row..layout.len {
            assert!(!layout.folder_busy(row, &groups, &cards));
        }
        assert_eq!(layout.wide_busy.borrow().len(), 32);
        assert!(layout.wide_busy.borrow().capacity() <= 32);
        drawer.invalidate_activity();
        assert!(layout.wide_busy.borrow().is_empty());
    }

    #[test]
    fn folder_shortening_is_only_for_paint_not_search() {
        assert_eq!(project_caption("/"), "Проект");
        assert_eq!(project_caption(r"C:\dir\same\"), "same");
        let mut cards = [entry(0, 1, "title")];
        cards[0].workspace = "/parent/same/".into();
        assert_eq!(project_caption(&cards[0].workspace), "same");
        let groups = session_groups(&cards);
        let rows = SessionDrawer::default().rows(&cards, &groups, "parent", &HashSet::new());
        assert_eq!(rows.line(1, &groups), Some(Item(0)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn same_length_catalog_keeps_equal_text_but_not_stale_placement_or_activity() {
        let make = |id: &str, project: u128| Chat {
            id: id.into(),
            title: format!("Chat {id} has a recorded title"),
            workspace: "A shared human-readable workspace caption".into(),
            project: uuid::Uuid::from_u128(project),
            archived: false, running: false,
            pending: 0,
            updated_at_ms: 42,
        };
        let mut incoming = vec![make("a", 1), make("b", 2)];
        let state = State {
            chat: "a".into(),
            title: "Live title takes precedence over the saved title".into(),
            run_id: Some("run".into()),
            ..Default::default()
        };
        let mut cards = prepare_catalog::<Arc<str>>(incoming.clone());
        apply_watch_summary(&mut cards, &state, None);
        let title = cards[0].title.as_ptr();
        let workspace = cards[0].workspace.as_ptr();
        incoming[1].running = true;
        incoming[1].pending = 1;
        assert_eq!(refresh_session_cards(&mut cards, incoming.clone(), Some(&state)), (false, false));
        assert_eq!(cards[0].title.as_ptr(), title);
        assert_eq!(cards[0].workspace.as_ptr(), workspace);
        assert!(cards.iter().all(|card| card.running));
        assert_eq!(cards[1].pending, 1);

        incoming.swap(0, 1);
        assert_eq!(refresh_session_cards(&mut cards, incoming, Some(&state)), (true, true));
        assert_eq!(cards[0].id.as_ref(), "b");
        assert_eq!(cards[1].id.as_ref(), "a");
        assert_eq!(cards[1].title.as_ref(), state.title);
        assert_eq!(cards[0].workspace.as_ptr(), cards[1].workspace.as_ptr());
    }

    #[test]
    fn refresh_and_streaming_keep_opaque_ids_and_only_update_the_matching_row() {
        let original = |id: &str| Chat {
            id: id.into(),
            title: "Одинаковое длинное название чата".into(),
            workspace: "Общее отображаемое имя проекта".into(),
            project: Uuid::from_u128(7),
            archived: false, running: false,
            pending: 0,
            updated_at_ms: 0,
        };
        let mut entries = [
            SessionEntry::<Arc<str>>::from(original("A")),
            original("B").into(),
        ];
        let before = entries[0].title.clone();
        let unchanged = entries[1].title.clone();
        let opaque = entries[0].id.clone();
        let state = State {
            chat: "A".into(),
            title: before.to_string(),
            run_id: Some("run".into()),
            ..Default::default()
        };
        apply_watch_summary(&mut entries, &state, None);
        assert!(entries[0].running);
        assert!(Arc::ptr_eq(&entries[0].title, &before));
        assert!(Arc::ptr_eq(&entries[1].title, &unchanged));
        let renamed = State {
            title: "Новое название".into(),
            run_id: None,
            ..state.clone()
        };
        assert!(apply_watch_summary(&mut entries, &renamed, Some(&state)));
        assert_eq!(entries[0].title.as_ref(), renamed.title);
        assert!(!entries[0].running);
        assert!(Arc::ptr_eq(&entries[0].id, &opaque));
        assert!(Arc::ptr_eq(&entries[1].title, &unchanged));
        let stable = entries[0].title.clone();
        assert!(!apply_watch_summary(&mut entries, &renamed, Some(&renamed)));
        assert!(Arc::ptr_eq(&entries[0].title, &stable));
        let mut replaced = [
            SessionEntry::<Arc<str>>::from(original("B")),
            original("A").into(),
        ];
        apply_watch_summary(&mut replaced, &renamed, None);
        assert_eq!(replaced[0].id.as_ref(), "B");
        assert_eq!(replaced[1].title.as_ref(), renamed.title);
    }

    #[test]
    fn shared_caption_runs_keep_identity_and_split_on_a_real_label_change() {
        let row = |id: &str, workspace: &str| Chat {
            id: id.into(), title: "Test".into(), workspace: workspace.into(),
            project: Uuid::from_u128(1), archived: false, running: false, pending: 0, updated_at_ms: 0,
        };
        let a = "/long/workspace/path/with-a-shared-caption";
        let b = "/long/workspace/path/with-a-different-caption";
        let input = [row("a", a), row("b", a), row("c", a)];
        let mut cards = prepare_catalog::<Arc<str>>(input.to_vec());
        let held = cards[0].workspace.clone();
        assert!(Arc::ptr_eq(&held, &cards[2].workspace));
        assert_eq!(refresh_session_cards(&mut cards, input.to_vec(), None), (false, false));
        assert!(Arc::ptr_eq(&held, &cards[2].workspace));
        let mut split = input.to_vec();
        split[1].workspace = b.into();
        assert_eq!(refresh_session_cards(&mut cards, split, None), (false, true));
        assert_eq!(cards[1].workspace.as_ref(), b);
        assert!(Arc::ptr_eq(&held, &cards[2].workspace));
        assert_eq!(refresh_session_cards(&mut cards, input.to_vec(), None), (false, true));
        assert!(cards.iter().all(|row| Arc::ptr_eq(&held, &row.workspace)));
    }

    #[test]
    fn shared_workspace_is_exact_and_never_rebinds_a_session() {
        fn entry(id: &str, label: &str, project: u128) -> Chat {
            Chat {
                id: id.into(),
                title: "Толстая запись".into(),
                workspace: label.into(),
                project: Uuid::from_u128(project),
                archived: false, running: false,
                pending: 0,
                updated_at_ms: 0,
            }
        }
        let left = "Одинаковый workspace с длинной меткой";
        let renamed = "Переименованный workspace с длинной меткой";
        let rows = prepare_catalog::<Arc<str>>(vec![
            entry("a", left, 1),
            entry("b", left, 2),
            entry("c", renamed, 1),
            entry("d", left, 1),
        ]);
        assert_eq!(
            rows.iter().map(|row| row.id.as_ref()).collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
        assert_eq!(rows[2].workspace.as_ref(), renamed);
        assert!(Arc::ptr_eq(&rows[0].workspace, &rows[3].workspace));
        assert!(!Arc::ptr_eq(&rows[0].workspace, &rows[1].workspace));
    }
}

#[cfg(test)]
#[test]
fn cached_watch_summary_resolves_the_exact_first_session_after_catalog_refresh() {
    let row = |i: usize| Chat {
        id: format!("row-{i}"),
        title: format!("Title {i}"),
        workspace: "Workspace".into(),
        project: uuid::Uuid::from_u128(1),
        archived: false, running: false,
        pending: 0,
        updated_at_ms: 0,
    };
    let state = State {
        chat: "row-138".into(),
        title: "Watched initial".into(),
        run_id: Some("run".into()),
        ..Default::default()
    };
    let mut entries = prepare_catalog::<std::sync::Arc<str>>((0..140).map(row).collect());
    let mut hint = SessionSummaryHint::default();
    assert!(hint.apply(&mut entries, &state, None).title_changed);
    assert_eq!(hint.index.map(std::num::NonZeroUsize::get), Some(139));
    assert!(entries[138].running);

    // Same length and the old slot still has this ID, but the first
    // occurrence moved earlier. A catalog refresh must drop the hint.
    hint.clear();
    let mut refreshed = (0..140).map(row).collect::<Vec<_>>();
    refreshed[3].id = state.chat.clone();
    refresh_session_cards(&mut entries, refreshed, Some(&state));
    let renamed = State { title: "Watched replacement".into(), run_id: None, ..state.clone() };
    assert!(hint.apply(&mut entries, &renamed, Some(&state)).title_changed);
    assert_eq!(hint.index.map(std::num::NonZeroUsize::get), Some(4));
    assert_eq!(entries[3].title.as_ref(), "Watched replacement");
    assert_eq!(entries[138].title.as_ref(), "Title 138");

    let other = State { chat: "row-139".into(), title: "another".into(), ..State::default() };
    assert!(hint.apply(&mut entries, &other, Some(&renamed)).title_changed);
    assert_eq!(entries[139].title.as_ref(), "another");
    assert!(!hint.apply(&mut entries, &other, Some(&other)).title_changed);
    let missing = State { chat: "unknown".into(), ..other };
    assert!(!hint.apply(&mut entries, &missing, None).title_changed);
    assert!(hint.index.is_none());
}
