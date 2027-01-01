//! Scroll and gesture delivery are native to the phone. Insertion boundaries,
//! neighbour motion and the lifted surface come from the Desktop list.
use super::*;
use crate::primitives::geometry::{insertion, virtual_displacement};
use crate::ui::surfaces::{reorder::Shift, widgets::lifted};
use std::cmp::Ordering;

#[derive(Default)]
pub(in crate::ui) struct ProviderView {
    pub(super) tabs: ScrollHandle,
    list: UniformListScrollHandle,
    drag: Option<Moving>,
}

struct Moving {
    ticket: Rc<Ticket>,
    source: usize,
    start: Point<Pixels>,
    at: Point<Pixels>,
    last: Instant,
    shifts: std::cell::RefCell<HashMap<usize, Shift>>,
}

impl ProviderView {
    pub(super) fn select(&mut self, index: usize) {
        self.tabs.scroll_to_item(index);
        self.list = UniformListScrollHandle::new();
        self.drag = None;
    }

    pub(in crate::ui) fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub(in crate::ui) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

fn slot(
    handle: &ScrollHandle,
    at: Point<Pixels>,
    height: Pixels,
    count: usize,
) -> Option<(usize, bool)> {
    let b = handle.bounds();
    if !b.contains(&at) || b.is_empty() || height <= px(0.) {
        return None;
    }
    let y = at.y - b.top() - handle.offset().y;
    let rank = f32::from(y) / f32::from(height);
    (0. <= rank && rank < count as f32).then_some((rank as usize, rank.fract() >= 0.5))
}

impl Chat {
    pub(in crate::ui) fn advance_provider_drag(&mut self, w: &Window, cx: &mut Context<Self>) {
        if !self.providers_open() {
            return;
        }
        // Don't leave an invisible modal shield behind when a live refresh
        // removes the provider or the open effort selector.
        if self.motion_menu.is_some()
            && !self.picker_ticket().is_ok_and(|(catalog, _)| {
                let (Some(p), Some(m)) = self.settings_nav.picker.locate(catalog) else {
                    return false;
                };
                !catalog.providers[p].models[m].efforts.is_empty()
            })
        {
            self.motion_menu = None;
            self.menu_layer = Layer::default();
        }
        let Some(drag) = &self.provider_view.drag else {
            return;
        };
        if !drag.ticket.current(self) || self.picker_busy() {
            self.provider_view.cancel_drag();
            return;
        }
        let scroll = self.provider_view.list.0.borrow().base_handle.clone();
        let b = scroll.bounds();
        let at = drag.at;
        let pitch = ProviderLayout::new(w, self.form_height()).pitch;
        let edge = pitch.min(b.size.height / 4.);
        if !b.contains(&at) || edge <= px(0.) {
            return;
        }
        let delta =
            (edge - (at.y - b.top())).max(px(0.)) - (edge - (b.bottom() - at.y)).max(px(0.));
        let now = Instant::now();
        let dt = now.duration_since(drag.last).as_secs_f32().min(0.05);
        self.provider_view.drag.as_mut().unwrap().last = now;
        let y = (scroll.offset().y + delta * (dt * 8.)).clamp(-scroll.max_offset().y, px(0.));
        if y != scroll.offset().y {
            scroll.set_offset(point(px(0.), y));
            w.request_animation_frame();
            cx.notify();
        }
    }

