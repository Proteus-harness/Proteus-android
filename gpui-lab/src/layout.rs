//! The phone has three horizontal widget hosts and no vertical rail. Position,
//! visibility and pinning are independent: a missing metric never edits layout.
use serde::{Deserialize, Serialize};

pub(crate) mod reorder;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Widget {
    Model,
    Usage,
    Speed,
    Context,
    Quota,
}
impl Widget {
    pub fn title(self) -> &'static str {
        match self {
            Self::Model => "Модель",
            Self::Usage => "Токены и кэш",
            Self::Speed => "Скорость",
            Self::Context => "Контекст",
            Self::Quota => "Лимиты модели",
        }
    }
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
impl Placement {
    pub fn location(self) -> &'static str {
        if !self.visible {
            return "Скрыт";
        }
        match (self.lane, self.end) {
            (Lane::Header, false) => "Заголовок · слева",
            (Lane::Header, true) => "Заголовок · справа",
            (Lane::Dock, false) => "Над полем · слева",
            (Lane::Dock, true) => "Над полем · справа",
            (Lane::Controls, false) => "Под полем · слева",
            (Lane::Controls, true) => "Под полем · справа",
        }
    }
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
                // Like Desktop, quota belongs next to the model and usage.
                // Existing placements are loaded as saved, never relocated.
                end: matches!(widget, Widget::Speed | Widget::Context),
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
    // Only the vertical hit area grows. Horizontal padding belongs to WidgetBar.
    pub badge_slot_height: f32,
    pub button: f32,
    pub button_width: f32,
    pub button_height: f32,
    pub icon: f32,
}

impl BarMetrics {
    // Faces scale with the widget preference, their shared outside edges don't.
    pub const SLOT_SCALE: f32 = 1.;

    /// Borrow space from the eight-pixel horizontal and four-pixel vertical
    /// gaps instead of pushing the face away from the field. An explicit
    /// large touch row stays large; neither target crosses a neighbour.
    pub fn button_reach(self) -> (f32, f32) {
        if self.button_width >= 44. { return (0., 0.); }
        let width = self.button.max(crate::control_metrics::FACE_HEIGHT);
        let x = ((self.button_width - width) / 2.).min(3.);
        let y = ((self.button_height - self.badge_slot_height) / 2.).max(0.);
        (x, y)
    }

    pub fn new(rows: crate::appearance::Rows, scale: f32) -> Self {
        use crate::control_metrics as m;
        let badge = m::COMPACT_ROW_HEIGHT * scale;
        let button = m::FACE_HEIGHT * scale;
        Self {
            badge,
            badge_slot_height: rows.picker.max(badge),
            button,
            // Keep the existing compact Attach/Stop/Send targets even at 80%.
            button_width: rows.picker.max(30.).max(button),
            button_height: rows.picker.max(36.).max(button),
            icon: 14. * scale,
        }
    }
}

/// Only offer a parent page if it has something besides the model link.
/// `model` is the catalog supplied by the session, in its original order.
#[derive(Clone, Copy)]
pub(crate) struct ModelMenu<'a> {
    pub model: Option<&'a crate::wire::Setting>,
    pub effort: Option<&'a crate::wire::Setting>,
    pub queued: Option<&'a str>,
}

impl<'a> ModelMenu<'a> {
    pub const WIDTH: f32 = 332.;

    pub fn new(settings: &'a [crate::wire::Setting], queued: Option<&'a str>, blocked: bool) -> Self {
        let model = settings.iter().find(|f| f.id == "model" && !f.options.is_empty());
        // The levels belong to the applied model, not its pending replacement.
        let effort = if blocked || queued == Some("model") {
            None
        } else {
            // Filtering can leave exactly one replacement for a hidden level.
            // A naturally fixed, already selected effort needs no control.
            settings.iter().find(|f| f.id == "reasoning_effort" && match f.options.as_slice() {
                [] => false,
                [only] => only.value != f.value,
                _ => true,
            })
        };
        Self { model, effort, queued: if blocked { None } else { queued } }
    }

    pub fn summary(self) -> bool {
        self.effort.is_some() || self.queued.is_some()
    }

