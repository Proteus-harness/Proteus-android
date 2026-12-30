//! Desktop's activity rules for the part of a run exposed by the phone wire.
use crate::{
    appearance::Motion,
    session::ToolStatus,
    wire::{Message, Role},
};
use std::time::{Duration, Instant};

pub(crate) fn full_motion(mode: Motion, reduced: bool, system: bool) -> bool {
    mode == Motion::Full && !reduced && system
}

/// A measured row or a zero-area intersection isn't a visible indicator.
/// The run clock is information, not motion: it still ticks once per second.
pub(crate) fn needs_tick(
    foreground: bool, width: f32, height: f32, moving: bool, clock: bool,
) -> bool {
    foreground && width > 0. && height > 0. && (moving || clock)
}

/// One 1.2 s turn, sampled at Desktop's 30 Hz. Keep full turns out of f32,
/// and use absolute deadlines: a delayed frame skips ticks, never replays them.
pub(crate) fn sweep(elapsed: Duration) -> (f32, Duration) {
    #[cfg(target_os = "android")]
    const PERIOD: u64 = crate::ui::motion::busy_indicator::PERIOD.as_nanos() as u64;
    #[cfg(not(target_os = "android"))]
    const PERIOD: u64 = 1_200_000_000;
    const FRAMES: u64 = 36;
    let ns = (elapsed.as_nanos() % u128::from(PERIOD)) as u64;
    let fraction = (ns as f64 / PERIOD as f64) as f32;
    let frame = ns * FRAMES / PERIOD;
    let next = ((frame + 1) * PERIOD).div_ceil(FRAMES);
    let phase = if fraction == 1. { 0. } else { fraction };
    (phase, Duration::from_nanos(next - ns))
}

pub(crate) fn run_seconds(start: Instant, frame: Instant) -> (u64, Instant) {
    let seconds = frame.saturating_duration_since(start).as_secs();
    (seconds, start + Duration::from_secs(seconds + 1))
}

/// Called on a snapshot, never on animation frames. Summary prose is not
/// a tool name or an authoritative phase of a run.
pub(crate) fn caption(live: &[Message]) -> (&str, bool) {
    let mut last = true;
    for row in live.iter().rev().filter(|m| !m.id.starts_with("queued-")) {
        if matches!(row.role, Role::Tool)
            && ToolStatus::for_message(row) == ToolStatus::Running
            && let Some(name) = row.tool_name.as_deref().filter(|s| !s.is_empty())
        {
            let text = if name == "code_mode" { "Code Mode" } else { name };
            return (text, last && row.child.is_none());
        }
        last = false;
    }
    ("Думаю", false)
}

/// Exactly one owner for the caption. The stopwatch belongs only to a live
/// compact chain, whether its members are expanded or not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Placement {
    Header,
    LastTool,
    Footer,
}

pub(crate) fn placement(chain_open: Option<bool>, inline: bool) -> (Placement, bool) {
    let owner = match (chain_open, inline) {
        (Some(false), _) => Placement::Header,
        (_, true) => Placement::LastTool,
        _ => Placement::Footer,
    };
    (owner, chain_open.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{session::Thread, wire::State};

    fn tool(id: &str, name: &str, status: &str) -> Message {
        serde_json::from_value(serde_json::json!({
            "id": id, "role": "tool", "text": "", "streaming": false,
            "tool_name": name, "tool_status": status
        })).unwrap()
    }

    #[test]
    fn latest_running_tool_wins_and_the_queue_is_not_a_caption() {
        let mut rows = vec![
            tool("1", "read_file", "running"),
            tool("2", "code_mode", "approved"),
            serde_json::from_value(serde_json::json!({
                "id": "queued-9", "role": "user", "text": "В очереди · Дальше", "streaming": false
            })).unwrap(),
        ];
        assert_eq!(caption(&rows), ("Code Mode", true));
        rows[1].tool_status = Some("failed".into());
        assert_eq!(caption(&rows), ("read_file", false));
        rows[0].tool_status = Some("interrupted".into());
        assert_eq!(caption(&rows), ("Думаю", false));
        assert_eq!(caption(&[]), ("Думаю", false));
    }

    #[test]
    fn one_caption_and_seconds_only_on_a_compact_chain() {
        use Placement::*;
        assert_eq!(placement(None, false), (Footer, false));
        assert_eq!(placement(None, true), (LastTool, false));
        assert_eq!(placement(Some(false), false), (Header, true));
        assert_eq!(placement(Some(false), true), (Header, true));
        assert_eq!(placement(Some(true), true), (LastTool, true));
        assert_eq!(placement(Some(true), false), (Footer, true));
    }

    #[test]
    fn root_time_is_not_caption_age_or_number_of_repaints() {
        let start = Instant::now();
        let mut thread = Thread::default();
        let mut state = State { run_id: Some("run".into()), ..State::default() };
        thread.replace(state.clone());
        assert!(thread.thinking());
        let sec = Duration::from_secs(1);
        assert_eq!(run_seconds(start, start), (0, start + sec));
        assert_eq!(run_seconds(start, start + sec - Duration::from_nanos(1)), (0, start + sec));
        state.messages.push(serde_json::from_value(serde_json::json!({
            "id": "reply", "role": "assistant", "text": "Ответ", "streaming": true
        })).unwrap());
        thread.replace(state.clone());
        assert!(!thread.thinking());
        state.messages[0].streaming = false;
        thread.replace(state);
        assert!(thread.thinking());
        let resumed = start + Duration::from_millis(12_450);
        assert_eq!(run_seconds(start, resumed), (12, start + sec * 13));
        assert_eq!(run_seconds(start, start + sec * 13), (13, start + sec * 14));
    }

    #[test]
    fn only_visible_full_motion_ticks_but_seconds_ignore_motion() {
        for mode in [Motion::Full, Motion::Reduced, Motion::Off] {
            for reduced in [false, true] {
                for system in [false, true] {
                    let moving = full_motion(mode, reduced, system);
                    assert_eq!(needs_tick(true, 1., 1., moving, false),
                        mode == Motion::Full && !reduced && system);
                    assert!(needs_tick(true, 1., 1., moving, true));
                    for clock in [false, true] {
                        assert!(!needs_tick(false, 1., 1., moving, clock));
                        assert!(!needs_tick(true, 0., 1., moving, clock));
                        assert!(!needs_tick(true, 1., 0., moving, clock));
                    }
                }
            }
        }
    }

    #[test]
    fn sweep_visits_each_frame_without_drift_or_lost_precision() {
        let mut at = Duration::ZERO;
        for frame in 0..36 {
            let (phase, wait) = sweep(at);
            assert!((phase - frame as f32 / 36.).abs() < 1e-6);
            assert!(matches!(wait.as_nanos(), 33_333_333 | 33_333_334));
            at += wait;
        }
        assert_eq!(at, Duration::from_millis(1200));
        assert_eq!(sweep(at), sweep(Duration::ZERO));
        assert!(sweep(at - Duration::from_nanos(1)).0 < 1.);
        let long = Duration::from_secs(86400 * 365);
        assert_eq!(sweep(long + Duration::from_millis(600)).0, 0.5);
        assert_eq!(sweep(long + Duration::from_millis(995)).1, Duration::from_millis(5));
    }
}
