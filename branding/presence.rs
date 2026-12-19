// Shared from Proteus Desktop: src/ui/motion/popup.rs (scripts/sync_desktop.py)
fn destination(open: bool) -> f32 {
    if open { 1. } else { 0. }
}

struct Presence {
    open: bool,
    from: f32,
    at: Instant,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            open: false,
            from: 0.,
            at: Instant::now(),
        }
    }
}

impl Presence {
    fn sample(&self, now: Instant) -> f32 {
        let target = destination(self.open);
        let distance = (target - self.from).abs();
        if distance == 0. {
            return target;
        }
        let duration = SLOW.mul_f32(distance);
        let progress =
            now.saturating_duration_since(self.at).as_secs_f32() / duration.as_secs_f32();
        self.from + (target - self.from) * ease_enter(progress.min(1.))
    }

    fn target(&mut self, open: bool, now: Instant) -> bool {
        if self.open == open {
            return false;
        }
        self.from = self.sample(now);
        self.at = now;
        self.open = open;
        true
    }
}
