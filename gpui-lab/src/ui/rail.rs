//! Session navigation sits above the live chat. Until a swipe commits, keep
//! the editor, focus and network state untouched. Only the virtual rows scroll.
use super::*;
use crate::drawer;

fn width(w: &Window) -> Pixels {
    let safe = safe_area(w);
    px(drawer::width(
        (w.viewport_size().width - safe.left - safe.right).into(),
    ))
}

impl Chat {
    pub(in crate::ui) fn can_browse(&self) -> bool {
        (self.link.is_some() || self.paired || self.demo)
            && self.document.is_none()
            && self.child.is_none()
            && !self.picking
            && self.dragging.is_none()
            && self.selected.is_none()
    }

    pub(in crate::ui) fn rail_frame(&mut self, w: &Window, cx: &App) -> Option<f32> {
        let open = self.panel == Some(Panel::Sessions);
        if !open && (self.panel.is_some() || !self.can_browse()) {
            self.rail = Default::default();
            return None;
        }
        if self.rail.tracking() && !self.can_browse() {
            self.rail.cancel();
        }
        let (p, animating) = self.rail.frame(open, motion::plays(cx), Instant::now());
        if animating {
            w.request_animation_frame();
        }
        (open || p > 0.).then_some(p)
    }

    // These viewports own both directions even when scrolled to their ends.
    // Listeners are installed in paint order, before the root gesture arbiter.
    pub(in crate::ui) fn horizontal_owner(&self) -> impl IntoElement + use<> {
        let enabled = self.panel.is_none() && self.can_browse();
        let claimed = self.horizontal_pan.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                if !enabled {
                    return;
                }
                // The child canvas moves sideways with the content; the
                // overflow mask stays fixed at the actual viewport.
                let clip = w.content_mask().bounds;
                w.on_mouse_event(move |e: &ScrollEvent, phase, _, _| {
                    if phase.capture()
                        && e.source == ScrollSource::Touch
                        && e.touch_phase == TouchPhase::Started
                        && clip.contains(&e.position)
                        && e.position.y >= bounds.top()
                        && e.position.y < bounds.bottom()
                    {
                        claimed.set(true);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    pub(in crate::ui) fn rail_gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let reserved = self.horizontal_pan.clone();
        let consumed = self.rail_momentum.clone();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |event: &ScrollEvent, phase, w, cx| {
                    if !phase.capture() || event.source != ScrollSource::Touch {
                        return;
                    }
                    if entity.read(cx).session_menu_open() {
                        return; // the popup owns both axes, including its scroll viewport
                    }
                    let delta = event.delta.pixel_delta(px(20.));
                    let start = event.touch_phase == TouchPhase::Started;
                    let horizontal = reserved.take();
                    if start {
                        consumed.set(false);
                    } else if consumed.get() {
                        // GPUI appends Moved/Ended fling ticks after release.
                        // Don't let a vertical list turn them into scrolling.
                        if delta.x != px(0.) {
                            cx.stop_propagation();
                        }
                        return;
                    } else if !entity.read(cx).rail.tracking() {
                        return;
                    }
                    let handled = entity.update(cx, |chat, cx| {
                        let now = Instant::now();
                        let open = chat.panel == Some(Panel::Sessions);
                        let dragging = chat.rail.dragging();
                        if !chat.can_browse()
                            || (!open && chat.panel.is_some())
                            || event.touch_phase == TouchPhase::Cancelled
                        {
                            chat.rail.cancel();
                            if dragging {
                                consumed.set(true);
                                cx.notify();
                            }
                            return dragging;
                        }
                        if start {
                            // GPUI's ScrollEvent.position is the contact origin.
                            // Include tablet gutters but not header or composer.
                            let safe = safe_area(w);
                            let y = event.position.y;
                            let in_chat = if chat.active.is_some() || chat.demo {
                                let list = chat.list.viewport_bounds();
                                y >= list.top() && y < list.bottom()
                            } else {
                                // Welcome has no list, but still has a widget header.
                                y >= safe.top + px(44.)
                            };
                            let x = event.position.x - safe.left;
                            let eligible = drawer::eligible(open, x.into(), in_chat, horizontal);
                            chat.rail.arm(open, eligible);
                            if dragging {
                                cx.notify(); // a missing Ended mustn't leave a partially open rail
                            }
                        }
                        if !chat.rail.dragging() {
                            // Usually Started includes the full axis-locked pan.
                            // Catching a fling instead sends a zero Started and
                            // picks the new axis on the first movement.
                            if event.touch_phase == TouchPhase::Ended {
                                chat.rail.cancel();
                                return false;
                            }
                            if !chat.rail.try_begin(
                                open,
                                width(w).into(),
                                delta.x.into(),
                                delta.y.into(),
                                now,
                            ) {
                                return false;
                            }
                            chat.held_pan = None;
                            chat.glide = None;
                            chat.pan.take();
                        }
                        let moved = chat.rail.shift(delta.x.into(), now);
                        let ended = event.touch_phase == TouchPhase::Ended;
                        if ended {
                            consumed.set(true);
                            if let Some(target) = chat.rail.release(now)
                                && target != open
                            {
                                if target {
                                    chat.show_sessions(w, cx);
                                } else {
                                    chat.dismiss(w, cx);
                                }
                            }
                        }
                        // Ownership changes need a frame even at a clamped endpoint.
                        if !dragging || moved || ended {
                            cx.notify();
                        }
                        true
                    });
                    if handled {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn rail_button(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: &'static str,
    ) -> Stateful<Div> {
        self.icon_target(id, label, glyph, theme().quiet)
            .size(px(40.))
    }

    fn rail_title(&self, w: &Window, cx: &Context<Self>) -> Div {
        let visit = self.visit;
        let head = row().flex_none().gap_2().min_w_0().h(px(44.));
        let busy = self.session_activity().busy;
        if self.panel == Some(Panel::Sessions) && self.show_search {
            return head
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(self.control_radius())
                        .bg(rgb(theme().input))
                        .child(self.field(w, cx)),
                )
                .when(busy, |d| d.child(motion::spinner(16., theme().dim)))
                .child(
                    self.rail_button("end-search", "Закрыть поиск", "x")
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.panel == Some(Panel::Sessions) && chat.show_search {
                                chat.back(w, cx);
                            }
                        })),
                );
        }
        head.child(self.pc_selector(cx))
            .when(busy, |d| d.child(motion::spinner(16., theme().dim)))
            .child(
                self.rail_button("filter", "Поиск по сессиям", "search")
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.visit != visit
                            || chat.panel != Some(Panel::Sessions)
                            || chat.show_search
                        {
                            return;
                        }
                        chat.input_mut().marked = None;
                        chat.session_search.get_mut().begin_search(&chat.session_collapsed);
                        chat.show_search = true;
                        chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                        chat.sessions_scroll.set_offset(Point::default());
                        chat.focus.focus(w, cx);
                        cx.notify();
                    })),
            )
    }

    fn rail_footer(&self, room: Pixels, cx: &Context<Self>) -> Div {
        let visit = self.visit;
        let (label, glyph) = if self.demo {
            ("Подключить ПК", "monitor")
        } else if self.link.is_none() {
            ("Подключиться", "monitor")
        } else {
            ("Новый чат", "plus")
        };
        let face = self.line_face().text_sm().text_color(rgb(theme().quiet))
            .child(icon(glyph, crate::control_metrics::ACTION_ICON, theme().quiet))
            .when(room >= px(202.), |r| r.child(faded(label)));
        let create = self.line("new-session", label, face).h(px(40.))
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.panel != Some(Panel::Sessions) || chat.visit != visit {
                    return;
                }
                if chat.demo {
                    chat.dismiss(w, cx);
                    chat.back(w, cx);
                } else if chat.link.is_some() {
                    chat.new_panel(w, cx);
                } else {
                    chat.connect(None, w, cx);
                }
            }));
        row()
            .flex_none()
            .gap_2()
            .justify_between()
            .child(create)
            .child(
                self.rail_button("rail-settings", "Настройки", "settings")
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.panel == Some(Panel::Sessions) && chat.visit == visit {
                            chat.open(Panel::Appearance, w, cx);
                        }
                    })),
            )
    }

    pub(in crate::ui) fn session_rail(
        &mut self,
        progress: f32,
        pc_menu: Option<Frame<()>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let safe = safe_area(w);
        let inset = px(gpui_mobile::keyboard_height() / w.scale_factor()).max(safe.bottom);
        let room = w.viewport_size().height - safe.top - inset;
        let body_width = width(w);
        let total = body_width + safe.left;
        let live = self.panel == Some(Panel::Sessions) && !self.rail.dragging();
        let pad = if room < px(145.) { px(0.) } else { px(8.) };
        // Reduced motion keeps the fade but never translates the surface.
        // Off/system-disabled still supports direct finger manipulation.
        let fade_only = motion::plays(cx) && !motion::moves(cx);
        let rail = col()
            .absolute()
            .top_0()
            .bottom_0()
            .left(if fade_only {
                px(0.)
            } else {
                total * (progress - 1.)
            })
            .when(fade_only, |d| d.opacity(progress))
            .w(total)
            .pt(safe.top + pad)
            .pb(inset + pad)
            .pl(safe.left + px(8.))
            .pr_2()
            .gap(pad)
            .rounded_r(self.corners())
            .bg(rgb(theme().rail))
            .overflow_hidden()
            .occlude()
            .text_sm()
            .line_height(px(20.))
            .child(self.rail_title(w, cx))
            .when(live, |d| {
                d.children(self.problem(cx)).children(self.receipt(cx))
            })
            .child(self.sessions(body_width, w, cx).flex_1())
            .when(room >= px(145.) && !self.show_search, |d| {
                d.child(self.rail_footer(body_width, cx))
            })
            .when_some(pc_menu, |d, frame| {
                d.child(self.pc_options(
                    frame,
                    safe.top,
                    safe.left + px(8.),
                    (body_width - px(16.)).max(px(0.)),
                    room.max(px(0.)),
                    w,
                    cx,
                ))
            })
            .when(!live, |d| d.child(div().absolute().inset_0().occlude()));
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("rail-scrim")
                    .occlude()
                    .role(Role::Button)
                    .aria_label("Закрыть список чатов")
                    .bg(rgba(0x00000077))
                    .opacity(progress)
                    .on_click(cx.listener(|chat, _, w, cx| {
                        if chat.panel == Some(Panel::Sessions) {
                            chat.dismiss(w, cx);
                        }
                    })),
            )
            .child(rail)
            .children(self.session_popup(body_width, w, cx))
    }
}
