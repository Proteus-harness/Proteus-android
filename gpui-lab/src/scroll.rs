//! The transcript can change between touch events, even inside one frame.
//! Carry distances across those changes, never a virtual row number.

pub(crate) const OVERDRAW: f32 = 220.;

#[derive(Default, Clone, Copy)]
pub(crate) struct Pan {
    pending: f32,
    carried: bool,
}

impl Pan {
    /// Positive input moves the content down (towards older messages).
    pub(crate) fn push(&mut self, dy: f32) {
        // Before a frame has committed, add signed samples. After that a
        // reversal takes over from a long swipe, as in Desktop's WheelScroll.
        if self.carried && self.pending.signum() != dy.signum() {
            self.pending = 0.;
            self.carried = false;
        }
        self.pending += dy;
    }

    /// Only expose a measured strip per frame. Keep the native fling curve:
    /// ordinary deltas, including subpixel motion, pass through unchanged.
    pub(crate) fn step(&mut self) -> f32 {
        let dy = self.pending.clamp(-OVERDRAW, OVERDRAW);
        self.pending -= dy;
        self.carried = self.pending != 0.;
        dy
    }

    pub(crate) fn more(self) -> bool {
        self.carried
    }
}

/// Keep only the remainder of the frame that actually hit the boundary.
/// The history query may have started several gestures *before* this frame.
pub(crate) struct HeldPan {
    cursor: crate::wire::HistoryCursor,
    revision: u64,
    since: std::time::Instant,
    rest: Pan,
}

impl HeldPan {
    pub(crate) fn new(cursor: crate::wire::HistoryCursor, revision: u64, rest: Pan) -> Self {
        Self { cursor, revision, since: std::time::Instant::now(), rest }
    }

    pub(crate) fn resume(self, cursor: crate::wire::HistoryCursor, revision: u64) -> Option<Pan> {
        (cursor == self.cursor && revision == self.revision
            && self.since.elapsed() < std::time::Duration::from_millis(100))
            .then_some(self.rest)
    }
}

/// Give a moving reader some lead time without growing passive archive reads.
/// A single fragmented reply can be much taller than a screen.
pub(crate) fn near_history(row: usize, offset: f32, viewport: f32, older: bool) -> bool {
    if older {
        row <= 8 && offset < viewport.clamp(OVERDRAW, 3. * OVERDRAW)
    } else {
        row <= 3 && offset < OVERDRAW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesce_signed_samples_on_either_side_of_a_page_reply() {
        let mut pan = Pan::default();
        pan.push(27.);
        // The old message moves from virtual row 3 to 20 before paint.
        // Only the final layout owns its index and measures the rows above.
        pan.push(3.);
        assert_eq!(pan.step(), 30.);
        assert_eq!(pan.step(), 0.);
        pan.push(82.);
        pan.push(-16.);
        assert_eq!(pan.step(), 66.);
        assert!(!pan.more());
    }

    #[test]
    fn fast_swipes_preserve_distance_until_reversed() {
        let mut pan = Pan::default();
        pan.push(2. * OVERDRAW + 0.25);
        assert_eq!(pan.step(), OVERDRAW);
        assert!(pan.more());
        assert_eq!(pan.step(), OVERDRAW);
        assert_eq!(pan.step(), 0.25);
        assert!(!pan.more());
        pan.push(-3. * OVERDRAW);
        assert_eq!(pan.step(), -OVERDRAW);
        pan.push(1.5);
        assert_eq!(pan.step(), 1.5);
        assert_eq!(pan.step(), 0.);
    }

    #[test]
    fn pending_pan_belongs_to_the_frame_at_the_edge_not_the_prefetch() {
        let cursor = crate::wire::HistoryCursor {
            watch: uuid::Uuid::nil(), epoch: uuid::Uuid::nil(), before: 20, text_end: None,
        };
        let hold = || {
            let mut pan = Pan::default();
            pan.push(OVERDRAW + 7.);
            assert_eq!(pan.step(), OVERDRAW);
            HeldPan::new(cursor, 44, pan)
        };
        assert_eq!(hold().resume(cursor, 44).unwrap().step(), 7.);
        assert!(hold().resume(cursor, 45).is_none());
        assert!(hold().resume(crate::wire::HistoryCursor { before: 10, ..cursor }, 44).is_none());
        let mut delayed = hold();
        delayed.since -= std::time::Duration::from_millis(101);
        assert!(delayed.resume(cursor, 44).is_none());
    }

    #[test]
    fn lead_time_is_bounded_to_a_moving_reader_near_the_top() {
        assert!(near_history(3, 219., 800., false));
        assert!(!near_history(4, 0., 800., false));
        assert!(near_history(8, 300., 520., true));
        assert!(!near_history(9, 0., 520., true));
        assert!(!near_history(1, 900., 1400., true));
    }
}
