//! Presentation-owned catalog strings. Prepare them once when the catalog
//! changes, then share IDs, text and accessible names with the painted rows.
use crate::wire::{Chat, State};
use std::{collections::HashMap, num::NonZeroUsize};
use uuid::Uuid;

pub(crate) struct SessionEntry<T> {
    pub id: T,
    pub title: T,
    pub workspace: T,
    pub project: Uuid,
    pub running: bool,
    pub pending: usize,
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
            card.id = chat.id.into();
        }
        projects_changed |= card.project != chat.project;
        card.project = chat.project;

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

/// One successful, exact lookup in the currently maintained catalog.
/// Invalidate before replacing its rows or changing their IDs/order: a
/// verified hit must still be the first occurrence of this opaque ID.
#[derive(Default)]
pub(crate) struct SessionSummaryHint(Option<NonZeroUsize>);

impl SessionSummaryHint {
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    pub(crate) fn apply<T>(
        &mut self,
        chats: &mut [SessionEntry<T>],
        state: &State,
        previous: Option<&State>,
    ) -> bool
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
            return false;
        }
        let summary = if chats.len() < 128 {
            chats.iter_mut().find(|s| s.id.as_ref() == state.chat)
        } else {
            let index = self.0.map(|slot| slot.get() - 1)
                .filter(|&i| chats.get(i).is_some_and(|s| s.id.as_ref() == state.chat))
                .or_else(|| chats.iter().position(|s| s.id.as_ref() == state.chat));
            self.0 = index.and_then(|i| NonZeroUsize::new(i + 1));
            index.map(|i| &mut chats[i])
        };
        let Some(summary) = summary else { return false };
        let title_changed = summary.title.as_ref() != state.title;
        if title_changed {
            summary.title = T::from(state.title.as_str());
        }
        summary.running = running;
        summary.pending = pending;
        title_changed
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
    SessionSummaryHint::default().apply(chats, state, previous)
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
            running: false,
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
            running: false,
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
            project: Uuid::from_u128(1), running: false, pending: 0, updated_at_ms: 0,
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
                running: false,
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
        running: false,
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
    assert!(hint.apply(&mut entries, &state, None));
    assert_eq!(hint.0.map(std::num::NonZeroUsize::get), Some(139));
    assert!(entries[138].running);

    // Same length and the old slot still has this ID, but the first
    // occurrence moved earlier. A catalog refresh must drop the hint.
    hint.clear();
    let mut refreshed = (0..140).map(row).collect::<Vec<_>>();
    refreshed[3].id = state.chat.clone();
    refresh_session_cards(&mut entries, refreshed, Some(&state));
    let renamed = State { title: "Watched replacement".into(), run_id: None, ..state.clone() };
    assert!(hint.apply(&mut entries, &renamed, Some(&state)));
    assert_eq!(hint.0.map(std::num::NonZeroUsize::get), Some(4));
    assert_eq!(entries[3].title.as_ref(), "Watched replacement");
    assert_eq!(entries[138].title.as_ref(), "Title 138");

    let other = State { chat: "row-139".into(), title: "another".into(), ..State::default() };
    assert!(hint.apply(&mut entries, &other, Some(&renamed)));
    assert_eq!(entries[139].title.as_ref(), "another");
    assert!(!hint.apply(&mut entries, &other, Some(&other)));
    let missing = State { chat: "unknown".into(), ..other };
    assert!(!hint.apply(&mut entries, &missing, None));
    assert!(hint.0.is_none());
}
