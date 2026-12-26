use gpui::{prelude::*, *};
include!(concat!(env!("OUT_DIR"), "/palette.rs"));
// Desktop Graphite tokens. The dock uses the same one-third blend as kit/frame.rs.
pub(super) const GREEN: u32 = 0x40dc85;
pub(super) const RED: u32 = 0xf68682;
pub(super) const BLUE: u32 = LINK;
pub(super) fn choice_fill() -> Hsla {
    Hsla::from(rgb(BLUE)).opacity(0.22)
}
pub(super) fn icon(name: &str, size: f32, color: u32) -> Svg {
    let source = match name {
        "archive" => include_bytes!("../../assets/archive.svg").as_slice(),
        "arrow-down" => include_bytes!("../../assets/arrow-down.svg").as_slice(),
        "arrow-up" => include_bytes!("../../assets/arrow-up.svg").as_slice(),
        "chart-column" => include_bytes!("../../assets/chart-column.svg").as_slice(),
        "check" => include_bytes!("../../assets/check.svg").as_slice(),
        "chevron-down" => include_bytes!("../../assets/chevron-down.svg").as_slice(),
        "chevron-left" => include_bytes!("../../assets/chevron-left.svg").as_slice(),
        "chevron-right" => include_bytes!("../../assets/chevron-right.svg").as_slice(),
        "clipboard-paste" => include_bytes!("../../assets/clipboard-paste.svg").as_slice(),
        "copy" => include_bytes!("../../assets/copy.svg").as_slice(),
        "database" => include_bytes!("../../assets/database.svg").as_slice(),
        "ellipsis" => include_bytes!("../../assets/ellipsis.svg").as_slice(),
        "file" => include_bytes!("../../assets/file.svg").as_slice(),
        "folder-plus" => include_bytes!("../../assets/folder-plus.svg").as_slice(),
        "folder" => include_bytes!("../../assets/folder.svg").as_slice(),
        "gauge" => include_bytes!("../../assets/gauge.svg").as_slice(),
        "loader-circle" => include_bytes!("../../assets/loader-circle.svg").as_slice(),
        "logs" => include_bytes!("../../assets/logs.svg").as_slice(),
        "message-square" => include_bytes!("../../assets/message-square.svg").as_slice(),
        "messages-square" => include_bytes!("../../assets/messages-square.svg").as_slice(),
        "monitor" => include_bytes!("../../assets/monitor.svg").as_slice(),
        "plus" => include_bytes!("../../assets/plus.svg").as_slice(),
        "rotate-cw" => include_bytes!("../../assets/rotate-cw.svg").as_slice(),
        "send" => include_bytes!("../../assets/send.svg").as_slice(),
        "settings-2" => include_bytes!("../../assets/settings-2.svg").as_slice(),
        "settings" => include_bytes!("../../assets/settings.svg").as_slice(),
        "smartphone" => include_bytes!("../../assets/smartphone.svg").as_slice(),
        "square" => include_bytes!("../../assets/square.svg").as_slice(),
        "unlink" => include_bytes!("../../assets/unlink.svg").as_slice(),
        "wifi" => include_bytes!("../../assets/wifi.svg").as_slice(),
        "x" => include_bytes!("../../assets/x.svg").as_slice(),
        "pin" => include_bytes!("../../assets/pin.svg").as_slice(),
        "search" => include_bytes!("../../assets/search.svg").as_slice(),
        "palette" => include_bytes!("../../assets/palette.svg").as_slice(),
        "blocks" => include_bytes!("../../assets/blocks.svg").as_slice(),
        _ => unreachable!("unknown glyph"),
    };
    svg()
        .data(source)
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
pub(super) fn button(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(label.to_owned())
        .flex_none()
        .justify_center()
        .rounded(px(8.))
        .min_h(px(42.))
        .min_w(px(42.))
        .active(|d| d.bg(rgba(0xffffff16)))
}
pub(super) fn action(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    button(id, label)
        .px(px(12.))
        .gap(px(8.))
        .child(label.to_owned())
}
pub(super) fn primary(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    action(id, label)
        .bg(rgb(PRIMARY))
        .text_color(rgb(ON_PRIMARY))
        .font_weight(FontWeight::MEDIUM)
}
pub(super) fn line(id: impl Into<ElementId>, name: &str) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(name.to_owned())
        .gap(px(8.))
        .flex_none()
        .min_h(px(44.))
        .rounded(px(8.))
        .px(px(10.))
        .active(|el| el.bg(rgba(0xffffff14)))
}
