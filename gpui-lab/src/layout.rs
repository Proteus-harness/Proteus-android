//! The phone has three horizontal widget hosts and no vertical rail. Position,
//! visibility and pinning are independent: a missing metric never edits layout.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Model,
    Usage,
    Speed,
    Context,
    Quota,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Header,
    Dock,
    Controls,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub widget: Widget,
    pub lane: Lane,
    pub end: bool,
    pub visible: bool,
    pub pinned: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout(pub [Placement; Self::COUNT]);
impl Default for Layout {
    fn default() -> Self {
        Self(
            [
                Widget::Model,
                Widget::Usage,
                Widget::Speed,
                Widget::Context,
                Widget::Quota,
            ]
            .map(|widget| Placement {
                widget,
                lane: Lane::Dock,
                end: matches!(widget, Widget::Speed | Widget::Context | Widget::Quota),
                visible: true,
                pinned: false,
            }),
        )
    }
}
impl Layout {
    pub const COUNT: usize = 5;
    pub fn valid(&self) -> bool {
        Self::default()
            .0
            .iter()
            .all(|entry| self.0.iter().any(|p| entry.widget == p.widget))
    }
    pub fn entry(&self, widget: Widget) -> Placement {
        *self
            .0
            .iter()
            .find(|p| p.widget == widget)
            .expect("validated widget layout")
    }
    pub fn entry_mut(&mut self, widget: Widget) -> &mut Placement {
        self.0
            .iter_mut()
            .find(|p| p.widget == widget)
            .expect("validated widget layout")
    }

    pub fn place(&mut self, widget: Widget, lane: Lane, end: bool, before: Option<Widget>) {
        let from = self.0.iter().position(|p| p.widget == widget).unwrap();
        if self.0[from].pinned || before == Some(widget) {
            return;
        }
        let in_destination = |p: &Placement| p.lane == lane && p.end == end;
        let before_index = before.and_then(|next| {
            self.0.iter().position(|p| p.widget == next && in_destination(p))
        });
        if in_destination(&self.0[from]) {
            let following = self.0[from + 1..]
                .iter()
                .find(|p| in_destination(p))
                .map(|p| p.widget);
            if before.filter(|_| before_index.is_some()) == following {
                // Crossing an unrelated lane is not a placement change.
                return;
            }
        }
        self.0[from].lane = lane;
        self.0[from].end = end;
        // The target's rank in the remaining entries drops by one only
        // when the dragged item preceded it. Rotate that interval directly.
        let to = before_index.map_or(Self::COUNT - 1, |index| index - usize::from(index > from));
        if to < from {
            self.0[to..=from].rotate_right(1);
        } else if to > from {
            self.0[from..=to].rotate_left(1);
        }
    }
}

/// Desktop h_7 badges and Small buttons, inside independent Android hit slots.
/// Use the live widget scale (including a slider scrub), not the chat font.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarMetrics {
    pub badge: f32,
    pub badge_slot: f32,
    pub button: f32,
    pub button_width: f32,
    pub button_height: f32,
    pub icon: f32,
}

impl BarMetrics {
    pub fn new(rows: crate::appearance::Rows, scale: f32) -> Self {
        use crate::control_metrics as m;
        let badge = m::COMPACT_ROW_HEIGHT * scale;
        let button = m::FACE_HEIGHT * scale;
        Self {
            badge,
            badge_slot: rows.picker.max(badge),
            button,
            // Keep the existing compact Attach/Stop/Send targets even at 80%.
            button_width: rows.picker.max(30.).max(button),
            button_height: rows.picker.max(36.).max(button),
            icon: 14. * scale,
        }
    }
}

/// A wrapped pair of strips has a vertical split, even when both rows
/// extend across the horizontal midpoint. Otherwise keep the usual x hit test.
pub(crate) fn wrapped_end(y: f32, start_bottom: Option<f32>, end_top: Option<f32>) -> Option<bool> {
    let (bottom, top) = (start_bottom?, end_top?);
    (bottom <= top).then_some(y >= (bottom + top) * 0.5)
}

#[cfg(test)]
mod tests {
    use super::{Lane::*, Widget::*, *};
    #[test]
    fn composer_faces_scale_independently_of_touch_slots_and_chat_font() {
        let mut look = crate::appearance::Appearance::default();
        let compact = BarMetrics::new(look.rows(), look.scale);
        assert_eq!(compact, BarMetrics {
            badge: 28., badge_slot: 28., button: 24., button_width: 30.,
            button_height: 36., icon: 14.,
        });
        look.text_size = 22;
        assert_eq!(BarMetrics::new(look.rows(), look.scale), compact);
        let small = BarMetrics::new(look.rows(), 0.8);
        assert_eq!((small.badge_slot, small.button_width, small.button_height), (28., 30., 36.));
        let zoomed = BarMetrics::new(look.rows(), 1.25);
        assert_eq!((zoomed.badge_slot, zoomed.button, zoomed.icon), (35., 30., 17.5));
        look.large_rows = true;
        assert_eq!(BarMetrics::new(look.rows(), 1.25), BarMetrics {
            badge_slot: 44., button_width: 44., button_height: 44., ..zoomed
        });
    }

    #[test]
    fn wrapped_drop_uses_the_nearest_row_only_when_groups_are_stacked() {
        for height in [28., 44.] {
            let bottom = 100. + height;
            assert_eq!(wrapped_end(110., Some(bottom), Some(100.)), None);
            assert_eq!(wrapped_end(110., None, Some(100.)), None);
            assert_eq!(wrapped_end(bottom + 1., Some(bottom), Some(bottom + 4.)), Some(false));
            assert_eq!(wrapped_end(bottom + 3., Some(bottom), Some(bottom + 4.)), Some(true));
        }
    }

    #[test]
    fn a_pin_blocks_drags_without_changing_visibility_or_order() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, Some(Model));
        layout.entry_mut(Usage).pinned = true;
        layout.entry_mut(Usage).visible = false;
        let before = layout;
        layout.place(Usage, Controls, false, None);
        assert_eq!(layout, before);
    }

    #[test]
    fn releasing_at_the_same_lane_position_keeps_the_serialized_layout() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, None);
        assert_eq!(layout, Layout::default());

        layout.place(Model, Dock, false, Some(Usage));
        assert_eq!(layout, Layout::default());
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(
            layout.0.map(|p| p.widget),
            [Usage, Model, Speed, Context, Quota]
        );
    }

    #[test]
    fn reorders_across_hosts_without_losing_hidden_or_pinned_widgets() {
        let mut layout = Layout::default();
        layout.place(Usage, Dock, false, Some(Model));
        assert_eq!(
            layout.0.map(|p| p.widget),
            [Usage, Model, Speed, Context, Quota]
        );
        layout.0[0].visible = false;
        layout.place(Model, Controls, true, None);
        layout.place(Speed, Controls, true, Some(Model));
        assert_eq!(
            layout.0.map(|p| p.widget),
            [Usage, Context, Quota, Speed, Model]
        );
        assert!(!layout.entry(Usage).visible);
        layout.entry_mut(Speed).pinned = true;
        layout.place(Speed, Header, false, None);
        assert_eq!(layout.entry(Speed).lane, Controls);
        assert!(layout.valid());
    }
}
