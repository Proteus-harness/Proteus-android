//! One foreground panel, one text input at a time. Never use a display
//! title as a session, folder, setting, or request key.
use super::*;
use crate::control_metrics as metrics;
use std::collections::HashSet;

#[path = "rail.rs"]
mod rail;

#[path = "session_list.rs"]
mod session_list;

// Keep authorization and irreversible device actions easy to hit even in compact mode.
const CONFIRM_TARGET: f32 = 44.;

// Leave at least one caption above a tall landscape keyboard. A short
// sheet may use the picker's height instead of the normal 40px panel bar.
fn header_height(look: &Appearance, height: Pixels) -> Pixels {
    let room = height - sheet_gap(look) - px(8. + metrics::CAPTION_LINE);
    room.min(px(40.)).max(px(look.rows().picker))
}

fn sheet_gap(look: &Appearance) -> Pixels {
    px(if look.large_rows { 8. } else { 4. })
}

#[derive(Clone)]
pub(super) struct InputQuestionView {
    visit: u64,
    revision: u64,
    request: Arc<str>,
    field: Arc<str>,
    index: usize,
    count: usize,
}


fn has_live_choice(options: &[wire::Choice], index: usize, label: &str) -> bool {
    // Normal taps hit the original row. Keep the same exact label check,
    // including its fallback if the catalog no longer agrees with that index.
    let matches = |choice: &wire::Choice| choice.label == label;
    options.get(index).is_some_and(matches) || options.iter().any(matches)
}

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

