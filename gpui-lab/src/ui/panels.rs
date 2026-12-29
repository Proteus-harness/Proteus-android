//! One native bottom sheet, one text input at a time. Never use a display
//! title as a session, folder, setting, or request key.
use super::*;
use std::collections::HashSet;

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
            && (self.sessions.get(index).is_some_and(|s| s.id.as_str() == id)
                || self.sessions.iter().any(|s| s.id.as_str() == id))
        {
            self.select(id.to_owned(), w, cx);
        }
    }

    fn sessions(&self, cx: &Context<Self>) -> Div {
        let searching = self.panel == Some(Panel::Sessions) && self.show_search;
        let mut content = col().gap(px(3.));
        if self.sessions.is_empty() {
            // The sheet header already indicates the in-flight read.
            if self.loading || self.queued_catalog == Some(CatalogRefresh::Sessions) {
                return content;
            }
            return content.child(small().px(px(10.)).child("Нет открытых чатов"));
        }
        let visit = self.visit;
        // The watch changes badge/title data, not project membership or
        // row positions. Reuse the grouping until the catalog is replaced.
        let groups = self.session_groups.get_or_init(|| crate::catalog::session_groups(&self.sessions));
        let query = if searching { self.search.text.as_str() } else { "" };
        let mut search = self.session_search.borrow_mut();
        let mut filter = search.filter(&self.sessions, groups, query);
        let mut any = false;
        for group in groups {
            let mut matches = group.indexes()
                .filter(|&i| filter.includes(i, &self.sessions[i]))
                .peekable();
            let Some(&first) = matches.peek() else { continue; };
            let first = &self.sessions[first];
            any = true;
            content = content.child(
                row()
                    .gap(px(8.))
                    .mt(px(12.))
                    .px(px(10.))
                    .child(icon("folder", 15., QUIET))
                    .child(small().truncate().child(first.workspace.clone())),
            );
            for i in matches {
                let s = &self.sessions[i];
                let id = s.id.clone();
                let title = if s.title.is_empty() {
                    SharedString::new_static("Новый чат")
                } else {
                    s.title.clone()
                };
                content = content.child(
                    self.line(("session", i), &title)
                        .aria_selected(self.active.as_deref() == Some(id.as_str()))
                        .when(self.active.as_deref() == Some(id.as_str()), |d| d.bg(choice_fill()))
                        .child(div().min_w_0().flex_1().truncate().child(title))
                        .when(self.saved.contains_key(id.as_str()), |d| {
                            d.child(small().text_color(rgb(QUIET)).child("Черновик"))
                        })
                        .when(s.pending > 0, |d| {
                            d.child(
                                small()
                                    .text_color(rgb(BLUE))
                                    .child(format!("Ответить · {}", s.pending)),
                            )
                        })
                        .when(s.running, |d| d.child(motion::spinner(16., GREEN)))
                        .on_click(
                            cx.listener(move |chat, _, w, cx| {
                                chat.select_from_sessions(id.as_str(), i, visit, w, cx)
                            }),
                        ),
                );
            }
        }
        content.when(!any, |d| d.child(small().p_2().child("Чаты не найдены")))
    }
    fn folders(&self, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(6.));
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
                    self.line("root", "Проекты")
                        .child(icon("chevron-left", 16., INK))
                        .child("Проекты")
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            chat.browse_rendered_folder(revision, None, w, cx)
                        })),
                )
                .child(div().pl(px(10.)).child(here.name.clone()))
                .child(self.primary("start", "Создать чат здесь").on_click(cx.listener(
                    move |chat, _, w, cx| chat.create_in_folder(id, revision, w, cx),
                )));
        }
        for (i, f) in page.folders.iter().enumerate() {
            let id = f.id;
            let (entry, name) = self.labeled_line(("folder", i), &f.name);
            content = content.child(
                entry.child(icon("folder", 16., QUIET))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(div().truncate().child(name))
                            .when_some(f.subtitle.as_deref(), |d, s| {
                                d.child(small().truncate().child(SharedString::from(s)))
                            }),
                    )
                    .child(icon("chevron-right", 15., DIM))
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

    fn request(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(9.));
        if self.thread.input_answer_accepted() {
            return content.child(small().child("Ответ принят. Жду обновления чата…"));
        }
        match self.thread.tail.requests.first() {
            Some(wire::Prompt::Desktop { title, .. }) => content
                .child(title.clone())
                .child(small().child("Этот запрос можно завершить только на компьютере.")),
            Some(wire::Prompt::Approval { id, title, detail }) => {
                content = content.child(title.clone()).child(
                    div()
                        .text_size(px(14.))
                        .bg(rgb(BG))
                        .p(px(12.))
                        .rounded(self.control_radius())
                        .child(detail.clone()),
                );
                for (decision, label) in [(true, "Разрешить"), (false, "Отклонить")]
                {
                    let id = id.clone();
                    content = content.child(
                        self.action(label, label)
                            .bg(rgb(FIELD))
                            .text_color(rgb(if decision { INK } else { RED }))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.thread.request_id() == Some(id.as_str()) {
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
                for (i, option) in q.options.iter().enumerate() {
                    let picked = selected_index.as_ref().map_or_else(
                        || selected.iter().any(|answer| answer == &option.label),
                        |index| index.contains(option.label.as_str()),
                    );
                    let (entry, title) = self.labeled_line(("answer", i), &option.label);
                    let label = title.clone();
                    let view = view.clone();
                    content = content.child(
                        entry.aria_selected(picked).child(
                                col()
                                    .min_w_0()
                                    .flex_1()
                                    .child(title)
                                    .when(!option.description.is_empty(), |d| {
                                        d.child(small().child(SharedString::from(&option.description)))
                                    }),
                            )
                            .when(picked, |d| d.bg(choice_fill()).child(icon("check", 16., BLUE)))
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
                let free = q.is_other || q.options.is_empty();
                if free {
                    content = content.child(
                        shared::writing_surface(rgb(FIELD).into(), self.corners())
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
                        chat.notice = Some("Выберите или введите ответ");
                        cx.notify();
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
                        .gap(px(8.))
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
            self.notice = Some(NO_CLIPBOARD_TEXT);
            cx.notify();
            return;
        };
        if self.notice == Some(NO_CLIPBOARD_TEXT) {
            self.notice = None;
        }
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
        let (title,body)=match panel {
            Panel::Appearance|Panel::Models|Panel::ModelList|Panel::Metrics=>unreachable!("separate surfaces"),Panel::Sessions=>("Сессии",self.sessions(cx)),Panel::Request=>("Запрос",self.request(window,cx)),Panel::New=>(if self.folders_supported && self.folders.as_ref().is_none_or(|p| p.current.is_none()) { "Проекты" } else { "Новый чат" },self.folders(cx)),
            Panel::Attach=>("Добавить",col().gap(px(8.)).child(self.line("file","Прикрепить файл").child(icon("file",17.,INK)).child("Файл до 5 МБ").on_click(cx.listener(|chat,_,w,cx|chat.pick(51,w,cx))))
                .child(self.line("paste","Вставить").child(icon("clipboard-paste",17.,INK)).child("Вставить из буфера").on_click(cx.listener(move |chat,_,w,cx|chat.paste_from_clipboard(visit,w,cx))))),
            Panel::Forget=>("Отвязать устройство?",col().gap(px(12.)).child("Черновики и ключ этого устройства будут удалены с телефона. Переписка останется на компьютере.")
                .when(self.link.is_some(),|d|d.child(self.primary("revoke","Отозвать доступ и отвязать").on_click(cx.listener(|chat,_,w,cx|chat.query(Query::Do(Action::Forget),w,cx)))))
                .child(self.action("erase","Удалить только на телефоне").text_color(rgb(RED)).on_click(cx.listener(|chat,_,w,cx|chat.forget_local(w,cx)))))
        };
        let content = col()
            .id(("sheet-content", panel as usize))
            .when(panel == Panel::Sessions, |d| d.track_scroll(&self.sessions_scroll))
            .overflow_y_scroll()
            .min_h_0()
            .gap(px(6.))
            .when_some(self.notice, |d, n| {
                d.child(small().text_color(rgb(RED)).child(n))
            })
            .child(body.flex_none());
        let safe = safe_area(window);
        let inset = px(gpui_mobile::keyboard_height() / window.scale_factor()).max(safe.bottom);
        let (inset, sheet_height) = fit_sheet(window.viewport_size().height, safe.top, inset);
        let sheet = col()
            .w_full()
            .min_h_0()
            .max_w(px(530.))
            .max_h(sheet_height)
            // Keep the search field in place as the list narrows to zero hits.
            .when(panel == Panel::Sessions && self.show_search, |d| d.h(sheet_height))
            .overflow_hidden()
            .px(px(14.))
            .pt(px(6.))
            .pb(px(12.))
            .gap(px(8.))
            .rounded_t(self.corners())
            .bg(rgb(if panel == Panel::Sessions {
                RAIL
            } else {
                SURFACE
            }))
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .child(
                row()
                    .flex_none()
                    .pl(px(8.))
                    .map(|d| {
                        if panel == Panel::Sessions {
                            d.child(self.catalog_header(panel, title, window, cx))
                        } else {
                            d.child(div().flex_1().font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(18.)).child(title))
                        }
                    })
                    .when(self.loading || self.pending, |d| {
                        d.child(motion::spinner(17., DIM))
                    })
                    .child(
                        self.button("close", "Закрыть")
                            .child(icon("x", 19., DIM))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.panel == Some(panel) && chat.visit == visit {
                                    if panel == Panel::Sessions && chat.show_search {
                                        chat.back(w, cx);
                                    } else {
                                        chat.dismiss(w, cx);
                                    }
                                }
                            })),
                    ),
            )
            .child(content);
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
