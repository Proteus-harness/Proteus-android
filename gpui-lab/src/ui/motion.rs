//! Desktop layout and timing with GPUI Mobile's single-window lifecycle.
use super::*;
use crate::animation::{Frame, Layer};
use crate::appearance::Motion;
use std::f32::consts::{FRAC_PI_2, TAU};

pub(crate) use super::surfaces::busy_indicator;

#[path = "indicator_tick.rs"]
mod indicator_tick;
pub(super) use indicator_tick::{Ticking, frame_time, pause, phase};

use super::surfaces::reveal::{self, preview_with_progress};

pub(super) fn preview(
    key: SharedString,
    open: bool,
    progress: Option<f32>,
    peek: impl FnOnce() -> Div,
    full: impl FnOnce() -> Div,
) -> AnyElement {
    preview_with_progress(key, open, progress, peek, full)
}
pub(super) use super::surfaces::transition::PageTransition;

// gpui-pre requires an explicit conversion for custom elements, whereas
// Desktop's gpui-fast provides this via a blanket implementation.
impl IntoElement for reveal::Reveal {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Global for Motion {}

pub(super) fn plays(cx: &App) -> bool {
    !cx.reduce_motion() && crate::host::system_motion() && *cx.global::<Motion>() != Motion::Off
}

pub(super) fn moves(cx: &App) -> bool {
    crate::animation::activity::full_motion(
        *cx.global::<Motion>(), cx.reduce_motion(), crate::host::system_motion(),
    )
}

pub(super) fn reveal(id: impl Into<ElementId>, progress: Option<f32>, body: Div) -> AnyElement {
    reveal::Reveal::new(id, progress, body.into_any_element()).into_any_element()
}

pub(super) fn chevron(id: impl Into<ElementId>, open: bool, size: f32, cx: &App) -> AnyElement {
    rotate_caret(id, icon("chevron-right", size, theme().dim), open, FRAC_PI_2, cx)
}

pub(super) fn selector_caret(open: bool, cx: &App) -> AnyElement {
    rotate_caret(
        "selector-caret",
        icon("chevron-down", crate::control_metrics::CARET, theme().quiet),
        open,
        std::f32::consts::PI,
        cx,
    )
}

fn rotate_caret(
    id: impl Into<ElementId>,
    glyph: Svg,
    open: bool,
    angle: f32,
    cx: &App,
) -> AnyElement {
    let rotate =
        |svg: Svg, angle: f32| svg.with_transformation(Transformation::rotate(radians(angle)));
    if !moves(cx) {
        return rotate(glyph, if open { angle } else { 0. }).into_any_element();
    }
    glyph
        .with_spring(
            id,
            SpringAnimation::new(super::surfaces::CARET_SPRING).to(open),
            move |svg, phase| rotate(svg, phase.interpolate(0., angle)),
        )
        .into_any_element()
}

/// Same 280ms response and damping ratio as Desktop's switch spring. The
/// keyed spring retains velocity when a second tap reverses the switch.
pub(super) fn thumb(thumb: Div, on: bool, cx: &App) -> AnyElement {
    let x = if on { px(16.) } else { px(0.) };
    if !moves(cx) {
        return thumb.relative().left(x).into_any_element();
    }
    let w = TAU / 0.28;
    let spring = SpringConfig::new(w * w, 2. * 0.85 * w, 1.);
    thumb
        .with_spring(
            "thumb",
            SpringAnimation::new(spring).to(x).with_epsilon(0.1),
            |d, x| d.relative().left(x),
        )
        .into_any_element()
}

/// Sample once per frame. A change of page within an open layer does not
/// replay the entrance; PageTransition owns that change.
pub(super) fn frame<T: Copy>(
    layer: &mut Layer<T>,
    target: Option<T>,
    w: &Window,
    cx: &App,
) -> Option<Frame<T>> {
    let frame = layer.frame(target, plays(cx), std::time::Instant::now())?;
    if frame.running {
        w.request_animation_frame();
    }
    Some(frame)
}

/// Move from the anchor, not through it. Reduced motion is opacity only.
/// The final child shields the outgoing controls, not the whole window:
/// the trigger outside a popup can still be tapped to reverse its exit.
pub(super) fn surface<E: Styled + ParentElement, T>(
    surface: E,
    frame: Frame<T>,
    travel: f32,
    cx: &App,
) -> E {
    let offset = if moves(cx) {
        travel * (1. - frame.opacity)
    } else {
        0.
    };
    shield(surface.relative().top(px(offset)).opacity(frame.opacity), frame)
}

pub(super) fn popup<E: Styled + ParentElement, T>(surface: E, frame: Frame<T>) -> E {
    shield(shared::popup_fade(surface.relative(), frame.opacity), frame)
}

fn shield<E: ParentElement, T>(surface: E, frame: Frame<T>) -> E {
    if frame.closing {
        surface.child(div().absolute().inset_0().occlude())
    } else {
        surface
    }
}

/// Keep a separate identity for each spinner, but sample the same turn as
/// the status caption. Reused list slots must use this frame's size/color.
#[derive(IntoElement, PartialEq)]
pub(super) struct Spinner {
    size: f32,
    color: u32,
}

pub(super) fn spinner(size: f32, color: u32) -> Spinner {
    Spinner { size, color }
}

impl Spinner {
    fn glyph(&self, phase: Option<f32>) -> Svg {
        svg().data(busy_indicator::spinner_frame(phase))
            .flex_shrink_0().size(px(self.size)).text_color(rgb(self.color))
    }
}

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !moves(cx) || !window.is_window_active() || !window.is_visible() {
            return self.glyph(None).into_any_element();
        }
        window.with_global_id("spinner".into(), |id, window| {
            window.with_element_state(id, |view: Option<Entity<SpinnerView>>, _| {
                let view = view.filter(|view| view.read(cx).0 == self)
                    .unwrap_or_else(|| cx.new(|_| SpinnerView(self)));
                (view.clone().into_any_element(), view)
            })
        })
    }
}

