use super::panels::InputQuestionView;
use super::*;
use crate::control_metrics as metrics;
use crate::remote::validate_send_size;
use std::sync::Weak;

fn take_paste_text(item: ClipboardItem) -> Option<String> {
    // Android's clipboard adapter already hands us a single owned String.
    // Move large exact-size text instead of allocating a second copy. Keep
    // GPUI's join/path fallback (and its tight result for oversized backing).
    if let [ClipboardEntry::String(entry)] = item.entries()
        && entry.text.len() >= 256
        && entry.text.capacity() == entry.text.len()
    {
        return item.into_entries().find_map(|entry| match entry {
            ClipboardEntry::String(text) => Some(text.into_text()),
            _ => None,
        });
    }
    item.text()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputTarget {
    Chat,
    Request,
    Search,
}

// One Android keyboard per render thread. Preserve the token across IME
// transactions but not a restored/replaced Draft, field or Activity. A
// selection-only event never needs a second copy of the document.
#[derive(PartialEq)]
struct Mirror {
    token: u64,
    activity: u64,
    visit: u64,
    epoch: u64,
    target: InputTarget,
    revision: u64,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
}

thread_local! {
    static MIRROR: std::cell::RefCell<Option<Mirror>> = const { std::cell::RefCell::new(None) };
}

impl Chat {
    fn mirror(&self) -> Mirror {
        let d = self.input();
        Mirror {
            token: d.ime_token.get(), activity: crate::host::activity_id(),
            visit: self.visit, epoch: self.editor_epoch, target: self.input_target(),
            revision: d.text_revision(), selection: d.selection.clone(),
            reversed: d.reversed, marked: d.marked.clone(),
        }
    }

    fn sync_editor(&self) {
        let mut state = self.mirror();
        MIRROR.with_borrow_mut(|last| {
            if last.as_ref() == Some(&state) { return; }
            state.token = last.as_ref().map_or(1, |m| m.token + 1);
            let picker = state.target == InputTarget::Search;
            if crate::host::sync_editor(state.token, self.input(), picker) {
                self.input().ime_token.set(state.token);
                *last = Some(state);
            }
        });
    }

    fn proxy_edit(&mut self, event: &str, w: &mut Window, cx: &mut Context<Self>) {
        let old = self.mirror();
        if !MIRROR.with_borrow(|last| last.as_ref() == Some(&old)) {
            return;
        }
        if let Some(packet) = event.strip_prefix("hardware:") {
            if old.target == InputTarget::Chat && old.token != 0 && composer_overlay(self.panel)
                && old.marked.is_none() && self.focus.is_focused(w)
                && let Some((token, key @ ("enter" | "ctrl-enter"))) = packet.split_once(':')
                && token.parse() == Ok(old.token)
            {
                if self.look.ctrl_enter == (key == "ctrl-enter") {
                    self.send(old.visit, w, cx);
                } else {
                    self.editor.edit(None, "\n", false, None);
                    self.changed(w, cx);
                }
            } else if old.target == InputTarget::Request && old.token != 0 && old.marked.is_none()
                && packet.split_once(':').is_some_and(|(token, _)| token.parse() == Ok(old.token)) {
                self.request_draft.edit(None, "\n", false, None);
                self.changed(w, cx);
            }
            return;
        }
        if let Some(packet) = event.strip_prefix("picker:") {
            if old.target == InputTarget::Search && old.token != 0
                && let Some((token, key)) = packet.split_once(':')
                && token.parse() == Ok(old.token)
            {
                if self.panel == Some(Panel::Sessions) && key == "enter" {
                    self.first_search_hit(w, cx);
                } else if self.panel == Some(Panel::Appearance) {
                    self.setting_keys(key, w, cx);
                } else {
                    self.model_keys(key, w, cx);
                }
            }
            return;
        }
        if !self.input_mut().apply_proxy_edit(old.token, event) {
            return;
        }
        let new = self.mirror();
        if new == old { return; }
        let edited = new.revision != old.revision;
        MIRROR.set(Some(new));
        if edited {
            self.changed(w, cx);
        } else {
            w.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }
}

// GPUI owns this string after layout. Convert directly from the draft's
// bytes instead of making a temporary owned String first.
pub(super) fn draft_display(text: &str, empty: &'static str) -> SharedString {
    if text.is_empty() {
        SharedString::new_static(empty)
    } else {
        SharedString::from(text)
    }
}

// Desktop Textarea: Medium input_px/input_py inside shared::input_body.
// Allow extra leading for Android's larger chat fonts rather than clipping them.
fn chat_field<T: Styled>(field: T, font: f32) -> T {
    let line = (font * 1.25).max(20.);
    field.px(px(10.)).py_2().line_height(px(line)).min_h(px(line + 16.))
}

const CHAT_HINT: &str = "Сообщение для Proteus";
// Match Desktop's 12 full lines when space permits. On a short display,
// reserve the header, dock and controls above the actual keyboard edge.
fn draft_height(font: f32, available: f32) -> f32 {
    let line = (font * 1.25).max(20.);
    line * (available / line).floor().clamp(1., 12.)
}

fn has_send_text(text: &str) -> bool {
    // A non-whitespace scalar at either edge is enough. Do not walk
    // a pasted prefix or suffix just to enable Send. Keep the existing
    // Unicode blankness check when neither edge settles it.
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    !first.is_whitespace()
        || chars.next_back().is_some_and(|last| !last.is_whitespace())
        || {
            let bytes = text.as_bytes();
            let rest = if bytes.len() >= 4096
                && bytes[0] == b' '
                && bytes.starts_with(&DRAFT_SPACES)
            {
                skip_verified_draft_spaces(&text[DRAFT_SPACES.len()..])
            } else {
                text
            };
            !rest.trim().is_empty()
        }
}

const DRAFT_SPACES: [u8; 256] = [b' '; 256];
#[inline(never)]
fn skip_verified_draft_spaces(text: &str) -> &str {
    let (blocks, _) = text.as_bytes().as_chunks::<256>();
    let skipped = blocks.iter().take_while(|block| *block == &DRAFT_SPACES).count() * DRAFT_SPACES.len();
    // Every skipped byte is ASCII space, so the offset is UTF-8 aligned.
    &text[skipped..]
}

// Android may drain input before painting the replacement handler. Never let
// a callback for the previous field edit or read the next field's draft.
struct PaintedInput {
    chat: Entity<Chat>,
    bounds: Bounds<Pixels>,
    epoch: u64,
    visit: u64,
    panel: Option<Panel>,
    target: InputTarget,
    question: Option<InputQuestionView>,
    commit_unmark: bool,
}

impl PaintedInput {
    fn with_editor<R>(
        &self,
        w: &mut Window,
        cx: &mut App,
        use_editor: impl FnOnce(&mut Chat, &mut Window, &mut Context<Chat>) -> R,
    ) -> Option<R> {
        self.chat.update(cx, |chat, cx| {
            if chat.editor_epoch == self.epoch
                && (chat.panel == self.panel || (self.target == InputTarget::Chat
                    && composer_overlay(self.panel) && composer_overlay(chat.panel)))
                && chat.child.is_none()
                && chat.owns_editor(self.visit, self.target, self.question.as_ref())
                && chat.focus.is_focused(w)
            {
                Some(use_editor(chat, w, cx))
            } else {
                None
            }
        })
    }
}

impl InputHandler for PaintedInput {
    fn selected_text_range(
        &mut self, ignore_disabled: bool, w: &mut Window, cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.with_editor(w, cx, |chat, w, cx| chat.selected_text_range(ignore_disabled, w, cx))
            .flatten()
    }

    fn marked_text_range(&mut self, w: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.with_editor(w, cx, |chat, w, cx| chat.marked_text_range(w, cx)).flatten()
    }

    fn text_for_range(
        &mut self, range: Range<usize>, actual: &mut Option<Range<usize>>,
        w: &mut Window, cx: &mut App,
    ) -> Option<String> {
        self.with_editor(w, cx, |chat, w, cx| chat.text_for_range(range, actual, w, cx))
            .flatten()
    }

    fn replace_text_in_range(
        &mut self, range: Option<Range<usize>>, text: &str, w: &mut Window, cx: &mut App,
    ) {
        // gpui-mobile drains kind 1 as replace(None) then unmark. The
        // transaction already owns both; a stale commit must not unmark
        // the new field. Explicit GPUI replacements keep their own path.
        self.commit_unmark = range.is_none() && text.starts_with("\u{1}");
        if self.commit_unmark {
            let _ = self.with_editor(w, cx, |chat, w, cx| chat.proxy_edit(&text[1..], w, cx));
        } else {
            let _ = self.with_editor(w, cx, |chat, w, cx| chat.replace_text_in_range(range, text, w, cx));
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self, range: Option<Range<usize>>, text: &str, selection: Option<Range<usize>>,
        w: &mut Window, cx: &mut App,
    ) {
        let _ = self.with_editor(w, cx, |chat, w, cx| {
            if range.is_none() && let Some(event) = text.strip_prefix('\u{1}') {
                chat.proxy_edit(event, w, cx);
            } else {
                chat.replace_and_mark_text_in_range(range, text, selection, w, cx)
            }
        });
    }

    fn unmark_text(&mut self, w: &mut Window, cx: &mut App) {
        if !std::mem::take(&mut self.commit_unmark) {
            let _ = self.with_editor(w, cx, |chat, w, cx| chat.unmark_text(w, cx));
        }
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, w: &mut Window, cx: &mut App) {
        let _ = self.with_editor(w, cx, |chat, w, cx| chat.set_selected_text_range(range, w, cx));
    }

    fn bounds_for_range(
        &mut self, range: Range<usize>, w: &mut Window, cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        self.with_editor(w, cx, |chat, w, cx| chat.bounds_for_range(range, self.bounds, w, cx))
            .flatten()
    }

    fn element_bounds(&mut self, w: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        self.with_editor(w, cx, |_, _, _| self.bounds)
    }

    fn character_index_for_point(
        &mut self, point: Point<Pixels>, w: &mut Window, cx: &mut App,
    ) -> Option<usize> {
        self.with_editor(w, cx, |chat, w, cx| chat.character_index_for_point(point, w, cx))
            .flatten()
    }

    fn accepts_text_input(&mut self, w: &mut Window, cx: &mut App) -> bool {
        self.with_editor(w, cx, |chat, w, cx| chat.accepts_text_input(w, cx))
            .unwrap_or(false)
    }

    fn prefers_ime_for_printable_keys(&mut self, w: &mut Window, cx: &mut App) -> bool {
        self.accepts_text_input(w, cx)
    }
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

    fn chat_draft_height(&self, w: &Window) -> f32 {
        let safe = safe_area(w);
        let bottom = self.input_inset;
        let mut room = f32::from(w.viewport_size().height - safe.top - bottom) - 200.;
        if !self.attachment.0.is_empty() { room -= 52.; }
        if self.submissions.has_retained() { room -= 100.; }
        if self.unconfirmed || !self.thread.tail.requests.is_empty() { room -= 48.; }
        draft_height(self.chat_size(), room)
    }

    pub(super) fn can_send(&self) -> bool {
        self.ready && !self.demo
            && !self.model_blocked()
            && self.thread.tail.requests.is_empty()
            && !self.pending
            && !self.unconfirmed
            && !self.picking
            && (!self.attachment.0.is_empty() || has_send_text(&self.editor.text))
    }
    pub(super) fn send(&mut self, visit: u64, w: &mut Window, cx: &mut Context<Self>) {
        if self.visit != visit {
            return;
        }
        if self.panel == Some(Panel::Attach) {
            self.dismiss(w, cx);
        } else if self.panel.is_some() {
            if composer_overlay(self.panel) {
                self.dismiss_popup(w, cx);
            } else {
                self.root.focus(w, cx);
            }
            return;
        }
        if !self.can_send() {
            return;
        }
        if let Err(error) = validate_send_size(&self.editor.text, &self.attachment) {
            self.show_action(error.label(), cx);
            return;
        }
        self.submit_editor(w, cx);
    }
    fn discard_attachment(&mut self, visit: u64, rendered: &Weak<Upload>, cx: &mut Context<Self>) {
        if self.visit == visit && !self.pending && !self.picking
            && let Some(index) = self.attachment.0.iter().position(|part| {
                std::ptr::eq(rendered.as_ptr(), Arc::as_ptr(&part.upload))
            })
        {
            self.attachment.0.remove(index);
            cx.notify();
        }
    }

    pub(super) fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Dismiss only for an actual composer edit. Selection, finishing an
        // IME composition without changing text, and picker search are not edits
        // to this draft. Keep the same keyboard token and marked text alive.
        if self.panel.is_some() && composer_overlay(self.panel) && !self.show_search
            && self.editor.text_revision() != self.popup_anchor.draft_revision
        {
            self.dismiss_popup(w, cx);
        }
        w.notify_text_input_changed(&self.focus);
        if self.panel == Some(Panel::Sessions) && self.show_search {
            self.sessions_scroll.set_offset(Point::default());
        } else if self.panel == Some(Panel::Appearance) && self.show_search {
            self.choice_cursor = None;
            self.settings_nav.menu = ScrollHandle::new();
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
        let key_question = question.clone();
        let focused = self.focus.is_focused(w);
        let target = self.input_target();
        let visit = self.visit;
        let input = self.input();
        let empty = input.text.is_empty();
        let label = match target {
            InputTarget::Chat => CHAT_HINT,
            InputTarget::Request => "Свой ответ",
            InputTarget::Search if self.panel == Some(Panel::Sessions) => "Поиск по сессиям",
            InputTarget::Search if self.panel == Some(Panel::Appearance) => crate::control_metrics::SEARCH,
            InputTarget::Search => "Model",
        };
        let mut styled = StyledText::new(draft_display(&input.text, label));
        if focused {
            self.sync_editor();
            if !input.selection.is_empty() {
                styled = styled.with_highlights([(input.selection.clone(), HighlightStyle {
                    background_color: Some(Hsla::from(rgb(theme().link)).opacity(0.42)),
                    ..Default::default()
                })]);
            }
        }
        let layout = styled.layout().clone();
        let hit = layout.clone();
        let focus = self.focus.clone();
        let entity = cx.entity();
        let editor_epoch = self.editor_epoch;
        let panel = self.panel;
        let search = target == InputTarget::Search;
        let revision = input.text_revision();
        let cursor = input.head();
        let editor = div()
            .relative()
            .w_full()
            .when(target != InputTarget::Chat, |d| d.min_h(px(if search { 20. } else { 24. })))
            .child(styled)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        if focused {
                            w.handle_input(&focus, PaintedInput {
                                chat: entity,
                                bounds,
                                epoch: editor_epoch,
                                visit,
                                panel,
                                target,
                                question,
                                commit_unmark: false,
                            }, cx);
                            if let Some(position) = layout.position_for_index(cursor) {
                                w.paint_quad(fill(
                                    Bounds::new(position, size(px(1.6), layout.line_height())),
                                    rgb(theme().link),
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
            .map(|d| match target {
                InputTarget::Chat => chat_field(d, self.chat_size()),
                InputTarget::Search => {
                    let height = if self.panel == Some(Panel::Sessions) {
                        metrics::COMPACT_ROW_HEIGHT
                    } else {
                        crate::control_metrics::FACE_HEIGHT
                    };
                    d.h(px(height)).px_2().py(px((height - 20.) * 0.5)).line_height(px(20.))
                }
                InputTarget::Request => d.px_2().py_2().min_h(px(metrics::SETTING_HEIGHT)),
            })
            .when(empty, |d| {
                let alpha = if target == InputTarget::Chat { 0.65 } else { 1. };
                d.text_color(Hsla::from(rgb(theme().quiet)).opacity(alpha))
            })
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .id(("draft-scroll", target as usize))
                            .track_scroll(self.active_field_scroll())
                            .overflow_y_scroll()
                            .max_h(px(match target {
                                InputTarget::Chat => self.chat_draft_height(w),
                                InputTarget::Search => 20.,
                                InputTarget::Request => 90.,
                            }))
                            .child(editor),
                    )
                    .when(target == InputTarget::Chat, |frame| {
                        frame.child(fades::editor(self.active_field_scroll().clone()))
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, w, cx| {
                // Hit coordinates belong to the text and editor that were painted.
                if this.editor_epoch != editor_epoch || this.child.is_some() || this.panel != panel
                    || !this.owns_editor(visit, target, click_question.as_ref())
                    || this.input().text_revision() != revision
                {
                    return;
                }
                let index = hit
                    .index_for_position(event.position())
                    .unwrap_or_else(|i| i);
                let caret = this
                    .input()
                    .text
                    .floor_char_boundary(index.min(this.input().text.len()));
                let text = &this.input().text;
                let selection = match event.click_count() {
                    2 if !text.is_empty() => crate::draft::words(text, caret, caret),
                    3.. => {
                        let start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
                        let end = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
                        start..end
                    }
                    _ => caret..caret,
                };
                if this.panel == Some(Panel::Attach) {
                    this.resume_draft(w, cx);
                }
                this.input_mut().selection = selection;
                this.input_mut().reversed = false;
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
                if this.editor_epoch != editor_epoch || this.child.is_some() || !this.focus.is_focused(w)
                    || !this.owns_editor(visit, target, key_question.as_ref())
                {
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
                    "left" | "right" if !key.modifiers.control && !key.modifiers.alt
                        && !key.modifiers.platform && !key.modifiers.function => {
                        if key.modifiers.shift {
                            this.input_mut().extend_selection(key.key == "right");
                        } else {
                            this.input_mut().move_caret(key.key == "right");
                        }
                        w.notify_text_selection_changed(&this.focus);
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    "enter" if this.show_search => {
                        if this.panel == Some(Panel::Sessions) {
                            this.first_search_hit(w, cx);
                        } else if this.panel == Some(Panel::Appearance) {
                            this.setting_keys("enter", w, cx);
                        } else {
                            this.model_keys("enter", w, cx);
                        }
                        cx.stop_propagation();
                        return;
                    }
                    "enter" if !key.modifiers.shift && !key.modifiers.alt && !key.modifiers.platform
                        && key.modifiers.control == this.look.ctrl_enter && target == InputTarget::Chat => {
                        this.send(visit, w, cx);
                        cx.stop_propagation();
                        return;
                    }
                    // A free-form answer has an explicit Next/Send button.
                    "enter" => this.input_mut().edit(None, "\n", false, None),
                    "v" if key.modifiers.control && !key.modifiers.alt && !key.modifiers.shift => {
                        let Some(text) = cx.read_from_clipboard().and_then(take_paste_text)
                            .filter(|text| !text.is_empty()) else { return; };
                        this.input_mut().paste(text);
                    }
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

    // Do not depend on the Model placement: it may be hidden, pinned or in
    // the header. This action has its own dock anchor and never starts a drag.
    fn blocked_model_action(&self, cx: &Context<Self>) -> Stateful<Div> {
        let visit = self.visit;
        let has_models = self.thread.settings.iter().any(|s| s.id == "model" && !s.options.is_empty());
        let label = if has_models {
            "Модель скрыта. Выберите другую"
        } else {
            "Нет доступных моделей. Открыть провайдеры"
        };
        let anchor = Rc::new(Cell::new(Bounds::default()));
        let measured = anchor.clone();
        let popup = self.popup_anchor.clone();
        let face = self.line_face().relative().px_1().gap_1()
            .child(canvas(move |b, w, _| {
                measured.set(b);
                popup.measure(None, b, w);
            }, |_, _, _, _| {}).absolute().inset_0())
            .child(icon("circle-alert", 14., theme().warning))
            .child(small().min_w_0().text_color(rgb(theme().ink)).child(label))
            .child(icon("chevron-right", metrics::CARET, theme().quiet));
        self.line("blocked-model", label, face).max_w_full()
            .on_mouse_down(MouseButton::Left, widgets::preserve_editor)
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.visit != visit || !chat.model_blocked() || chat.panel.is_some()
                    || chat.child.is_some() || chat.dragging.is_some() || chat.selected.is_some()
                {
                    return;
                }
                if has_models {
                    chat.open_widget(Widget::Model, anchor.get(), None, w, cx);
                } else {
                    use crate::appearance::settings_nav::{Page, Tab};
                    chat.open(Panel::Appearance, w, cx);
                    chat.settings_page(Page::Tab(Tab::Providers), cx);
                    chat.load_providers(w, cx);
                }
            }))
    }

    fn resume_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(w, cx);
        self.tray.resume(Instant::now());
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn composer(
        &self,
        w: &Window,
        badges: &widgets::Badges,
        cx: &Context<Self>,
    ) -> Div {
        let visit = self.visit;
        let busy = self.thread.busy();
        let ready = self.can_send();
        let bar = self.bar_metrics();
        let safe = safe_area(w);
        let bottom = self.input_inset;
        let room = w.viewport_size().height - safe.top - bottom;
        let width = w.viewport_size().width - safe.left - safe.right;
        let short = room < px(230.);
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
                self.line("request", caption, self.line_face().px_3()
                    .text_color(rgb(theme().link)).child(caption))
                    .min_h(px(42.)).max_w_full()
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Request, w, cx)))
                    .into_any_element(),
            )
        } else {
            None
        };
        let dock_start = self.badge_strip(Lane::Dock, false, badges, cx);
        let dock_end = self.badge_strip(Lane::Dock, true, badges, cx);
        let blocked = self.model_blocked();
        let has_dock = blocked || self.dragging.is_some() || action.is_some()
            || dock_start.is_some() || dock_end.is_some();
        let flat = short && !blocked && action.is_none();
        let dock = shared::activity_strip()
            .px(px(badges.dock.pad_x)).py(px(badges.dock.pad_y))
            .when(flat, |d| d.flex_nowrap().gap_0().p_0())
            .relative()
            .children(dock_start)
            .children(dock_end.map(|d| d.ml_auto()))
            .when(blocked || action.is_some(), |d| {
                d.child(row().w_full().min_w_0().gap_1().flex_wrap()
                    .when(blocked, |r| r.child(self.blocked_model_action(cx)))
                    .when_some(action, |r, a| r.child(row().min_w_0().max_w_full().ml_auto().child(a))))
            });

        // Extend the outer hit edges *away* from the neighbouring badge.
        // In particular, the first pixels of the model must never send a draft.
        let pitch = px(bar.action_pitch);
        let extra = px(bar.hit_width - bar.action_pitch);
        let slot = || shared::action_slot().size(pitch);
        let hit = |id: &'static str, label: &'static str| {
            row().id(id).role(Role::Button).aria_label(label)
                .group("composer-action").flex_none().justify_center()
                .w(px(bar.hit_width)).h(px(bar.hit_height))
                .on_mouse_down(MouseButton::Left, widgets::preserve_editor)
        };
        let face = |glyph: &'static str, ink: u32, pressed: Option<u32>| {
            shared::square_action(row()).id("face").justify_center()
                .rounded(self.control_radius())
                .when_some(pressed, |d, color| {
                    d.group_active("composer-action", move |s| s.bg(rgb(color)))
                })
                .child(icon(glyph, metrics::ACTION_ICON, ink))
        };
        let t = theme();
        let attach = slot().child(
            hit("attach", if self.picking { "Загружаю вложения" } else { "Вложения" })
                .ml(-extra).pl(extra)
                .child(face(if self.picking { "loader-circle" } else { "plus" }, t.ink,
                    (!self.picking).then_some(t.attach_pressed)))
                .when(!self.picking, |d| {
                    d.on_mouse_down(MouseButton::Left, widgets::preserve_editor)
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.visit != visit || chat.picking { return; }
                            if chat.panel == Some(Panel::Attach) {
                                if chat.tray.replaces_keyboard() { chat.resume_draft(w, cx); }
                                else { chat.dismiss(w, cx); }
                            } else if chat.panel.is_none() {
                                let safe = safe_area(w);
                                chat.tray.open(gpui_mobile::keyboard_height() / w.scale_factor(),
                                    safe.bottom.into(), (w.viewport_size().height - safe.top).into());
                                chat.open(Panel::Attach, w, cx);
                            }
                        }))
                }),
        );
        // One right-hand slot. Touch keyboards can still queue via the + sheet.
        let actions = row().flex_none()
            .when_some(self.thread.tail.run_id.clone(), |el, run| {
                let stop = hit("stop", "Остановить")
                    .child(face("square", t.stop_ink, Some(t.stop_pressed)).bg(rgb(t.stop)))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        // The visible Stop belongs to this run, not a queued successor.
                        if chat.visit == visit && chat.thread.tail.run_id.as_ref() == Some(&run) {
                            chat.query(Query::Do(Action::Cancel(run.clone())), w, cx);
                        }
                    }));
                el.child(slot().child(stop.mr(-extra).pr(extra)))
            })
            .when(!busy, |el| {
                let (fill, ink) = if ready {
                    (t.send, t.send_ink)
                } else {
                    (t.send_disabled, t.send_disabled_ink)
                };
                el.child(slot().child(
                    hit("send", "Отправить")
                        .mr(-extra).pr(extra)
                        .child(face("arrow-up", ink, ready.then_some(t.send_pressed)).bg(rgb(fill)))
                        .on_click(cx.listener(move |chat, _, w, cx| chat.send(visit, w, cx))),
                ))
            });
        let start = self.badge_strip(Lane::Controls, false, badges, cx);
        let end = self.badge_strip(Lane::Controls, true, badges, cx);
        // Landscape at 200% (or above a tall IME) can leave less than
        // 100px below the header. Keep the same two actions, handlers and
        // hit areas; reclaim the second editor row when it is unoccupied.
        let inline = short && width >= px(212.) && start.is_none() && end.is_none();
        let input = shared::input_body()
            .when(inline, |d| d.py(px(2.)))
            .when(self.submissions.has_retained(), |el| {
                el.child(col().id("unsent").max_h(px(96.)).overflow_y_scroll().gap_1()
                    .children(self.submissions.drafts().map(|(id, caption)| {
                        let label = SharedString::from(caption);
                        shared::retained_draft(rgb(t.surface).into(), self.control_radius())
                            .id(SharedString::from(id.to_string())).flex_none().min_h(px(bar.hit_height))
                            .child(div().flex_none().text_color(rgb(t.quiet)).child("Черновик"))
                            .child(div().flex_1().min_w_0().child(faded(label)))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.visit == visit && !chat.pending && !chat.picking {
                                    chat.submissions.restore(id, &mut chat.editor, &mut chat.attachment);
                                    chat.focus.focus(w, cx);
                                    chat.changed(w, cx);
                                }
                            }))
                    })))
            })
            .when(!self.attachment.0.is_empty(), |d| {
                d.child(row().id("attachments").min_w_0().gap_1().px_1().overflow_x_scroll()
                    .children(self.attachment.0.iter().enumerate().map(|(i, part)| {
                        // Weak identity also distinguishes two picks of the same photo.
                        let rendered = Arc::downgrade(&part.upload);
                        let name = part.upload.name.clone();
                        let image = part.image;
                        row().flex_none().gap_1().rounded(self.control_radius()).bg(rgb(t.surface))
                            .map(|row| if let Some(preview) = &part.preview {
                                row.child(img(preview.clone()).size(px(42.)).object_fit(ObjectFit::Contain)
                                    .rounded(self.control_radius()).aria_label(name))
                            } else {
                                row.pl_2().child(icon("file", metrics::ACTION_ICON, t.quiet))
                                    .child(small().max_w(px(140.)).min_w_0().child(faded(name)))
                            })
                            .child(self.icon_target(("discard-file", i),
                                if image { "Убрать изображение" } else { "Убрать файл" }, "x", t.dim)
                                .min_h(px(bar.hit_height)).min_w(px(bar.hit_width))
                                .on_click(cx.listener(move |chat, _, _, cx| {
                                    chat.discard_attachment(visit, &rendered, cx);
                                })))
                    })))
            })
            .map(|body| {
                let editor = if self.panel == Some(Panel::Request) || self.show_search {
                    // Another field owns the keyboard. Keep the same line breaks,
                    // placeholder and scroll offset behind it, but no input handler.
                    let text = self.editor.text.as_str();
                    chat_field(div(), self.chat_size())
                        .when(text.is_empty(), |d| {
                            d.text_color(Hsla::from(rgb(theme().quiet)).opacity(0.65))
                        })
                        .child(div().id("passive-draft")
                            .track_scroll(&self.field_scroll[InputTarget::Chat as usize])
                            .overflow_y_scroll().max_h(px(self.chat_draft_height(w)))
                            .child(StyledText::new(draft_display(text, CHAT_HINT))))
                        .into_any_element()
                } else {
                    self.field(w, cx)
                };
                if inline {
                    body.child(row().w_full().min_w_0()
                        .child(attach)
                        .child(col().flex_1().min_w_0().child(editor))
                        .child(actions))
                } else {
                    let controls = shared::input_controls(
                        Some(attach), start.map(IntoElement::into_any_element),
                        end.map(IntoElement::into_any_element), actions,
                    );
                    body.child(editor).child(controls)
                }
            });
        let bg: Hsla = rgb(theme().bg).into();
        let field: Hsla = rgb(theme().field).into();
        let column = col()
            .w_full()
            .min_w_0()
            .text_size(px(self.chat_size()))
            .line_height(px(self.chat_size() * 1.5))
            .when(has_dock, |el| {
                el.child(shared::dock(shared::dock_color(bg, field), self.corners())
                    .when(flat, |d| d.mx_0().rounded_t(self.control_radius()))
                    .child(dock))
            })
            .child(shared::writing_surface(field, self.corners()).child(input));
        let frame = shared::composer_frame(w).flex_none();
        if short {
            // Attachments, recoverable drafts, approvals and user-placed
            // widgets cannot be discarded to fit. Keep them in a scrollable
            // stack, initially revealing Send/Stop and the active field.
            let limit = (room - px(shared::BAR_HEIGHT)).max(px(0.));
            let old = self.input_stack.bounds();
            if old.is_empty() || old.size.height > limit || old.size.width > width {
                self.input_stack.scroll_to_bottom();
            }
            frame.pb_0().child(col().id("short-input").w_full().min_h_0().max_h(limit)
                .overflow_y_scroll().track_scroll(&self.input_stack).child(column.flex_none()))
        } else {
            frame.child(column)
        }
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
        let (text, range) = self.input().text_for_utf16(r);
        *actual = Some(range);
        Some(text.to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.input().utf16(self.input().selection.clone()),
            reversed: self.input().reversed,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let input = self.input_mut();
        let old = (input.selection.clone(), input.reversed);
        input.select_utf16(r.start, r.end);
        let changed = old != (input.selection.clone(), input.reversed);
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

#[cfg(test)]
mod draft_display_tests {
    use super::*;

    #[test]
    fn visible_lines_scale_with_font_and_keyboard_room() {
        assert_eq!(draft_height(16., 500.), 240.);
        assert_eq!(draft_height(20., 500.), 300.);
        assert_eq!(draft_height(16., 119.), 100.);
        assert_eq!(draft_height(16., -10.), 20.);
    }

    #[test]
    fn send_text_matches_unicode_blankness_at_either_edge() {
        for text in [
            String::new(),
            "\u{2003}\u{85}\t\r\n".repeat(1400),
            format!("{}\u{00a0}", " ".repeat(4100)),
            format!("{}visible", "\u{2003}".repeat(1400)),
            format!("Ж{}", " ".repeat(4100)),
            format!("{}🪶{}", " ".repeat(4100), "\u{2003}".repeat(4)),
            "\0".to_owned(),
        ] {
            assert_eq!(has_send_text(&text), !text.trim().is_empty());
        }
    }

    #[test]
    fn active_and_passive_drafts_keep_exact_text() {
        for raw in ["", "  ", "явь 🐦‍🔥\\n", "中文🏁\r\n", "x\0z"] {
            let text = draft_display(raw, "Сообщение для Proteus");
            assert_eq!(
                text.as_str(),
                if raw.is_empty() { "Сообщение для Proteus" } else { raw }
            );
            assert_eq!(draft_display(raw, "").as_str(), raw);
        }
        let mut draft = Draft::default();
        draft.paste("旧".repeat(24_000));
        let old = draft_display(&draft.text, "");
        draft.selection = 0..draft.text.len();
        draft.paste("новый 🪶".into());
        assert_eq!(old.as_str(), "旧".repeat(24_000));
        assert_eq!(draft_display(&draft.text, "").as_str(), "новый 🪶");
        assert_eq!(draft.selection, draft.text.len()..draft.text.len());
    }

}
