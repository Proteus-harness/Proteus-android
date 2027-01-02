//! Plan once per frame. Drawing, drag previews and hit-testing then all use
//! the same faces, including when a reading disappears or TPS changes width.
use super::*;
use crate::layout::{
    Layout,
    dock::{Dock, Fit},
};

const USAGE: &str = "Объём";
const ICON_BOX: f32 = 22.;
const ICON: f32 = 14.;
const GAP: f32 = 4.;
pub(super) const MAX_LABEL: f32 = 240.;

pub(in crate::ui) struct Badges {
    faces: [Option<Face>; Layout::COUNT],
    pub(in crate::ui) dock: Dock,
}

pub(in crate::ui) enum Face {
    Model(SharedString, usize, Option<f32>),
    Title,
    Icon(&'static str, u32),
    Ring(f32, u32, indicators::Ring),
    Count(SharedString),
    Label(SharedString),
}

impl Face {
    pub(super) fn body(&self, scale: f32) -> Div {
        let body = row().min_w_0().gap(px(GAP * scale));
        match self {
            Self::Icon(glyph, ink) => body.size(px(ICON_BOX * scale)).justify_center().child(icon(
                glyph,
                ICON * scale,
                *ink,
            )),
            Self::Title => body
                .child(icon("chart-column", ICON * scale, theme().quiet))
                .child(faded(USAGE)),
            Self::Ring(fraction, color, display) => {
                body.child(metric::ring(*fraction, scale, *color, *display))
            }
            Self::Count(label) => body
                .font_weight(FontWeight::MEDIUM)
                .child(faded(label.clone())),
            Self::Model(label, _, limit) => body.child(
                div()
                    .flex()
                    .min_w_0()
                    .when_some(*limit, |d, n| d.max_w(px(n)))
                    .child(faded(label.clone())),
            ),
            Self::Label(label) => body.child(faded(label.clone())),
        }
    }
}

impl Badges {
    pub(super) fn face(&self, id: Widget) -> Option<&Face> {
        self.faces[id as usize].as_ref()
    }
}

impl Chat {
    pub(in crate::ui) fn badges(&self, w: &Window, turn: Option<&wire::TurnInfo>) -> Badges {
        let safe = safe_area(w);
        let width = w.viewport_size().width - safe.left - safe.right;
        let narrow = w.viewport_size().width < w.rem_size() * 30.;
        let mut badges = Badges {
            faces: Default::default(),
            dock: Dock::new(width.into(), narrow, self.bar_metrics()),
        };
        let mut groups = [0usize; 2];
        for p in self.look.widgets.0 {
            if self.visible(&p, turn) {
                badges.faces[p.widget as usize] = Some(self.badge_content(p.widget, turn, false));
                if p.lane == Lane::Dock {
                    groups[p.end as usize] += 1;
                }
            }
        }
        if groups == [0, 0]
            || !matches!(badges.face(Widget::Model), Some(Face::Model(..)))
            || self.look.widgets.entry(Widget::Model).lane != Lane::Dock
        {
            return badges;
        }
        let scale = self.widget_scale();
        let available = badges
            .dock
            .content(groups[0] + groups[1], !groups.contains(&0), scale);
        let style = w.text_style();
        let font = w.interface_text() * (metrics::WidgetBar::Composer.font() * scale / 16.);
        let measure = |text: SharedString| -> f32 {
            let run = style.to_run(text.len());
            w.text_system()
                .shape_line(text, font, &[run], None)
                .width()
                .ceil()
                .into()
        };
        let mut occupied = [0f32; 2];
        let (mut full, mut name, mut saving) = (0., 0., 0.);
        for p in self.look.widgets.0 {
            if p.lane != Lane::Dock {
                continue;
            }
            let Some(face) = badges.face(p.widget) else {
                continue;
            };
            occupied[p.end as usize] += match face {
                Face::Model(caption, end, _) => {
                    full = measure(caption.clone());
                    name = if *end == caption.len() {
                        full
                    } else {
                        measure(SharedString::from(&caption[..*end]))
                    };
                    continue;
                }
                Face::Title => {
                    let title = (ICON + GAP) * scale + measure(USAGE.into());
                    saving = title - ICON_BOX * scale;
                    title
                }
                Face::Icon(..) => ICON_BOX * scale,
                Face::Ring(value, _, indicators::Ring::Number) => {
                    measure(metric::percent(*value).into())
                }
                Face::Ring(..) => metric::diameter(scale).into(),
                Face::Count(label) | Face::Label(label) => measure(label.clone()),
            };
        }
        let free = available - occupied[0] - occupied[1];
        let mut fit = Fit::choose(free, full, name, saving, scale);
        // On a genuine wrap, fit the model against its own neighbours again.
        // Restoring the effort suffix blindly can push the next badge offscreen.
        if full > free && fit.model_limit.is_none() && !groups.contains(&0) {
            let side = |id| self.look.widgets.entry(id).end as usize;
            let i = side(Widget::Model);
            let own = badges.dock.content(groups[i], false, scale) - occupied[i];
            let saving = if side(Widget::Usage) == i { saving } else { 0. };
            fit = Fit::choose(own, full, name, saving, scale);
        }
        if let Some(limit) = fit.model_limit {
            if let Some(Face::Model(caption, end, cap)) = &mut badges.faces[Widget::Model as usize]
            {
                if *end < caption.len() {
                    *caption = SharedString::from(&caption[..*end]);
                }
                *cap = Some(limit.min(MAX_LABEL * scale));
            }
            if fit.icon_only {
                badges.faces[Widget::Usage as usize] =
                    Some(Face::Icon("chart-column", theme().quiet));
            }
        }
        badges
    }
}
