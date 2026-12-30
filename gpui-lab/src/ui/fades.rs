//! The Android viewport has no desktop scrollbar gutter. Paint the same
//! gradients after the list, but before its floating controls.
use super::*;
use crate::geometry::{self, Edges};

mod prefs {
    pub(super) fn scaled(value: f32) -> gpui::Rems {
        gpui::rems(value / 16.)
    }
}
include!("../../../branding/scroll_fades.rs");
include!("../../../branding/bottom_fade.rs");

pub(super) fn chat(list: ListState) -> impl IntoElement {
    canvas(
        move |_, _, _| {
            let viewport = list.viewport_bounds();
            let Some(last) = list.item_count().checked_sub(1) else {
                return Edges::default();
            };
            let anchor = list.logical_scroll_top();
            Edges {
                top: anchor.item_ix > 0 || anchor.offset_in_item > px(1.),
                bottom: list
                    .bounds_for_item(last)
                    .is_none_or(|b| b.bottom() > viewport.bottom() + px(1.)),
            }
        },
        |bounds, edges, window, _| paint(bounds, edges, rgb(theme().bg).into(), CHAT, window),
    )
    .absolute()
    .inset_0()
}

pub(super) fn editor(scroll: ScrollHandle) -> impl IntoElement {
    panel(scroll, theme().field)
}

pub(super) fn panel(scroll: ScrollHandle, background: u32) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            let height = bounds.size.height;
            Edges::from_scroll(
                height.into(),
                (height + scroll.max_offset().y).into(),
                scroll.offset().y.into(),
            )
        },
        move |bounds, edges, window, _| paint(bounds, edges, rgb(background).into(), PANEL, window),
    )
    .absolute()
    .inset_0()
}
