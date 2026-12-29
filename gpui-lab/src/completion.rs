//! One detector per validated root watch, never seeded from a cached
//! transcript. A reconnect starts fresh, even for the same chat.
use crate::wire::State;

#[derive(Default)]
pub(crate) struct Completion {
    running: bool,
}

impl Completion {
    pub(crate) fn observe(&mut self, state: &State, background: bool) -> bool {
        // Consume foreground edges too: minimizing after a completion must
        // not turn the next identical snapshot into a notification.
        let was_running = self.running;
        self.running = state.run_id.is_some();
        was_running && !self.running && state.requests.is_empty() && background
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{watch::Inbox, wire::Prompt};

    fn running(id: &str) -> State {
        State {
            run_id: Some(id.into()),
            ..State::default()
        }
    }

    #[test]
    fn only_the_first_terminal_snapshot_of_each_run_notifies() {
        let mut watch = Completion::default();
        let idle = State::default();
        assert!(!watch.observe(&idle, true));
        assert!(!watch.observe(&idle, true));
        for id in ["one", "two"] {
            assert!(!watch.observe(&running(id), false));
            assert!(!watch.observe(&running(id), true));
            assert!(watch.observe(&idle, true));
            assert!(!watch.observe(&idle, true));
        }
    }

    #[test]
    fn foreground_completion_is_consumed_not_replayed() {
        let mut watch = Completion::default();
        assert!(!watch.observe(&running("a"), true));
        assert!(!watch.observe(&State::default(), false));
        assert!(!watch.observe(&State::default(), true));
    }

    #[test]
    fn replacement_watch_does_not_inherit_an_unfinished_run() {
        let mut old = Completion::default();
        assert!(!old.observe(&running("old"), true));
        let mut replacement = Completion::default();
        assert!(!replacement.observe(&State::default(), true));
    }

    #[test]
    fn run_replacement_and_waiting_for_input_are_not_completion() {
        let mut watch = Completion::default();
        assert!(!watch.observe(&running("a"), true));
        assert!(!watch.observe(&running("b"), true));
        let waiting = State {
            requests: vec![Prompt::Desktop {
                id: "input".into(),
                title: String::new(),
            }],
            ..State::default()
        };
        assert!(!watch.observe(&waiting, true));
        assert!(!watch.observe(&State::default(), true));
    }

    #[test]
    fn background_edges_survive_coalescing_without_extra_wakes() {
        let (inbox, rx) = Inbox::new();
        let mut watch = Completion::default();
        let mut count = 0;
        for state in [running("a"), State::default(), State::default(), running("b")] {
            if watch.observe(&state, true) {
                count += 1;
            }
            inbox.publish(Ok(state)).unwrap();
        }
        assert_eq!(count, 1);
        assert_eq!(rx.len(), 1);
        assert_eq!(inbox.take().0.unwrap().run_id.as_deref(), Some("b"));
    }
}
