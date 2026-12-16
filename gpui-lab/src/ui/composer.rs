use super::*;
impl Chat {
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.text.trim().is_empty() {
            return;
        }
        let busy = self.session.busy();
        self.session.submit(&self.editor.text);
        self.editor = Draft::default();
        window.notify_text_input_changed(&self.focus);
        self.dismiss(window, cx);
        self.list.scroll_to_bottom();
        if !busy {
            self.generating = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(210))
                        .await;
                    if !this
                        .update(cx, |chat, cx| {
                            let following =
                                chat.list.offset().y + chat.list.max_offset().y < px(24.);
                            chat.session.tick();
                            if following {
                                chat.list.scroll_to_bottom();
                            }
                            cx.notify();
                            chat.session.busy()
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            }));
        }
    }
    fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.notify_text_input_changed(&self.focus);
        self.field_scroll.scroll_to_bottom();
        cx.notify();
    }
    fn field(&self, w: &Window, cx: &Context<Self>) -> AnyElement {
        let focused = self.focus.is_focused(w);
        let empty = self.editor.text.is_empty();
        let styled = StyledText::new(if empty {
            "Сообщение для Proteus".to_string()
        } else {
            self.editor.text.clone()
        });
        let layout = styled.layout().clone();
        let hit = layout.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let cursor = self.editor.selection.end;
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
            .when(empty, |d| d.text_color(rgb(DIM)))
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
                    .editor
                    .text
                    .floor_char_boundary(index.min(this.editor.text.len()));
                this.editor.selection = caret..caret;
                this.editor.marked = None;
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
                    "backspace" => this.editor.backspace(),
                    "enter" if !key.modifiers.shift => {
                        this.send(w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    "enter" => this.editor.edit(None, "\n", false, None),
                    _ if let Some(s) = &key.key_char
                        && !key.modifiers.control =>
                    {
                        this.editor.edit(None, s, false, None)
                    }
                    _ => return,
                }
                this.changed(w, cx);
                cx.stop_propagation();
            }))
            .into_any_element()
    }
    pub(super) fn composer(&self, w: &Window, cx: &Context<Self>) -> Div {
        let busy = self.session.busy();
        let ready = !self.editor.text.trim().is_empty();
        let choice = self.session.choice;
        let pending = busy
            && self
                .session
                .turns
                .last()
                .is_some_and(|t| t.choice != choice);
        let label = if pending {
            format!("→ {}", choice.label())
        } else {
            choice.label()
        };
        let scale = self.scale;
        let mut composer = col().flex_none().px(px(12.));
        if !self.session.queue.is_empty() || !self.session.drafts.is_empty() {
            composer = composer.child(
                col()
                    .id("queue")
                    .max_h(px(84.))
                    .overflow_y_scroll()
                    .children(
                        self.session
                            .drafts
                            .iter()
                            .enumerate()
                            .map(|(i, s)| (false, i, s))
                            .chain(
                                self.session
                                    .queue
                                    .iter()
                                    .enumerate()
                                    .map(|(i, s)| (true, i, s)),
                            )
                            .map(|(queued, i, text)| {
                                row()
                                    .id((if queued { "queued" } else { "drafted" }, i))
                                    .gap(px(7.))
                                    .h(px(42.))
                                    .flex_none()
                                    .px(px(8.))
                                    .child(small().text_color(rgb(BLUE)).child(if queued {
                                        "В очереди"
                                    } else {
                                        "Черновик"
                                    }))
                                    .child(small().flex_1().truncate().child(text.clone()))
                                    .child(icon("M20 17v-4a3 3 0 0 0-3-3H4m5 5-5-5 5-5", 15., DIM))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if !this.editor.text.is_empty() {
                                            return;
                                        }
                                        let session = &mut this.session;
                                        let text = if queued {
                                            session.queue.remove(i)
                                        } else {
                                            (i < session.drafts.len())
                                                .then(|| session.drafts.remove(i))
                                        };
                                        if let Some(text) = text {
                                            this.editor.edit(None, &text, false, None);
                                            this.changed(w, cx);
                                        }
                                    }))
                            }),
                    ),
            );
        }
        let model = row()
            .id("model")
            .aria_label("Модель и рассуждение")
            .mx(px(11.))
            .px(px(12.))
            .rounded_t(px(self.corners))
            .gap(px(6.))
            .bg(rgb(SURFACE))
            .text_size(px(14. * scale))
            .h(px((46. * scale).max(44.)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(pending, |d| d.text_color(rgb(BLUE)))
                    .child(label),
            )
            .child(icon(DOWN, 15. * scale, DIM))
            .child(div().flex_1())
            .when(self.show_tps, |el| {
                el.child(div().flex_none().child("25 TPS"))
            })
            .on_click(cx.listener(|this, _, w, cx| this.open(Panel::Models, w, cx)));
        let controls = row()
            .px(px(5.))
            .pb(px(3.))
            .gap(px(4.))
            .child(
                button("paste", "Вставить")
                    .child(icon(
                        "M8 5H5v16h14V5h-3M8 3h8v4H8zM9 10v7m-3.5-3.5h7",
                        19. * scale,
                        INK,
                    ))
                    .on_click(cx.listener(|this, _, w, cx| {
                        if let Some(s) = cx.read_from_clipboard().and_then(|item| item.text()) {
                            this.editor.edit(None, &s, false, None);
                            this.changed(w, cx);
                        }
                    })),
            )
            .when(busy, |el| {
                el.child(small().child(if ready {
                    "В очередь"
                } else {
                    "Демо-ответ…"
                }))
            })
            .child(div().flex_1())
            .when(busy, |el| {
                el.child(
                    button("stop", "Остановить")
                        .child(div().size(px(16. * scale)).bg(rgb(INK)).rounded(px(3.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.generating = None;
                            this.session.stop();
                            cx.notify();
                        })),
                )
            })
            .child(
                button(
                    "send",
                    if busy {
                        "В очередь"
                    } else {
                        "Отправить"
                    },
                )
                .child(
                    row()
                        .justify_center()
                        .size(px(30. * scale))
                        .bg(rgb(if ready { BLUE } else { 0x47474a }))
                        .rounded(px(self.corners.min(9.)))
                        .child(icon(
                            if busy {
                                "M3 4l18 8-18 8 3-8-3-8M6 12h15"
                            } else {
                                "M12 20V4m-7 7 7-7 7 7"
                            },
                            19. * scale,
                            if ready { BG } else { DIM },
                        )),
                )
                .on_click(cx.listener(|this, _, w, cx| this.send(w, cx))),
            );
        composer.child(model).child(
            col()
                .rounded(px(self.corners))
                .bg(rgb(FIELD))
                .child(self.field(w, cx))
                .child(controls),
        )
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
        let bytes = self.editor.bytes(r);
        *actual = Some(self.editor.utf16(bytes.clone()));
        Some(self.editor.text[bytes].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.editor.utf16(self.editor.selection.clone()),
            reversed: false,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        self.editor.selection = self.editor.bytes(r);
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor.marked.clone().map(|r| self.editor.utf16(r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.editor.marked.take().is_some() {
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
        self.editor.edit(r, s, false, None);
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
        self.editor.edit(r, s, true, sel);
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