    // Start only in the ID column. The three native controls keep their taps;
    // a vertical swipe without a hold continues to scroll the list.
    pub(super) fn drag_label(
        &self,
        ticket: &Rc<Ticket>,
        m: usize,
        label: Div,
        layout: ProviderLayout,
        cx: &Context<Self>,
    ) -> Div {
        let entity = cx.entity();
        let ticket = ticket.clone();
        label.relative().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, _| {
                    let clip = win.content_mask().bounds;
                    win.on_mouse_event(move |event: &LongPressEvent, phase, w, cx| {
                        if !phase.bubble()
                            || event.phase != TouchPhase::Started
                            || !clip.contains(&event.start_position)
                            || !bounds.contains(&event.start_position)
                        {
                            return;
                        }
                        entity.update(cx, |chat, cx| {
                            if !chat.settings_idle(PAGE)
                                || !ticket.current(chat)
                                || chat.picker_busy()
                            {
                                return;
                            }
                            let handle = chat.provider_view.list.0.borrow().base_handle.clone();
                            let b = handle.bounds();
                            let top = b.top() + handle.offset().y + layout.pitch * m as f32;
                            chat.provider_view.drag = Some(Moving {
                                ticket: ticket.clone(),
                                source: m,
                                start: event.start_position - point(b.left(), top),
                                at: event.position,
                                last: Instant::now(),
                                shifts: Default::default(),
                            });
                            w.capture_long_press(&entity);
                            w.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                        });
                    });
                },
            )
            .absolute()
            .left(-px(16.))
            .right(-px(4.))
            .top(-px(7.))
            .bottom(-px(7.))
            // The stacked ID already fills its slot. Don't overlap the controls below.
            .when(layout.stacked, |d| d.top_0().bottom_0().left(-px(8.)).right(-px(8.))),
        )
    }

    // Finish on the list, not the row: after auto-scroll the source may
    // already have been unmounted. Cancel / outside / same slot are no-ops.
    fn drag_listener(&self, pitch: Pixels, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, win, _| {
                win.on_mouse_event(move |event: &LongPressEvent, phase, w, cx| {
                    if !phase.bubble()
                        || event.phase == TouchPhase::Started
                        || !w.has_long_press_capture(&entity)
                    {
                        return;
                    }
                    entity.update(cx, |chat, cx| {
                        let Some(mut drag) = chat.provider_view.drag.take() else {
                            return;
                        };
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                        if !drag.ticket.current(chat) || chat.picker_busy() {
                            return;
                        }
                        if event.phase == TouchPhase::Moved {
                            drag.at = event.position;
                            chat.provider_view.drag = Some(drag);
                        } else if event.phase == TouchPhase::Ended {
                            let handle = chat.provider_view.list.0.borrow().base_handle.clone();
                            let count = chat.providers.as_ref().unwrap().providers
                                [drag.ticket.provider]
                                .models
                                .len();
                            if let Some((target, after)) =
                                slot(&handle, event.position, pitch, count)
                            {
                                let to = insertion(drag.source, target, after);
                                if drag.source != to {
                                    drag.ticket.edit(
                                        chat,
                                        drag.source,
                                        PickerChange::Move { to },
                                        w,
                                        cx,
                                    );
                                }
                            }
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn provider_list(
        &self,
        ticket: Rc<Ticket>,
        count: usize,
        layout: ProviderLayout,
        cx: &Context<Self>,
    ) -> Div {
        let pitch = layout.pitch;
        let view = &self.provider_view;
        let scroll = view.list.0.borrow().base_handle.clone();
        let target = view
            .drag
            .as_ref()
            .and_then(|d| slot(&scroll, d.at, pitch, count));
        let list = uniform_list(
            "provider-models",
            count,
            cx.processor(move |chat, range: Range<usize>, w, cx| {
                let current = ticket
                    .current(chat)
                    .then(|| &chat.providers.as_ref().unwrap().providers[ticket.provider]);
                let drag = chat.provider_view.drag.as_ref();
                let now = Instant::now();
                range
                    .map(|m| {
                        let Some(model) = current.and_then(|g| g.models.get(m)) else {
                            return div().h(pitch);
                        };
                        let mut row = chat
                            .provider_row(&ticket, model, m, layout, cx)
                            .h(pitch)
                            .when(m > 0, |r| r.border_t_1().border_color(transparent_black()));
                        if let Some(drag) = drag {
                            let offset = if m == drag.source {
                                row = row.opacity(metrics::SOURCE_OPACITY);
                                target.map_or(px(0.), |(t, a)| {
                                    pitch * (insertion(m, t, a) as f32 - m as f32)
                                })
                            } else if let Some((t, a)) = target {
                                match virtual_displacement(drag.source, t, a, m) {
                                    Ordering::Less => -pitch,
                                    Ordering::Greater => pitch,
                                    Ordering::Equal => px(0.),
                                }
                            } else {
                                px(0.)
                            };
                            let (y, moving) = drag
                                .shifts
                                .borrow_mut()
                                .entry(m)
                                .or_default()
                                .update(offset, now, motion::moves(cx));
                            if moving {
                                w.request_animation_frame();
                            }
                            row = row.relative().top(y);
                        }
                        div().w_full().h(pitch).child(row)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .track_scroll(&view.list)
        .w_full()
        .min_h_0();
        let card = self
            .card()
            .flex_shrink(1.)
            .min_h_0()
            .relative()
            .child(list)
            .child(fades::panel(scroll.clone(), theme().group))
            .child(self.drag_listener(pitch, cx));
        let mut host = col().min_h_0().relative().child(card);
        if let Some(drag) = &view.drag
            && let Some(c) = &self.providers
        {
            let id = &c.providers[drag.ticket.provider].models[drag.source].id;
            let y = drag.at.y - drag.start.y - scroll.bounds().top();
            let face = div()
                .w_full()
                .h(pitch)
                .px_3()
                .py_2()
                .text_sm()
                .overflow_hidden()
                .when_else(
                    layout.stacked,
                    |d| d.px_2().py_1().child(self.model_label(id)),
                    |d| d.child(div().truncate().child(SharedString::from(id.as_str()))),
                );
            host = host.child(
                lifted(
                    face,
                    rgb(theme().popover).into(),
                    rgb(theme().ink).into(),
                    self.control_radius(),
                )
                .absolute()
                .top(y)
                .left(drag.at.x - drag.start.x - scroll.bounds().left()),
            );
        }
        host
    }
}
