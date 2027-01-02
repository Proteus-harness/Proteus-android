//! The attachment tray and the IME occupy the same space, never two stacked
//! sheets. A floating keyboard (zero inset) does not provide usable geometry.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Tray {
    height: f32,
    from_keyboard: bool,
    original_room: f32,
    returning: Option<Instant>,
}

impl Tray {
    pub fn open(&mut self, keyboard: f32, bar: f32, room: f32) {
        self.original_room = room;
        self.from_keyboard = keyboard > bar + 1.;
        self.height = if self.from_keyboard {
            keyboard
        } else {
            // Header, two actions, the file limit and room for the optional queue action.
            bar + 168.
        };
        self.returning = None;
    }

    pub fn replaces_keyboard(&self) -> bool {
        self.from_keyboard
    }

    pub fn resume(&mut self, now: Instant) {
        // No permanent spacer if the new IME is smaller, hardware-only,
        // or the user cancels the transition with Back.
        self.returning = Some(now + Duration::from_millis(550));
    }

    pub fn sample(
        &mut self,
        now: Instant,
        open: bool,
        focused: bool,
        ime: f32,
        bar: f32,
        available: f32,
        opacity: f32,
    ) -> f32 {
        let visible = ime.max(bar);
        let max = (available - 144.).max(bar).max(available * 0.40);
        // On the original display even a tall IME must not move a short
        // composer. Limit the tray only after rotation / window resize.
        let target = if self.from_keyboard && available + 1. >= self.original_room {
            self.height.max(bar)
        } else {
            self.height.min(max).max(bar)
        };
        if open {
            if self.from_keyboard {
                return target.max(visible);
            }
            return (bar + (target - bar) * opacity).max(visible);
        }
        if let Some(end) = self.returning {
            if focused && now < end && visible + 1. < target {
                return target;
            }
            *self = Self::default();
            return visible;
        }
        (bar + (target - bar) * opacity).max(visible)
    }

    pub fn waiting(&self) -> bool {
        self.returning.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_swap_does_not_move_the_input_in_either_direction() {
        let now = Instant::now();
        let mut tray = Tray::default();
        tray.open(301., 24., 776.);
        for ime in [301., 238., 120., 23., 0.] {
            assert_eq!(tray.sample(now, true, false, ime, 24., 776., 0.5), 301.);
        }
        tray.resume(now);
        for ime in [0., 28., 158., 293., 301.] {
            assert_eq!(tray.sample(now, false, true, ime, 24., 776., 0.), 301.);
        }
        assert!(!tray.waiting());
        assert_eq!(tray.sample(now, false, true, 0., 24., 776., 0.), 24.);
    }

    #[test]
    fn smaller_keyboard_rotation_and_cancel_never_leave_a_gap() {
        let now = Instant::now();
        let mut tray = Tray::default();
        tray.open(307., 24., 407.);
        assert_eq!(tray.sample(now, true, false, 0., 24., 407., 1.), 307.);
        assert_eq!(tray.sample(now, true, false, 0., 24., 328., 1.), 184.);
        for focused in [true, false] {
            tray.open(301., 24., 776.);
            tray.resume(now);
            let tick = if focused {
                now + Duration::from_secs(1)
            } else {
                now
            };
            assert_eq!(
                tray.sample(tick, false, focused, 180., 24., 776., 0.7),
                180.
            );
            assert!(!tray.waiting());
        }
        tray.open(0., 24., 776.);
        assert!(!tray.replaces_keyboard());
        assert_eq!(tray.sample(now, true, false, 0., 24., 776., 0.5), 108.);
    }
}