struct SpinnerView(Spinner);

impl Render for SpinnerView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let turn = phase(w, cx);
        let glyph = self.0.glyph(turn);
        if turn.is_none() { return glyph.into_any_element(); }
        Ticking {
            child: glyph,
            second: None,
        }.into_any_element()
    }
}

use crate::animation::jump::{self, Glyph};

pub(super) fn jump_icon(chat: &Chat, frame: Frame<()>) -> AnyElement {
    // A saved child is a read-only snapshot, not its parent's live run.
    let live = chat.ready && chat.document.is_none();
    let shown = chat.show_jump && chat.selected.is_none() && chat.panel.is_none();
    match jump::glyph(&chat.thread, live, shown, &chat.panel_layer, frame) {
        Glyph::Arrow => icon("arrow-down", 16., theme().ink).into_any_element(),
        Glyph::Still => dots(None).into_any_element(),
        Glyph::Wave => JumpWave.into_any_element(),
    }
}

fn dots(phase: Option<f32>) -> Div {
    row().size(px(16.)).justify_center().gap(px(2.)).children((0..3).map(|index| {
        let lift = jump::lift(phase, index);
        div().relative().top(px(-2. * lift)).size(px(3.)).rounded_full()
            .bg(Hsla::from(rgb(theme().quiet)).opacity(0.65 + 0.35 * lift))
    }))
}

#[derive(IntoElement)]
struct JumpWave;

impl RenderOnce for JumpWave {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        // Unlike use_keyed_state, this does not observe the leaf from Chat.
        // Unmounting drops both the view and its paint-time subscription.
        w.with_global_id("jump-wave".into(), |id, w| {
            w.with_element_state(id, |old: Option<Entity<JumpDots>>, w| {
                let view = old.unwrap_or_else(|| cx.new(|cx| JumpDots {
                    _visibility: cx.observe_window_visibility(w, |_, _, w, cx| {
                        if w.is_visible() && w.is_window_active() {
                            cx.notify();
                        } else {
                            pause(cx);
                        }
                    }),
                }));
                (view.clone(), view)
            })
        })
    }
}

struct JumpDots {
    _visibility: Subscription,
}

impl Render for JumpDots {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = phase(w, cx);
        let child = dots(phase);
        if phase.is_some() {
            Ticking { child, second: None }.into_any_element()
        } else {
            child.into_any_element()
        }
    }
}
