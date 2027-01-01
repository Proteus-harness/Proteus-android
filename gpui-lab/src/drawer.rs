//! Session drawer geometry and direct manipulation, in logical pixels.
use crate::primitives::motion::{BASE, Tween, destination, ease_enter};
use std::time::{Duration, Instant};

// Leave a visible strip of the chat as a dismissal target. On tablets the
// drawer is a sidebar, not a stretched phone screen. At high UI scales leave
// at least room for a pair of icon buttons, their insets and the title.
pub fn width(available: f32) -> f32 {
    (available * 0.8)
        .clamp(144., 380.)
        .min((available - 32.).max(0.))
}

// Android can reserve the very edge for system Back. Accept an adjacent band
// as well, but never steal an ordinary horizontal pan in the middle of a chat.
pub fn starts_here(open: bool, x: f32, width: f32, dx: f32, dy: f32) -> bool {
    width > 0.
        && x >= 0.
        && dx.abs() > 1.5 * dy.abs()
        && if open { dx < 0. } else { x <= 48. && dx > 0. }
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
}

#[derive(Default)]
pub struct Drawer {
    position: f32,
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

    pub fn begin(&mut self, open: bool, width: f32, now: Instant) {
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

    pub fn shift(&mut self, dx: f32, now: Instant) {
        let Some(drag) = &mut self.drag else { return };
        drag.distance = (drag.distance + dx).clamp(0., drag.width);
        self.position = drag.distance / drag.width;
        if dx.abs() < 0.1 {
            return;
        }
        if now.duration_since(drag.since) > Duration::from_millis(110) || dx * drag.recent < 0. {
            drag.since = drag.last;
            drag.recent = 0.;
        }
        drag.recent += dx;
        drag.last = now;
    }

    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.closing_swipe = !drag.started_open;
        }
    }

    pub fn release(&mut self, now: Instant) -> Option<bool> {
        let drag = self.drag.take()?;
        let fraction = if drag.started_open {
            1. - self.position
        } else {
            self.position
        };
        let fast = drag.recent.abs() >= 16.
            && now.duration_since(drag.last) < Duration::from_millis(80)
            && drag.recent.abs() / now.duration_since(drag.since).as_secs_f32().max(0.035) >= 550.;
        let open = if fast && fraction * drag.width >= 36. {
            drag.recent > 0.
        } else if fraction >= 0.38 {
            !drag.started_open
        } else {
            drag.started_open
        };
        self.closing_swipe = !open;
        Some(open)
    }

    pub fn frame(&mut self, open: bool, motion: bool, now: Instant) -> (f32, bool) {
        if let Some(drag) = self.drag.as_ref() {
            if open == drag.started_open {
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
            self.settle = Some(Settle {
                open,
                from: self.position,
                clock: Tween::start_at(BASE.mul_f32((target - self.position).abs().sqrt()), now),
            });
        }
        let step = self.settle.as_ref().unwrap();
        if !step.clock.running(now) {
            self.closing_swipe = false;
            self.settle = None;
            self.position = target;
            return (target, false);
        }
        self.position = step.from + (target - step.from) * ease_enter(step.clock.linear(now));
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
        assert!(starts_here(false, 40., 320., 10., 1.));
        assert!(!starts_here(false, 90., 320., 10., 0.));
        assert!(!starts_here(false, 2., 320., 10., 9.));
        assert!(!starts_here(false, 2., 320., -10., 0.));
        assert!(starts_here(true, 290., 320., -10., 0.));
        assert!(!starts_here(true, 25., 320., 0., -1.));
    }
    #[test]
    fn follows_the_finger_then_settles_without_jumping_on_cancel_or_reversal() {
        let t = Instant::now();
        let mut d = Drawer::default();
        d.begin(false, 320., t);
        d.shift(240., t + MS * 100);
        assert_eq!(d.frame(false, true, t + MS * 101), (0.75, false));
        d.shift(-120., t + MS * 131);
        assert_eq!(d.release(t + MS * 138), Some(false));
        assert_eq!(d.frame(false, true, t + MS * 140), (0.375, true));
        assert_eq!(d.frame(false, true, t + MS * 350), (0., false));
        assert_eq!(d.frame(true, false, t + MS * 400), (1., false));
        d.begin(true, 320., t + MS * 410);
        d.shift(-270., t + MS * 440);
        d.cancel();
        assert_eq!(d.release(t + MS * 442), None);
        assert_eq!(d.frame(true, false, t + MS * 443), (1., false));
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
            assert_eq!(d.frame(open, false, t + MS * 53), (destination(open), false));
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
