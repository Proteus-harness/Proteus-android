//! The phone has three horizontal widget hosts and no vertical rail. Position,
//! visibility and pinning are saved: a missing metric never edits layout.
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
            Self::Model => "Model",
            Self::Usage => "Объём сессии",
            Self::Speed => "TPS",
            Self::Context => "Context",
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

    pub fn toggle_pin(&mut self, widget: Widget) -> bool {
        let p = self.entry_mut(widget);
        if !p.visible {
            return false;
        }
        p.pinned = !p.pinned;
        true
    }

    pub fn toggle_visibility(&mut self, widget: Widget) -> bool {
        let p = self.entry_mut(widget);
        if p.visible {
            if p.pinned {
                return false;
            }
            p.visible = false;
        } else {
            // Restoring removes the placement override, including a legacy
            // hidden pin. Do not reset any other widget's lane or order.
            let defaults = Self::default();
            let original = defaults.entry(widget);
            let next = defaults.0.iter().skip_while(|d| d.widget != widget).skip(1)
                .map(|d| self.entry(d.widget))
                .find(|d| d.lane == original.lane && d.end == original.end)
                .map(|d| d.widget);
            *self.entry_mut(widget) = original;
            self.place(widget, original.lane, original.end, next);
        }
        true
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

/// Widget zoom never changes the native Small action or its tap area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BarMetrics {
    pub badge: f32,
    pub badge_slot_height: f32,
    pub action_pitch: f32,
    pub hit_width: f32,
    pub hit_height: f32,
}

impl BarMetrics {
    pub const SLOT_SCALE: f32 = 1.;

    pub fn new(rows: crate::appearance::Rows, scale: f32) -> Self {
        use crate::control_metrics as m;
        let badge = m::COMPACT_ROW_HEIGHT * scale;
        Self {
            badge,
            badge_slot_height: rows.picker.max(badge),
            action_pitch: rows.picker.max(m::ACTION_SLOT),
            hit_width: rows.picker.max(30.),
            hit_height: rows.picker.max(36.),
        }
    }

    // In large mode the extra half-pitch fits inside input_body's padding.
    // Keep the full 44px target but don't indent icons by another 8px.
    pub fn outer_reach(self) -> f32 {
        (self.action_pitch - crate::control_metrics::ACTION_SLOT) * 0.5
    }
}

/// Byte boundary of the selected model, including the optional pending
/// marker. The provider's own label may itself contain the separator.
pub(crate) fn model_prefix(caption: &str, model: &str) -> usize {
    for prefix in ["", "→ "] {
        if let Some(tail) = caption.strip_prefix(prefix).and_then(|s| s.strip_prefix(model))
            && tail.starts_with(" · ")
        {
            return caption.len() - tail.len();
        }
    }
    caption.len()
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
    fn only_badges_zoom_with_the_widget_slider() {
        let mut look = crate::appearance::Appearance::default();
        for large in [false, true] {
            look.large_rows = large;
            for scale in [0.8, 1., 1.1, 1.25] {
                let bar = BarMetrics::new(look.rows(), scale);
                assert_eq!(bar.badge, 28. * scale);
                assert_eq!(bar.action_pitch, if large { 44. } else { 28. });
                assert_eq!((bar.hit_width, bar.hit_height), if large { (44., 44.) } else { (30., 36.) });
                look.text_size = 22;
                assert_eq!(bar, BarMetrics::new(look.rows(), scale));
            }
        }
    }

    #[test]
    fn three_outside_edges_have_the_same_inset_without_moving_hits_into_a_neighbour() {
        use crate::control_metrics as m;
        let mut look = crate::appearance::Appearance::default();
        for large in [false, true] {
            look.large_rows = large;
            let bar = BarMetrics::new(look.rows(), 1.);
            let center = 1. + 8. - bar.outer_reach() + bar.action_pitch * 0.5;
            assert_eq!(center, 23.);
            assert_eq!(center - m::FACE_HEIGHT * 0.5, 11.);
            assert!(bar.outer_reach() + bar.hit_width - bar.action_pitch <= 8.);
            assert!((bar.hit_height - bar.action_pitch) * 0.5 <= 4.);
            assert!(bar.action_pitch >= m::FACE_HEIGHT);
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
    fn restore_clears_only_the_hidden_override_and_pins_prevent_hiding() {
        let mut layout = Layout::default();
        layout.place(Usage, Header, true, None);
        assert!(layout.toggle_pin(Usage));
        let pinned = layout;
        assert!(!layout.toggle_visibility(Usage));
        assert_eq!(layout, pinned);
        assert!(layout.toggle_pin(Usage));
        assert!(layout.toggle_visibility(Usage));
        assert!(!layout.toggle_pin(Usage));
        layout.entry_mut(Usage).pinned = true; // saved by an older phone
        layout.place(Context, Controls, true, None);
        let other = layout.entry(Context);
        assert!(layout.toggle_visibility(Usage));
        assert_eq!(layout.entry(Usage), Layout::default().entry(Usage));
        assert_eq!(layout.entry(Context), other);
        assert_eq!(layout.0.iter().filter(|p| p.lane == Dock && !p.end)
            .map(|p| p.widget).collect::<Vec<_>>(), [Model, Usage, Quota]);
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

#[test]
fn compact_model_never_splits_an_id_or_loses_a_pending_marker() {
    let model = "Луна · β";
    for prefix in ["", "→ "] {
        for suffix in ["", " · high", " · очень · долго"] {
            let full = format!("{prefix}{model}{suffix}");
            assert_eq!(&full[..model_prefix(&full, model)], format!("{prefix}{model}"));
        }
    }
    assert_eq!(model_prefix("Луна", "Другой"), "Луна".len());
}
