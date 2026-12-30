//! The bottom sheet owns the header and IME. Only the rows scroll.
use super::*;
use crate::session_catalog::{SessionLayout, SessionLine, project_caption};

impl Chat {
    // UniformList measures one slot for all projects, sessions and retired rows.
    fn session_slot(&self) -> Div {
        row().w_full().min_w_0().h(px(self.look.rows().session))
    }

    pub(super) fn sessions(&self, cx: &Context<Self>) -> Div {
        let content = col().relative().min_h_0().overflow_hidden();
        if self.sessions.is_empty() {
            if self.loading || self.queued_catalog == Some(CatalogRefresh::Sessions) {
                return content;
            }
            return content.child(small().px_2().child("Нет открытых чатов"));
        }
        let groups = self
            .session_groups
            .get_or_init(|| crate::catalog::session_groups(&self.sessions));
        let query = if self.panel == Some(Panel::Sessions) && self.show_search {
            self.search.text.as_str()
        } else {
            ""
        };
        let layout = self.session_search.borrow_mut().rows(
            &self.sessions,
            groups,
            query,
            &self.session_collapsed,
        );
        if layout.len == 0 {
            return content.child(small().p_2().child("Чаты не найдены"));
        }
        let visit = self.visit;
        let list = uniform_list(
            "sessions-list",
            layout.len,
            cx.processor(move |chat, range: Range<usize>, window, cx| {
                let safe = safe_area(window);
                let narrow =
                    window.viewport_size().width - safe.left.max(safe.right) * 2. < px(360.);
                let groups = chat.session_groups.get().filter(|_| {
                    chat.visit == visit && chat.session_search.borrow().current(&layout)
                });
                range
                    .map(|row| {
                        let line = groups.and_then(|g| layout.line(row, g));
                        match line {
                            Some(SessionLine::Project { first, count, open }) => chat
                                .session_project(first, count, open, !open && groups.is_some_and(|g| {
                                    layout.folder_busy(row, g, &chat.sessions)
                                }), &layout, cx)
                                .into_any_element(),
                            Some(SessionLine::Chat(i)) => {
                                chat.session_item(i, narrow, cx).into_any_element()
                            }
                            // A retired measurement still needs a non-zero height.
                            None => chat.session_slot().into_any_element(),
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .track_scroll(&self.session_viewport)
        .w_full()
        .min_h_0();
        content
            .child(list)
            .child(fades::panel(self.sessions_scroll.clone(), theme().rail))
    }

    fn session_face(&self) -> Div {
        // Fill the tap slot except for the same gap between faces as Desktop.
        // Keep one line height regardless of status or selection.
        shared::setting_title()
            .w_full()
            .h(px(self.look.rows().session - crate::control_metrics::COMPACT_ROW_GAP))
            .text_size(px(15.))
            .rounded(self.control_radius())
    }

    fn session_project(
        &self,
        first: usize,
        count: usize,
        open: bool,
        busy: bool,
        layout: &Rc<SessionLayout>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let card = &self.sessions[first];
        let project = card.project;
        let caption = project_caption(card.workspace.as_str());
        let name = if caption == card.workspace.as_str() {
            card.workspace.clone()
        } else {
            SharedString::from(caption)
        };
        let visit = self.visit;
        let layout = layout.clone();
        let ink = if open { theme().ink } else { theme().quiet };
        self.session_slot()
            .id(ElementId::Uuid(project))
            .role(Role::Button)
            .aria_expanded(open)
            .aria_label(&name)
            .aria_description(format!("Чатов: {count}"))
            .rounded(self.control_radius())
            .active(|s| s.bg(rgb(theme().ink).opacity(0.08)))
            .child(
                self.session_face()
                    .px_2()
                    .text_color(rgb(ink))
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(if open { "folder-open" } else { "folder" }, 16., ink))
                    .child(div().flex_1().min_w_0().truncate().child(transcript::activity_title(name, busy)))
                    .when(!open, |d| d.child(small().flex_none().child(count.to_string()))),
            )
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.visit == visit
                    && chat.panel == Some(Panel::Sessions)
                    && chat.dragging.is_none()
                    && chat.session_search.get_mut().current(&layout)
                {
                    chat.session_search
                        .get_mut()
                        .toggle(project, &mut chat.session_collapsed);
                    cx.notify();
                }
            }))
    }

    fn session_item(&self, i: usize, narrow: bool, cx: &Context<Self>) -> Stateful<Div> {
        let card = &self.sessions[i];
        let id = card.id.clone();
        let selected = self.active.as_deref() == Some(id.as_str());
        let draft = self.saved.contains_key(id.as_str());
        let visit = self.visit;
        let title = if card.title.trim().is_empty() {
            SharedString::new_static("Новая сессия")
        } else {
            card.title.clone()
        };
        let face = self
            .session_face()
            .pl(px(28.))
            .pr_1()
            .when(selected, |s| s.bg(rgb(theme().selected)))
            .child(div().flex_1().min_w_0().truncate().child(
                transcript::activity_title(title.clone(), card.running),
            ))
            .when(draft, |s| {
                if narrow || card.pending > 0 {
                    s.child(icon("file", 14., theme().quiet))
                } else {
                    s.child(small().flex_none().text_color(rgb(theme().quiet)).child("Черновик"))
                }
            })
            .when(card.pending > 0, |s| {
                let n = if card.pending > 99 {
                    "99+".to_string()
                } else {
                    card.pending.to_string()
                };
                s.child(
                    row()
                        .flex_none()
                        .gap_1()
                        .child(icon("circle-alert", 14., theme().link))
                        .child(small().text_color(rgb(theme().link)).child(n)),
                )
            });
        self.session_slot()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(title)
            .aria_selected(selected)
            .when(draft || card.running || card.pending > 0, |s| {
                let activity = match (draft, card.running) {
                    (true, true) => "Черновик, в работе",
                    (true, false) => "Черновик",
                    (false, true) => "В работе",
                    (false, false) => "",
                };
                if card.pending == 0 {
                    s.aria_description(activity)
                } else {
                    let separator = if activity.is_empty() { "" } else { ", " };
                    s.aria_description(format!("{activity}{separator}Ответить: {}", card.pending))
                }
            })
            .rounded(self.control_radius())
            .active(|s| s.bg(rgb(theme().ink).opacity(0.08)))
            .child(face)
            .on_click(cx.listener(move |chat, _, w, cx| {
                chat.select_from_sessions(id.as_str(), i, visit, w, cx)
            }))
    }
}
