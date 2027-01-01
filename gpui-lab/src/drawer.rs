//! Session drawer geometry and direct manipulation, in logical pixels.
use crate::primitives::motion::{FAST, SLOW, Tween, destination};
use std::time::{Duration, Instant};

// Leave a visible strip of the chat as a dismissal target. On tablets the
// drawer is a sidebar, not a stretched phone screen. At high UI scales leave
// at least room for a pair of icon buttons, their insets and the title.
pub fn width(available: f32) -> f32 {
    (available * 0.8)
        .clamp(144., 380.)
        .min((available - 32.).max(0.))
}

// The origin belongs to the transcript, not just the Android Back exclusion
// strip. A horizontal viewport gets first refusal even at its scroll limits.
pub fn eligible(open: bool, x: f32, in_chat: bool, horizontal: bool) -> bool {
    x >= 0. && (open || (in_chat && !horizontal))
}

struct Drag {
    started_open: bool,
    width: f32,
    distance: f32,
    // Measure a recent flick, not the whole gesture. Reversing or waiting
    // at release must not commit a swipe in the old direction.
    recent: f32,
    since: Instant,
    last: Instant,
}

struct Settle {
    open: bool,
    from: f32,
    clock: Tween,
    slope: f32,
}

#[derive(Default)]
pub struct Drawer {
    position: f32,
    // A contact catching GPUI momentum starts before it has an axis.
    pending: Option<bool>,
    drag: Option<Drag>,
    // Release can run before an already dispatched Android Back. Keep the
    // swipe as its owner until the closed frame, even at zero distance.
    closing_swipe: bool,
    settle: Option<Settle>,
}

impl Drawer {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn owns_back(&self) -> bool {
        self.dragging() || self.closing_swipe
    }

    pub fn tracking(&self) -> bool {
        self.pending.is_some() || self.dragging()
    }

    pub fn arm(&mut self, open: bool, eligible: bool) {
        self.cancel();
        self.pending = eligible.then_some(open);
    }

    // Only the first non-zero sample can claim the gesture. A vertical pan,
    // wrong-way swipe or post-release momentum cannot turn into a drawer drag.
    pub fn try_begin(&mut self, open: bool, width: f32, dx: f32, dy: f32, now: Instant) -> bool {
        if dx == 0. && dy == 0. {
            return false;
        }
        if self.pending.take() != Some(open)
            || width <= 0.
            || dx.abs() <= 1.5 * dy.abs()
            || (dx < 0.) != open
        {
            return false;
        }
        self.begin(open, width, now);
        true
    }

    fn begin(&mut self, open: bool, width: f32, now: Instant) {
        self.settle = None;
        self.closing_swipe = false;
        self.drag = Some(Drag {
            started_open: open,
            width,
            distance: self.position * width,
            recent: 0.,
            since: now,
            last: now,
        });
    }

    // Keep sampling velocity at the stops, but don't repaint a stationary rail.
    pub fn shift(&mut self, dx: f32, now: Instant) -> bool {
        let Some(drag) = &mut self.drag else { return false };
        let before = drag.distance;
        drag.distance = (before + dx).clamp(0., drag.width);
        if dx.abs() < 0.1 {
            return drag.distance != before;
        }
        if now.duration_since(drag.since) > Duration::from_millis(110) || dx * drag.recent < 0. {
            drag.since = drag.last;
            drag.recent = 0.;
        }
        drag.recent += dx;
        drag.last = now;
        drag.distance != before
    }

    pub fn cancel(&mut self) {
        self.pending = None;
        if let Some(drag) = self.drag.take() {
            self.closing_swipe = !drag.started_open;
        }
    }

    pub fn release(&mut self, now: Instant) -> Option<bool> {
        self.pending = None;
        let drag = self.drag.take()?;
        let position = drag.distance / drag.width;
        let fraction = if drag.started_open {
            1. - position
        } else {
            position
        };
        let speed = if now.duration_since(drag.last) < Duration::from_millis(80) {
            drag.recent / now.duration_since(drag.since).as_secs_f32().max(0.035)
        } else {
            0.
        };
        let fast = drag.recent.abs() >= 16. && speed.abs() >= 550.;
        let open = if fast && fraction * drag.width >= 36. {
            drag.recent > 0.
        } else if fraction >= 0.38 {
            !drag.started_open
        } else {
            drag.started_open
        };
        self.closing_swipe = !open;
        // Start the clock on release, not a frame later after the panel has
        // opened. A batched flick still departs from the last painted position.
        self.start_settle(open, speed / drag.width, now);
        Some(open)
    }

    fn start_settle(&mut self, open: bool, speed: f32, now: Instant) {
        let travel = destination(open) - self.position;
        if travel == 0. {
            self.settle = None;
            return;
        }
        let duration = SLOW.mul_f32(travel.abs().sqrt()).max(FAST);
        // Cubic Hermite: carry velocity without overshooting or starting
        // away from the chosen endpoint. Taps and cancellations start at rest.
        self.settle = Some(Settle {
            open,
            from: self.position,
            slope: (speed * duration.as_secs_f32() / travel).clamp(0., 3.),
            clock: Tween::start_at(duration, now),
        });
    }

