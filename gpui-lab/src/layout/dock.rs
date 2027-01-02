//! Fit the two groups above the editor before GPUI decides whether to wrap.
//! Measurements are logical pixels. Never squeeze controls, hide a numeric
//! reading, change the user's layout or reserve a slot for an absent widget.
use super::BarMetrics;
use crate::control_metrics::{COMPACT_ROW_GAP, WidgetBar};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Dock {
    pub pad_x: f32,
    pub pad_y: f32,
    pub room: f32,
}

impl Dock {
    pub fn new(width: f32, narrow: bool, bar: BarMetrics) -> Self {
        // Keep the Desktop recess, border and painted faces. On phones the
        // drop target needs only 2 dp above/below the 28 dp touch slot. At
        // small widget scales the empty space inside that slot counts too.
        let pad_y = if narrow {
            (COMPACT_ROW_GAP - (bar.badge_slot_height - bar.badge) / 2.).max(0.)
        } else {
            4.
        };
        let pad_x = if narrow { 6. } else { 8. };
        // shared::chat_column, shared::dock (12 + 1 per edge), activity_strip.
        let gutters = if narrow { 12. } else { 24. };
        let room = (width.min(820.) - 2. * (gutters + 13. + pad_x)).max(0.);
        Self { pad_x, pad_y, room }
    }

    pub fn content(self, slots: usize, both: bool, scale: f32) -> f32 {
        let inset = WidgetBar::Composer.inset() * BarMetrics::SLOT_SCALE;
        let padding = 2. * (inset + 4. * scale);
        (self.room - slots as f32 * padding - if both { 4. } else { 0. }).max(0.)
    }
}

/// Fit complete labels first. A title may use its existing icon-only face
/// only if that avoids a wrap. Keep a useful model prefix on long names;
/// if even that won't fit, let the groups wrap with the full information.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fit {
    pub model_limit: Option<f32>,
    pub icon_only: bool,
}

impl Fit {
    pub fn choose(free: f32, full: f32, name: f32, title_saving: f32, scale: f32) -> Self {
        if full <= free {
            return Self::default();
        }
        let readable = name.min(7. * WidgetBar::Composer.font() * scale);
        for (icon_only, budget) in [(false, free), (true, free + title_saving)] {
            if budget >= readable {
                return Self {
                    model_limit: Some(budget),
                    icon_only,
                };
            }
        }
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_zoom_reclaims_blank_space_not_the_hit_target() {
        for (scale, expected) in [(0.8, 30.), (1., 34.), (1.25, 41.)] {
            let bar = BarMetrics::new(scale);
            let dock = Dock::new(360., true, bar);
            assert_eq!(bar.badge_slot_height + 2. * dock.pad_y + 2., expected);
            assert!(bar.badge_slot_height >= 28.);
        }
        let wide = Dock::new(1000., false, BarMetrics::new(1.));
        assert_eq!(wide.pad_y, 4.);
        assert_eq!(wide.room, 730.);
    }

    #[test]
    fn a_missing_or_relocated_widget_releases_its_slot_and_group_gap() {
        let dock = Dock::new(360., true, BarMetrics::new(1.));
        let five = dock.content(5, true, 1.);
        assert_eq!(dock.content(4, true, 1.) - five, 12.);
        assert_eq!(dock.content(4, false, 1.) - five, 16.);
        assert_eq!(dock.content(5, true, 1.25), five - 10.);
    }

    #[test]
    fn normal_model_and_numeric_readings_fit_without_a_second_row() {
        let fit = |width| {
            let budget = Dock::new(width, true, BarMetrics::new(1.)).content(5, true, 1.);
            // Two actual rings, a speed reading and the usage title.
            Fit::choose(budget - 2. * 18. - 53. - 60., 155., 80., 60. - 22., 1.)
        };
        assert_eq!(fit(440.), Fit::default());
        assert_eq!(
            fit(360.),
            Fit {
                model_limit: Some(85.),
                icon_only: false
            }
        );
        assert_eq!(
            fit(320.),
            Fit {
                model_limit: Some(83.),
                icon_only: true
            }
        );
        assert_eq!(fit(280.), Fit::default());
    }

    #[test]
    fn wrap_instead_of_hiding_numeric_data_or_leaving_a_sliver() {
        assert_eq!(Fit::choose(62., 100., 80., 0., 1.), Fit::default());
        assert_eq!(Fit::choose(95., 145., 140., 0., 1.), Fit::default());
        assert_eq!(Fit::choose(99., 145., 140., 0., 1.).model_limit, Some(99.));
    }
}
