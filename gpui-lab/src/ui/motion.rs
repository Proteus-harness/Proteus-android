//! Desktop layout and timing with GPUI Mobile's single-window lifecycle.
use super::*;
use crate::animation::{FAST, Frame, Layer, SLOW, Tween, ease_enter};
use crate::appearance::Motion;
use std::cell::RefCell;
use std::f32::consts::{FRAC_PI_2, TAU};

#[path = "../../../branding/reveal.rs"]
mod reveal;
use reveal::Reveal;
include!("../../../branding/preview_reveal.rs");

pub(super) fn preview(
    key: SharedString,
    open: bool,
    progress: Option<f32>,
    peek: impl FnOnce() -> Div,
    full: impl FnOnce() -> Div,
) -> AnyElement {
    preview_with_progress(key, open, progress, peek, full)
}
#[path = "../../../branding/transition.rs"]
mod transition;
pub(super) use transition::PageTransition;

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
    plays(cx) && *cx.global::<Motion>() == Motion::Full
}

pub(super) fn reveal(id: impl Into<ElementId>, progress: Option<f32>, body: Div) -> AnyElement {
    reveal::Reveal::new(id, progress, body.into_any_element()).into_any_element()
}

pub(super) fn chevron(id: impl Into<ElementId>, open: bool, size: f32, cx: &App) -> AnyElement {
    rotate_caret(id, icon("chevron-right", size, DIM), open, FRAC_PI_2, cx)
}

pub(super) fn selector_caret(open: bool, cx: &App) -> AnyElement {
    rotate_caret(
        "selector-caret",
        icon("chevron-down", 14., QUIET),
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
            SpringAnimation::new(SpringConfig::new(420., 34., 1.)).to(open),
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
    let surface = surface.relative().top(px(offset)).opacity(frame.opacity);
    if frame.closing {
        surface.child(div().absolute().inset_0().occlude())
    } else {
        surface
    }
}

/// Desktop's 1.2 s turn. Only an indicator that intersects the paint clip
/// requests a shared tick, not every running chat in a scrollable sheet.
#[derive(IntoElement)]
pub(super) struct Spinner {
    size: f32,
    color: u32,
}

pub(super) fn spinner(size: f32, color: u32) -> Spinner {
    Spinner { size, color }
}

impl RenderOnce for Spinner {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let glyph = icon("loader-circle", self.size, self.color);
        if !moves(cx) || !window.is_window_active() {
            return glyph.into_any_element();
        }
        window.with_global_id("spinner".into(), |id, window| {
            window.with_element_state(id, |view: Option<Entity<SpinnerView>>, _| {
                let view = view.unwrap_or_else(|| {
                    cx.new(|_| SpinnerView {
                        started: std::time::Instant::now(),
                        queued: false,
                        moving: false,
                        glyph: self,
                    })
                });
                (view.clone().into_any_element(), view)
            })
        })
    }
}

struct SpinnerView {
    started: std::time::Instant,
    queued: bool,
    moving: bool,
    glyph: Spinner,
}

#[derive(Default)]
struct SpinnerClock(RefCell<SpinnerTick>);

#[derive(Default)]
struct SpinnerTick {
    views: Vec<WeakEntity<SpinnerView>>,
    task: Option<Task<()>>,
}

impl Global for SpinnerClock {}

impl SpinnerClock {
    fn request(view: WeakEntity<SpinnerView>, cx: &mut App) {
        let clock = match cx.try_global::<Self>() {
            Some(clock) => clock,
            None => {
                cx.set_global(Self::default());
                cx.global::<Self>()
            }
        };
        // This queue is not observed UI state. Don't notify global observers
        // for each view that joins the same tick.
        let mut tick = clock.0.borrow_mut();
        tick.views.push(view);
        if tick.task.is_none() {
            tick.task = Some(cx.spawn(async |cx| {
                cx.background_executor()
                    .timer(Duration::from_secs_f32(1. / 24.))
                    .await;
                cx.update(Self::notify_views);
            }));
        }
    }

    fn notify_views(cx: &mut App) {
        let mut ready = {
            let mut tick = cx.global::<Self>().0.borrow_mut();
            tick.task = None;
            std::mem::take(&mut tick.views)
        };
        for view in ready.drain(..) {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| {
                    view.queued = false;
                    if view.moving {
                        cx.notify();
                    }
                });
            }
        }
        // Avoid retaining the high-water mark of an unusually crowded view.
        // A normal visible batch can reuse its allocation on the next frame.
        if ready.capacity() <= 64 {
            let mut tick = cx.global::<Self>().0.borrow_mut();
            if tick.views.is_empty() {
                tick.views = ready;
            }
        }
    }
}

impl SpinnerView {
    fn sync_tick(&mut self, moving: bool, cx: &mut Context<Self>) {
        self.moving = moving;
        if moving && !self.queued {
            self.queued = true;
            SpinnerClock::request(cx.weak_entity(), cx);
        }
    }
}

impl Render for SpinnerView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = (self.started.elapsed().as_millis() % 1200) as f32 / 1200.;
        SpinnerPaint {
            glyph: icon("loader-circle", self.glyph.size, self.glyph.color)
                .with_transformation(Transformation::rotate(radians(phase * TAU))),
            view: cx.weak_entity(),
            ticking: self.queued && self.moving,
        }
    }
}

// Keep the SVG's existing layout/paint and accessibility tree. Render is
// too early to see the scroll clip: the sheet still builds offscreen rows.
struct SpinnerPaint {
    glyph: Svg,
    view: WeakEntity<SpinnerView>,
    ticking: bool,
}

impl IntoElement for SpinnerPaint {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

fn visible_spinner(bounds: &Bounds<Pixels>, clip: &Bounds<Pixels>) -> bool {
    bounds.size.width > px(0.)
        && bounds.size.height > px(0.)
        && clip.size.width > px(0.)
        && clip.size.height > px(0.)
        && bounds.intersects(clip)
}

impl Element for SpinnerPaint {
    type RequestLayoutState = <Svg as Element>::RequestLayoutState;
    type PrepaintState = <Svg as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.glyph)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.glyph.source_location()
    }

    fn request_layout(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        window: &mut Window, cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.glyph.request_layout(id, inspector, window, cx)
    }

    fn prepaint(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState,
        window: &mut Window, cx: &mut App,
    ) -> Self::PrepaintState {
        self.glyph.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState, window: &mut Window, cx: &mut App,
    ) {
        let moving = window.is_window_active() && moves(cx)
            && visible_spinner(&bounds, &window.content_mask().bounds);
        if moving != self.ticking {
            let view = self.view.clone();
            // Do not mutate an entity while GPUI still paints its frame.
            window.defer(cx, move |window, cx| {
                let moving = moving && window.is_window_active() && moves(cx);
                let _ = view.update(cx, |view, cx| view.sync_tick(moving, cx));
            });
        }
        self.glyph.paint(id, inspector, bounds, layout, hitbox, window, cx);
    }
}
