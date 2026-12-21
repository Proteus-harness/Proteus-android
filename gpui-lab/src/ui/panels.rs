//! One native bottom sheet, one text input at a time. Never use a display
//! title as a session, folder, setting, or request key.
use super::*;

#[derive(Clone)]
struct InputQuestionView {
    visit: u64,
    request: Arc<str>,
    field: Arc<str>,
    index: usize,
    count: usize,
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
        visit: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.visit == visit
            && self.panel == Some(Panel::Sessions)
            && self.sessions.iter().any(|s| s.id == id)
        {
            self.select(id.to_owned(), w, cx);
        }
    }

    fn sessions(&self, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(3.)).child(
            line("create", "Новый чат")
                .child(icon("plus", 17., INK))
                .child("Новый чат")
                .on_click(cx.listener(|chat, _, w, cx| chat.new_panel(w, cx))),
        );
        if self.sessions.is_empty() {
            let label = if self.loading || self.queued_catalog == Some(CatalogRefresh::Sessions) {
                "Проверяю список чатов…"
            } else {
                "Нет открытых чатов"
            };
            return content.child(small().px(px(10.)).child(label));
        }
        let visit = self.visit;
        for group in session_groups(&self.sessions) {
            let first = group[0].1;
            content = content.child(
                row()
                    .gap(px(8.))
                    .mt(px(12.))
                    .px(px(10.))
                    .child(icon("folder", 15., QUIET))
                    .child(small().truncate().child(first.workspace.clone())),
            );
            for (i, s) in group {
                let id = s.id.clone();
                let title = if s.title.is_empty() {
                    "Новая сессия"
                } else {
                    &s.title
                };
                content = content.child(
                    line(("session", i), title)
                        .when(self.active.as_ref() == Some(&id), |d| d.bg(rgb(FIELD)))
                        .child(div().min_w_0().flex_1().truncate().child(title.to_owned()))
                        .when(s.pending > 0, |d| {
                            d.child(
                                small()
                                    .text_color(rgb(BLUE))
                                    .child(format!("Ответить · {}", s.pending)),
                            )
                        })
                        .when(s.running, |d| d.child(icon("loader-circle", 16., GREEN)))
                        .on_click(
                            cx.listener(move |chat, _, w, cx| {
                                chat.select_from_sessions(&id, visit, w, cx)
                            }),
                        ),
                );
            }
        }
        content
    }
    fn folders(&self, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(6.));
        if self.picking {
            return content
                .child(small().child("Новый чат будет доступен после обработки вложения"));
        }
        if !self.folders_supported {
            return content.child(primary("start", "Создать чат").on_click(
                cx.listener(|chat, _, w, cx| chat.query(Query::Do(Action::New(None)), w, cx)),
            ));
        }
        let Some(page) = &self.folders else {
            if self.loading || self.pending || self.queued_folder {
                return content.child(small().child("Загрузка…"));
            }
            let revision = self.folder_revision;
            let parent = self.folder_parent;
            return content
                .child(
                    action(
                        "reload-folders",
                        if parent.is_some() { "Повторить" } else { "Открыть папки" },
                    )
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.recover_folder_navigation(revision, parent, w, cx)
                    })),
                )
                .when(parent.is_some(), |d| {
                    d.child(action("folders-root", "К списку проектов").on_click(cx.listener(
                        move |chat, _, w, cx| {
                            chat.recover_folder_navigation(revision, None, w, cx)
                        },
                    )))
                });
        };
        if let Some(here) = &page.current {
            let id = here.id;
            let revision = self.folder_revision;
            content = content
                .child(
                    line("root", "Проекты")
                        .child(icon("chevron-left", 16., INK))
                        .child("Проекты")
                        .on_click(
                            cx.listener(|chat, _, w, cx| chat.browse_folder(None, w, cx)),
                        ),
                )
                .child(div().pl(px(10.)).child(here.name.clone()))
                .child(primary("start", "Создать чат здесь").on_click(cx.listener(
                    move |chat, _, w, cx| chat.create_in_folder(id, revision, w, cx),
                )));
        } else {
            content = content.child(small().pl(px(10.)).child("Выберите проект на компьютере"));
        }
        for (i, f) in page.folders.iter().enumerate() {
            let id = f.id;
            content = content.child(
                line(("folder", i), &f.name)
                    .child(icon("folder", 16., QUIET))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(div().truncate().child(f.name.clone()))
                            .when_some(f.subtitle.clone(), |d, s| {
                                d.child(small().truncate().child(s))
                            }),
                    )
                    .child(icon("chevron-right", 15., DIM))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.browse_folder(Some(id), w, cx)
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
    fn current_question(&self, view: &InputQuestionView) -> Option<&wire::Question> {
        // A previously painted input listener cannot own the new question.
        if self.visit != view.visit || self.panel != Some(Panel::Request) {
            return None;
        }
        let wire::Prompt::Input { id, questions, .. } = self.thread.tail.requests.first()? else {
            return None;
        };
        if id != view.request.as_ref()
            || questions.len() != view.count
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
                        .rounded(self.corners() * 0.5)
                        .child(detail.clone()),
                );
                for (decision, label) in [(true, "Разрешить"), (false, "Отклонить")]
                {
                    let id = id.clone();
                    content = content.child(
                        action(label, label)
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
                let view = InputQuestionView {
                    visit: self.visit,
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
                for (i, option) in q.options.iter().enumerate() {
                    let picked = self
                        .thread
                        .answers
                        .get(&q.id)
                        .is_some_and(|a| a.contains(&option.label));
                    let label = option.label.clone();
                    let view = view.clone();
                    content = content.child(
                        line(("answer", i), &label)
                            .child(
                                col()
                                    .flex_1()
                                    .child(label.clone())
                                    .when(!option.description.is_empty(), |d| {
                                        d.child(small().child(option.description.clone()))
                                    }),
                            )
                            .when(picked, |d| d.bg(rgb(FIELD)).child(icon("check", 16., INK)))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                let Some(q) = chat.current_question(&view) else {
                                    return;
                                };
                                if !q.options.iter().any(|o| o.label == label) {
                                    return;
                                }
                                let multi = q.multi_select;
                                let answer = chat
                                    .thread
                                    .answers
                                    .entry(view.field.to_string())
                                    .or_default();
                                if let Some(n) = answer.iter().position(|v| v == &label) {
                                    answer.remove(n);
                                } else {
                                    if !multi {
                                        answer.clear();
                                        chat.request_draft = Draft::default();
                                    }
                                    answer.push(label.clone());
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
                            .child(self.field(w, cx)),
                    );
                }
                let last = index + 1 == questions.len();
                let back_view = view.clone();
                let previous =
                    action("prev", "Назад").on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.current_question(&back_view).is_some() {
                            chat.move_question(index.saturating_sub(1), w, cx);
                        }
                    }));
                let next = primary(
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
                    let field = view.field.to_string();
                    let mut answer = chat.thread.answers.get(&field).cloned().unwrap_or_default();
                    let text = chat.request_draft.text.trim();
                    if free && !text.is_empty() && !answer.iter().any(|a| a == text) {
                        if !multi {
                            answer.clear();
                        }
                        answer.push(text.to_string());
                    }
                    if answer.is_empty() {
                        chat.notice = Some("Выберите или введите ответ");
                        cx.notify();
                        return;
                    }
                    if last {
                        // A failed send leaves both the chosen options and the
                        // editor intact. Build each payload from their live state.
                        let mut answers = chat.thread.answers.clone();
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
            .and_then(|item| item.text())
            .filter(|text| !text.is_empty())
        else {
            self.notice = Some(NO_CLIPBOARD_TEXT);
            cx.notify();
            return;
        };
        if self.notice == Some(NO_CLIPBOARD_TEXT) {
            self.notice = None;
        }
        self.editor.edit(None, &text, false, None);
        self.changed(w, cx);
        self.dismiss(w, cx);
    }

    pub(super) fn options(
        &self,
        window: &Window,
        panel: Panel,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> AnyElement {
        if matches!(panel, Panel::Metrics | Panel::Models | Panel::ModelList) {
            return self.widget_popup(panel, window, turn, cx);
        }
        let visit = self.visit;
        let (title,body)=match panel {
            Panel::Appearance|Panel::Models|Panel::ModelList|Panel::Metrics=>unreachable!("separate surfaces"),Panel::Sessions=>("Сессии",self.sessions(cx)),Panel::Request=>("Запрос",self.request(window,cx)),Panel::New=>("Новый чат",self.folders(cx)),
            Panel::Attach=>("Добавить",col().gap(px(8.)).child(line("file","Прикрепить файл").child(icon("file",17.,INK)).child("Файл до 5 МБ").on_click(cx.listener(|chat,_,w,cx|chat.pick(51,w,cx))))
                .child(line("paste","Вставить").child(icon("clipboard-paste",17.,INK)).child("Вставить из буфера").on_click(cx.listener(move |chat,_,w,cx|chat.paste_from_clipboard(visit,w,cx))))),
            Panel::Forget=>("Отвязать устройство?",col().gap(px(12.)).child("Черновики и ключ этого устройства будут удалены с телефона. Переписка останется на компьютере.")
                .when(self.link.is_some(),|d|d.child(primary("revoke","Отозвать доступ и отвязать").on_click(cx.listener(|chat,_,w,cx|chat.query(Query::Do(Action::Forget),w,cx)))))
                .child(action("erase","Удалить только на телефоне").text_color(rgb(RED)).on_click(cx.listener(|chat,_,w,cx|chat.forget_local(w,cx)))))
        };
        let content = col()
            .id(("sheet-content", panel as usize))
            .overflow_y_scroll()
            .min_h_0()
            .gap(px(6.))
            .when_some(self.notice, |d, n| {
                d.child(small().text_color(rgb(RED)).child(n))
            })
            .child(body.flex_none());
        let safe = safe_area(window);
        let inset = if self.focus.is_focused(window) {
            px(gpui_mobile::keyboard_height() / window.scale_factor()).max(safe.bottom)
        } else {
            safe.bottom
        };
        let sheet = col()
            .w_full()
            .max_w(px(530.))
            .max_h((window.viewport_size().height - safe.top - inset - px(12.)).max(px(120.)))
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
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child(title),
                    )
                    .when(self.loading || self.pending, |d| {
                        d.child(icon("loader-circle", 17., DIM))
                    })
                    .child(
                        button("close", "Закрыть")
                            .child(icon("x", 19., DIM))
                            .on_click(cx.listener(|chat, _, w, cx| chat.dismiss(w, cx))),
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
                    .on_click(cx.listener(|chat, _, w, cx| chat.dismiss(w, cx))),
            )
            .child(motion::enter("sheet", sheet, 26., cx))
            .into_any_element()
    }
}

// The first appearance of a project determines its header and group order.
fn session_groups(chats: &[wire::Chat]) -> Vec<Vec<(usize, &wire::Chat)>> {
    let mut positions = HashMap::new();
    let mut groups: Vec<Vec<_>> = Vec::new();
    for (index, chat) in chats.iter().enumerate() {
        let group = *positions.entry(chat.project).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push((index, chat));
    }
    groups
}
