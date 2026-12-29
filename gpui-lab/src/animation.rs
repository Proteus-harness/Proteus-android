//! Transition clocks independent of Android's frame scheduler. The same
//! presence curve drives a disclosure in either direction, including retaps.
use crate::session::{Row, Thread};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[path = "activity.rs"]
pub(crate) mod activity;

pub(crate) mod jump {
    use super::{Frame, Layer, Thread};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Glyph {
        Arrow,
        Still,
        Wave,
    }

    // An outgoing surface keeps its last glyph, but no longer owns a tick.
    // Include the outgoing panel too, until the overlay actually unmounts.
    pub(crate) fn glyph<T>(
        thread: &Thread, live: bool, shown: bool, panel: &Layer<T>, frame: Frame<()>,
    ) -> Glyph {
        // Thread::busy spans preparation, tool calls, and streaming.
        if !live || !thread.busy() {
            Glyph::Arrow
        } else if !shown || panel.mounted.is_some() || frame.closing || frame.opacity <= 0. {
            Glyph::Still
        } else {
            Glyph::Wave
        }
    }

    pub(crate) fn lift(phase: Option<f32>, index: usize) -> f32 {
        let Some(phase) = phase else { return 0. };
        include!("../../branding/wave_lift.rs")
    }
}

include!("../../branding/timing.rs");
include!("../../branding/presence.rs");

