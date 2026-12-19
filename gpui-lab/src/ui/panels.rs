//! One native bottom sheet, one text input at a time. Never use a display
//! title as a session, folder, setting, or request key.
use super::*;
impl Chat {
    pub(super) fn new_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.open(Panel::New, w, cx);
        self.folders = None;
        if self.folders_supported {
            self.query(Query::Folders(None), w, cx);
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
            return content.child(small().px(px(10.)).child("Нет открытых чатов"));
        }
        let mut seen = std::collections::HashSet::new();
        for first in &self.sessions {
            if !seen.insert(first.project) {
                continue;
            }
            content = content.child(
                row()
                    .gap(px(8.))
                    .mt(px(12.))
                    .px(px(10.))
                    .child(icon("folder", 15., QUIET))
                    .child(small().truncate().child(first.workspace.clone())),
            );
            for (i, s) in self
                .sessions
                .iter()
                .enumerate()
                .filter(|(_, s)| s.project == first.project)
            {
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
                            cx.listener(move |chat, _, w, cx| chat.select(id.clone(), w, cx)),
                        ),
                );
            }
        }
        content
    }
    fn folders(&self, cx: &Context<Self>) -> Div {
        let mut content = col().gap(px(6.));
        if !self.folders_supported {
            return content.child(primary("start", "Создать чат").on_click(
                cx.listener(|chat, _, w, cx| chat.query(Query::Do(Action::New(None)), w, cx)),
            ));
        }
        let Some(page) = &self.folders else {
            return content.child(
                action(
                    "reload-folders",
                    if self.loading {
                        "Загрузка…"
                    } else {
                        "Открыть папки"
                    },
                )
                .on_click(cx.listener(|chat, _, w, cx| chat.query(Query::Folders(None), w, cx))),
            );
        };
        if let Some(here) = &page.current {
            let id = here.id;
            content = content
                .child(
                    line("root", "Проекты")
                        .child(icon("chevron-left", 16., INK))
                        .child("Проекты")
                        .on_click(
                            cx.listener(|chat, _, w, cx| chat.query(Query::Folders(None), w, cx)),
                        ),
                )
                .child(div().pl(px(10.)).child(here.name.clone()))
                .child(primary("start", "Создать чат здесь").on_click(cx.listener(
                    move |chat, _, w, cx| chat.query(Query::Do(Action::New(Some(id))), w, cx),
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
                        chat.query(Query::Folders(Some(id)), w, cx)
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
                let id = id.clone();
                let qid = q.id.clone();
                let multi = q.multi_select;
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
                    let field = qid.clone();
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
                                let answer = chat.thread.answers.entry(field.clone()).or_default();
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
                let previous =
                    action("prev", "Назад").on_click(cx.listener(move |chat, _, w, cx| {
                        chat.move_question(index.saturating_sub(1), w, cx)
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
                    if chat.pending || chat.thread.request_id() != Some(id.as_str()) {
                        return;
                    }
                    let answer = chat.thread.answers.entry(qid.clone()).or_default();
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
                        chat.query(
                            Query::Do(Action::Answer(id.clone(), chat.thread.answers.clone())),
                            w,
                            cx,
                        );
                    } else {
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
        self.question = index;
        self.root.focus(w, cx);
        self.notice = None;
        self.request_draft = Draft::default();
        if let Some(wire::Prompt::Input { questions, .. }) = self.thread.tail.requests.first()
            && let Some(q) = questions.get(index)
            && let Some(a) = self.thread.answers.get_mut(&q.id)
            && let Some(pos) = a
                .iter()
                .position(|s| !q.options.iter().any(|o| o.label == *s))
        {
            self.request_draft.edit(None, &a.remove(pos), false, None);
        }
        cx.notify();
    }
    pub(super) fn options(&self, window: &Window, panel: Panel, cx: &Context<Self>) -> AnyElement {
        if matches!(panel, Panel::Metrics | Panel::Models | Panel::ModelList) {
            return self.widget_popup(panel, window, cx);
        }
        let (title,body)=match panel {
            Panel::Appearance|Panel::Models|Panel::ModelList|Panel::Metrics=>unreachable!("separate surfaces"),Panel::Sessions=>("Сессии",self.sessions(cx)),Panel::Request=>("Запрос",self.request(window,cx)),Panel::New=>("Новый чат",self.folders(cx)),
            Panel::Attach=>("Добавить",col().gap(px(8.)).child(line("file","Прикрепить файл").child(icon("file",17.,INK)).child("Файл до 5 МБ").on_click(cx.listener(|chat,_,w,cx|chat.pick(51,w,cx))))
                .child(line("paste","Вставить").child(icon("clipboard-paste",17.,INK)).child("Вставить из буфера").on_click(cx.listener(|chat,_,w,cx|{
                    if let Some(text)=cx.read_from_clipboard().and_then(|i|i.text()){chat.editor.edit(None,&text,false,None);chat.changed(w,cx);}
                    chat.dismiss(w,cx);
                })))),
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
            .child(if self.look.animations {
                sheet
                    .with_animation(
                        ("sheet", panel as usize),
                        Animation::new(Duration::from_millis(185)).with_easing(ease_out_quint()),
                        |d, t| d.relative().top(px((1. - t) * 82.)).opacity(t),
                    )
                    .into_any_element()
            } else {
                sheet.into_any_element()
            })
            .into_any_element()
    }
}