impl Chat {
    pub(super) fn new_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.open(Panel::New, w, cx);
        if self.folders_supported {
            self.browse_folder(None, w, cx);
        }
    }
    fn select_from_sessions(
        &mut self,
        id: &str,
        index: usize,
        visit: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.visit == visit
            && self.panel == Some(Panel::Sessions)
            && self.dragging.is_none()
            && (self.sessions.get(index).is_some_and(|s| s.id.as_str() == id)
                || self.sessions.iter().any(|s| s.id.as_str() == id))
        {
            if self.demo {
                self.dismiss(w, cx);
            } else {
                self.select(id.to_owned(), w, cx);
            }
        }
    }

    fn folders(&self, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(metrics::COMPACT_ROW_GAP));
        if self.picking {
            return content
                .child(small().child("Новый чат будет доступен после обработки вложения"));
        }
        if !self.folders_supported {
            return content.child(self.primary("start", "Создать чат").on_click(
                cx.listener(|chat, _, w, cx| chat.query(Query::Do(Action::New(None)), w, cx)),
            ));
        }
        let Some(page) = &self.folders else {
            if self.loading || self.pending || self.queued_folder {
                return content;
            }
            let revision = self.folder_revision;
            let parent = self.folder_parent;
            return content
                .child(
                    self.action(
                        "reload-folders",
                        if parent.is_some() { "Повторить" } else { "Открыть папки" },
                    )
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.recover_folder_navigation(revision, parent, w, cx)
                    })),
                )
                .when(parent.is_some(), |d| {
                    d.child(self.action("folders-root", "К списку проектов").on_click(cx.listener(
                        move |chat, _, w, cx| {
                            chat.recover_folder_navigation(revision, None, w, cx)
                        },
                    )))
                });
        };
        let revision = self.folder_revision;
        if let Some(here) = &page.current {
            let id = here.id;
            content = content
                .child(
                    self.line("root", "Проекты", self.line_face().w_full()
                        .child(icon("chevron-left", metrics::ACTION_ICON, theme().ink))
                        .child("Проекты"))
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            chat.browse_rendered_folder(revision, None, w, cx)
                        })),
                )
                .child(div().pl_2().child(here.name.clone()))
                .child(self.primary("start", "Создать чат здесь").on_click(cx.listener(
                    move |chat, _, w, cx| chat.create_in_folder(id, revision, w, cx),
                )));
        }
        for (i, f) in page.folders.iter().enumerate() {
            let id = f.id;
            let name = SharedString::from(f.name.as_str());
            content = content.child(
                self.line(("folder", i), name.clone(), self.line_face().w_full()
                    .child(icon("folder", metrics::ACTION_ICON, theme().quiet))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(div().min_w_0().child(faded(name)))
                            .when_some(f.subtitle.as_deref(), |d, s| {
                                d.child(small().min_w_0().child(faded(SharedString::from(s))))
                            }),
                    )
                    .child(icon("chevron-right", metrics::CARET, theme().dim)))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.browse_rendered_folder(revision, Some(id), w, cx)
                    })),
            );
        }
        if page.truncated {
            content = content.child(small().child("Часть папок доступна только на ПК"));
        }
        if page.current.is_none() && page.folders.is_empty() {
            content = content.child(small().child("Сначала откройте папку в Desktop"));
        }
        content
    }
    pub(super) fn current_question(&self, view: &InputQuestionView) -> Option<&wire::Question> {
        // A previously painted action cannot own an updated form, even
        // if the host kept its request ID and all field IDs unchanged.
        if self.visit != view.visit
            || self.panel != Some(Panel::Request)
            || self.thread.pending_input_revision(view.request.as_ref()) != Some(view.revision)
        {
            return None;
        }
        let wire::Prompt::Input { questions, .. } = self.thread.tail.requests.first()? else {
            return None;
        };
        if questions.len() != view.count
            || self.question.min(questions.len().saturating_sub(1)) != view.index
        {
            return None;
        }
        questions
            .get(view.index)
            .filter(|q| q.id == view.field.as_ref())
    }

    // Forms keep their own revision/IME/draft lifecycle. Browsing the
    // independent approvals before them must never reorder the host snapshot.
    fn approval_index(&self) -> (usize, usize) {
        let list = &self.thread.tail.requests;
        let count = list.iter().take_while(|p| !matches!(p, wire::Prompt::Input { .. })).count();
        let index = self.pending_choice.as_deref().and_then(|id| list[..count].iter()
            .position(|p| crate::session::prompt_id(p) == id)).unwrap_or(0);
        (index, count)
    }

    fn request(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut content = col().gap(sheet_gap(&self.look));
        if self.thread.input_answer_accepted() {
            return content.child(small().child("Ответ принят. Жду обновления чата…"));
        }
        let (index, count) = self.approval_index();
        let visit = self.visit;
        if count > 1 {
            let jump = |to, title: &'static str| {
                let id = crate::session::prompt_id(&self.thread.tail.requests[to]).to_owned();
                self.action(title, title).on_click(cx.listener(move |chat, _, _, cx| {
                    if visit == chat.visit && !chat.pending && chat.panel == Some(Panel::Request) {
                        chat.pending_choice = Some(id.clone());
                        cx.notify();
                    }
                }))
            };
            content = content.child(row().w_full().justify_between().flex_wrap()
                .when(index > 0, |d| d.child(jump(index - 1, "Назад")))
                .child(small().child(format!("{} / {count}", index + 1)))
                .when(index + 1 < count, |d| d.child(jump(index + 1, "Далее"))));
        }
        match self.thread.tail.requests.get(index) {
            Some(wire::Prompt::Desktop { title, .. }) => content
                .child(title.clone())
                .child(small().child("Этот запрос можно завершить только на компьютере.")),
            Some(wire::Prompt::Approval { id, title, detail }) => {
                content = content.gap_2().child(title.clone()).child(
                    div()
                        .text_size(px(14.))
                        .bg(rgb(theme().bg))
                        .p(px(12.))
                        .rounded(self.control_radius())
                        .child(detail.clone()),
                );
                for (decision, label) in [(true, "Разрешить"), (false, "Отклонить")]
                {
                    let (id, heading, body) = (id.clone(), title.clone(), detail.clone());
                    content = content.child(
                        self.action(label, label)
                            .min_h(px(CONFIRM_TARGET))
                            .bg(rgb(theme().field))
                            .text_color(rgb(if decision { theme().ink } else { theme().danger }))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if visit == chat.visit && !chat.pending && chat.panel == Some(Panel::Request)
                                    && matches!(chat.thread.tail.requests.get(chat.approval_index().0),
                                        Some(wire::Prompt::Approval { id: now, title, detail })
                                        if now == &id && title == &heading && detail == &body)
                                {
                                    chat.query(
                                        Query::Do(Action::Approve(id.clone(), decision)),
                                        w,
                                        cx,
                                    );
                                }
                            })),
                    );
                }
                content
            }
            Some(wire::Prompt::Input {
                id,
                title,
                questions,
            }) => {
                let index = self.question.min(questions.len().saturating_sub(1));
                let Some(q) = questions.get(index) else {
                    return content.child("Продолжите на компьютере");
                };
                let Some(revision) = self.thread.pending_input_revision(id) else {
                    return content;
                };
                let view = InputQuestionView {
                    visit: self.visit,
                    revision,
                    request: Arc::from(id.as_str()),
                    field: Arc::from(q.id.as_str()),
                    index,
                    count: questions.len(),
                };
                content = content
                    .child(small().child(format!("{title} · {} / {}", index + 1, questions.len())))
                    .when(!q.header.is_empty(), |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(q.header.clone()),
                        )
                    })
                    .child(q.question.clone());
                let selected = self.thread.answers.get(&q.id)
                    .map_or(&[][..], Vec::as_slice);
                // Avoid scanning every selected label for every row of a
                // large multi-choice form. Small forms need no allocation.
                let selected_index = (q.options.len() >= 16 && selected.len() >= 16)
                    .then(|| selected.iter().map(String::as_str).collect::<HashSet<_>>());
                // As in Desktop question_card.rs, the options have their own tight
                // rhythm. Keep section spacing outside the choice list.
                let mut choices = col().gap(px(metrics::COMPACT_ROW_GAP));
                for (i, option) in q.options.iter().enumerate() {
                    let picked = selected_index.as_ref().map_or_else(
                        || selected.iter().any(|answer| answer == &option.label),
                        |index| index.contains(option.label.as_str()),
                    );
                    let label = SharedString::from(option.label.as_str());
                    let view = view.clone();
                    let face = self.line_face().w_full().py_1()
                            .child(small().text_color(rgb(theme().quiet)).child(format!("{}.", i + 1)))
                            .child(
                                col()
                                    .min_w_0()
                                    .flex_1()
                                    .child(label.clone())
                                    .when(!option.description.trim().is_empty(), |d| {
                                        d.child(small().text_xs().text_color(rgb(theme().quiet))
                                            .child(SharedString::from(&option.description)))
                                    }),
                            )
                            .child(div().flex_none().w(px(metrics::CHECK))
                                .when(picked, |d| d.child(icon("check", metrics::CHECK, theme().ink))));
                    choices = choices.child(
                        self.row_target(("answer", i), label.clone()).aria_selected(picked)
                            .child(self.row_face(face, picked.then(choice_fill)))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                let Some(q) = chat.current_question(&view) else {
                                    return;
                                };
                                if !has_live_choice(&q.options, i, label.as_str()) {
                                    return;
                                }
                                let multi = q.multi_select;
                                let answer = chat
                                    .thread
                                    .answers
                                    .entry(view.field.to_string())
                                    .or_default();
                                if let Some(n) = answer.iter().position(|v| v == label.as_str()) {
                                    answer.remove(n);
                                } else {
                                    if !multi {
                                        answer.clear();
                                        chat.request_draft = Draft::default();
                                    }
                                    answer.push(label.as_str().to_owned());
                                }
                                chat.root.focus(w, cx);
                                cx.notify();
                            })),
                    );
                }
                if !q.options.is_empty() {
                    content = content.child(choices);
                }
                let free = q.is_other || q.options.is_empty();
                if free {
                    content = content.child(
                        shared::writing_surface(rgb(theme().field).into(), self.corners())
                            .child(if self.panel == Some(Panel::Request) {
                                self.request_field(w, cx, view.clone())
                            } else {
                                // The editor already belongs to the composer on exit.
                                div()
                                    .p_2()
                                    .child(super::composer::draft_display(&self.request_draft.text, ""))
                                    .into_any_element()
                            }),
                    );
                }
                let last = index + 1 == questions.len();
                let back_view = view.clone();
                let previous =
                    self.action("prev", "Назад").on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.current_question(&back_view).is_some() {
                            chat.move_question(index.saturating_sub(1), w, cx);
                        }
                    }));
                let next = self.primary(
                    "next",
                    if last {
                        "Отправить"
                    } else {
                        "Далее"
                    },
                )
                .on_click(cx.listener(move |chat, _, w, cx| {
                    if chat.pending {
                        return;
                    }
                    let Some(q) = chat.current_question(&view) else {
                        return;
                    };
                    let free = q.is_other || q.options.is_empty();
                    let multi = q.multi_select;
                    let field: &str = view.field.as_ref();
                    let selected = chat.thread.answers.get(field).map_or(&[][..], Vec::as_slice);
                    let text = chat.request_draft.text.trim();
                    let add_free = free && !text.is_empty() && !selected.iter().any(|a| a == text);
                    if selected.is_empty() && !add_free {
                        chat.show_action("Выберите или введите ответ", cx);
                        return;
                    }
                    if !last && !add_free {
                        chat.move_question(index + 1, w, cx);
                        return;
                    }
                    let mut answer = if add_free && !multi {
                        Vec::with_capacity(1)
                    } else {
                        selected.to_vec()
                    };
                    if add_free {
                        answer.push(text.to_owned());
                    }
                    let field = field.to_owned();
                    if last {
                        // Leave the editor and selected options intact on a
                        // failed send. The current answer is already prepared;
                        // copy only the other fields into this payload.
                        let mut answers: std::collections::BTreeMap<_, _> = chat
                            .thread
                            .answers
                            .iter()
                            .filter(|(key, _)| key.as_str() != field)
                            .map(|(key, value)| (key.clone(), value.clone()))
                            .collect();
                        answers.insert(field, answer);
                        chat.query(
                            Query::Do(Action::Answer(view.request.to_string(), answers)),
                            w,
                            cx,
                        );
                    } else {
                        chat.thread.answers.insert(field, answer);
                        chat.move_question(index + 1, w, cx);
                    }
                }));
                content.child(
                    row()
                        .flex_wrap()
                        .justify_end()
                        .gap(sheet_gap(&self.look))
                        .when(index > 0, |d| d.child(previous))
                        .child(next),
                )
            }
            None => content.child(small().child("Ответ уже получен")),
        }
    }
    fn move_question(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.thread
            .move_answer_draft(self.question, index, &mut self.request_draft);
        if index != self.question {
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
        }
        self.question = index;
        self.receipts.clear();
        self.root.focus(w, cx);
        self.notice = None;
        cx.notify();
    }
    fn paste_from_clipboard(&mut self, visit: u64, w: &mut Window, cx: &mut Context<Self>) {
        const NO_CLIPBOARD_TEXT: &str = "В буфере обмена нет текста";
        if self.visit != visit || self.panel != Some(Panel::Attach) {
            return;
        }
        let Some(text) = cx
            .read_from_clipboard()
            .and_then(take_paste_text)
            .filter(|text| !text.is_empty())
        else {
            self.show_action(NO_CLIPBOARD_TEXT, cx);
            return;
        };
        self.receipts.clear_if(&[NO_CLIPBOARD_TEXT]);
        self.editor.paste(text);
        self.changed(w, cx);
        self.dismiss(w, cx);
    }

    pub(super) fn options(
        &self,
        window: &Window,
        frame: Frame<Panel>,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let panel = frame.value;
        if matches!(panel, Panel::Metrics | Panel::Models | Panel::ModelList) {
            return self.widget_popup(frame, window, turn, cx);
        }
        let visit = self.visit;
        let gap = sheet_gap(&self.look);
        let (title, body) = match panel {
            Panel::Sessions | Panel::Appearance | Panel::Models | Panel::ModelList | Panel::Metrics => {
                unreachable!("separate surfaces")
            }
            Panel::Request => ("Запрос", self.request(window, cx)),
            Panel::New => {
                let projects = self.folders_supported
                    && self.folders.as_ref().is_none_or(|p| p.current.is_none());
                (if projects { "Проекты" } else { "Новый чат" }, self.folders(cx))
            }
            Panel::Attach => (if self.demo { "Пример · без отправки" } else { "Добавить" }, col().gap(px(metrics::COMPACT_ROW_GAP))
                .when_some(self.thread.tail.run_id.clone().filter(|_| self.can_send()), |d, run| {
                    d.child(self.line("queue-input", "В очередь", self.line_face().w_full()
                        .child(icon("arrow-up", metrics::ACTION_ICON, theme().ink)).child("В очередь"))
                        .min_h(px(44.))
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.visit == visit && chat.panel == Some(Panel::Attach)
                                && chat.thread.tail.run_id.as_ref() == Some(&run) && chat.can_send()
                            {
                                chat.dismiss(w, cx);
                                chat.send(visit, w, cx);
                            }
                        })))
                })
                .child(self.line("images", "Прикрепить изображения для модели", self.line_face().w_full()
                    .child(icon("plus", metrics::ACTION_ICON, theme().ink)).child("Изображения для модели"))
                    .min_h(px(44.))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.visit == visit { chat.pick(crate::platform::PICK_IMAGES, w, cx); }
                    })))
                .child(self.line("file", "Загрузить файл в проект", self.line_face().w_full()
                    .child(icon("file", metrics::ACTION_ICON, theme().ink)).child("Файл в проект на ПК"))
                    .min_h(px(44.))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.visit == visit { chat.pick(crate::platform::PICK_FILE, w, cx); }
                    })))
                .child(small().px_2().child("До 4 вложений, суммарно до 5 МиБ"))
                .child(self.line("paste", "Вставить", self.line_face().w_full()
                    .child(icon("clipboard-paste", metrics::ACTION_ICON, theme().ink)).child("Вставить из буфера"))
                    .min_h(px(44.))
                    .on_click(cx.listener(move |chat, _, w, cx| chat.paste_from_clipboard(visit, w, cx))))),
            Panel::Pair => ("Подключить второй ПК", col().gap_2()
                .child(small().child("На другом ПК откройте «Настройки → Телефон и ПК» и создайте приглашение. Первая привязка сохранится."))
                .child(self.primary("paste-link", "Вставить код")
                    .on_click(cx.listener(move |chat,_,w,cx| {
                        if chat.visit == visit && chat.panel == Some(Panel::Pair) {
                            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                            chat.pair(zeroize::Zeroizing::new(text),w,cx);
                        }
                    })))
                .child(self.action("qr", "QR из файла").on_click(cx.listener(move |chat,_,w,cx| {
                    if chat.visit == visit && chat.panel == Some(Panel::Pair) { chat.pick(52,w,cx); }
                })))
                .child(self.action("scan", "Сканировать QR").on_click(cx.listener(move |chat,_,w,cx| {
                    if chat.visit == visit && chat.panel == Some(Panel::Pair) { chat.pick(53,w,cx); }
                })))),
            Panel::Forget => ("Отвязать компьютер?", col().gap_3()
                .when_else(self.peers.hosts.active().is_some(), |d| d
                    .child(self.peers.hosts.label(self.peers.hosts.current))
                    .child("С телефона будут удалены черновики и ключ только этого ПК. Переписка останется на компьютере."),
                    |d| d.child("Не удалось прочитать привязки. С телефона будут удалены все сохранённые подключения. На ПК их понадобится отозвать отдельно."))
                .when(self.link.is_some(), |d| d.child(
                    self.primary("revoke", "Отозвать доступ и отвязать")
                        .min_h(px(CONFIRM_TARGET))
                        .on_click(cx.listener(|chat, _, w, cx| chat.query(Query::Do(Action::Forget), w, cx))),
                ))
                .child(self.action("erase", "Удалить только на телефоне")
                    .min_h(px(CONFIRM_TARGET))
                    .text_color(rgb(theme().danger))
                    .on_click(cx.listener(|chat, _, w, cx| chat.forget_local(w, cx))))),
        };
        let content = col()
            .id(("sheet-content", panel as usize))
            .overflow_y_scroll()
            .min_h_0()
            .gap(gap)
            .when(self.panel == Some(panel), |d| d.children(self.problem(cx)).children(self.receipt(cx)))
            .child(body.flex_none());
        let safe = safe_area(window);
        let tray = panel == Panel::Attach;
        let (inset, sheet_height) = if tray {
            (safe.bottom, (self.input_inset - safe.bottom).max(px(0.)))
        } else {
            let ime = px(gpui_mobile::keyboard_height() / window.scale_factor());
            fit_sheet(window.viewport_size().height, safe.top, ime.max(safe.bottom))
        };
        let sheet = col()
            .w_full()
            .min_h_0()
            .max_w(px(530.))
            .max_h(sheet_height)
            .when(tray, |d| d.h(sheet_height))
            .overflow_hidden()
            .pb_2()
            .gap(gap)
            .rounded_t(self.corners())
            .bg(rgb(theme().surface))
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .child(
                shared::panel_header()
                    .h(header_height(&self.look, sheet_height))
                    .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_sm().child(title))
                    .when(self.loading || self.pending, |d| {
                        d.child(motion::spinner(17., theme().dim))
                    })
                    .child(
                        self.icon_target("close", "Закрыть", "x", theme().dim)
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.panel == Some(panel) && chat.visit == visit {
                                    chat.dismiss(w, cx);
                                }
                            })),
                    ),
            )
            .child(content.px_2());
        if tray {
            // The composer remains a live sibling above this surface. The
            // keyboard covers the tray during its own native hide animation.
            return row().absolute().bottom(inset).left(safe.left).right(safe.right)
                .h(sheet_height).overflow_hidden().justify_center()
                .child(motion::surface(sheet, frame, 0., cx))
                .into_any_element();
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_end()
            .justify_center()
            .px(safe.left.max(safe.right))
            .pb(inset)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("scrim")
                    .occlude()
                    .bg(rgba(0x00000077))
                    .opacity(frame.opacity)
                    .on_click(cx.listener(|chat, _, w, cx| chat.dismiss(w, cx))),
            )
            .child(motion::surface(sheet, frame, 26., cx))
            .into_any_element()
    }
}

