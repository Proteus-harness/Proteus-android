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
        (self.link.is_some() || self.demo)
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
        let (p, animating) = self.rail.frame(open, motion::moves(cx), Instant::now());
        if animating {
            w.request_animation_frame();
        }
        (open || p > 0.).then_some(p)
    }

    // These viewports own both directions even when scrolled to their ends.
    // Listeners are installed in paint order, before the root gesture arbiter.
    pub(in crate::ui) fn horizontal_owner(&self) -> impl IntoElement + use<> {
        let claimed = self.horizontal_pan.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, w, _| {
                let clip = w.content_mask().bounds;
                w.on_mouse_event(move |e: &ScrollEvent, phase, _, _| {
                    if phase.capture()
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
                    if !phase.capture() {
                        return;
                    }
                    let horizontal = reserved.take();
                    if event.source != ScrollSource::Touch {
                        return;
                    }
                    let delta = event.delta.pixel_delta(px(20.));
                    if event.touch_phase == TouchPhase::Started {
                        consumed.set(false);
                        if delta.x == px(0.) {
                            return;
                        }
                    } else if consumed.get() {
                        // GPUI sends the rest of a fling as Moved/Ended AFTER
                        // release. Don't let a vertical list translate that
                        // horizontal momentum into scrolling the new screen.
                        if delta.x != px(0.) {
                            cx.stop_propagation();
                        }
                        return;
                    }
                    if event.touch_phase != TouchPhase::Started && !entity.read(cx).rail.dragging()
                    {
                        return;
                    }
                    let handled = entity.update(cx, |chat, cx| {
                        let now = Instant::now();
                        let open = chat.panel == Some(Panel::Sessions);
                        if !chat.can_browse() || (!open && chat.panel.is_some()) {
                            chat.rail.cancel();
                            return false;
                        }
                        if event.touch_phase == TouchPhase::Started {
                            // GPUI sends Started only after resolving slop & axis;
                            // synthesized momentum never starts another gesture.
                            // A centred tablet transcript doesn't fill its side gutters.
                            // Permit the edge there, but leave header and input strips alone.
                            let list = chat.list.viewport_bounds();
                            let outside =
                                event.position.y < list.top() || event.position.y >= list.bottom();
                            if !open
                                && (horizontal || (outside && (chat.active.is_some() || chat.demo)))
                            {
                                return false;
                            }
                            let x = event.position.x - safe_area(w).left;
                            let size = width(w).into();
                            if !drawer::starts_here(
                                open,
                                x.into(),
                                size,
                                delta.x.into(),
                                delta.y.into(),
                            ) {
                                return false;
                            }
                            chat.rail.begin(open, size, now);
                            chat.held_pan = None;
                            chat.glide = None;
                            chat.pan.take();
                        }
                        chat.rail.shift(delta.x.into(), now);
                        if event.touch_phase == TouchPhase::Ended {
                            consumed.set(true);
                        }
                        if event.touch_phase == TouchPhase::Cancelled {
                            chat.rail.cancel();
                        } else if event.touch_phase == TouchPhase::Ended
                            && let Some(target) = chat.rail.release(now)
                            && target != open
                        {
                            if target {
                                chat.show_sessions(w, cx);
                            } else {
                                chat.dismiss(w, cx);
                            }
                        }
                        cx.notify();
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
        self.button(id, label)
            .size(px(44.))
            .bg(rgb(theme().field))
            .child(icon(glyph, 18., theme().ink))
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
        head.child(
            div()
                .pl_2()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Чаты"),
        )
        .when(busy, |d| {
            d.child(motion::spinner(16., theme().dim))
        })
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
                    chat.show_search = true;
                    chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                    chat.sessions_scroll.set_offset(Point::default());
                    chat.focus.focus(w, cx);
                    cx.notify();
                })),
        )
    }

    fn rail_footer(&self, room: Pixels, cx: &Context<Self>) -> Div {
        let label = if self.demo {
            "Подключить ПК"
        } else {
            "Новая сессия"
        };
        let visit = self.visit;
        let create = self
            .button("new-session", label)
            .h(px(44.))
            .gap_2()
            .bg(rgb(theme().field))
            .font_weight(FontWeight::MEDIUM)
            .child(icon(
                if self.demo { "monitor" } else { "pencil" },
                16.,
                theme().ink,
            ))
            .when(room >= px(222.), |r| r.px_3().child(label))
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.panel != Some(Panel::Sessions) || chat.visit != visit {
                    return;
                }
                if chat.demo {
                    chat.dismiss(w, cx);
                    chat.back(w, cx);
                } else {
                    chat.new_panel(w, cx);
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

    pub(in crate::ui) fn session_rail(&self, progress: f32, w: &Window, cx: &Context<Self>) -> Div {
        let safe = safe_area(w);
        let inset = px(gpui_mobile::keyboard_height() / w.scale_factor()).max(safe.bottom);
        let room = w.viewport_size().height - safe.top - inset;
        let body_width = width(w);
        let total = body_width + safe.left;
        let live = self.panel == Some(Panel::Sessions) && !self.rail.dragging();
        let pad = if room < px(145.) { px(0.) } else { px(8.) };
        let rail = col()
            .absolute()
            .top_0()
            .bottom_0()
            .left(total * (progress - 1.))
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
            .text_size(px(14.))
            .line_height(px(20.))
            .child(self.rail_title(w, cx))
            .when(live, |d| {
                d.children(self.problem(cx)).children(self.receipt(cx))
            })
            .child(self.sessions(cx).flex_1())
            .when(room >= px(145.) && !self.show_search, |d| {
                d.child(self.rail_footer(body_width, cx))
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
    }
}
