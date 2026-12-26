use super::panels::InputQuestionView;
use super::*;
use crate::remote::validate_send_size;
use std::sync::Weak;

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputTarget {
    Chat,
    Request,
    Search,
}

impl Chat {
    fn input_target(&self) -> InputTarget {
        if self.panel == Some(Panel::Request) {
            InputTarget::Request
        } else if self.show_search {
            InputTarget::Search
        } else {
            InputTarget::Chat
        }
    }

    fn owns_editor(
        &self,
        visit: u64,
        target: InputTarget,
        question: Option<&InputQuestionView>,
    ) -> bool {
        self.visit == visit
            && target == self.input_target()
            && (target != InputTarget::Request
                || question
                    .and_then(|view| self.current_question(view))
                    .is_some_and(|q| q.is_other || q.options.is_empty()))
    }

    pub(super) fn input(&self) -> &Draft {
        match self.input_target() {
            InputTarget::Chat => &self.editor,
            InputTarget::Request => &self.request_draft,
            InputTarget::Search => &self.search,
        }
    }

    pub(super) fn input_mut(&mut self) -> &mut Draft {
        match self.input_target() {
            InputTarget::Chat => &mut self.editor,
            InputTarget::Request => &mut self.request_draft,
            InputTarget::Search => &mut self.search,
        }
    }

    fn active_field_scroll(&self) -> &ScrollHandle {
        &self.field_scroll[self.input_target() as usize]
    }

    fn can_send(&self) -> bool {
        self.ready
            && self.thread.tail.requests.is_empty()
            && !self.pending
            && !self.unconfirmed
            && !self.picking
            && (self.attachment.is_some() || !self.editor.text.trim().is_empty())
    }
    fn send(&mut self, visit: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.visit != visit {
            return;
        }
        if self.panel.is_some() {
            self.root.focus(w, cx);
            return;
        }
        if !self.can_send() {
            return;
        }
        if let Err(error) = validate_send_size(&self.editor.text, self.attachment.as_deref()) {
            self.notice = Some(error.label());
            cx.notify();
            return;
        }
        let action = Action::Send(self.editor.text.clone(), self.attachment.clone());
        self.query(Query::Do(action), w, cx);
    }
    fn discard_attachment(&mut self, visit: u64, rendered: &Weak<Upload>, cx: &mut Context<Self>) {
        if self.visit == visit
            && !self.pending
            && self
                .attachment
                .as_ref()
                .is_some_and(|file| std::ptr::eq(rendered.as_ptr(), Arc::as_ptr(file)))
        {
            self.attachment = None;
            cx.notify();
        }
    }

