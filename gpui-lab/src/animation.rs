//! Transition clocks independent of Android's frame scheduler. The same
//! presence curve drives a disclosure in either direction, including retaps.
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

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
        self.presence.target(open, now);
        if !play {
            self.presence.from = destination(open);
        }
        let opacity = self.presence.sample(now);
        if !open && opacity == 0. {
            self.mounted = None;
            return None;
        }
        self.mounted = Some(value);
        Some(Frame {
            value,
            opacity,
            closing: !open,
            running: opacity != destination(open),
        })
    }
}

/// Scroll only through a short measured stretch of the virtual list. Never
/// walk unloaded rows to estimate the distance to the live tail.
pub(crate) struct Glide {
    clock: Tween,
    distance: f32,
    applied: f32,
    gesture: u64,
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
            clock: Tween::start_at(if distance < viewport { BASE } else { SLOW }, now),
            distance,
            applied: 0.,
            gesture,
        })
    }

    pub fn step(&mut self, gesture: u64, play: bool, now: Instant) -> Step {
        if gesture != self.gesture {
            return Step::Cancel;
        }
        if !play || !self.clock.running(now) {
            return Step::Finish;
        }
        let offset = self.distance * ease_enter(self.clock.linear(now));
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
    settled_floor: Option<usize>,
}

struct Disclosure {
    clock: Presence,
    earliest_row: usize,
}

impl Disclosures {
    pub(crate) fn toggle(&mut self, id: &str, open: bool, now: Instant, row: usize) {
        if let Some(entry) = self.active.get_mut(id) {
            entry.earliest_row = entry.earliest_row.min(row);
            if entry.clock.target(open, now) && entry.clock.from == destination(open) {
                // A reversal with no distance left needs no clock, but the
                // last measured height still needs the usual invalidation.
                let row = entry.earliest_row;
                self.settled_floor = Some(self.settled_floor.map_or(row, |first| first.min(row)));
                self.active.remove(id);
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
            },
        );
    }

    pub(crate) fn progress(&self, id: &str, open: bool, now: Instant) -> Option<f32> {
        self.active
            .get(id)
            .map(|entry| &entry.clock)
            .filter(|v| v.open == open)
            .map(|p| p.sample(now))
    }

    pub(crate) fn active(&self) -> bool {
        !self.active.is_empty()
    }

    pub(crate) fn remove_leading_row(&mut self) {
        self.settled_floor = self.settled_floor.map(|row| row.saturating_sub(1));
        for entry in self.active.values_mut() {
            entry.earliest_row = entry.earliest_row.saturating_sub(1);
        }
    }

    pub(crate) fn remeasure_from(&mut self, stable_prefix: usize) -> usize {
        // The unchanged prefix preserves row indices. Beyond it a rebuild
        // can move a disclosure earlier, so keep a conservative floor.
        let first = self.settled_floor.take().map_or(stable_prefix, |row| row.min(stable_prefix));
        self.active.values_mut().fold(first, |first, entry| {
            entry.earliest_row = entry.earliest_row.min(stable_prefix);
            first.min(entry.earliest_row)
        })
    }

    pub(crate) fn advance(&mut self, now: Instant, play: bool) -> bool {
        self.active.retain(|_, entry| {
            let p = &entry.clock;
            let moving = play && p.sample(now) != destination(p.open);
            if !moving {
                // An offscreen row can still have an intermediate measured
                // height. Include it at the next transcript invalidation.
                let row = entry.earliest_row;
                self.settled_floor = Some(self.settled_floor.map_or(row, |first| first.min(row)));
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
