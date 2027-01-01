//! Local visual preferences only. The model catalogue and permissions never
//! belong in Android's settings store.
use crate::layout::{Layout, Widget};
use crate::turn_caption::{Caption, TurnField};
use crate::wire::TurnInfo;
use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};

// Also exercised by host tests, without linking the Android GPUI backend.
#[path = "ui/settings/choices.rs"]
pub(crate) mod choices;
#[path = "ui/settings/nav.rs"]
pub(crate) mod settings_nav;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    #[default]
    Full,
    Reduced,
    Off,
}

pub(crate) use crate::control_metrics::CornersFor;

// Desktop gets hover and switch paint from the native GPUI components.
impl CornersFor {
    pub fn switch(self) -> (f32, f32) {
        let track = self.control().clamp(0., 10.);
        (track, (track - 2.).max(0.))
    }
}

#[cfg(test)]
#[test]
fn desktop_control_and_menu_corners_follow_even_odd_and_zero_surfaces() {
    for (r, control, padding, switch) in [
        (0., 0., 4., (0., 0.)),
        (3., 1.5, 4., (1.5, 0.)),
        (16., 8., 5., (8., 6.)),
        (32., 16., 10., (10., 8.)),
    ] {
        let corners = CornersFor(r);
        assert_eq!(corners.control(), control);
        assert_eq!(corners.menu_padding(), padding);
        assert_eq!(corners.switch(), switch);
    }
}

// One list backs the tolerant legacy type and the complete snapshot
// emitted by today's writer. Only a complete typed snapshot can bypass
// migration, so a missing widget layout or a legacy field takes the old path.
macro_rules! appearance_fields {
    ($($name:ident: $kind:ty $(=> $saved:ty)?),+ $(,)?) => {
        #[derive(Deserialize, Serialize, Clone)]
        #[serde(default)]
        pub struct Appearance {
            $(pub $name: $kind,)+
        }

        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SavedAppearance {
            $($name: appearance_fields!(@saved $kind $(=> $saved)?),)+
        }

        impl From<SavedAppearance> for Appearance {
            fn from(saved: SavedAppearance) -> Self {
                Self { $($name: appearance_fields!(@stored saved.$name, $kind $(=> $saved)?),)+ }
            }
        }
    };
    (@saved $kind:ty => $saved:ty) => { $saved };
    (@saved $kind:ty) => { $kind };
    (@stored $value:expr, $kind:ty => $saved:ty) => { $value as $kind };
    (@stored $value:expr, $kind:ty) => { $value };
}

appearance_fields! {
    // The existing Value path parses decimal numbers as f64 before casting.
    corners: f32 => f64,
    // Widget size is relative to the interface scale and has its own reset.
    scale: f32 => f64,
    ui_percent: u8,
    theme: String,
    dark_palette: String,
    light_palette: String,
    system_theme: bool,
    ctrl_enter: bool,
    text_size: u8,
    compact_tools: bool,
    large_rows: bool,
    autoscroll: bool,
    show_time: bool,
    show_tps: bool,
    show_model: bool,
    show_input: bool,
    show_output: bool,
    show_cache: bool,
    order: [TurnField; 6],
    widgets: Layout,
    label_truncation: choices::LabelTruncation,
    indicators: crate::indicators::Preferences,
    motion: Motion,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            corners: 16.,
            scale: 1.,
            ui_percent: 100,
            theme: crate::palette::THEMES[0].name.to_owned(),
            dark_palette: crate::palette::THEMES[0].name.to_owned(),
            light_palette: "Proteus Light".to_owned(),
            system_theme: false,
            ctrl_enter: false,
            text_size: 16,
            compact_tools: true,
            large_rows: false,
            autoscroll: true,
            show_time: true,
            show_tps: true,
            show_model: true,
            show_input: false,
            show_output: false,
            show_cache: false,
            order: TurnField::DEFAULT,
            widgets: Layout::default(),
            indicators: Default::default(),
            label_truncation: Default::default(),
            motion: Motion::Full,
        }
    }
}

/// Layout pitch, distinct from the visual heights of controls. A touch
/// minimum belongs on the slot only when the user asks for larger targets.
#[derive(Clone, Copy)]
pub(crate) struct Rows {
    pub setting: f32,
    pub session: f32,
    pub picker: f32,
    /// Only the caption. The transcript or expanded list supplies both edges.
    pub disclosure: f32,
}

