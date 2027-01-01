//! A selector owns its values, order and labels. No preference is persisted
//! as a menu index. The same typed mapping drives the trigger, menu and reset.
use crate::appearance::{Appearance, Motion};
use crate::indicators::{Ring, Usage};
use crate::layout::Widget;
use crate::palette;

pub(crate) trait Choice {
    fn title(&self) -> &'static str;
    fn len(&self) -> usize;
    fn label(&self, index: usize) -> &'static str;
    fn current(&self, look: &Appearance) -> usize;
    fn set(&self, look: &mut Appearance, index: usize) -> bool;
}

struct Field<T: 'static> {
    title: &'static str,
    options: &'static [(T, &'static str)],
    read: fn(&Appearance) -> T,
    write: fn(&mut Appearance, T),
}

impl<T: Copy + Eq> Choice for Field<T> {
    fn title(&self) -> &'static str { self.title }
    fn len(&self) -> usize { self.options.len() }
    fn label(&self, index: usize) -> &'static str { self.options[index].1 }
    fn current(&self, look: &Appearance) -> usize {
        let current = (self.read)(look);
        self.options.iter().position(|&(v, _)| v == current).unwrap_or(self.options.len())
    }
    fn set(&self, look: &mut Appearance, index: usize) -> bool {
        let Some(&(value, _)) = self.options.get(index) else { return false };
        if (self.read)(look) == value { return false; }
        (self.write)(look, value);
        true
    }
}

// None means follow Android, not the palette that happened to be active
// when the user selected the system setting.
pub(crate) const THEME: &dyn Choice = &Field {
    title: "Тема",
    options: &[(None, "Как в системе"), (Some(true), "Тёмная"), (Some(false), "Светлая")],
    read: |a| (!a.system_theme).then(|| palette::find(&a.theme).dark),
    write: |a, dark| {
        a.system_theme = dark.is_none();
        if let Some(dark) = dark {
            a.resolve_theme(dark);
        }
    },
};

struct PaletteChoice {
    dark: bool,
}

impl PaletteChoice {
    // The snapshot already has Desktop's ordering and translated captions.
    fn options(&self) -> impl Iterator<Item = &'static palette::Palette> {
        palette::THEMES.iter().filter(|p| p.dark == self.dark)
    }
}

impl Choice for PaletteChoice {
    fn title(&self) -> &'static str {
        if self.dark { "Тёмная палитра" } else { "Светлая палитра" }
    }
    fn len(&self) -> usize { self.options().count() }
    fn label(&self, index: usize) -> &'static str { self.options().nth(index).unwrap().label }
    fn current(&self, look: &Appearance) -> usize {
        let name = if self.dark { &look.dark_palette } else { &look.light_palette };
        self.options().position(|p| p.name == name).unwrap_or(0)
    }
    fn set(&self, look: &mut Appearance, index: usize) -> bool {
        let Some(palette) = self.options().nth(index) else { return false };
        if index == self.current(look) { return false; }
        look.prefer_palette(palette.name);
        if palette::find(&look.theme).dark == self.dark {
            look.resolve_theme(self.dark);
        }
        true
    }
}

pub(crate) const DARK: &dyn Choice = &PaletteChoice { dark: true };
pub(crate) const LIGHT: &dyn Choice = &PaletteChoice { dark: false };

// Keep an old slider value (e.g. 115%) until the user chooses a Desktop step.
pub(crate) const SCALE: &dyn Choice = &Field {
    title: "Масштаб интерфейса",
    options: &[(75, "75%"), (80, "80%"), (90, "90%"), (100, "100%"), (110, "110%"),
        (125, "125%"), (150, "150%"), (175, "175%"), (200, "200%")],
    read: |a| a.ui_percent,
    write: |a, v| a.ui_percent = v,
};

pub(crate) const SEND: &dyn Choice = &Field {
    title: "Отправка сообщения",
    options: &[(false, "Enter"), (true, "Ctrl + Enter")],
    read: |a| a.ctrl_enter,
    write: |a, v| a.ctrl_enter = v,
};

pub(crate) const MOTION: &dyn Choice = &Field {
    title: "Анимации",
    options: &[
        (Motion::Full, "Полные"),
        (Motion::Reduced, "Уменьшенные"),
        (Motion::Off, "Выключены"),
    ],
    read: |a| a.motion,
    write: |a, v| a.motion = v,
};
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LabelTruncation {
    #[default]
    Fade,
    Ellipsis,
}