    pub(super) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.notify_text_input_changed(&self.focus);
        if self.panel == Some(Panel::Sessions) && self.show_search {
            self.sessions_scroll.set_offset(Point::default());
        }
        let input = self.input();
        // Follow typing at the tail without moving an in-place edit offscreen.
        if input.selection.end == input.text.len() {
            self.active_field_scroll().scroll_to_bottom();
        }
        cx.notify();
    }
    fn apply_ime_edit(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        composing: bool,
        selection: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.input_mut();
        let (revision, caret, marked) =
            (input.text_revision(), input.selection.clone(), input.marked.clone());
        input.edit(range, text, composing, selection);
        if revision == input.text_revision() && caret == input.selection && marked == input.marked {
            // The platform still receives its normal input notification.
            // An identical IME update need not redraw or follow the caret.
            w.notify_text_input_changed(&self.focus);
        } else {
            self.changed(w, cx);
        }
    }

    pub(super) fn field(&self, w: &Window, cx: &Context<Self>) -> AnyElement {
        self.render_field(w, cx, None)
    }

    pub(super) fn request_field(
        &self,
        w: &Window,
        cx: &Context<Self>,
        question: InputQuestionView,
    ) -> AnyElement {
        self.render_field(w, cx, Some(question))
    }

    fn render_field(
        &self,
        w: &Window,
        cx: &Context<Self>,
        question: Option<InputQuestionView>,
    ) -> AnyElement {
        let click_question = question.clone();
        let key_question = question;
        let focused = self.focus.is_focused(w);
        let target = self.input_target();
        let visit = self.visit;
        let input = self.input();
        let empty = input.text.is_empty();
        let label = match target {
            InputTarget::Chat => "Сообщение для Proteus",
            InputTarget::Request => "Свой ответ",
            InputTarget::Search if self.panel == Some(Panel::Sessions) => "Чат или проект",
            InputTarget::Search => "Модель или провайдер",
        };
        let styled = StyledText::new(if empty {
            label.to_owned()
        } else {
            input.text.clone()
        });
        let layout = styled.layout().clone();
        let hit = layout.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let cursor = input.selection.end;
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
            .id(("draft", target as usize))
            .track_focus(&self.focus)
            .aria_label(label)
            .px(px(9.))
            .pt(px(10.))
            .pb(px(4.))
            .min_h(px(42.))
            .when(empty, |d| {
                let alpha = if target == InputTarget::Chat { 0.65 } else { 1. };
                d.text_color(Hsla::from(rgb(QUIET)).opacity(alpha))
            })
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id(("draft-scroll", target as usize))
                            .track_scroll(self.active_field_scroll())
                            .overflow_y_scroll()
                            .max_h(px(if matches!(target, InputTarget::Search) { 24. } else { 90. }))
                            .child(editor),
                    )
                    .when(target == InputTarget::Chat, |frame| {
                        frame.child(fades::editor(self.active_field_scroll().clone()))
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                if !this.owns_editor(visit, target, click_question.as_ref()) {
                    return;
                }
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
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, w, cx| {
                if !this.owns_editor(visit, target, key_question.as_ref()) {
                    return;
                }
                let key = &event.keystroke;
                let unmodified = !key.modifiers.shift
                    && !key.modifiers.control
                    && !key.modifiers.alt
                    && !key.modifiers.platform
                    && !key.modifiers.function;
                match key.key.as_str() {
                    "backspace" => this.input_mut().backspace(),
                    "delete" if unmodified => this.input_mut().delete_forward(),
                    "left" | "right" if unmodified => {
                        this.input_mut().move_caret(key.key == "right");
                        w.notify_text_selection_changed(&this.focus);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    "enter" if this.show_search => {
                        // Search is single-line. Keep the filter and retire its
                        // composition before hiding the keyboard.
                        this.search.marked = None;
                        this.root.focus(w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    "enter" if !key.modifiers.shift && this.panel != Some(Panel::Request) => {
                        this.send(visit, w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    // A free-form answer has an explicit Next/Send button.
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
    pub(super) fn composer(
        &self,
        w: &Window,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Div {
        let visit = self.visit;
        let busy = self.thread.busy();
        let ready = self.can_send();
        let scale = self.widget_scale();
        let question = self.thread.tail.requests.first();
        let action = if let Some(question) = question {
            let caption = match question {
                wire::Prompt::Approval { .. } => "Подтвердите действие",
                wire::Prompt::Input { .. } if self.thread.input_answer_accepted() => {
                    "Ответ отправлен"
                }
                wire::Prompt::Input { .. } => "Ответьте на вопрос",
                wire::Prompt::Desktop { .. } => "Продолжите на ПК",
            };
            Some(
                action("request", caption)
                    .text_color(rgb(BLUE))
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Request, w, cx)))
                    .into_any_element(),
            )
        } else {
            None
        };
        let has_dock = self.dragging.is_some() || action.is_some() || self.has_widgets(Lane::Dock, turn);
        let dock = shared::activity_strip()
            .relative()
            .min_h(px(40.))
            .child(self.lane_bounds(Lane::Dock))
            // A new metric must not push the whole chat up a second line.
            // Allow the model title to shrink; only an explicit action below
            // the strip takes another row.
            .child(
                row().w_full().min_w_0().gap_1()
                    .children(self.badges(Lane::Dock, false, turn, cx))
                    .child(div().flex_1())
                    .children(self.badges(Lane::Dock, true, turn, cx)),
            )
            .when_some(action, |d, a| {
                d.child(row().w_full().justify_end().child(a))
            });
        let controls = row()
            .relative()
            .w_full()
            .min_w_0()
            .min_h(px(36.))
            .mx_0()
            .gap(px(2.))
            .child(self.lane_bounds(Lane::Controls))
            .child(
                button("attach", "Вложения и буфер обмена")
                    .min_w(px(30.))
                    .min_h(px(36.))
                    .child(icon("plus", 16. * scale, INK))
                    .when(!self.demo, |d| {
                        d.on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.visit == visit {
                                chat.open(Panel::Attach, w, cx);
                            }
                        }))
                    }),
            )
            .children(self.badges(Lane::Controls, false, turn, cx))
            .child(div().flex_1())
            .children(self.badges(Lane::Controls, true, turn, cx))
            .when_some(self.thread.tail.run_id.clone(), |el, run| {
                el.child(
                    button("stop", "Остановить")
                        .min_w(px(30.))
                        .min_h(px(36.))
                        .child(
                            row()
                                .size(px(24. * scale))
                                .rounded(self.corners() * 0.5)
                                .justify_center()
                                .bg(rgb(0x673a3a))
                                .child(icon("square", 15. * scale, RED)),
                        )
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            // The visible Stop belongs to this run, not a queued successor.
                            if chat.visit == visit && chat.thread.tail.run_id.as_ref() == Some(&run) {
                                chat.query(Query::Do(Action::Cancel(run.clone())), w, cx);
                            }
                        })),
                )
            })
            // A touch keyboard may offer only newline: keep submission next
            // to Stop instead of adding an extra row when the draft changes.
            .when(!busy || ready, |el| {
                el.child(
                    button("send", if busy { "В очередь" } else { "Отправить" })
                        .min_w(px(30.))
                        .min_h(px(36.))
                        .child(
                            row()
                                .size(px(24. * scale))
                                .rounded(self.corners() * 0.5)
                                .justify_center()
                                .bg(rgb(if ready { PRIMARY } else { EDGE }))
                                .child(icon(
                                    "arrow-up",
                                    15. * scale,
                                    if ready { ON_PRIMARY } else { DIM },
                                )),
                        )
                        .on_click(cx.listener(move |chat, _, w, cx| chat.send(visit, w, cx))),
                )
            });
        let input = shared::input_body()
            .gap_0()
            .py_1()
            .when_some(self.attachment.as_ref(), |d, file| {
                // The old button must not remove a replacement with the same
                // name, or keep the previous upload's bytes alive.
                let rendered = Arc::downgrade(file);
                d.child(
                    row()
                        .pl(px(12.))
                        .child(small().flex_1().truncate().child(file.name.clone()))
                        .child(
                            button("discard-file", "Убрать файл")
                                .child(icon("x", 17., DIM))
                                .on_click(cx.listener(move |chat, _, _, cx| {
                                    chat.discard_attachment(visit, &rendered, cx);
                                })),
                        ),
                )
            })
            .map(|body| {
                if self.demo {
                    body.child(
                        div()
                            .text_color(Hsla::from(rgb(QUIET)).opacity(0.65))
                            .px(px(9.))
                            .pt(px(10.))
                            .min_h(px(42.))
                            .child("Сообщение для Proteus"),
                    )
                } else if self.panel == Some(Panel::Request) || self.show_search {
                    body.child(
                        div()
                            .h(px(42.))
                            .px(px(9.))
                            .pt(px(10.))
                            .truncate()
                            .child(self.editor.text.clone()),
                    )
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
            .text_size(px(self.chat_size()))
            .line_height(px(self.chat_size() * 1.5))
            .when(self.submissions.has_retained(), |el| {
                el.child(col().id("unsent").max_h(px(96.)).overflow_y_scroll()
                    .children(self.submissions.drafts().map(|(id, caption)| {
                        let label: String = caption.chars().take(200).collect();
                        row().id(SharedString::from(id.to_string())).flex_none().min_h(px(36.)).gap_2()
                            .child(small().text_color(rgb(BLUE)).child("Черновик"))
                            .child(small().min_w_0().truncate().child(label))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.visit == visit && !chat.pending && !chat.picking {
                                    chat.submissions.restore(id, &mut chat.editor, &mut chat.attachment);
                                    chat.focus.focus(w, cx);
                                    chat.changed(w, cx);
                                }
                            }))
                    })))
            })
            .when(has_dock, |el| {
                el.child(shared::dock(shared::dock_color(bg, field), self.corners()).child(dock))
            })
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
        let input = self.input_mut();
        let selection = input.bytes(r);
        let changed = selection != input.selection;
        input.selection = selection;
        w.notify_text_selection_changed(&self.focus);
        if changed {
            cx.notify();
        }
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
        self.apply_ime_edit(r, s, false, None, w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        sel: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_ime_edit(r, s, true, sel, w, cx);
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
