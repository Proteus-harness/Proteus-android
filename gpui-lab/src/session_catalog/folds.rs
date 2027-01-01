//! Only explicit drawer preferences, never the search tree, are durable. Desktop
//! assigns random addresses to folders, but chat UUIDs survive a host restart.
use super::{HashMap, HashSet, SessionDrawer, SessionEntry, SessionGroup, Uuid};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Folds {
    archive: bool,
    projects: Vec<Project>,
}

#[derive(Serialize, Deserialize)]
struct Project {
    id: Uuid,
    closed: bool,
    all: bool,
    anchors: Vec<Uuid>,
}

impl SessionDrawer {
    /// None: no write (temporary search). Empty: delete the old preference.
    pub fn save_folds<T: AsRef<str>>(
        &self,
        cards: &[SessionEntry<T>],
        groups: &[SessionGroup],
        closed: &HashSet<Uuid>,
    ) -> Option<String> {
        if !self.query.is_empty() {
            return None;
        }
        let mut projects = Vec::new();
        for group in groups {
            let Some(first) = group.index(0) else {
                continue;
            };
            let id = cards[first].project;
            let (closed, all) = (closed.contains(&id), self.expanded.contains(&id));
            if closed || all {
                // Keep a bounded sample, not a copy of the catalog. No captions,
                // paths or previews. The offline example has only a local ID.
                let anchors = group
                    .indexes()
                    .take(3)
                    .filter_map(|i| Uuid::parse_str(cards[i].id.as_ref()).ok())
                    .filter(|id| !id.is_nil())
                    .collect();
                projects.push(Project {
                    id,
                    closed,
                    all,
                    anchors,
                });
            }
        }
        if !self.archived && projects.is_empty() {
            return Some(String::new());
        }
        serde_json::to_string(&Folds {
            archive: self.archived,
            projects,
        })
        .ok()
    }

    /// Call only on a fresh catalog, not on each paint or activity update.
    pub fn restore_folds<T: AsRef<str>>(
        &mut self,
        saved: &str,
        cards: &[SessionEntry<T>],
        closed: &mut HashSet<Uuid>,
    ) {
        closed.clear();
        self.expanded.clear();
        self.archived = false;
        let Ok(folds) = serde_json::from_str::<Folds>(saved) else {
            return;
        };
        self.archived = folds.archive;
        if folds.projects.is_empty() {
            return;
        }
        // A single project can have thousands of rows. Only allocate one
        // entry per saved folder, never a map sized for the entire catalog.
        let mut missing: HashSet<_> = folds.projects.iter().map(|p| p.id).collect();
        for card in cards {
            missing.remove(&card.project);
            if missing.is_empty() {
                break;
            }
        }
        // Only index missing anchors when Desktop has actually changed IDs.
        let mut owners: HashMap<Uuid, Option<Uuid>> = folds
            .projects
            .iter()
            .filter(|p| missing.contains(&p.id))
            .flat_map(|p| p.anchors.iter().map(|&id| (id, None)))
            .collect();
        if !owners.is_empty() {
            for card in cards {
                if let Ok(id) = Uuid::parse_str(card.id.as_ref())
                    && let Some(owner) = owners.get_mut(&id)
                {
                    *owner = Some(card.project);
                }
            }
        }
        for p in folds.projects {
            let id = if !missing.contains(&p.id) {
                p.id
            } else {
                // Never guess by name, position, or a split project's rows.
                let mut candidates = p
                    .anchors
                    .iter()
                    .filter_map(|id| owners.get(id).copied().flatten());
                let Some(first) = candidates.next() else {
                    continue;
                };
                if candidates.any(|id| id != first) {
                    continue;
                }
                first
            };
            if p.closed {
                closed.insert(id);
            }
            if p.all {
                self.expanded.insert(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::session_groups, session_catalog::SessionLine};

    fn card(project: u128, chat: u128) -> SessionEntry<String> {
        SessionEntry {
            project: Uuid::from_u128(project),
            id: Uuid::from_u128(chat).to_string(),
            workspace: "private folder".into(),
            title: "private title".into(),
            archived: false,
            running: false,
            updated_at_ms: 0,
            pending: 0,
        }
    }

    #[test]
    fn opening_last_chat_does_not_expand_folder_and_search_does_not_persist() {
        let cards = [card(1, 10), card(2, 20), card(1, 11)];
        let groups = session_groups(&cards);
        let mut closed = HashSet::new();
        let mut drawer = SessionDrawer::default();
        drawer.toggle(cards[0].project, &mut closed);
        let saved = drawer.save_folds(&cards, &groups, &closed).unwrap();
        assert!(!saved.contains("private") && !saved.contains(&cards[1].id));
        let mut drawer = SessionDrawer::default();
        closed.clear();
        drawer.restore_folds(&saved, &cards, &mut closed);
        drawer.select(Some(&cards[0].id));
        let list = drawer.rows(&cards, &groups, "", &closed);
        assert!(matches!(
            list.line(0, &groups),
            Some(SessionLine::Project {
                open: false,
                count: 2,
                ..
            })
        ));
        assert_eq!(list.first_visible_hit(), Some(1));
        let hits = drawer.rows(&cards, &groups, "private", &closed);
        assert_eq!(hits.first_visible_hit(), Some(0));
        drawer.toggle(cards[1].project, &mut closed);
        drawer.more(None);
        assert!(drawer.save_folds(&cards, &groups, &closed).is_none());
        drawer.clear_search();
        assert_eq!(drawer.save_folds(&cards, &groups, &closed), Some(saved));
        drawer.toggle(cards[0].project, &mut closed);
        assert_eq!(
            drawer.save_folds(&cards, &groups, &closed).as_deref(),
            Some("")
        );
    }

    #[test]
    fn restart_reconciles_unique_chat_membership_not_titles_or_indexes() {
        let cards = [card(1, 10), card(2, 20), card(1, 11), card(1, 12)];
        let mut drawer = SessionDrawer::default();
        let mut closed = HashSet::from([cards[0].project]);
        drawer.more(Some(cards[0].project));
        drawer.more(None);
        let saved = drawer
            .save_folds(&cards, &session_groups(&cards), &closed)
            .unwrap();
        let mut fresh = SessionDrawer::default();
        let next = [card(9, 20), card(8, 12), card(8, 11)];
        fresh.restore_folds(&saved, &next, &mut closed);
        assert_eq!(closed, HashSet::from([next[1].project]));
        assert_eq!(fresh.expanded, closed);
        assert!(fresh.archived);
        fresh.restore_folds(&saved, &[card(9, 11), card(8, 10)], &mut closed);
        assert!(closed.is_empty() && fresh.expanded.is_empty());
        fresh.restore_folds(&saved, &[card(7, 90)], &mut closed);
        assert!(closed.is_empty());
        fresh.restore_folds(&saved, &[card(1, 90)], &mut closed);
        assert_eq!(closed, HashSet::from([cards[0].project]));
        fresh.restore_folds("{", &cards, &mut closed);
        assert!(closed.is_empty() && fresh.expanded.is_empty() && !fresh.archived);
    }
}