    pub fn empty_label(self) -> &'static str {
        if self.model.is_some() {
            "Подходящих Model нет"
        } else {
            "Выбор модели недоступен"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Lane::*, Widget::*, *};
    #[test]
    fn composer_faces_scale_independently_of_touch_slots_and_chat_font() {
        let mut look = crate::appearance::Appearance::default();
        let compact = BarMetrics::new(look.rows(), look.scale);
        assert_eq!(compact, BarMetrics {
            badge: 28., badge_slot_height: 28., button: 24., button_width: 30.,
            button_height: 36., icon: 14.,
        });
        look.text_size = 22;
        assert_eq!(BarMetrics::new(look.rows(), look.scale), compact);
        let small = BarMetrics::new(look.rows(), 0.8);
        assert_eq!((small.badge_slot_height, small.button_width, small.button_height), (28., 30., 36.));
        let zoomed = BarMetrics::new(look.rows(), 1.25);
        assert_eq!((zoomed.badge_slot_height, zoomed.button, zoomed.icon), (35., 30., 17.5));
        look.large_rows = true;
        assert_eq!(BarMetrics::new(look.rows(), 1.25), BarMetrics {
            badge_slot_height: 44., button_width: 44., button_height: 44., ..zoomed
        });
    }

    #[test]
    fn composer_hits_share_the_gaps_without_growing_the_control_row() {
        let mut look = crate::appearance::Appearance::default();
        let bar = BarMetrics::new(look.rows(), 1.);
        let (x, y) = bar.button_reach();
        assert_eq!(bar.button_width - x * 2., 24.);
        assert_eq!(bar.button_height - y * 2., 28.);
        for large in [false, true] {
            look.large_rows = large;
            for scale in [0.8, 1., 1.1, 1.25] {
                let bar = BarMetrics::new(look.rows(), scale);
                let (x, y) = bar.button_reach();
                assert!(x >= 0. && x * 2. < 8. && (0.0..=4.0).contains(&y));
                assert!(bar.button_width - x * 2. >= bar.button);
                assert!(bar.button_height - y * 2. >= bar.button);
                if large {
                    assert_eq!(bar.button_height - y * 2., 44.);
                }
            }
        }
    }

    #[test]
    fn badge_spacing_is_independent_of_the_vertical_target_and_face_scale() {
        use crate::control_metrics::WidgetBar;
        let mut look = crate::appearance::Appearance::default();
        for large in [false, true] {
            look.large_rows = large;
            for scale in [0.8, 1., 1.25] {
                let bar = BarMetrics::new(look.rows(), scale);
                assert!(bar.badge_slot_height >= bar.badge);
                for (kind, gap) in [(WidgetBar::Header, 2.), (WidgetBar::Composer, 4.)] {
                    let inset = kind.inset() * BarMetrics::SLOT_SCALE;
                    assert_eq!(inset * 2., gap);
                }
            }
        }
    }

    #[test]
    fn model_picker_has_a_parent_only_for_an_adjustable_or_queued_setting() {
        let mut fields: Vec<crate::wire::Setting> =
            serde_json::from_str(include_str!("preview-options.json")).unwrap();
        let normal = ModelMenu::new(&fields, None, false);
        assert!(normal.summary() && normal.effort.is_some());
        let pending = ModelMenu::new(&fields, Some("model"), false);
        assert!(pending.summary() && pending.effort.is_none());
        let blocked = ModelMenu::new(&fields, Some("reasoning_effort"), true);
        assert!(!blocked.summary() && blocked.model.is_some());
        fields[1].options.truncate(1);
        assert!(ModelMenu::new(&fields, None, false).summary());
        fields[1].value = fields[1].options[0].value.clone();
        assert!(!ModelMenu::new(&fields, None, false).summary());
        assert!(ModelMenu::new(&fields, Some("reasoning_effort"), false).summary());
        let direct = ModelMenu::new(&fields[..1], None, false);
        assert!(!direct.summary());
        assert_eq!(direct.empty_label(), "Подходящих Model нет");
        fields[0].options.clear();
        let empty = ModelMenu::new(&fields, None, true);
        assert!(empty.model.is_none() && !empty.summary());
        assert_eq!(empty.empty_label(), "Выбор модели недоступен");
        assert_eq!(empty.empty_label(), ModelMenu::new(&[], None, false).empty_label());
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
        layout.place(Usage, Dock, false, Some(Quota));
        layout.place(Quota, Dock, false, None);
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
