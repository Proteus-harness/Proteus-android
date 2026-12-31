use super::Chat;
use crate::{appearance::CornersFor, control_metrics as metrics, shared};
use gpui::{prelude::*, *};
pub(super) use crate::palette::theme;
pub(super) fn choice_fill() -> Hsla {
    crate::shared::choice_fill(rgb(theme().marked).into())
}
pub(super) fn selector_border() -> Hsla {
    crate::shared::selector_border(rgb(theme().ink).into())
}
pub(super) fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(crate::icons::path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}
pub(super) fn col() -> Div {
    div().flex().flex_col()
}
pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn small() -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(rgb(theme().dim))
}
// The bare target is transparent and has no independent corner policy.
pub(super) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .justify_center()
        .min_h(px(42.))
        .min_w(px(42.))
        .active(|d| d.bg(rgb(theme().ink).opacity(0.09)))
}
pub(super) fn action(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    let label = SharedString::from(label);
    button(id, &label)
        .max_w_full()
        .px_3()
        .py_1()
        .gap_2()
        .child(div().min_w_0().text_center().child(label))
}
pub(super) fn primary(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    action(id, label)
        .bg(rgb(theme().primary))
        .text_color(rgb(theme().on_primary))
        .active(|d| d.bg(Hsla::from(rgb(theme().primary)).blend(rgb(theme().bg).opacity(0.1).into())))
        .font_weight(FontWeight::MEDIUM)
}

impl Chat {
    pub(super) fn radii(&self) -> CornersFor {
        CornersFor(f32::from(self.corners()))
    }

    pub(super) fn control_radius(&self) -> Pixels {
        px(self.radii().control())
    }

    pub(super) fn button(&self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        button(id, label).rounded(self.control_radius()).min_h(px(44.)).min_w(px(44.))
    }

    /// Feedback belongs to the same Small face as on Desktop, not to the
    /// larger, transparent touch target around it.
    pub(super) fn icon_target(
        &self,
        id: impl Into<ElementId>,
        label: &'static str,
        glyph: &'static str,
        ink: u32,
    ) -> Stateful<Div> {
        row().id(id).role(Role::Button).aria_label(label)
            .flex_none().justify_center().group("icon-action")
            .size(px(self.look.rows().picker))
            .child(shared::square_action(row()).id("face").justify_center()
                .rounded(self.control_radius())
                .group_active("icon-action", |d| d.bg(rgb(theme().hover)))
                .child(icon(glyph, metrics::ACTION_ICON, ink)))
    }

    pub(super) fn header_icon(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: &'static str,
        ink: u32,
    ) -> Stateful<Div> {
        self.icon_target(id, label, glyph, ink)
            .size(px(shared::BAR_HEIGHT.max(self.look.rows().picker)))
    }

    // Override both minima on the bare target, not the toolbar's button policy.
    pub(super) fn sheet_control(&self, target: Stateful<Div>) -> Stateful<Div> {
        let slot = px(self.look.rows().picker);
        target.rounded(self.control_radius()).min_h(slot).min_w(slot)
    }

    pub(super) fn action(&self, id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
        self.sheet_control(action(id, label))
    }

    pub(super) fn primary(&self, id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
        self.sheet_control(primary(id, label))
    }

    pub(super) fn line(&self, id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .gap_2()
            .flex_none()
            .min_w_0()
            .min_h(px(self.look.rows().picker))
            .rounded(self.control_radius())
            .px_2()
            .active(|el| el.bg(rgb(theme().ink).opacity(0.08)))
    }

    /// Keep the accessible name and the displayed text on the same allocation.
    pub(super) fn labeled_line(
        &self,
        id: impl Into<ElementId>,
        name: &str,
    ) -> (Stateful<Div>, SharedString) {
        let label = SharedString::from(name);
        (self.line(id, &label), label)
    }
}