    pub fn frame(&mut self, open: bool, motion: bool, now: Instant) -> (f32, bool) {
        if self.pending.is_some_and(|initial| initial != open) {
            self.pending = None;
        }
        if let Some(drag) = &self.drag {
            if open == drag.started_open {
                // Each paint consumes all deltas since the last one. Finger
                // tracking needs no easing or autonomous catch-up frames.
                self.position = drag.distance / drag.width;
                return (self.position, false);
            }
            self.cancel();
        }
        let target = destination(open);
        if open || !motion || self.position == target {
            self.closing_swipe = false;
        }
        if !motion || self.position == target {
            self.position = target;
            self.settle = None;
            return (target, false);
        }
        if self.settle.as_ref().is_none_or(|s| s.open != open) {
            self.start_settle(open, 0., now);
        }
        let step = self.settle.as_ref().unwrap();
        if !step.clock.running(now) {
            self.closing_swipe = false;
            self.settle = None;
            self.position = target;
            return (target, false);
        }
        let t = step.clock.linear(now);
        let progress = t * t * (3. - 2. * t) + step.slope * t * (1. - t).powi(2);
        self.position = step.from + (target - step.from) * progress;
        (self.position, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MS: Duration = Duration::from_millis(1);
    #[test]
    fn side_rail_and_tap_strip_fit_even_at_maximum_scale() {
        for (screen, rail) in [
            (320., 256.),
            (360., 288.),
            (400., 320.),
            (900., 380.),
            (160., 128.),
        ] {
            assert_eq!(width(screen), rail);
            assert!(screen - rail >= 32.);
        }
    }

    #[test]
    fn middle_of_chat_opens_but_scrollers_and_chrome_keep_their_pans() {
        let t = Instant::now();
        let mut d = Drawer::default();
        for x in [4., 48., 200., 290., 600.] {
            assert!(eligible(false, x, true, false));
            assert!(!eligible(false, x, true, true));
            assert!(!eligible(false, x, false, false));
            assert!(eligible(true, x, false, true));
        }
        for (open, dx, dy, expected) in [
            (false, 10., 1., true),
            (false, 10., 9., false),
            (false, -10., 0., false),
            (true, -10., 0., true),
            (true, 0., -10., false),
        ] {
            d.arm(open, true);
            assert_eq!(d.try_begin(open, 320., dx, dy, t), expected);
            assert!(!d.try_begin(open, 320., 12., 0., t));
        }
    }

    #[test]
    fn catching_a_fling_defers_only_direction_not_ownership() {
        let mut d = Drawer::default();
        let t = Instant::now();
        for allowed in [false, true] {
            d.arm(false, allowed);
            assert!(!d.try_begin(false, 320., 0., 0., t));
            assert_eq!(d.tracking(), allowed);
            assert!(!d.owns_back());
            assert_eq!(d.try_begin(false, 320., 4., 0., t), allowed);
        }
        d.arm(false, true);
        assert!(!d.try_begin(false, 320., 0., 2., t));
        assert!(!d.try_begin(false, 320., 10., 0., t));
        d.arm(false, true);
        d.cancel();
        assert!(!d.try_begin(false, 320., 10., 0., t));
        assert!(!d.tracking());
    }

    #[test]
    fn tap_settles_with_ease_in_and_out_and_reverses_at_the_painted_position() {
        let t = Instant::now();
        let mut d = Drawer::default();
        assert_eq!(d.frame(true, true, t), (0., true));
        let early = d.frame(true, true, t + SLOW / 4).0;
        assert!(early > 0. && early < 0.25);
        assert_eq!(d.frame(true, true, t + SLOW / 2), (0.5, true));
        let late = d.frame(true, true, t + SLOW * 3 / 4).0;
        assert!(late > 0.75 && late < 1.);
        assert_eq!(d.frame(false, true, t + SLOW * 3 / 4), (late, true));
        assert!(d.frame(false, true, t + SLOW).0 < late);
        assert_eq!(d.frame(false, true, t + SLOW * 2), (0., false));
    }

    #[test]
    fn batched_flick_commits_before_first_paint_but_never_teleports_or_overshoots() {
        let t = Instant::now();
        let mut d = Drawer::default();
        d.begin(false, 320., t);
        d.shift(320., t + MS * 20);
        let released = t + MS * 25;
        assert_eq!(d.release(released), Some(true));
        assert_eq!(d.frame(true, true, released), (0., true));
        let mut last = 0.;
        for i in 1..=16 {
            let (p, running) = d.frame(true, true, released + SLOW * i / 16);
            assert!(last < p && p <= 1.);
            assert_eq!(running, i < 16);
            last = p;
        }
        assert_eq!(last, 1.);
    }

    #[test]
    fn cancelled_pan_returns_to_original_panel_and_motion_off_never_replays() {
        let t = Instant::now();
        let mut d = Drawer::default();
        d.begin(false, 320., t);
        d.shift(200., t + MS * 20);
        assert_eq!(d.frame(false, false, t + MS * 21), (0.625, false));
        d.cancel();
        assert_eq!(d.frame(false, true, t + MS * 30), (0.625, true));
        assert!(d.frame(false, true, t + MS * 80).0 < 0.625);
        assert_eq!(d.frame(false, false, t + MS * 81), (0., false));
        assert_eq!(d.frame(false, true, t + MS * 82), (0., false));
        assert!(!d.owns_back());
    }

    #[test]
    fn follows_the_finger_then_settles_without_jumping_on_cancel_or_reversal() {
        let t = Instant::now();
        let mut d = Drawer::default();
        d.begin(false, 320., t);
        d.shift(240., t + MS * 100);
        assert_eq!(d.frame(false, true, t + MS * 101), (0.75, false));
        assert_eq!(d.frame(false, true, t + MS * 190), (0.75, false));
        d.shift(-120., t + MS * 201);
        assert_eq!(d.frame(false, true, t + MS * 206), (0.375, false));
        assert_eq!(d.release(t + MS * 209), Some(false));
        assert_eq!(d.frame(false, true, t + MS * 209), (0.375, true));
        assert!(d.frame(false, true, t + MS * 225).0 < 0.375);
        assert_eq!(d.frame(false, true, t + MS * 399), (0., false));
        assert_eq!(d.frame(true, false, t + MS * 400), (1., false));
        d.begin(true, 320., t + MS * 410);
        d.shift(-270., t + MS * 440);
        d.cancel();
        assert_eq!(d.release(t + MS * 442), None);
        assert_eq!(d.frame(true, false, t + MS * 443), (1., false));
    }

    #[test]
    fn batched_input_tracks_the_last_sample_and_only_settling_needs_frames() {
        let t = Instant::now();
        let mut d = Drawer::default();
        d.begin(false, 320., t);
        for i in 1..=8 {
            assert!(d.shift(20., t + MS * i));
        }
        assert_eq!(d.frame(false, true, t + MS * 9), (0.5, false));
        assert!(!d.shift(0., t + MS * 10));
        assert_eq!(d.release(t + MS * 11), Some(true));
        let (p, running) = d.frame(true, true, t + MS * 27);
        assert!(running && p > 0.5 && p < 1.);
        assert_eq!(d.frame(true, true, t + SLOW), (1., false));
        d.begin(true, 320., t + SLOW);
        assert!(!d.shift(10., t + SLOW + MS));
        assert!(d.shift(-320., t + SLOW + MS * 2));
        assert!(!d.shift(-10., t + SLOW + MS * 3));
        assert_eq!(d.frame(true, true, t + SLOW + MS * 4), (0., false));
    }

    #[test]
    fn back_cancels_the_drag_before_release_and_leaves_the_starting_panel_intact() {
        let t = Instant::now();
        for open in [false, true] {
            let mut d = Drawer::default();
            d.frame(open, false, t);
            d.begin(open, 320., t);
            d.shift(if open { -280. } else { 280. }, t + MS * 50);
            assert!(d.owns_back());
            d.cancel();
            assert!(!d.dragging());
            d.shift(80., t + MS * 51);
            assert_eq!(d.release(t + MS * 52), None);
            assert_eq!(
                d.frame(open, false, t + MS * 53),
                (destination(open), false)
            );
            assert!(!d.owns_back());
        }
    }

    #[test]
    fn released_swipe_owns_queued_back_until_closed_but_click_dismissal_does_not() {
        let t = Instant::now();
        for (open, dx) in [(false, 48.), (true, -280.), (true, -320.)] {
            let mut d = Drawer::default();
            d.frame(open, false, t);
            d.begin(open, 320., t);
            d.shift(dx, t + MS * 50);
            assert_eq!(d.release(t + MS * 300), Some(false));
            assert!(d.owns_back());
            d.cancel();
            let (_, settling) = d.frame(false, true, t + MS * 301);
            assert_eq!(d.owns_back(), settling);
            assert_eq!(d.frame(false, true, t + MS * 900), (0., false));
            assert!(!d.owns_back());
        }
        let mut d = Drawer::default();
        d.frame(true, false, t);
        d.frame(false, true, t + MS);
        assert!(!d.owns_back());
    }

    #[test]
    fn short_flick_is_distinct_from_a_slow_tug_and_fling_ticks() {
        let t = Instant::now();
        for (ms, expected) in [(50, true), (310, false)] {
            let mut d = Drawer::default();
            d.begin(false, 320., t);
            d.shift(72., t + MS * 50);
            assert_eq!(d.release(t + MS * ms), Some(expected));
            d.shift(190., t + MS * 330);
            assert_eq!(d.release(t + MS * 332), None);
            assert_eq!(
                d.frame(expected, false, t + MS * 340),
                (destination(expected), false)
            );
        }
    }
}
