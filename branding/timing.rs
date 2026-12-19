// Shared from Proteus Desktop: src/ui/motion/mod.rs (scripts/sync_desktop.py)
/// Hover-sized changes: tabs appearing, small toggles.
pub(super) const FAST: Duration = Duration::from_millis(120);
/// Blocks appearing and panes taking their new places.
pub(super) const BASE: Duration = Duration::from_millis(180);
/// Larger content opening: disclosures, screens.
pub(super) const SLOW: Duration = Duration::from_millis(260);
/// A transition started at a moment; samples its progress over time.
#[derive(Clone, Copy, Debug)]
pub(super) struct Tween {
    at: Instant,
    duration: Duration,
}

impl Tween {
    pub(super) fn start(duration: Duration) -> Self {
        Self::start_at(duration, Instant::now())
    }

    pub(super) fn start_at(duration: Duration, at: Instant) -> Self {
        Self { at, duration }
    }

    /// Linear progress in `0..=1`.
    pub(super) fn linear(&self, now: Instant) -> f32 {
        let duration = self.duration.as_secs_f32();
        if duration <= 0. {
            return 1.;
        }
        (now.saturating_duration_since(self.at).as_secs_f32() / duration).min(1.)
    }

    pub(super) fn running(&self, now: Instant) -> bool {
        self.age(now) < self.duration
    }

    /// Time since the transition started.
    pub(super) fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.at)
    }
}
