//! Only explicit drawer preferences, never the search tree, are durable. Desktop
//! assigns random addresses to folders, but chat UUIDs survive a host restart.
use super::{HashMap, HashSet, SessionDrawer, SessionEntry, SessionGroup, Uuid};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Folds {
    archive: bool,
    projects: Vec<Project>,
    // Session addresses are opaque (including the offline preview ID).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pinned_chats: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Project {
    id: Uuid,
    closed: bool,
    all: bool,
    anchors: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
}

impl SessionDrawer {
    /// None: no write (temporary search). Empty: delete the old preference.
    pub fn save_folds<T: AsRef<str>>(
        &self,
        cards: &[SessionEntry<T>],
        groups: &[SessionGroup],
        closed: &HashSet<Uuid>,
    ) -> Option<String> {
        if self.search_preview.is_some() || !self.query.is_empty() {
            return None;
        }
        self.save_preferences(cards, groups, closed)
    }

    /// A pin made from search is durable, but must save only the normal
    /// disclosures, never the current search's collapsed projects/archive.
    pub fn save_preferences<T: AsRef<str>>(
        &self,
        cards: &[SessionEntry<T>],
        groups: &[SessionGroup],
        closed: &HashSet<Uuid>,
    ) -> Option<String> {
        let mut projects = Vec::new();
        for group in groups {
            let Some(first) = group.index(0) else {
                continue;
            };
            let id = cards[first].project;
            let (closed, all) = (closed.contains(&id), self.expanded.contains(&id));
            let pinned = self.project_pinned(id);
            if closed || all || pinned {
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
                    pinned,
                });
            }
        }
        if !self.archived && projects.is_empty() && self.pinned_chats.is_empty() {
            return Some(String::new());
        }
        let mut pinned_chats: Vec<_> = self.pinned_chats.iter().cloned().collect();
        pinned_chats.sort_unstable();
        serde_json::to_string(&Folds {
            archive: self.archived,
            projects,
            pinned_chats,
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
        self.invalidate();
        closed.clear();
        self.pinned_chats.clear();
        self.pinned_projects.clear();
        self.expanded.clear();
        self.archived = false;
        let Ok(folds) = serde_json::from_str::<Folds>(saved) else {
            return;
        };
        self.archived = folds.archive;
        if !folds.pinned_chats.is_empty() {
            let mut wanted: HashSet<_> = folds.pinned_chats.into_iter().collect();
            for card in cards {
                if let Some(id) = wanted.take(card.id.as_ref()) {
                    self.pinned_chats.insert(id);
                    if wanted.is_empty() { break; }
                }
            }
        }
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
            if p.pinned {
                self.pinned_projects.insert(id);
            }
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
    use crate::{catalog::session_groups, session_catalog::{DrawerTarget, SessionLine}};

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
    fn old_folds_accept_pins_and_migrate_them_by_membership_not_label() {
        let cards = [card(1, 10), card(2, 20), card(1, 11)];
        let project = cards[0].project;
        let legacy = format!(r#"{{"archive":true,"projects":[{{"id":"{project}","closed":true,"all":true,"anchors":[]}}]}}"#);
        let mut drawer = SessionDrawer::default();
        let mut closed = HashSet::new();
        drawer.restore_folds(&legacy, &cards, &mut closed);
        assert!(closed.contains(&project) && drawer.archived && drawer.expanded.contains(&project));
        assert!(!drawer.project_pinned(project));
        let groups = session_groups(&cards);
        drawer.begin_search(&closed);
        drawer.rows(&cards, &groups, "  ", &closed);
        drawer.toggle(project, &mut closed);
        drawer.more(Some(project));
        drawer.more(None);
        assert!(drawer.save_folds(&cards, &groups, &closed).is_none());
        assert!(closed.contains(&project) && drawer.expanded.contains(&project) && drawer.archived);
        drawer.rows(&cards, &groups, "private", &closed);
        drawer.toggle(cards[1].project, &mut closed);
        drawer.more(None);
        drawer.toggle_pin(&DrawerTarget::Project(project));
        drawer.toggle_pin(&DrawerTarget::Chat(cards[2].id.clone()));
        let saved = drawer.save_preferences(&cards, &groups, &closed).unwrap();
        assert!(!saved.contains("private"));
        let next = [card(9, 20), card(8, 11), card(8, 10)];
        drawer.restore_folds(&saved, &next, &mut closed);
        assert_eq!(closed, HashSet::from([next[1].project]));
        assert_eq!(drawer.expanded, closed);
        assert!(drawer.archived && drawer.project_pinned(next[1].project));
        assert!(!drawer.project_pinned(project) && drawer.chat_pinned(&next[1].id));
        drawer.restore_folds(&saved, &[card(8, 10), card(9, 11)], &mut closed);
        assert!(drawer.pinned_projects.is_empty()); // ambiguous split, chat still known
        assert!(drawer.chat_pinned(&next[1].id));
        drawer.restore_folds("", &cards, &mut closed);
        assert!(drawer.pinned_chats.is_empty() && drawer.pinned_projects.is_empty());
    }

    #[test]
    fn offline_pins_survive_and_unpin_clears_the_last_preference() {
        let mut preview = card(0, 0);
        preview.id = "local-example".into();
        let cards = [preview];
        let groups = session_groups(&cards);
        let mut closed = HashSet::new();
        let mut drawer = SessionDrawer::default();
        let project = DrawerTarget::Project(Uuid::nil());
        let chat = DrawerTarget::Chat(cards[0].id.clone());
        drawer.toggle_pin(&project);
        drawer.toggle_pin(&chat);
        let saved = drawer.save_folds(&cards, &groups, &closed).unwrap();
        let mut fresh = SessionDrawer::default();
        fresh.restore_folds(&saved, &cards, &mut closed);
        assert!(fresh.project_pinned(Uuid::nil()) && fresh.chat_pinned("local-example"));
        fresh.toggle_pin(&project);
        fresh.toggle_pin(&chat);
        assert_eq!(fresh.save_folds(&cards, &groups, &closed).as_deref(), Some(""));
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
