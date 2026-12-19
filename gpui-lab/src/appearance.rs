//! Local visual preferences only. The model catalogue and permissions never
//! belong in Android's settings store.
use crate::layout::{Layout, Widget};
use crate::turn_caption::{Caption, TurnField};
use crate::wire::TurnInfo;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    #[default]
    Full,
    Reduced,
    Off,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct Appearance {
    pub corners: f32,
    pub scale: f32,
    pub text_size: u8,
    pub compact_tools: bool,
    pub autoscroll: bool,
    pub show_time: bool,
    pub show_tps: bool,
    pub show_model: bool,
    pub show_input: bool,
    pub show_output: bool,
    pub show_cache: bool,
    pub order: [TurnField; 6],
    pub widgets: Layout,
    pub motion: Motion,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            corners: 16.,
            scale: 1.,
            text_size: 16,
            compact_tools: true,
            autoscroll: true,
            show_time: true,
            show_tps: true,
            show_model: true,
            show_input: false,
            show_output: false,
            show_cache: false,
            order: TurnField::DEFAULT,
            widgets: Layout::default(),
            motion: Motion::Full,
        }
    }
}

impl Appearance {
    pub fn load(saved: &str) -> Self {
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(saved) else {
            return Self::default();
        };
        if let Some(o) = value.as_object_mut() {
            if o.remove("animations").and_then(|v| v.as_bool()) == Some(false) {
                o.entry("motion").or_insert("off".into());
            }
            if let Some(tokens) = o.remove("show_tokens") {
                o.entry("show_input").or_insert(tokens.clone());
                o.entry("show_output").or_insert(tokens);
            }
            if !o.contains_key("widgets")
                && o.get("show_tps").and_then(|v| v.as_bool()) == Some(false)
            {
                let mut layout = Layout::default();
                for p in &mut layout.0 {
                    if p.widget == Widget::Speed {
                        p.visible = false;
                    }
                }
                o.insert("widgets".into(), serde_json::to_value(layout).unwrap());
            }
        }
        let mut v: Self = serde_json::from_value(value).unwrap_or_default();
        if !TurnField::DEFAULT
            .iter()
            .all(|field| v.order.contains(field))
        {
            v.order = TurnField::DEFAULT;
        }
        if !v.widgets.valid() {
            v.widgets = Layout::default();
        }
        v.text_size = v.text_size.clamp(12, 22);
        v.corners = v.corners.round().clamp(0., 32.);
        v.scale = v.scale.clamp(0.8, 1.25);
        v
    }
    pub fn toggle(&mut self, field: TurnField) -> &mut bool {
        match field {
            TurnField::Time => &mut self.show_time,
            TurnField::Model => &mut self.show_model,
            TurnField::Tps => &mut self.show_tps,
            TurnField::Cache => &mut self.show_cache,
            TurnField::Input => &mut self.show_input,
            TurnField::Output => &mut self.show_output,
        }
    }
    pub fn enabled(&self, field: TurnField) -> bool {
        match field {
            TurnField::Time => self.show_time,
            TurnField::Model => self.show_model,
            TurnField::Tps => self.show_tps,
            TurnField::Cache => self.show_cache,
            TurnField::Input => self.show_input,
            TurnField::Output => self.show_output,
        }
    }
    pub fn move_field(&mut self, from: usize, to: usize) {
        if from < to {
            self.order[from..=to].rotate_left(1);
        } else if from > to {
            self.order[to..=from].rotate_right(1);
        }
    }
    pub fn caption(&self, timestamp: Option<i64>, turn: &TurnInfo) -> String {
        let time = timestamp
            .filter(|_| self.show_time)
            .and_then(DateTime::from_timestamp_millis)
            .map(|t| {
                let date = t.with_timezone(&Local);
                let today = date.date_naive() == Local::now().date_naive();
                date.format(if today { "%H:%M" } else { "%H:%M %d.%m.%Y" })
                    .to_string()
            });
        Caption {
            time,
            input: turn.input_tokens,
            output: turn.output_tokens,
            cached: turn.cached_input_tokens,
            tps: turn.tps,
        }
        .render(
            self.order,
            |f| self.enabled(f),
            |add| add(turn.model.trim()),
        )
        .0
    }
}

/// Index under the finger, rounded to the nearest discrete slider tick.
pub fn tick(fraction: f32, count: usize) -> usize {
    (fraction.clamp(0., 1.) * count.saturating_sub(1) as f32).round() as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_preserves_opt_out_and_new_modes_survive_upgrades() {
        assert_eq!(Appearance::load("{}").motion, Motion::Full);
        assert_eq!(
            Appearance::load(r#"{"animations":true}"#).motion,
            Motion::Full
        );
        let old = Appearance::load(r#"{"animations":false,"corners":7}"#);
        assert_eq!((old.motion, old.corners), (Motion::Off, 7.));
        let v = Appearance::load(r#"{"animations":false,"motion":"reduced"}"#);
        assert_eq!(v.motion, Motion::Reduced);
        assert_eq!(
            Appearance::load(&serde_json::to_string(&v).unwrap()).motion,
            v.motion
        );
    }
    fn info() -> TurnInfo {
        TurnInfo {
            tps: Some(1.25),
            model: "alpha".into(),
            input_tokens: Some(100),
            cached_input_tokens: Some(98),
            output_tokens: Some(3),
        }
    }
    #[test]
    fn upgrade_splits_tokens_and_preserves_disabled_dock_speed() {
        let mut v =
            Appearance::load(r#"{"show_tokens":true,"show_tps":false,"corners":0,"scale":1.15}"#);
        assert!(
            v.show_input
                && v.show_output
                && !v.widgets.entry(Widget::Speed).visible
                && v.corners == 0.
        );
        *v.toggle(TurnField::Input) = false;
        v.move_field(5, 0);
        assert_eq!(v.caption(None, &info()), "Выход 3  ·  alpha");
        let again = Appearance::load(&serde_json::to_string(&v).unwrap());
        assert_eq!(again.order, v.order);
        assert!(!again.show_input && again.show_output);
    }
    #[test]
    fn incomplete_results_do_not_reuse_another_turn() {
        let mut v = Appearance::load(
            r#"{"order":["model","time","cache","model","input","output"],"show_cache":true}"#,
        );
        assert_eq!(v.order, TurnField::DEFAULT);
        v.move_field(2, 4);
        assert_eq!(
            v.caption(None, &info()),
            "1,2 TPS  ·  Cache hit 98 %  ·  alpha"
        );
        let mut t = info();
        t.cached_input_tokens = Some(101);
        t.model.clear();
        t.tps = None;
        assert!(v.caption(None, &t).is_empty());
    }
    #[test]
    fn finger_travel_clips_to_ends_and_supports_one_level() {
        assert_eq!(tick(-0.1, 4), 0);
        assert_eq!(tick(0.52, 4), 2);
        assert_eq!(tick(1.1, 4), 3);
        assert_eq!(tick(1., 1), 0);
    }
}
#[cfg(test)]
#[test]
fn widget_choice_and_independent_stamp_survive_restart() {
    use crate::layout::Lane;
    let mut v = Appearance::default();
    v.widgets.place(Widget::Model, Lane::Controls, false, None);
    v.show_tps = false;
    let copy = Appearance::load(&serde_json::to_string(&v).unwrap());
    assert_eq!(copy.widgets, v.widgets);
    assert!(copy.widgets.entry(Widget::Speed).visible && !copy.show_tps);
    v.widgets.0[1] = v.widgets.0[0];
    assert_eq!(
        Appearance::load(&serde_json::to_string(&v).unwrap()).widgets,
        Layout::default()
    );
}
