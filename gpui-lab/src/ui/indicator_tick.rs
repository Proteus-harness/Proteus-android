//! One demand-driven clock for the single Android window. Only painted leaves
//! hold subscriptions. In particular a retained chat entity is NOT a lease on
//! the clock while it is in the list's measurement/overdraw range.
use super::*;
use crate::animation::activity::{needs_tick, sweep};
use std::{cell::RefCell, rc::Weak};

struct Clock {
    origin: Instant,
    frame: Cell<Option<Instant>>,
    sweep: RefCell<Weak<Tick>>,
    seconds: RefCell<Weak<Tick>>,
}
impl Global for Clock {}

/// One sample throughout layout and paint, including repeated list probes.
/// defer runs after draw, without requesting another frame.
pub(in crate::ui) fn frame_time(cx: &mut App) -> Instant {
    if let Some(at) = cx.try_global::<Clock>().and_then(|clock| clock.frame.get()) {
        return at;
    }
    let now = Instant::now();
    if cx.try_global::<Clock>().is_none() {
        cx.set_global(Clock {
            origin: now,
            frame: Cell::default(),
            sweep: RefCell::default(),
            seconds: RefCell::default(),
        });
    }
    cx.global::<Clock>().frame.set(Some(now));
    cx.defer(|cx| cx.global::<Clock>().frame.set(None));
    now
}

fn foreground(w: &Window) -> bool {
    crate::host::is_resumed() && w.is_window_active() && w.is_visible()
}

pub(in crate::ui) fn phase(w: &Window, cx: &mut App) -> Option<f32> {
    (foreground(w) && moves(cx)).then(|| {
        let now = frame_time(cx);
        sweep(now - cx.global::<Clock>().origin).0
    })
}

pub(in crate::ui) fn pause(cx: &App) {
    if let Some(clock) = cx.try_global::<Clock>() {
        for pending in [&clock.sweep, &clock.seconds] {
            if let Some(tick) = pending.take().upgrade() {
                tick.task.take();
            }
        }
    }
}

struct Tick {
    deadline: Instant,
    views: RefCell<Vec<Weak<Listener>>>,
    task: RefCell<Option<Task<()>>>,
}

struct Listener {
    view: EntityId,
    tick: Rc<Tick>,
}

impl Tick {
    fn arm(deadline: Instant, moving: bool, w: &Window, cx: &App) -> Rc<Self> {
        let tick = Rc::new(Self {
            deadline,
            views: RefCell::default(),
            task: RefCell::default(),
        });
        let weak = Rc::downgrade(&tick);
        tick.task.replace(Some(w.spawn(cx, async move |cx| {
            let wait = deadline.saturating_duration_since(Instant::now());
            cx.background_executor().timer(wait).await;
            let _ = cx.update(|w, cx| {
                let Some(tick) = weak.upgrade() else { return };
                tick.task.take();
                if !foreground(w) || moving && !moves(cx) {
                    return;
                }
                // Android's host sleeps until GPUI asks the choreographer for
                // a frame. Invalidate the painted views inside that frame,
                // not while painting or by refreshing the whole window.
                w.on_next_frame(move |w, cx| {
                    if foreground(w) && (!moving || moves(cx)) {
                        for view in tick.views.borrow().iter().filter_map(Weak::upgrade) {
                            cx.notify(view.view);
                        }
                    }
                });
            });
        })));
        tick
    }
}

/// None for the shared sweep, an absolute deadline for a run clock. The
/// second boundary never moves when another view happens to repaint us.
fn subscribe(deadline: Option<Instant>, w: &mut Window, cx: &App) {
    let clock = cx.global::<Clock>();
    let pending = if deadline.is_some() { &clock.seconds } else { &clock.sweep };
    let mut slot = pending.borrow_mut();
    let tick = slot.upgrade().filter(|tick| {
        tick.task.borrow().is_some() && deadline.is_none_or(|at| at == tick.deadline)
    }).unwrap_or_else(|| {
        let due = deadline.unwrap_or_else(|| {
            let at = clock.frame.get().expect("sweep sampled during layout");
            at + sweep(at - clock.origin).1
        });
        let tick = Tick::arm(due, deadline.is_none(), w, cx);
        *slot = Rc::downgrade(&tick);
        tick
    });
    let view = w.current_view();
    w.with_global_id("indicator-tick".into(), |id, w| {
        w.with_element_state(id, |old: Option<Rc<Listener>>, _| {
            let listener = old.filter(|l| l.view == view && Rc::ptr_eq(&l.tick, &tick))
                .unwrap_or_else(|| {
                    let listener = Rc::new(Listener { view, tick });
                    listener.tick.views.borrow_mut().push(Rc::downgrade(&listener));
                    listener
                });
            ((), listener)
        });
    });
}

/// Preserve the actual glyph/text element's layout, hit testing and accessible
/// text. Only paint sees the final list clip; prepaint can be speculative.
pub(in crate::ui) struct Ticking<E> {
    pub(in crate::ui) child: E,
    pub(in crate::ui) second: Option<Instant>,
}

impl<E: Element> IntoElement for Ticking<E> {
    type Element = Self;
    fn into_element(self) -> Self { self }
}

impl<E: Element> Element for Ticking<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> { self.child.id() }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.child.source_location()
    }

    fn request_layout(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        w: &mut Window, cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.child.request_layout(id, inspector, w, cx)
    }

    fn prepaint(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState,
        w: &mut Window, cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(id, inspector, bounds, layout, w, cx)
    }

    fn paint(
        &mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState,
        state: &mut Self::PrepaintState, w: &mut Window, cx: &mut App,
    ) {
        let visible = bounds.intersect(&w.content_mask().bounds).size;
        if needs_tick(
            foreground(w), visible.width.into(), visible.height.into(), moves(cx), self.second.is_some(),
        ) {
            subscribe(self.second, w, cx);
        }
        self.child.paint(id, inspector, bounds, layout, state, w, cx);
    }
}
