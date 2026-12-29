use super::Chat;
use crate::appearance::CornersFor;
use gpui::{prelude::*, *};
pub(super) use crate::palette::*;
// Desktop Graphite tokens. The dock uses the same one-third blend as kit/frame.rs.
pub(super) const GREEN: u32 = 0x40dc85;
pub(super) const RED: u32 = 0xf68682;
pub(super) const BLUE: u32 = LINK;
pub(super) fn choice_fill() -> Hsla {
    // Graphite list.active.border, not the text link color (picker.rs).
    Hsla::from(rgb(MARKED)).opacity(0.22)
}
pub(super) fn selector_border() -> Hsla {
    crate::shared::selector_border(rgb(INK).into())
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
        .text_color(rgb(DIM))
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
        .active(|d| d.bg(rgba(0xffffff16)))
}
pub(super) fn action(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    let label = SharedString::from(label);
    button(id, &label)
        .max_w_full()
        .px(px(12.))
        .py_1()
        .gap(px(8.))
        .child(div().min_w_0().text_center().child(label))
}
pub(super) fn primary(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    action(id, label)
        .bg(rgb(PRIMARY))
        .text_color(rgb(ON_PRIMARY))
        .active(|d| d.bg(Hsla::from(rgb(PRIMARY)).blend(rgb(BG).opacity(0.1).into())))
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
            .gap(px(8.))
            .flex_none()
            .min_w_0()
            .min_h(px(self.look.rows().picker))
            .rounded(self.control_radius())
            .px(px(10.))
            .active(|el| el.bg(rgba(0xffffff14)))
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
