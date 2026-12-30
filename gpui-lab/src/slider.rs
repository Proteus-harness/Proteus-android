//! Slider state changes independent of the Android gesture handlers.
use crate::appearance::Appearance;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Interface,
    Radius,
    Scale,
    Font,
    Effort,
}

// None restores just this field, using the same commit path as a released drag.
pub(crate) fn write_size(look: &mut Appearance, key: Control, position: Option<usize>) -> bool {
    match key {
        Control::Interface => {
            let value = position.map_or(100, |n| 85 + 5 * n.min(9) as u8);
            std::mem::replace(&mut look.ui_percent, value) != value
        }
        Control::Radius => {
            let value = position.map_or_else(|| Appearance::default().corners, |n| n as f32);
            std::mem::replace(&mut look.corners, value) != value
        }
        Control::Scale => {
            let value =
                position.map_or_else(|| Appearance::default().scale, |n| (n + 80) as f32 / 100.);
            std::mem::replace(&mut look.scale, value) != value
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
    assert!(write_size(&mut look, Control::Interface, Some(9)));
    assert_eq!(look.ui_percent, 130);
    assert!(write_size(&mut look, Control::Interface, Some(0)));
    assert_eq!(look.ui_percent, 85);
    assert!(write_size(&mut look, Control::Interface, None));
    assert_eq!((look.ui_percent, look.scale), (100, 1.25));
    assert!(write_size(&mut look, Control::Font, None));
    assert!(!write_size(&mut look, Control::Font, None));
    assert_eq!(look.text_size, Appearance::default().text_size);
    assert_eq!(look.corners, 0.);
    assert_eq!(look.scale, 1.25);
    assert_eq!(look.order, order);
}