pub(crate) fn ease_enter(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

/// The UI owns input and focus; this retains only a drawing key, never a
/// popup tree, its event handlers or a second copy of the chat.
pub(crate) struct Layer<T> {
    mounted: Option<T>,
    presence: Presence,
}

impl<T> Default for Layer<T> {
    fn default() -> Self {
        Self {
            mounted: None,
            presence: Presence::default(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Frame<T> {
    pub value: T,
    pub opacity: f32,
    pub closing: bool,
    pub running: bool,
}

impl<T: Copy> Layer<T> {
    pub fn frame(&mut self, current: Option<T>, play: bool, now: Instant) -> Option<Frame<T>> {
        let value = current.or(self.mounted)?;
        let open = current.is_some();
        let target = destination(open);
        let opacity = if play {
            self.presence.target(open, now);
            self.presence.sample(now)
        } else {
            // Snapping cannot use the discarded intermediate opacity.
            // Still advance the clock anchor only on an open-state change.
            if self.presence.open != open {
                self.presence.open = open;
                self.presence.at = now;
            }
            self.presence.from = target;
            target
        };
        if !open && opacity == 0. {
            self.mounted = None;
            return None;
        }
        self.mounted = Some(value);
        Some(Frame {
            value,
            opacity,
            closing: !open,
            running: opacity != target,
        })
    }
}

/// Scroll only through a short measured stretch of the virtual list. Never
/// walk unloaded rows to estimate the distance to the live tail.
pub(crate) struct Glide {
    started: Instant,
    distance: f32,
    applied: f32,
    gesture: u64,
    quick: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    Scroll(f32),
    Finish,
    Cancel,
}

impl Glide {
    pub fn new(distance: f32, viewport: f32, gesture: u64, now: Instant) -> Option<Self> {
        if distance <= 1. || distance > viewport * 2. {
            return None;
        }
        Some(Self {
            started: now,
            quick: distance < viewport,
            distance,
            applied: 0.,
            gesture,
        })
    }

    pub fn step(&mut self, gesture: u64, play: bool, now: Instant) -> Step {
        if gesture != self.gesture {
            return Step::Cancel;
        }
        if !play {
            return Step::Finish;
        }
        // These are the only two glide durations. Keeping the choice lets
        // each float conversion be folded while the deadline stays exact.
        let (duration, seconds) = if self.quick {
            (BASE, BASE.as_secs_f32())
        } else {
            (SLOW, SLOW.as_secs_f32())
        };
        let elapsed = now.saturating_duration_since(self.started);
        if elapsed >= duration {
            return Step::Finish;
        }
        // Use the precise Duration for the deadline, then the same rounded
        // progress as Tween::linear. A float can reach 1 before this deadline.
        let progress = (elapsed.as_secs_f32() / seconds).min(1.);
        let offset = self.distance * ease_enter(progress);
        let delta = offset - self.applied;
        self.applied = offset;
        Step::Scroll(delta)
    }
}

/// The chat already owns the desired state. Keep only the clocks currently
/// in flight, not an animation per (potentially archived) message.
#[derive(Default)]
pub(crate) struct Disclosures {
    active: HashMap<String, Disclosure>,
    // An explicit tap may precede its body by an arbitrary RPC delay.
    // Waiting owns no clock, list index or animation frame.
    awaiting_body: HashSet<String>,
    settled: DirtyRows,
}

struct Disclosure {
    clock: Presence,
    earliest_row: usize,
    exact: bool,
    duration_secs: f32,
}

impl Disclosure {
    fn sample(&self, now: Instant) -> f32 {
        let target = destination(self.clock.open);
        let distance = target - self.clock.from;
        if distance == 0. {
            return target;
        }
        // Match Presence's interpolation, including its rounded Duration.
        // Only the duration conversion is moved out of the sampled frame.
        let elapsed = now.saturating_duration_since(self.clock.at).as_secs_f32();
        self.clock.from + distance * ease_enter((elapsed / self.duration_secs).min(1.))
    }

    fn refresh_duration(&mut self) {
        let distance = (destination(self.clock.open) - self.clock.from).abs();
        self.duration_secs = SLOW.mul_f32(distance).as_secs_f32();
    }
}

#[derive(Default)]
struct DirtyRows {
    points: [usize; 8],
    len: usize,
    suffix: Option<usize>,
}

impl DirtyRows {
    fn record(&mut self, row: usize, exact: bool) {
        if self.suffix.is_some_and(|first| first <= row) {
            return;
        }
        if exact {
            if self.points[..self.len].contains(&row) {
                return;
            }
            if let Some(place) = self.points.get_mut(self.len) {
                *place = row;
                self.len += 1;
                return;
            }
        }
        // Bound the number of separate ListState edits. Fall back to the
        // old conservative suffix for unknown locations or a large burst.
        self.suffix = Some(self.suffix.map_or(row, |first| first.min(row)));
    }
}

impl Disclosures {
    #[cfg(test)]
    fn toggle(&mut self, id: &str, open: bool, now: Instant, row: usize) {
        self.toggle_at(id, open, now, row, false);
    }

    pub(crate) fn toggle_at(&mut self, id: &str, open: bool, now: Instant, row: usize, exact: bool) {
        if let Some(entry) = self.active.get_mut(id) {
            entry.exact &= exact && entry.earliest_row == row;
            entry.earliest_row = entry.earliest_row.min(row);
            if entry.clock.target(open, now) {
                if entry.clock.from == destination(open) {
                    // A reversal with no distance left needs no clock, but the
                    // last measured height still needs the usual invalidation.
                    self.settled.record(entry.earliest_row, entry.exact);
                    self.active.remove(id);
                } else {
                    entry.refresh_duration();
                }
            }
            return;
        }
        self.active.insert(
            id.to_owned(),
            Disclosure {
                clock: Presence {
                    open,
                    from: destination(!open),
                    at: now,
                },
                earliest_row: row,
                exact,
                duration_secs: SLOW.mul_f32(1.).as_secs_f32(),
            },
        );
    }

    // Only a user tap can arm a deferred reveal. Closing before the reply
    // also skips the normal clock: there is nothing to collapse yet.
    pub(crate) fn defer_tool(&mut self, thread: &Thread, id: &str, play: bool) -> bool {
        if !thread.missing_tool_body(id) {
            return false;
        }
        if play && thread.open.contains(id) && thread.tool_detail(id).is_none() {
            self.awaiting_body.insert(id.to_owned());
        } else {
            self.awaiting_body.remove(id);
        }
        true
    }

    pub(crate) fn sync_tool_details(&mut self, thread: &Thread) {
        // A replacement can retire a tap or invalidate a body mid-reveal.
        // Neither should run an empty clock or replay on a live refresh.
        self.awaiting_body.retain(|id| thread.tool_detail_pending(id) && thread.missing_tool_body(id));
        self.active.retain(|id, entry| {
            if !thread.missing_tool_body(id) {
                return true;
            }
            self.settled.record(entry.earliest_row, entry.exact);
            false
        });
    }

    pub(crate) fn tool_detail_arrived(
        &mut self, thread: &Thread, items: &[Row], id: &str, play: bool, now: Instant,
    ) -> Option<usize> {
        // Consume even when folded or snapped. Resolve the current index
        // after any history prepend or merge, never the one at tap time.
        let first = self.awaiting_body.remove(id);
        let row = thread.find_live_tool_row(items, id)?;
        if let Row::Tools(range, _) = &items[row]
            && let Some(chain) = crate::transcript_actions::tool_header(thread, range)
        {
            let group = format!("chain:{chain}");
            if !thread.open.contains(&group) {
                // While folding, only the outer reveal owns the height.
                return self.progress(&group, false, now).map(|_| row);
            }
        }
        if first && play && thread.tool_detail_body(id).is_some() {
            self.toggle_at(id, true, now, row, true);
        }
        Some(row)
    }

    pub(crate) fn progress(&self, id: &str, open: bool, now: Instant) -> Option<f32> {
        self.active
            .get(id)
            .filter(|entry| entry.clock.open == open)
            .map(|entry| entry.sample(now))
    }

    pub(crate) fn active(&self) -> bool {
        !self.active.is_empty()
    }

    pub(crate) fn needs_remeasure(&self) -> bool {
        self.active() || self.settled.suffix.is_some() || self.settled.len != 0
    }

    pub(crate) fn remove_leading_row(&mut self) {
        self.settled.suffix = self.settled.suffix.map(|row| row.saturating_sub(1));
        for row in &mut self.settled.points[..self.settled.len] {
            *row = row.saturating_sub(1);
        }
        for entry in self.active.values_mut() {
            entry.earliest_row = entry.earliest_row.saturating_sub(1);
        }
    }

    #[cfg(test)]
    fn remeasure_from(&mut self, stable_prefix: usize) -> usize {
        self.remeasure(stable_prefix, |_| {})
    }

    pub(crate) fn remeasure(&mut self, stable_prefix: usize, mut point: impl FnMut(usize)) -> usize {
        // Normal transcript refreshes have no animating or settled point.
        // Consume a possible suffix directly instead of resetting a plan.
        if self.active.is_empty() && self.settled.len == 0 {
            return self.settled.suffix.take().map_or(stable_prefix, |row| row.min(stable_prefix));
        }
        let mut dirty = std::mem::take(&mut self.settled);
        for entry in self.active.values_mut() {
            // The unchanged prefix certifies exact positions. Once a
            // rebuild can move the owner, keep the conservative boundary.
            if entry.earliest_row >= stable_prefix {
                entry.earliest_row = stable_prefix;
                entry.exact = false;
            }
            dirty.record(entry.earliest_row, entry.exact);
        }
        let suffix = dirty.suffix.map_or(stable_prefix, |row| row.min(stable_prefix));
        for &row in &dirty.points[..dirty.len] {
            if row < suffix {
                point(row);
            }
        }
        suffix
    }

    pub(crate) fn advance(&mut self, now: Instant, play: bool) -> bool {
        self.active.retain(|_, entry| {
            let moving = play && entry.sample(now) != destination(entry.clock.open);
            if !moving {
                // An offscreen row can still have an intermediate measured
                // height. Include it at the next transcript invalidation.
                self.settled.record(entry.earliest_row, entry.exact);
            }
            moving
        });
        // Avoid keeping a burst-sized table for the rest of the chat visit.
        // Keep the small reusable table for normal single-tool toggles.
        if self.active.is_empty() && self.active.capacity() > 32 {
            self.active = HashMap::new();
        }
        self.active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jump_tracks_the_live_run_through_streaming_and_remounts() {
        use crate::wire::State;
        use jump::Glyph::*;
        let mut thread = Thread::default();
        let now = Instant::now();
        let mut layer = Layer::default();
        let panel = Layer::<()>::default();
        let shown = layer.frame(Some(()), false, now).unwrap();
        let glyph = |thread: &Thread| jump::glyph(thread, true, true, &panel, shown);
        assert_eq!(glyph(&thread), Arrow);
        let mut state = State { run_id: Some("run".into()), ..State::default() };
        thread.replace(state.clone());
        assert!(thread.thinking());
        assert_eq!(glyph(&thread), Wave);
        state.messages.push(serde_json::from_value(serde_json::json!({
            "id": "answer", "role": "assistant", "text": "Ответ", "streaming": true
        })).unwrap());
        thread.replace(state.clone());
        assert!(!thread.thinking());
        assert_eq!(glyph(&thread), Wave);
        assert_eq!(jump::glyph(&thread, false, true, &panel, shown), Arrow);
        assert_eq!(jump::glyph(&thread, true, false, &panel, shown), Still);
        let closing = layer.frame(None, true, now).unwrap();
        assert_eq!(jump::glyph(&thread, true, true, &panel, closing), Still);
        assert!(layer.frame(None, true, now + SLOW).is_none());
        let opening = layer.frame(Some(()), true, now + SLOW).unwrap();
        assert_eq!(jump::glyph(&thread, true, true, &panel, opening), Still);
        let back = layer.frame(Some(()), true, now + SLOW + FAST).unwrap();
        assert_eq!(jump::glyph(&thread, true, true, &panel, back), Wave);
        state.run_id = None;
        thread.replace(state);
        assert_eq!(glyph(&thread), Arrow);
    }

    #[test]
    fn jump_waits_for_the_panel_to_finish_closing() {
        use jump::Glyph::*;
        let mut thread = Thread::default();
        thread.replace(crate::wire::State { run_id: Some("run".into()), ..Default::default() });
        let now = Instant::now();
        let mut panel = Layer::default();
        let frame = Layer::default().frame(Some(()), false, now).unwrap();
        let glyph = |panel: &Layer<()>| jump::glyph(&thread, true, true, panel, frame);
        panel.frame(Some(()), false, now).unwrap();
        assert_eq!(glyph(&panel), Still);
        assert!(panel.frame(None, true, now).unwrap().closing);
        assert_eq!(glyph(&panel), Still);
        assert!(panel.frame(None, true, now + SLOW).is_none());
        assert_eq!(glyph(&panel), Wave);
    }

    #[test]
    fn jump_dots_stagger_on_the_shared_sweep_and_rest_without_motion() {
        let lifts = |phase| [0, 1, 2].map(|i| jump::lift(phase, i));
        assert_eq!(lifts(None), [0.; 3]);
        let at = |ms| lifts(Some(activity::sweep(Duration::from_millis(ms)).0));
        let [a, b, c] = at(300);
        assert!((a - 1.).abs() < 1e-6 && a > b && b > c && c > 0.);
        let [a, b, c] = at(600);
        assert!(a < b && b < c);
        assert_eq!(at(900), [0.; 3]);
        assert_eq!(at(1500), at(300));
    }

    #[test]
    fn cached_disclosure_duration_preserves_the_shared_curve_and_retaps() {
        let at = Instant::now();
        let mut d = Disclosures::default();
        for (i, open) in [true, false, true, false, true].into_iter().enumerate() {
            let now = at + Duration::from_micros(33_321 * i as u64);
            d.toggle_at("detail", open, now, 12, true);
            let entry = &d.active["detail"];
            for delay in [0, 1, 13, 7_131_003, 128_000_000, 259_999_999, 260_000_000] {
                let frame = now + Duration::from_nanos(delay);
                assert_eq!(entry.sample(frame).to_bits(), entry.clock.sample(frame).to_bits());
            }
        }
    }

    #[test]
    fn retap_reverses_at_visible_height_and_other_tools_are_independent() {
        let mut d = Disclosures::default();
        let start = Instant::now();
        d.toggle("chain", true, start, 3);
        assert_eq!(d.progress("chain", true, start), Some(0.));
        let at = start + SLOW / 3;
        let height = d.progress("chain", true, at).unwrap();
        assert!((0.6..0.8).contains(&height));
        d.toggle("chain", false, at, 3);
        d.toggle("other", false, at, 4);
        assert_eq!(d.progress("chain", false, at), Some(height));
        assert_eq!(d.progress("other", false, at), Some(1.));
        assert_eq!(d.progress("chain", true, at), None);
        assert!(d.advance(at + FAST, true));
        assert!(!d.advance(at + SLOW, true));
        assert!(!d.active());
    }

    #[test]
    fn removing_the_history_control_shifts_the_first_active_row() {
        let mut d = Disclosures::default();
        let now = Instant::now();
        d.toggle("later", true, now, 20);
        d.toggle("earlier", true, now, 10);
        d.remove_leading_row();
        assert_eq!(d.remeasure_from(25), 9);
    }

    #[test]
    fn settled_early_disclosure_stops_invalidating_history_behind_it() {
        let mut d = Disclosures::default();
        let start = Instant::now();
        d.toggle("older", true, start, 10);
        d.toggle("newer", true, start + SLOW / 2, 4_999);
        assert_eq!(d.remeasure_from(5_000), 10);

        assert!(d.advance(start + SLOW, true));
        assert!(d.progress("older", true, start + SLOW).is_none());
        // Refresh the final height even if the earlier row is now offscreen.
        assert_eq!(d.remeasure_from(5_000), 10);
        // Only the later disclosure still moves. Do not remeasure thousands
        // of archived rows on every remaining live update.
        assert_eq!(d.remeasure_from(5_000), 4_999);
        // A changed prefix may still relocate a moving disclosure earlier.
        assert_eq!(d.remeasure_from(4_800), 4_800);
        assert_eq!(d.remeasure_from(5_000), 4_800);
        d.remove_leading_row();
        assert_eq!(d.remeasure_from(5_000), 4_799);
    }

    #[test]
    fn a_reversal_before_first_motion_retires_the_clock_but_keeps_the_row_floor() {
        let t = Instant::now();
        for first in [true, false] {
            let mut d = Disclosures::default();
            d.toggle("row", first, t, 3);
            assert!(d.active());
            d.toggle("row", !first, t, 5);
            assert_eq!(d.progress("row", !first, t), None);
            assert!(!d.active());
            assert_eq!(d.remeasure_from(100), 3);
            assert_eq!(d.remeasure_from(100), 100);

            // A new opening at the same address still starts from the closed endpoint.
            d.toggle("row", first, t, 5);
            assert_eq!(d.progress("row", first, t), Some(destination(!first)));
        }
    }

    #[test]
    fn settled_disclosure_burst_releases_oversized_clock_table() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        for key in 0..128 {
            d.toggle(&format!("tool-{key}"), true, now, key);
        }
        assert!(d.active.capacity() >= 128);
        assert!(d.advance(now + FAST, true));
        assert_eq!(d.active.len(), 128);
        assert!(!d.advance(now + SLOW, true));
        assert_eq!(d.active.capacity(), 0);
        d.toggle("next", true, now + SLOW, 0);
        assert_eq!(d.progress("next", true, now + SLOW), Some(0.));
        assert!(!d.advance(now + SLOW, false));
        assert!(d.active.capacity() <= 32);
    }

    #[test]
    fn disabling_motion_settles_without_replay() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        d.toggle("a", true, now, 10);
        assert!(!d.advance(now, false));
        assert!(!d.advance(now + FAST, true));
        assert_eq!(d.remeasure_from(25), 10);
        assert_eq!(d.remeasure_from(25), 25);
    }

    #[test]
    fn known_disclosures_remeasure_only_their_unchanged_slots() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        d.toggle_at("row", true, now, 9, true);
        d.toggle_at("subject:row", true, now, 9, true);
        d.toggle_at("output:other", true, now, 41, true);
        let mut points = Vec::new();
        assert_eq!(d.remeasure(49_995, |row| points.push(row)), 49_995);
        points.sort_unstable();
        assert_eq!(points, [9, 41]);

        assert!(!d.advance(now + SLOW, true));
        assert!(d.needs_remeasure(), "one final settled height is still dirty");
        d.remove_leading_row();
        points.clear();
        assert_eq!(d.remeasure(49_995, |row| points.push(row)), 49_995);
        points.sort_unstable();
        assert_eq!(points, [8, 40]);
        assert!(!d.needs_remeasure());
    }

    #[test]
    fn rebuilt_owners_and_group_keys_keep_a_conservative_suffix() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        d.toggle_at("moving", true, now, 40, true);
        assert_eq!(d.remeasure(30, |_| panic!("owner can move")), 30);
        assert_eq!(d.remeasure(60, |_| panic!("old row is not known")), 30);
        d.toggle_at("steady", true, now, 4, true);
        d.toggle_at("chain:telemetry", true, now, 20, false);
        let mut points = Vec::new();
        assert_eq!(d.remeasure(60, |row| points.push(row)), 20);
        assert_eq!(points, [4]);
    }

    #[test]
    fn an_exact_disclosure_burst_can_fall_back_without_losing_a_dirty_item() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        let dirty = (1..40).map(|row| row * 3).collect::<Vec<_>>();
        for &row in &dirty {
            d.toggle_at(&row.to_string(), true, now, row, true);
        }
        let mut points = Vec::new();
        let suffix = d.remeasure(200, |row| points.push(row));
        assert!(points.len() <= 8);
        assert!(suffix < 200);
        assert!(dirty.iter().all(|row| *row >= suffix || points.contains(row)));
        assert!(points.iter().all(|row| *row < suffix));
    }

    #[test]
    fn settled_position_shift_keeps_duplicates_and_consumes_the_floor_once() {
        let mut d = Disclosures::default();
        d.settled.record(1, true);
        d.settled.record(0, true);
        d.settled.record(19, true);
        d.settled.record(15, false);
        d.remove_leading_row();
        let mut exact = Vec::new();
        assert_eq!(d.remeasure(100, |row| exact.push(row)), 14);
        assert_eq!(exact, [0, 0]);
        assert!(!d.needs_remeasure());

        d.settled.record(7, false);
        assert_eq!(d.remeasure(10, |_| panic!("only a suffix")), 7);
        assert_eq!(d.remeasure(10, |_| panic!("floor was already consumed")), 10);
    }

    #[test]
    fn closing_keeps_only_the_drawing_key_and_a_reopen_reverses() {
        let mut layer = Layer::default();
        let start = Instant::now();
        assert!(layer.frame(None, true, start).is_none());
        assert_eq!(layer.frame(Some(1), true, start).unwrap().opacity, 0.);
        let at = start + SLOW;
        let page = layer.frame(Some(2), true, at).unwrap();
        assert!(!page.running && !page.closing && page.opacity == 1.);
        layer.frame(None, true, at);
        let now = at + FAST / 2;
        let fading = layer.frame(None, true, now).unwrap();
        assert!(fading.closing && fading.running && fading.value == 2);
        let again = layer.frame(Some(3), true, now).unwrap();
        assert_eq!(again.opacity, fading.opacity);
        assert!(!again.closing && again.value == 3);
        assert_eq!(layer.frame(Some(3), false, now).unwrap().opacity, 1.);
        assert!(!layer.frame(Some(3), true, now).unwrap().running);
        assert!(layer.frame(None, false, now).is_none());
        assert!(layer.frame(None, true, now + SLOW).is_none());
    }

    #[test]
    fn glide_reuses_one_age_without_rounding_the_finish_deadline() {
        let start = Instant::now();
        for (distance, viewport, duration) in [(96., 480., BASE), (720., 480., SLOW)] {
            let clock = Tween::start_at(duration, start);
            let mut glide = Glide::new(distance, viewport, 7, start).unwrap();
            let mut applied: f32 = 0.;
            for at in [
                start - Duration::from_nanos(1),
                start,
                start + Duration::from_nanos(7),
                start + duration / 3,
                start + duration - Duration::from_nanos(10),
                start + duration - Duration::from_nanos(1),
                start + duration,
                start + duration + Duration::from_nanos(1),
            ] {
                assert_eq!(glide.step(8, true, at), Step::Cancel);
                assert_eq!(glide.step(7, false, at), Step::Finish);
                if clock.running(at) {
                    let offset = distance * ease_enter(clock.linear(at));
                    let Step::Scroll(delta) = glide.step(7, true, at) else { panic!("early finish") };
                    assert_eq!(delta.to_bits(), (offset - applied).to_bits());
                    applied = offset;
                } else {
                    assert_eq!(glide.step(7, true, at), Step::Finish);
                }
            }
        }
    }

    #[test]
    fn glide_is_incremental_and_touch_wins_even_on_the_last_frame() {
        let start = Instant::now();
        assert!(Glide::new(401., 200., 5, start).is_none());
        let mut g = Glide::new(100., 200., 5, start).unwrap();
        assert_eq!(g.step(5, true, start), Step::Scroll(0.));
        assert_eq!(g.step(5, true, start + BASE / 2), Step::Scroll(87.5));
        assert_eq!(g.step(5, true, start + BASE / 2), Step::Scroll(0.));
        assert_eq!(g.step(5, false, start + BASE / 2), Step::Finish);
        assert_eq!(g.step(5, true, start + BASE), Step::Finish);
        assert_eq!(g.step(6, true, start + BASE), Step::Cancel);
    }
}
