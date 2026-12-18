use super::*;
impl Chat {
    pub(super) fn input(&self) -> &Draft {
        if self.panel == Some(Panel::Request) {
            &self.request_draft
        } else {
            &self.editor
        }
    }
    fn input_mut(&mut self) -> &mut Draft {
        if self.panel == Some(Panel::Request) {
            &mut self.request_draft
        } else {
            &mut self.editor
        }
    }
    fn can_send(&self) -> bool {
        self.ready
            && self.thread.tail.requests.is_empty()
            && !self.pending
            && !self.unconfirmed
            && !self.picking
            && (self.attachment.is_some() || !self.editor.text.trim().is_empty())
    }
    fn send(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel == Some(Panel::Request) {
            self.root.focus(w, cx);
            return;
        }
        if !self.can_send() {
            return;
        }
        let action = Action::Send(self.editor.text.clone(), self.attachment.clone());
        self.dismiss(w, cx);
        self.query(Query::Do(action), w, cx);
    }
    pub(super) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.notify_text_input_changed(&self.focus);
        self.field_scroll.scroll_to_bottom();
        cx.notify();
    }
    pub(super) fn field(&self, w: &Window, cx: &Context<Self>) -> AnyElement {
        let focused = self.focus.is_focused(w);
        let empty = self.input().text.is_empty();
        let styled = StyledText::new(if empty {
            if self.panel == Some(Panel::Request) {
                "Свой ответ"
            } else {
                "Сообщение для Proteus"
            }
            .to_string()
        } else {
            self.input().text.clone()
        });
        let layout = styled.layout().clone();
        let hit = layout.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let cursor = self.input().selection.end;
        let editor = div()
            .relative()
            .w_full()
            .min_h(px(24.))
            .child(styled)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        if focused {
                            w.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                            if let Some(position) = layout.position_for_index(cursor) {
                                w.paint_quad(fill(
                                    Bounds::new(position, size(px(1.6), layout.line_height())),
                                    rgb(BLUE),
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        div()
            .id("draft")
            .track_focus(&self.focus)
            .aria_label("Сообщение для Proteus")
            .px(px(14.))
            .pt(px(10.))
            .pb(px(4.))
            .min_h(px(42.))
            .when(empty, |d| d.text_color(rgb(QUIET)))
            .child(
                div()
                    .id("draft-scroll")
                    .track_scroll(&self.field_scroll)
                    .overflow_y_scroll()
                    .max_h(px(90.))
                    .child(editor),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                let index = hit
                    .index_for_position(event.position())
                    .unwrap_or_else(|i| i);
                let caret = this
                    .input()
                    .text
                    .floor_char_boundary(index.min(this.input().text.len()));
                this.input_mut().selection = caret..caret;
                this.input_mut().marked = None;
                this.selected = None;
                if this.focus.is_focused(w) {
                    if gpui_mobile::keyboard_height() == 0. {
                        gpui_mobile::show_keyboard();
                    }
                    w.notify_text_selection_changed(&this.focus);
                } else {
                    this.focus.focus(w, cx);
                }
                cx.notify();
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                let key = &event.keystroke;
                match key.key.as_str() {
                    "backspace" => this.input_mut().backspace(),
                    "enter" if !key.modifiers.shift => {
                        this.send(w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    "enter" => this.input_mut().edit(None, "\n", false, None),
                    _ if let Some(s) = &key.key_char
                        && !key.modifiers.control =>
                    {
                        this.input_mut().edit(None, s, false, None)
                    }
                    _ => return,
                }
                this.changed(w, cx);
                cx.stop_propagation();
            }))
            .into_any_element()
    }
    pub(super) fn composer(&self, w: &Window, cx: &Context<Self>) -> Div {
        let busy = self.thread.busy();
        let ready = self.can_send();
        let label = if self.demo {
            "gpt-6.3-astra · persistent".to_owned()
        } else {
            self.thread.caption()
        };
        let scale = self.look.scale;
        let latest = self.thread.last_turn();
        let mut dock = row()
            .h(px(39. * scale))
            .gap(px(7.))
            .px(px(10.))
            .text_size(px(14. * scale));
        let question = self.thread.tail.requests.first();
        if let Some(question) = question {
            let caption = match question {
                wire::Prompt::Approval { .. } => "Подтвердите действие",
                wire::Prompt::Input { .. } => "Ответьте на вопрос",
                wire::Prompt::Desktop { .. } => "Продолжите на ПК",
            };
            dock = dock.child(
                action("request", caption)
                    .text_color(rgb(BLUE))
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Request, w, cx))),
            );
        } else if self.pending {
            dock = dock.child(small().child(if self.pending_send {
                "Отправляю…"
            } else {
                "Ожидаю подтверждения…"
            }));
        } else if busy && ready {
            // Android keyboards often have only a newline action. Keep one
            // Stop in the editor and an explicit, tappable queue action above.
            dock = dock.child(
                action("enqueue", "В очередь")
                    .text_color(rgb(BLUE))
                    .on_click(cx.listener(|chat, _, w, cx| chat.send(w, cx))),
            );
        } else if busy {
            dock = dock.child(small().child("В работе"));
        }
        if let Some(info) = latest.filter(|_| question.is_none() && !self.pending) {
            if let Some(cache) = info
                .cached_input_tokens
                .zip(info.input_tokens)
                .and_then(|(hit, input)| shared::cache_hit(hit, input))
            {
                dock = dock.child(
                    button("usage", "Объём последнего ответа")
                        .gap(px(6.))
                        .child(icon("chart-column", 15., QUIET))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(cache.replace("Cache hit ", "")),
                        )
                        .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Metrics, w, cx))),
                );
            } else if info.output_tokens.is_some() || !info.model.is_empty() {
                dock = dock.child(
                    button("usage", "Объём")
                        .gap(px(6.))
                        .child(icon("chart-column", 15., QUIET))
                        .child("Объём")
                        .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Metrics, w, cx))),
                );
            }
            dock = dock.child(div().flex_1());
            if self.look.show_tps
                && let Some(rate) = info.tps
            {
                dock = dock.child(div().flex_none().child(format!("{rate:.0} TPS")));
            }
        }
        let controls = row()
            .px(px(1.))
            .h(px(43. * scale))
            .gap(px(2.))
            .child(
                button("attach", "Вложения и буфер обмена")
                    .child(icon("plus", 17. * scale, INK))
                    .when(!self.demo, |d| {
                        d.on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Attach, w, cx)))
                    }),
            )
            .child(
                row()
                    .id("model")
                    .aria_label("Модель и рассуждения")
                    .min_w_0()
                    .h_full()
                    .gap(px(4.))
                    .text_size(px(14. * scale))
                    .rounded(px(7.))
                    .px(px(4.))
                    .child(div().min_w_0().truncate().child(label))
                    .when(self.thread.deferred.is_some(), |d| d.text_color(rgb(BLUE)))
                    .when(!self.demo, |d| {
                        d.active(|d| d.bg(rgb(EDGE)))
                            .on_click(cx.listener(|chat, _, w, cx| {
                                chat.open(Panel::Models, w, cx);
                                if chat.thread.settings.is_empty() {
                                    chat.query(Query::Options, w, cx);
                                }
                            }))
                    }),
            )
            .child(div().flex_1())
            .when(busy, |el| {
                el.child(
                    button("stop", "Остановить")
                        .child(
                            row()
                                .size(px(26. * scale))
                                .rounded(px(7.))
                                .justify_center()
                                .bg(rgb(0x673a3a))
                                .child(icon("square", 15. * scale, RED)),
                        )
                        .on_click(cx.listener(|chat, _, w, cx| {
                            if let Some(run) = chat.thread.tail.run_id.clone() {
                                chat.query(Query::Do(Action::Cancel(run)), w, cx);
                            }
                        })),
                )
            })
            .when(!busy, |el| {
                el.child(
                    button("send", "Отправить")
                        .child(
                            row()
                                .size(px(26. * scale))
                                .rounded(px(7.))
                                .justify_center()
                                .bg(rgb(if ready { PRIMARY } else { EDGE }))
                                .child(icon(
                                    "arrow-up",
                                    15. * scale,
                                    if ready { ON_PRIMARY } else { DIM },
                                )),
                        )
                        .on_click(cx.listener(|chat, _, w, cx| chat.send(w, cx))),
                )
            });
        let input = col()
            .w_full()
            .when_some(self.attachment.as_ref(), |d, file| {
                d.child(
                    row()
                        .pl(px(12.))
                        .child(small().flex_1().truncate().child(file.name.clone()))
                        .child(
                            button("discard-file", "Убрать файл")
                                .child(icon("x", 17., DIM))
                                .on_click(cx.listener(|chat, _, _, cx| {
                                    if !chat.pending {
                                        chat.attachment = None;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            .map(|body| {
                if self.demo {
                    body.child(
                        div()
                            .text_color(rgb(QUIET))
                            .px(px(14.))
                            .pt(px(12.))
                            .min_h(px(42.))
                            .child("Сообщение для Proteus"),
                    )
                } else if self.panel == Some(Panel::Request) {
                    body.child(div().h(px(42.)))
                } else {
                    body.child(self.field(w, cx))
                }
            })
            .child(controls);
        let bg: Hsla = rgb(BG).into();
        let field: Hsla = rgb(FIELD).into();
        col()
            .flex_none()
            .px(px(12.))
            .when(
                latest.is_some() || busy || self.pending || !self.thread.tail.requests.is_empty(),
                |el| {
                    el.child(
                        shared::dock(bg.blend(field.opacity(1. / 3.)), self.corners()).child(dock),
                    )
                },
            )
            .child(shared::writing_surface(field, self.corners()).child(input))
    }
}
impl EntityInputHandler for Chat {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let bytes = self.input().bytes(r);
        *actual = Some(self.input().utf16(bytes.clone()));
        Some(self.input().text[bytes].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.input().utf16(self.input().selection.clone()),
            reversed: false,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.input_mut().selection = self.input().bytes(r);
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.input().marked.clone().map(|r| self.input().utf16(r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.input_mut().marked.take().is_some() {
            self.changed(w, cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_mut().edit(r, s, false, None);
        self.changed(w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input_mut().edit(r, s, true, sel);
        self.changed(w, cx);
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(b)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
