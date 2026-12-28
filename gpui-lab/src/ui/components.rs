use gpui::{prelude::*, *};
pub(super) use crate::palette::*;
// Desktop Graphite tokens. The dock uses the same one-third blend as kit/frame.rs.
pub(super) const GREEN: u32 = 0x40dc85;
pub(super) const RED: u32 = 0xf68682;
pub(super) const BLUE: u32 = LINK;
pub(super) fn choice_fill() -> Hsla {
    Hsla::from(rgb(BLUE)).opacity(0.22)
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
pub(super) fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(label)
        .flex_none()
        .justify_center()
        .rounded(px(8.))
        .min_h(px(42.))
        .min_w(px(42.))
        .active(|d| d.bg(rgba(0xffffff16)))
}
pub(super) fn action(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    let label = SharedString::from(label);
    button(id, &label)
        .px(px(12.))
        .gap(px(8.))
        .child(label)
}
pub(super) fn primary(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    action(id, label)
        .bg(rgb(PRIMARY))
        .text_color(rgb(ON_PRIMARY))
        .font_weight(FontWeight::MEDIUM)
}
pub(super) fn line(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(name)
        .gap(px(8.))
        .flex_none()
        .min_h(px(44.))
        .rounded(px(8.))
        .px(px(10.))
        .active(|el| el.bg(rgba(0xffffff14)))
}

/// Keep the accessible name and the displayed text on the same allocation.
pub(super) fn labeled_line(
    id: impl Into<ElementId>,
    name: &str,
) -> (Stateful<Div>, SharedString) {
    let label = SharedString::from(name);
    (line(id, &label), label)
}
