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

/// The chat already owns the desired state. Keep only the clocks currently
/// in flight, not an animation per (potentially archived) message.
#[derive(Default)]
pub(crate) struct Disclosures(HashMap<String, Presence>);

impl Disclosures {
    pub(crate) fn toggle(&mut self, id: &str, open: bool, now: Instant) {
        let entry = self.0.entry(id.to_owned()).or_insert_with(|| Presence {
            open: !open,
            from: destination(!open),
            at: now,
        });
        entry.target(open, now);
    }

    pub(crate) fn progress(&self, id: &str, open: bool, now: Instant) -> Option<f32> {
        self.0
            .get(id)
            .filter(|v| v.open == open)
            .map(|p| p.sample(now))
    }

    pub(crate) fn active(&self) -> bool {
        !self.0.is_empty()
    }

    pub(crate) fn advance(&mut self, now: Instant, play: bool) -> bool {
        self.0
            .retain(|_, p| play && p.sample(now) != destination(p.open));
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
        d.toggle("chain", true, start);
        assert_eq!(d.progress("chain", true, start), Some(0.));
        let at = start + SLOW / 3;
        let height = d.progress("chain", true, at).unwrap();
        assert!((0.6..0.8).contains(&height));
        d.toggle("chain", false, at);
        d.toggle("other", false, at);
        assert_eq!(d.progress("chain", false, at), Some(height));
        assert_eq!(d.progress("other", false, at), Some(1.));
        assert_eq!(d.progress("chain", true, at), None);
        assert!(d.advance(at + FAST, true));
        assert!(!d.advance(at + SLOW, true));
        assert!(d.0.is_empty());
    }

    #[test]
    fn disabling_motion_settles_without_replay() {
        let now = Instant::now();
        let mut d = Disclosures::default();
        d.toggle("a", true, now);
        assert!(!d.advance(now, false));
        assert!(!d.advance(now + FAST, true));
    }
}
