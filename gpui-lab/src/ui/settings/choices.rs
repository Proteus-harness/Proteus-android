//! A selector owns its values, order and labels. No preference is persisted
//! as a menu index. The same typed mapping drives the trigger, menu and reset.
use crate::appearance::{Appearance, Motion};
use crate::indicators::{Ring, Usage};
use crate::layout::Widget;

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