pub(crate) const TRUNCATION: &dyn Choice = &Field {
    title: "Длинные подписи",
    options: &[
        (LabelTruncation::Fade, "Плавное затемнение"),
        (LabelTruncation::Ellipsis, "Многоточие"),
    ],
    read: |a| a.label_truncation,
    write: |a, value| a.label_truncation = value,
};

// In appearance-page order. A trigger and its retained exit use the same
// field identity even when two controls have identical captions.
pub(crate) const APPEARANCE: &[&dyn Choice] = &[THEME, DARK, LIGHT, SCALE, MOTION, TRUNCATION];

const EMPTY: &[(bool, &str)] = &[(true, "Скрывать"), (false, "Показывать")];
const RING: &[(Ring, &str)] = &[
    (Ring::RingNumber, "Кольцо с числом"),
    (Ring::Ring, "Только кольцо"),
    (Ring::Number, "Только процент"),
];

macro_rules! preference {
    ($title:literal, $options:expr, $field:ident) => {
        &Field {
            title: $title,
            options: $options,
            read: |a| a.indicators.$field,
            write: |a, v| a.indicators.$field = v,
        }
    };
}

pub(crate) fn for_widget(widget: Widget) -> &'static [&'static dyn Choice] {
    const CONTEXT: &[&dyn Choice] = &[
        preference!("При отсутствии данных", EMPTY, hide_empty_context),
        preference!("Вид индикатора", RING, context),
    ];
    const QUOTA: &[&dyn Choice] = &[
        preference!("При отсутствии данных", EMPTY, hide_empty_quota),
        preference!("Вид индикатора", RING, quota),
    ];
    const SPEED: &[&dyn Choice] = &[
        preference!("При отсутствии данных", EMPTY, hide_empty_speed),
        preference!("Точность", &[(false, "Целое число"), (true, "Один знак после запятой")], decimal_speed),
    ];
    const USAGE: &[&dyn Choice] = &[
        preference!("В строке чата", &[
            (Usage::Title, "Иконка и название"),
            (Usage::Icon, "Только иконка"),
            (Usage::Cache, "Cache hit"),
            (Usage::Input, "Вход"),
            (Usage::Output, "Выход"),
            (Usage::All, "Все показатели"),
        ], usage),
        preference!("Длина чисел", &[(false, "Короткие (23m)"), (true, "Точные (23 000 000)")], exact_tokens),
        preference!("Все показатели", &[(false, "С подписями"), (true, "Только числа")], bare_tokens),
    ];
    match widget {
        Widget::Model => &[],
        Widget::Context => CONTEXT,
        Widget::Quota => QUOTA,
        Widget::Speed => SPEED,
        Widget::Usage => USAGE,
    }
}

#[cfg(test)]
#[test]
fn every_selector_round_trips_and_resets_only_its_own_field() {
    let mut look = Appearance::default();
    look.corners = 0.;
    look.indicators.hide_zero_credits = false;
    let original = look.indicators;
    for widget in [Widget::Context, Widget::Quota, Widget::Speed, Widget::Usage] {
        for &field in for_widget(widget) {
            let default = field.current(&Appearance::default());
            for i in 0..field.len() {
                assert!(!field.label(i).is_empty());
                field.set(&mut look, i);
                assert_eq!(field.current(&look), i);
                assert!(!field.set(&mut look, i));
            }
            assert!(!field.set(&mut look, field.len()));
            field.set(&mut look, default);
            assert_eq!(look.indicators, original);
        }
    }
    assert!(SEND.set(&mut look, 1));
    assert!(Appearance::load(&serde_json::to_string(&look).unwrap()).ctrl_enter);
    assert!(SCALE.set(&mut look, 8));
    assert_eq!(look.ui_percent, 200);
    assert!(MOTION.set(&mut look, 2));
    assert_eq!(look.motion, Motion::Off);
    assert_eq!(look.corners, 0.);
    assert_eq!(look.indicators, original);
}