impl Rows {
    /// Unpainted room on EACH side of Back / Clear in a picker header.
    pub(crate) fn picker_slop(self) -> f32 {
        use crate::control_metrics as m;
        ((self.picker - m::FACE_HEIGHT) * 0.5).clamp(0., m::PICKER_GAP)
    }
}

impl Appearance {
    pub(crate) fn rows(&self) -> Rows {
        use crate::control_metrics as m;
        let minimum = if self.large_rows { 44. } else { 0. };
        Rows {
            setting: m::SETTING_HEIGHT.max(minimum),
            // UniformList owns the separator; navigation uses the same gap outside its rows.
            session: (m::COMPACT_ROW_HEIGHT + m::COMPACT_ROW_GAP).max(minimum),
            picker: m::COMPACT_ROW_HEIGHT.max(minimum),
            disclosure: m::CAPTION_LINE.max(minimum),
        }
    }

    pub fn prefer_palette(&mut self, name: &str) {
        let colors = crate::palette::find(name);
        let stored = if colors.dark { &mut self.dark_palette } else { &mut self.light_palette };
        *stored = colors.name.to_owned();
    }

    pub fn resolve_theme(&mut self, dark: bool) {
        self.theme.clone_from(if dark { &self.dark_palette } else { &self.light_palette });
    }

