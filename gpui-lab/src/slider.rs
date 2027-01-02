//! Slider state changes independent of the Android gesture handlers.
use crate::appearance::Appearance;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Radius,
    Scale,
    Font,
    InterfaceText,
    Effort,
}

// None restores just this field, using the same commit path as a released drag.
pub(crate) fn write_size(look: &mut Appearance, key: Control, position: Option<usize>) -> bool {
    match key {
        Control::Radius => {
            let value = position.map_or_else(|| Appearance::default().corners, |n| n as f32);
            std::mem::replace(&mut look.corners, value) != value
        }
        Control::Scale => {
            let value =
                position.map_or_else(|| Appearance::default().scale, |n| (n + 80) as f32 / 100.);
            std::mem::replace(&mut look.scale, value) != value
        }
        Control::InterfaceText => {
            let value = position.map_or_else(|| Appearance::default().interface_text,
                |n| (12 + n.min(10)) as u8);
            std::mem::replace(&mut look.interface_text, value) != value
        }
        Control::Font => {
            let value =
                position.map_or_else(|| Appearance::default().text_size, |n| (n + 12) as u8);
            std::mem::replace(&mut look.text_size, value) != value
        }
        Control::Effort => unreachable!("effort is a model setting"),
    }
}

#[cfg(test)]
#[test]
fn size_reset_is_local_and_idempotent() {
    let mut look = Appearance::default();
    look.move_field(0, 3);
    let order = look.order;
    assert!(write_size(&mut look, Control::Font, Some(10)));
    assert!(write_size(&mut look, Control::Radius, Some(0)));
    assert!(write_size(&mut look, Control::Scale, Some(45)));
    assert_eq!((look.ui_percent, look.scale), (100, 1.25));
    assert!(write_size(&mut look, Control::Font, None));
    assert!(!write_size(&mut look, Control::Font, None));
    assert_eq!(look.text_size, Appearance::default().text_size);
    assert_eq!(look.corners, 0.);
    assert_eq!(look.scale, 1.25);
    assert_eq!(look.order, order);
}

#[cfg(test)]
#[test]
fn interface_font_roundtrips_without_rescaling_chat_controls_or_badges() {
    let mut look = Appearance::load(r#"{"text_size":20,"ui_percent":110,"scale":1.25}"#);
    assert_eq!(look.interface_text, 16);
    for position in 0..=10 {
        assert!(write_size(&mut look, Control::InterfaceText, Some(position)));
        look = Appearance::load(&serde_json::to_string(&look).unwrap());
        assert_eq!(look.interface_text as usize, 12 + position);
        assert_eq!((look.text_size, look.ui_percent, look.scale), (20, 110, 1.25));
    }
    assert!(write_size(&mut look, Control::InterfaceText, None));
    assert!(!write_size(&mut look, Control::InterfaceText, None));
    assert_eq!(look.interface_text, 16);
    assert_eq!((look.text_size, look.ui_percent, look.scale), (20, 110, 1.25));
}

#[cfg(test)]
#[test]
fn interface_font_clamps_and_ignores_malformed_values_locally() {
    for (value, expected) in [("1", 12), ("65", 22), ("null", 16), ("[]", 16)] {
        let look = Appearance::load(&format!(r#"{{"interface_text":{value},"text_size":13}}"#));
        assert_eq!((look.interface_text, look.text_size), (expected, 13));
    }
}
