//! Public, numeric-only projection for Android's foreground notification.
//! A snapshot is a bounded tail, not a cumulative tool log. Count *active*
//! calls, never infer a total from how many old rows happen to fit.
use crate::{
    remote::Action,
    session::ToolStatus,
    wire::{Prompt, Role, State},
};

// JNI contract with DesktopSession. Never send labels, paths or chat/run IDs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Phase {
    #[default]
    Idle = 0,
    Thinking = 1,
    Tools = 2,
    Writing = 3,
    Approval = 4,
    Input = 5,
    Desktop = 6,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reading {
    pub ticket: i64,
    pub phase: Phase,
    pub tools: i32,
    pub queued: i32,
    pub context: Option<i32>,
    pub output: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Progress {
    run: Option<String>,
    last: Reading,
    claimed: bool,
}

impl Progress {
    /// One tracker per validated root subscription. A new action ticket is
    /// needed even if another run follows immediately, without an idle frame.
    pub(crate) fn observe(&mut self, state: &State) -> Option<Reading> {
        let mut next = Reading::default();
        let run = state.run_id.as_deref().filter(|id| !id.is_empty());
        if run != self.run.as_deref() {
            self.run = run.map(str::to_owned);
            self.claimed = false;
            if run.is_some() {
                next.ticket = (uuid::Uuid::new_v4().as_u128() as i64 & i64::MAX).max(1);
            }
        } else {
            next.ticket = self.last.ticket;
        }
        if run.is_some() {
            let mut writing = false;
            for row in state.messages.iter().rev().take_while(|m| m.turn.is_none()) {
                match row.role {
                    Role::Tool if ToolStatus::for_message(row) == ToolStatus::Running => {
                        next.tools += 1;
                    }
                    Role::Assistant if row.streaming => writing = true,
                    _ => {}
                }
            }
            next.phase = if writing {
                Phase::Writing
            } else if next.tools > 0 {
                Phase::Tools
            } else {
                Phase::Thinking
            };
            next.queued = state
                .queue_controls
                .values()
                .filter(|q| !q.retained)
                .count() as i32;
            next.context = state.context.as_ref().and_then(|c| {
                let max = u64::from(c.max.filter(|&n| n > 0)?);
                Some(((u64::from(c.used) * 100 + max / 2) / max).min(100) as i32)
            });
            next.output = state
                .live_usage
                .as_ref()
                .and_then(|usage| usage.output_tokens);
        }
        // Requests take priority over a thinking indicator. Older hosts can
        // send one without an active run: no stopwatch or Stop in that case.
        next.phase = match state.requests.first() {
            Some(Prompt::Approval { .. }) => Phase::Approval,
            Some(Prompt::Input { .. }) => Phase::Input,
            Some(Prompt::Desktop { .. }) => Phase::Desktop,
            None => next.phase,
        };
        if next == self.last {
            return None;
        }
        self.last = next;
        Some(next)
    }

    /// Consume the exact displayed action once. An uncertain RPC is never
    /// replayed, and Core also rejects a completed or superseded run ID.
    pub(crate) fn claim(&mut self, ticket: i64) -> Option<Action> {
        if ticket == 0 || ticket != self.last.ticket || self.claimed {
            return None;
        }
        self.claimed = true;
        Some(Action::Cancel(self.run.clone()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn running() -> State {
        serde_json::from_value(json!({
            "chat":"abc", "title":"private", "run_id":"turn-A", "truncated":true,
            "messages":[
                {"id":"old", "role":"tool", "text":"", "streaming":true},
                {"id":"end", "role":"assistant", "text":"", "streaming":false, "turn":{}},
                {"id":"1", "role":"tool", "text":"path", "tool_status":"running", "streaming":false},
                {"id":"2", "role":"tool", "text":"secret", "tool_status":"completed", "streaming":false},
                {"id":"3", "role":"reasoning", "text":"", "streaming":true}
            ], "requests":[], "context":{"used":37,"max":80}, "live_usage":{"output_tokens":42},
            "queue_controls": {
              "00000000-0000-0000-0000-000000000001":{"editable":true,"retained":false},
              "00000000-0000-0000-0000-000000000002":{"editable":true,"retained":true}
            }
        })).unwrap()
    }

    #[test]
    fn progress_ignores_prose_and_old_tools_and_keeps_one_ticket_across_phases() {
        let mut monitor = Progress::default();
        let mut state = running();
        let first = monitor.observe(&state).unwrap();
        assert_eq!(first.phase, Phase::Tools);
        assert_eq!(
            (first.tools, first.queued, first.context, first.output),
            (1, 1, Some(46), Some(42))
        );
        state.messages[4].text.push_str("private delta");
        assert_eq!(monitor.observe(&state), None);
        state.messages[4].role = Role::Assistant;
        assert_eq!(monitor.observe(&state).unwrap().phase, Phase::Writing);
        state.requests.push(Prompt::Approval {
            id: "id".into(),
            title: "".into(),
            detail: "".into(),
        });
        let waiting = monitor.observe(&state).unwrap();
        assert_eq!(waiting.phase, Phase::Approval);
        assert_eq!(first.ticket, waiting.ticket);
        state.run_id = None;
        let prompt = monitor.observe(&state).unwrap();
        assert_eq!(prompt.phase, Phase::Approval);
        assert_eq!(prompt.ticket, 0);
        assert!(monitor.claim(first.ticket).is_none());
        assert_eq!(monitor.observe(&State::default()), Some(Reading::default()));
    }

    #[test]
    fn no_duplicate_or_stale_stop_even_on_reconnect_and_direct_run_replacement() {
        let mut monitor = Progress::default();
        let mut state = running();
        let first = monitor.observe(&state).unwrap().ticket;
        state.run_id = Some("turn-B".into());
        let second = monitor.observe(&state).unwrap().ticket;
        assert_ne!(first, second);
        assert!(monitor.claim(first).is_none());
        assert!(matches!(monitor.claim(second), Some(Action::Cancel(id)) if id == "turn-B"));
        assert!(monitor.claim(second).is_none());
        let mut next = Progress::default();
        next.observe(&state);
        assert!(next.claim(second).is_none());
        assert!(next.claim(0).is_none());
    }
}