fn fit_sheet(height: Pixels, safe_top: Pixels, inset: Pixels) -> (Pixels, Pixels) {
    let inset = inset.min(height);
    let room = (height - safe_top - inset).max(px(0.));
    // A tall IME can leave less than our preferred sheet height. Use
    // the whole room instead of moving the header under the system bar.
    let body = (room - px(12.)).max(px(120.)).min(room);
    (inset, body)
}

#[cfg(test)]
mod sheet_geometry_tests {
    use super::*;

    #[test]
    fn compact_sheet_controls_leave_room_for_the_body_above_the_ime() {
        let mut look = Appearance::default();
        let (_, height) = fit_sheet(px(320.), px(24.), px(230.));
        assert_eq!(header_height(&look, px(240.)), px(40.));
        let header = header_height(&look, height);
        assert!(header >= px(look.rows().picker));
        assert!(height - header - sheet_gap(&look) - px(8.) >= px(metrics::CAPTION_LINE));
        look.large_rows = true;
        assert_eq!(header_height(&look, height), px(44.));
        assert!(CONFIRM_TARGET >= look.rows().picker);
    }

    #[test]
    fn sheet_above_landscape_keyboard_keeps_its_header_below_the_safe_top() {
        let (inset, height) = fit_sheet(px(320.), px(24.), px(230.));
        assert_eq!(inset, px(230.));
        assert_eq!(height, px(66.));
        assert_eq!(px(320.) - inset - height, px(24.));
    }

    #[test]
    fn sheet_keeps_its_normal_margin_and_drops_only_what_does_not_fit() {
        assert_eq!(fit_sheet(px(800.), px(24.), px(250.)), (px(250.), px(514.)));
        assert_eq!(fit_sheet(px(320.), px(24.), px(171.)), (px(171.), px(120.)));
        assert_eq!(fit_sheet(px(320.), px(24.), px(350.)), (px(320.), px(0.)));
    }
}