#[cfg(test)]
#[test]
fn scale_steps_keep_the_saved_value_distinct_from_widget_size() {
    let mut look = Appearance::load(r#"{"ui_percent":115,"scale":1.25}"#);
    assert_eq!(SCALE.current(&look), SCALE.len()); // No substitute check for a legacy value.
    let steps = [75, 80, 90, 100, 110, 125, 150, 175, 200];
    assert_eq!(SCALE.len(), steps.len());
    for (i, percent) in steps.into_iter().enumerate() {
        assert!(SCALE.set(&mut look, i));
        assert_eq!(SCALE.label(i), format!("{percent}%"));
        assert_eq!(SCALE.current(&look), i);
        assert_eq!(look.ui_percent, percent);
        assert_eq!(look.scale, 1.25);
    }
}

#[cfg(test)]
#[test]
fn inline_palettes_round_trip_by_name_without_changing_mode() {
    let mut look = Appearance::default();
    assert_eq!(THEME.current(&look), 1);
    for (dark, field) in [(false, LIGHT), (true, DARK)] {
        assert_eq!(THEME.current(&look), if dark { 2 } else { 1 });
        let active = look.theme.clone();
        for (i, palette) in palette::THEMES.iter().filter(|p| p.dark == dark).enumerate() {
            assert_eq!(field.label(i), palette.label);
            field.set(&mut look, i);
            assert_eq!(field.current(&look), i);
            assert_eq!(look.theme, active);
            assert!(!field.set(&mut look, i));
        }
        assert!(!field.set(&mut look, field.len()));
        assert!(THEME.set(&mut look, if dark { 1 } else { 2 }));
        let last = field.len() - 1;
        assert_eq!(palette::find(&look.theme).label, field.label(last));
        look = Appearance::load(&serde_json::to_string(&look).unwrap());
        assert_eq!(field.current(&look), last);
        assert!(field.set(&mut look, 0));
        assert_eq!(palette::find(&look.theme).label, field.label(0));
    }
    assert!(THEME.set(&mut look, 0));
    look.resolve_theme(false);
    assert!(DARK.set(&mut look, 1));
    assert_eq!(THEME.current(&look), 0);
    assert!(!palette::find(&look.theme).dark);
    look.resolve_theme(true);
    assert_eq!(palette::find(&look.theme).label, DARK.label(1));
}

#[cfg(test)]
#[test]
fn long_labels_default_to_fade_and_keep_the_desktop_choice() {
    let mut look = Appearance::load("{}");
    assert_eq!(TRUNCATION.current(&look), 0);
    assert!(TRUNCATION.set(&mut look, 1));
    let mut saved = Appearance::load(&serde_json::to_string(&look).unwrap());
    assert_eq!(TRUNCATION.current(&saved), 1);
    assert!(TRUNCATION.set(&mut saved, 0));
    assert_eq!(saved.label_truncation, LabelTruncation::Fade);
}

// Keep the stored value, filtered position and keyboard cursor distinct. An
// IME confirmation selects the same source row as a tap, even after a rematch.
pub(crate) fn matching(field: &dyn Choice, query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let terms: Vec<_> = query.split_whitespace().collect();
    let mut scratch = String::new();
    (0..field.len())
        .filter(|&i| crate::primitives::model::matches_terms(
            &terms, field.label(i), None, &mut scratch, &mut None,
        ))
        .collect()
}

pub(crate) fn cursor(rows: &[usize], current: usize, query: &str, moved: Option<usize>) -> Option<usize> {
    moved.or_else(|| query.trim().is_empty().then_some(current))
        .and_then(|source| rows.iter().position(|&i| i == source))
        .or_else(|| (!rows.is_empty()).then_some(0))
}

#[test]
fn both_palettes_offer_search_and_keep_source_indices_after_filtering() {
    for field in [DARK, LIGHT, SCALE] {
        assert!(crate::control_metrics::searchable(field.len()));
        let rows = matching(field, " ");
        let last = field.len() - 1;
        assert_eq!(cursor(&rows, last, " ", None), Some(last));
        assert_eq!(cursor(&rows, field.len(), "", None), Some(0));
    }
    let rows = matching(LIGHT, "LIGHT   Solar");
    assert_eq!(rows.len(), 1);
    assert_eq!(LIGHT.label(rows[cursor(&rows, 0, "solar", None).unwrap()]), "Solarized Light");
    let rows = matching(DARK, "тЁмНая-несуществующая");
    assert_eq!(cursor(&rows, 0, "no", Some(1)), None);
    assert_eq!(matching(DARK, "ГРАФИТ"), [0]);
    assert!(!crate::control_metrics::searchable(THEME.len()));
}