    pub fn load(saved: &str) -> Self {
        // Quickly decline differently shaped input before speculating on the
        // typed path. This guard only affects speed, not accepted settings.
        if (512..=2048).contains(&saved.len())
            && saved.starts_with("{\"corners\":")
            && [",\"motion\":\"full\"}", ",\"motion\":\"reduced\"}", ",\"motion\":\"off\"}"]
                .iter()
                .any(|end| saved.strip_suffix(end).is_some_and(|body| {
                    body.ends_with(",\"bare_tokens\":true}") || body.ends_with(",\"bare_tokens\":false}")
                }))
            && let Ok(value) = serde_json::from_str::<SavedAppearance>(saved)
        {
            return Self::from(value).repair_loaded();
        }
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(saved) else {
            return Self::default();
        };
        if let Some(o) = value.as_object_mut() {
            // 0.2.5 had three slots, 0.2.6 added context. Append missing
            // indicators without moving or unpinning any existing entries.
            if let Some(a) = o.get_mut("widgets").and_then(|v| v.as_array_mut()) {
                for (len, widget) in [(3, Widget::Context), (4, Widget::Quota)] {
                    if a.len() == len {
                        a.push(serde_json::to_value(Layout::default().entry(widget)).unwrap());
                    }
                }
            }
            // Keep a damaged or differently typed scalar from resetting other
            // preferences. Leave correctly typed values and migrations alone.
            o.retain(|key, value| match key.as_str() {
                "corners" | "scale" => value.is_number(),
                "theme" | "dark_palette" | "light_palette" => value.is_string(),
                "system_theme" | "ctrl_enter" => value.is_boolean(),
                "text_size" | "ui_percent" => u8::deserialize(&*value).is_ok(),
                "compact_tools" | "large_rows" | "autoscroll" | "show_time" | "show_tps" | "show_model"
                | "show_input" | "show_output" | "show_cache" | "show_tokens" => value.is_boolean(),
                // Drop an unsupported widget layout before applying legacy
                // defaults, not the independent appearance preferences.
                "widgets" => Layout::deserialize(&*value).is_ok(),
                "indicators" => crate::indicators::Preferences::deserialize(&*value).is_ok(),
                _ => true,
            });
            // An older client may read preferences saved by a newer one.
            // Ignore just the unsupported presentation field, not the
            // user's entire appearance. Legacy animation migration below
            // can still supply the mode if the stored name is unknown.
            if o.get("label_truncation").is_some_and(|v| choices::LabelTruncation::deserialize(v).is_err()) {
                o.remove("label_truncation");
            }
            if o.get("motion").is_some_and(|v| Motion::deserialize(v).is_err()) {
                o.remove("motion");
            }
            if o.get("order")
                .is_some_and(|v| <[TurnField; 6]>::deserialize(v).is_err())
            {
                o.remove("order");
            }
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
        let Ok(value) = serde_json::from_value::<Self>(value) else {
            return Self::default();
        };
        value.repair_loaded()
    }

    fn repair_loaded(mut self) -> Self {
        if !TurnField::DEFAULT
            .iter()
            .all(|field| self.order.contains(field))
        {
            self.order = TurnField::DEFAULT;
        }
        if !self.widgets.valid() {
            let saved = self.widgets;
            self.widgets = Layout::default();
            for placement in &mut self.widgets.0 {
                let mut matching = saved.0.iter().filter(|p| p.widget == placement.widget);
                if let Some(unique) = matching.next()
                    && matching.next().is_none()
                {
                    *placement = *unique;
                } else if placement.widget == Widget::Speed {
                    // Only a unique placement can override the legacy
                    // speed visibility when recovering a malformed array.
                    placement.visible = self.show_tps;
                }
            }
        }
        self.ui_percent = self.ui_percent.clamp(75, 200);
        if !crate::palette::find(&self.dark_palette).dark { self.dark_palette.clear(); }
        self.dark_palette = crate::palette::find(&self.dark_palette).name.to_owned();
        if crate::palette::find(&self.light_palette).dark { self.light_palette = "Proteus Light".into(); }
        if !self.system_theme {
            self.prefer_palette(&self.theme.clone());
        }
        self.theme = crate::palette::find(&self.theme).name.to_owned();
        self.text_size = self.text_size.clamp(12, 22);
        self.corners = self.corners.round().clamp(0., 32.);
        self.scale = self.scale.clamp(0.8, 1.25);
        self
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
    pub fn local_time(&self, timestamp: Option<i64>) -> Option<String> {
        timestamp
            .filter(|_| self.show_time)
            .and_then(DateTime::from_timestamp_millis)
            .map(|t| {
                // The footer shows local wall time, never the UTC offset.
                let date = t.with_timezone(&Local);
                let local = date.naive_local();
                let today = local.date() == Local::now().date_naive();
                let (pattern, capacity) = if today { ("%H:%M", 5) } else { ("%H:%M %d.%m.%Y", 16) };
                if !today && !(0..=9999).contains(&local.year()) {
                    return date.format(pattern).to_string();
                }
                let mut text = String::with_capacity(capacity);
                local.format(pattern).write_to(&mut text).expect("fixed turn time format");
                text
            })
    }
    pub fn caption(&self, timestamp: Option<i64>, turn: &TurnInfo) -> String {
        Caption {
            time: self.local_time(timestamp),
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
    fn saved_light_and_dark_palettes_follow_android_independently() {
        let mut a = Appearance::load(r#"{"theme":"Tokyo Night","ui_percent":115}"#);
        a.system_theme = true;
        a.resolve_theme(false);
        assert_eq!(a.theme, "Proteus Light");
        let mut b = Appearance::load(&serde_json::to_string(&a).unwrap());
        b.resolve_theme(true);
        assert_eq!(b.theme, "Tokyo Night");
        assert_eq!(b.ui_percent, 115);
    }

    #[test]
    fn palette_and_interface_scale_do_not_replace_legacy_widget_or_chat_preferences() {
        let old = Appearance::load(r#"{"scale":0.85,"text_size":17,"corners":10}"#);
        assert_eq!(old.ui_percent, 100);
        assert_eq!(old.theme, "Proteus Graphite");
        let mut look = old;
        look.ui_percent = 120;
        look.theme = "Tokyo Night".into();
        let saved = serde_json::to_string(&look).unwrap();
        let restored = Appearance::load(&saved);
        assert_eq!((restored.ui_percent, restored.theme.as_str()), (120, "Tokyo Night"));
        assert_eq!((restored.scale, restored.text_size, restored.corners), (0.85, 17, 10.));
        let invalid = Appearance::load(r#"{"theme":"removed","ui_percent":255,"text_size":13}"#);
        assert_eq!(invalid.theme, "Proteus Graphite");
        assert_eq!((invalid.ui_percent, invalid.text_size), (200, 13));
        let damaged = Appearance::load(r#"{"theme":[],"ui_percent":null,"corners":4}"#);
        assert_eq!((damaged.ui_percent, damaged.corners), (100, 4.));
    }

    #[test]
    fn picker_buttons_grow_without_moving_the_field_or_covering_the_next_row() {
        use crate::control_metrics as m;
        for (large_rows, expected) in [(false, 28.), (true, 32.)] {
            let rows = Appearance { large_rows, ..Default::default() }.rows();
            let extra = rows.picker_slop();
            assert!(extra <= m::PICKER_GAP && extra <= m::PICKER_PAD);
            assert_eq!(m::FACE_HEIGHT + 2. * extra, expected);
        }
    }

    #[test]
    fn desktop_row_spacing_and_large_touch_targets_survive_upgrade() {
        let mut look = Appearance::load(r#"{"corners":7,"compact_tools":false}"#);
        let pitch = |r: Rows| (r.session, r.setting, r.picker, r.disclosure);
        assert_eq!(pitch(look.rows()), (30., 35., 28., 23.));
        look.large_rows = true;
        let saved = serde_json::to_string(&look).unwrap();
        assert!(serde_json::from_str::<SavedAppearance>(&saved).is_ok());
        let restored = Appearance::load(&saved);
        assert_eq!(pitch(restored.rows()), (44., 44., 44., 44.));
        assert_eq!((restored.corners, restored.compact_tools), (7., false));
        let bad = Appearance::load(r#"{"large_rows":"other","corners":3}"#);
        assert_eq!((bad.large_rows, bad.corners), (false, 3.));
    }

    #[test]
    fn footer_uses_local_wall_time_and_keeps_signed_years() {
        use chrono::{TimeZone as _, Utc};

        let look = Appearance { show_model: false, show_tps: false, ..Appearance::default() };
        let turn = TurnInfo {
            input_tokens: None, cached_input_tokens: None, output_tokens: None,
            tps: None, model: String::new(),
        };
        for year in [-12001, 0, 2017, 12001] {
            let timestamp = Utc.with_ymd_and_hms(year, 7, 3, 0, 2, 0).single().unwrap();
            let local = timestamp.with_timezone(&Local);
            let today = local.date_naive() == Local::now().date_naive();
            let expected = local.format(if today { "%H:%M" } else { "%H:%M %d.%m.%Y" }).to_string();
            assert_eq!(look.caption(Some(timestamp.timestamp_millis()), &turn), expected);
        }
    }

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
    #[test]
    fn old_widget_slots_keep_their_order_visibility_and_pin_on_upgrade() {
        let mut a = Appearance::default();
        a.widgets.place(Widget::Usage, crate::layout::Lane::Header, true, None);
        a.widgets.entry_mut(Widget::Usage).pinned = true;
        a.widgets.entry_mut(Widget::Model).visible = false;
        let old: Vec<_> = a.widgets.0.iter().filter(|p| !matches!(p.widget, Widget::Context | Widget::Quota)).collect();
        let v = serde_json::json!({"widgets":old});
        let b = Appearance::load(&v.to_string());
        assert_eq!(&b.widgets.0[..3], old.into_iter().copied().collect::<Vec<_>>());
        assert!(b.widgets.entry(Widget::Context).visible);
        assert!(b.widgets.entry(Widget::Quota).visible);
        a.widgets.entry_mut(Widget::Context).visible = false;
        let old: Vec<_> = a.widgets.0.iter().filter(|p| p.widget != Widget::Quota).collect();
        let b = Appearance::load(&serde_json::json!({"widgets": old}).to_string());
        assert_eq!(&b.widgets.0[..4], old.into_iter().copied().collect::<Vec<_>>());
        assert_eq!(b.widgets.0[4], Layout::default().entry(Widget::Quota));
    }

    #[test]
    fn unsupported_widget_layout_keeps_unrelated_preferences() {
        let mut saved = serde_json::to_value(Appearance {
            motion: Motion::Off,
            corners: 7.,
            autoscroll: false,
            show_tps: false,
            ..Appearance::default()
        })
        .unwrap();
        // A newer client saved a placement this version does not understand.
        saved["widgets"][0]["widget"] = "latency".into();
        let loaded = Appearance::load(&saved.to_string());
        // An unreadable layout uses the same legacy Speed migration as a missing one.
        let mut expected = Layout::default();
        expected.0.iter_mut().find(|p| p.widget == Widget::Speed).unwrap().visible = false;
        assert_eq!(loaded.widgets, expected);
        assert_eq!(loaded.motion, Motion::Off);
        assert_eq!(loaded.corners, 7.);
        assert!(!loaded.autoscroll && !loaded.show_tps);
    }

    #[test]
    fn unavailable_motion_mode_keeps_the_rest_of_the_saved_appearance() {
        let loaded = Appearance::load(
            r#"{"motion":"system","animations":false,"corners":7,"text_size":20,
                "autoscroll":false,"order":["model","time","cache","tps","input","output"]}"#,
        );
        assert_eq!(loaded.motion, Motion::Off);
        assert_eq!(loaded.corners, 7.);
        assert_eq!(loaded.text_size, 20);
        assert!(!loaded.autoscroll);
        assert_eq!(loaded.order[0], TurnField::Model);
    }

    #[test]
    fn unavailable_caption_field_only_resets_caption_order() {
        for order in [
            r#"["latency","model","time","tps","cache","input"]"#,
            r#"["time","model"]"#,
        ] {
            let loaded = Appearance::load(&format!(
                r#"{{"motion":"reduced","scale":1.2,"show_output":true,"order":{order}}}"#
            ));
            assert_eq!(loaded.order, TurnField::DEFAULT);
            assert_eq!(loaded.motion, Motion::Reduced);
            assert_eq!(loaded.scale, 1.2);
            assert!(loaded.show_output);
        }
    }
    #[test]
    fn malformed_saved_scalar_does_not_discard_other_preferences() {
        for malformed in [
            r#""text_size":"large""#,
            r#""text_size":500"#,
            r#""scale":null"#,
            r#""compact_tools":"false""#,
            r#""show_tokens":"legacy""#,
        ] {
            let loaded = Appearance::load(&format!(
                r#"{{"motion":"reduced","corners":8,"autoscroll":false,
                    "show_time":false,{malformed}}}"#,
            ));
            assert_eq!(loaded.motion, Motion::Reduced, "{malformed}");
            assert_eq!(loaded.corners, 8.);
            assert!(!loaded.autoscroll && !loaded.show_time);
            assert!(loaded.compact_tools);
            assert_eq!(loaded.text_size, 16);
            assert_eq!(loaded.scale, 1.);
            assert!(!loaded.show_input && !loaded.show_output);
        }
    }

    #[test]
    fn unsupported_widget_layout_does_not_discard_appearance_preferences() {
        for widgets in [
            "null",
            "[]",
            r#"[{"widget":"model","lane":"new_lane","end":false,
                "visible":true,"pinned":false}]"#,
        ] {
            let loaded = Appearance::load(&format!(
                r#"{{"motion":"reduced","corners":8,"autoscroll":false,
                    "show_tps":false,"show_output":true,"widgets":{widgets}}}"#,
            ));
            assert_eq!(loaded.motion, Motion::Reduced, "{widgets}");
            assert_eq!(loaded.corners, 8.);
            assert!(!loaded.autoscroll);
            assert!(loaded.show_output);
            assert!(loaded.widgets.valid());
            assert!(!loaded.widgets.entry(Widget::Speed).visible);
        }
    }

    #[test]
    fn duplicate_widget_repairs_only_ambiguous_and_missing_placements() {
        use crate::layout::Lane;
        let mut saved = Appearance {
            show_tps: false,
            ..Appearance::default()
        };
        saved.widgets.place(Widget::Model, Lane::Header, true, None);
        let model = saved.widgets.entry(Widget::Model);
        let usage = saved.widgets.entry(Widget::Usage);
        let pinned_usage = crate::layout::Placement { pinned: true, ..usage };
        saved.widgets.0 = [usage, model, pinned_usage, saved.widgets.entry(Widget::Context), saved.widgets.entry(Widget::Quota)];

        let loaded = Appearance::load(&serde_json::to_string(&saved).unwrap());
        assert!(loaded.widgets.valid());
        assert_eq!(loaded.widgets.entry(Widget::Model), model);
        assert_eq!(loaded.widgets.entry(Widget::Usage), Layout::default().entry(Widget::Usage));
        assert!(!loaded.widgets.entry(Widget::Speed).visible);

        // A unique explicit placement still overrides the independent
        // caption setting, even when two other widget slots need repair.
        let speed = crate::layout::Placement {
            widget: Widget::Speed,
            ..usage
        };
        saved.widgets.0 = [usage, speed, pinned_usage, saved.widgets.entry(Widget::Context), saved.widgets.entry(Widget::Quota)];
        let loaded = Appearance::load(&serde_json::to_string(&saved).unwrap());
        assert!(loaded.widgets.valid());
        assert_eq!(loaded.widgets.entry(Widget::Speed), speed);
        assert!(!loaded.show_tps);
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
    let repaired = Appearance::load(&serde_json::to_string(&v).unwrap());
    assert!(repaired.widgets.valid());
    assert_eq!(repaired.widgets.entry(Widget::Model), v.widgets.entry(Widget::Model));
    assert_eq!(repaired.widgets.entry(Widget::Usage), Layout::default().entry(Widget::Usage));
    assert!(!repaired.widgets.entry(Widget::Speed).visible);
}
