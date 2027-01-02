//! Addresses outlive a row paint, never a PC visit or a layout replacement.
#[cfg(target_os = "android")]
use super::{Rc, SessionLayout};
use super::{SessionDrawer, SessionEntry, Uuid};
#[cfg(target_os = "android")]
use crate::animation::Layer;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DrawerTarget {
    Project(Uuid),
    Chat(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawerAction {
    Last,
    Pin,
    New,
    Copy,
}

impl DrawerTarget {
    pub fn actions(&self, pinned: bool, create: bool) -> Vec<(DrawerAction, &'static str)> {
        use DrawerAction::*;
        match self {
            Self::Project(_) => {
                let mut actions = vec![
                    (Last, "Открыть последний чат"),
                    (
                        Pin,
                        if pinned {
                            "Открепить проект"
                        } else {
                            "Закрепить проект"
                        },
                    ),
                ];
                if create {
                    actions.push((New, "Новый чат"));
                }
                actions
            }
            Self::Chat(_) => vec![
                (
                    Pin,
                    if pinned {
                        "Открепить"
                    } else {
                        "Закрепить сверху"
                    },
                ),
                (Copy, "Копировать название"),
            ],
        }
    }

    /// A project's last chat is the most recent live member, not the first
    /// pin or the first search hit. Ties use original catalog order.
    pub fn resolve<T: AsRef<str>>(&self, cards: &[SessionEntry<T>]) -> Option<usize> {
        match self {
            Self::Project(id) => cards
                .iter()
                .enumerate()
                .filter(|(_, card)| !card.archived && card.project == *id)
                .min_by_key(|(_, card)| std::cmp::Reverse(card.updated_at_ms))
                .map(|(i, _)| i),
            Self::Chat(id) => cards
                .iter()
                .position(|card| card.id.as_ref() == id.as_str()),
        }
    }
}

#[cfg(target_os = "android")]
pub(crate) struct SessionMenu<A> {
    pub visit: u64,
    pub target: Rc<DrawerTarget>,
    pub layout: Rc<SessionLayout>,
    pub anchor: A,
    pub open: bool,
    pub layer: Layer<()>,
}

impl SessionDrawer {
    pub fn matches_query(&self, query: &str) -> bool {
        self.query == query.trim()
    }
}
