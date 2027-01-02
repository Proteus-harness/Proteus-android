//! The side rail owns the header, footer and IME. Only the rows scroll.
use super::*;
#[path = "drawer_menu.rs"]
mod drawer_menu;
use crate::session_catalog::{DrawerTarget, DrawerFrame, SessionActivity, SessionLayout, SessionLine, project_caption};

// Include the same separator as the vertical stacks in Settings and sheets.
const PITCH: f32 = metrics::COMPACT_ROW_HEIGHT + metrics::COMPACT_ROW_GAP;

// A single frame's list. Only positions are shared across frames; read
// drafts, activity and pending counts at the time a row is built.
struct SessionRows {
    layout: Rc<SessionLayout>,
    visit: u64,
    narrow: bool,
    today: OnceCell<chrono::NaiveDate>,
}

impl SessionRows {
    fn row(&self, chat: &mut Chat, index: usize, cx: &Context<Chat>) -> AnyElement {
        self.draw(chat, index, &self.layout, cx)
    }

    fn draw(&self, chat: &mut Chat, index: usize, layout: &Rc<SessionLayout>, cx: &Context<Chat>) -> AnyElement {
        let Some(groups) = chat.session_groups.get().filter(|_| {
            chat.visit == self.visit && chat.session_search.borrow().current(&self.layout)
        }) else {
            return chat.session_slot().into_any_element();
        };
        match layout.line(index, groups) {
            Some(SessionLine::Project { first, count, open }) => {
                let busy = !open && chat.session_summary_hint.folder_busy(
                    layout, index, groups, &chat.sessions,
                );
                chat.session_project(index, first, count, open, busy, layout, cx).into_any_element()
            }
            Some(SessionLine::Archive { count, open }) => chat
                .session_more(index, None, count, open, layout, cx).into_any_element(),
            Some(SessionLine::More { first, hidden, all }) => chat
                .session_more(index, Some(first), hidden, all, layout, cx).into_any_element(),
            Some(SessionLine::Chat(i)) => chat.session_item(i, self, layout, cx).into_any_element(),
            None => chat.session_slot().into_any_element(),
        }
    }
}

impl Chat {
    // UniformList measures one slot for all projects, sessions and retired rows.
    fn session_slot(&self) -> Div {
        row().w_full().min_w_0().h(px(PITCH)).flex_none()
    }

    pub(super) fn session_activity(&self) -> SessionActivity {
        SessionActivity::new(self.demo, self.loading, self.pending)
    }

    fn can_select_session(&self) -> bool {
        self.panel == Some(Panel::Sessions) && self.can_browse() && (self.demo || self.link.is_some())
            && !self.rail.dragging() && self.session_activity().selectable
    }

    pub(in crate::ui) fn first_search_hit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.session_menu_open() || !self.can_select_session() || !self.show_search
            || self.search.text.trim().is_empty() || self.search.marked.is_some() {
            return;
        }
        let groups = self.session_groups.get_or_init(|| crate::catalog::session_groups(&self.sessions));
        let drawer = self.session_search.get_mut();
        drawer.select(self.active.as_deref());
        let layout = drawer.rows(&self.sessions, groups, &self.search.text, &self.session_collapsed);
        if let Some(i) = layout.first_visible_hit() {
            let id = self.sessions[i].id.clone();
            self.select_from_sessions(id.as_str(), i, self.visit, w, cx);
        }
    }

    fn persist_folds(&self, pin: bool) {
        let drawer = self.session_search.borrow();
        if let Some(groups) = self.session_groups.get()
            && let Some(value) = (if pin {
                drawer.save_preferences(&self.sessions, groups, &self.session_collapsed)
            } else {
                drawer.save_folds(&self.sessions, groups, &self.session_collapsed)
            })
            && let Some(key) = self.peers.hosts.drawer_key(self.demo)
        {
            self.os.set_sidebar_state(&key, &value);
        }
    }

    fn animate_sessions(&mut self, old: &Rc<SessionLayout>, index: usize, more: bool, cx: &App) {
        if !motion::moves(cx) { return; }
        let Some(groups) = self.session_groups.get() else { return };
        let query = if self.show_search { self.search.text.as_str() } else { "" };
        let drawer = self.session_search.get_mut();
        drawer.rows(&self.sessions, groups, query, &self.session_collapsed);
        drawer.animate_change(old, index, more, Instant::now());
    }

    // UniformList cannot give one moving edge a fractional height. For those
    // frames keep the same viewport and draw only its visible slice between
    // two spacers. At rest return to the native uniform list and its cache.
    fn revealing_sessions(&mut self, rows: &SessionRows, frame: DrawerFrame, pitch: f32,
        height: f32, cx: &Context<Self>) -> AnyElement {
        let top = (-f32::from(self.sessions_scroll.offset().y) / pitch)
            .clamp(0., (frame.height() - height).max(0.));
        let start = (top.floor() as usize).saturating_sub(1);
        let end = frame.slots.min((top + height).ceil() as usize + 2);
        let mut list = col().id("sessions-fold").overflow_y_scroll()
            .track_scroll(&self.sessions_scroll).min_h_0().w_full()
            .child(div().flex_none().h(px(frame.top(start) * pitch)));
        for slot in start..end {
            let (index, fraction, outgoing) = frame.row(slot);
            let line = rows.draw(self, index, outgoing.unwrap_or(&rows.layout), cx);
            list = list.child(div().flex_none().relative().overflow_hidden().w_full()
                .h(px(fraction * pitch)).child(line)
                .when(outgoing.is_some() || fraction < 1., |d| {
                    d.child(div().absolute().inset_0().occlude())
                }));
        }
        list.child(div().flex_none().h(px((frame.height() - frame.top(end)) * pitch)))
            .into_any_element()
    }

    pub(super) fn sessions(&mut self, width: Pixels, w: &Window, cx: &Context<Self>) -> Div {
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
        self.session_search.borrow_mut().select(self.active.as_deref());
        let layout = self.session_search.borrow_mut().rows(
            &self.sessions,
            groups,
            query,
            &self.session_collapsed,
        );
        if layout.len == 0 {
            return content.child(small().p_2().child("Чаты не найдены"));
        }
        let rows = Rc::new(SessionRows {
            layout,
            visit: self.visit,
            narrow: width < px(238.),
            today: OnceCell::new(),
        });
        let pitch = PITCH;
        let height = (f32::from(self.sessions_scroll.bounds().size.height) / pitch).max(1.);
        let moving = self.panel == Some(Panel::Sessions) && motion::moves(cx);
        if let Some(frame) = self.session_search.get_mut().frame(
            Instant::now(), moving, height.ceil() as usize + 2,
        ) {
            w.request_animation_frame();
            return content.child(self.revealing_sessions(&rows, frame, pitch, height, cx))
                .child(fades::panel(self.sessions_scroll.clone(), theme().rail));
        }
        let list = uniform_list(
            "sessions-list",
            rows.layout.len,
            cx.processor(move |chat, range: Range<usize>, _, cx| {
                // UniformList measures item zero in both request_layout and
                // prepaint, even when offscreen. Measure just the fixed
                // slot, not a whole folder (including its running scan). If
                // this is actually a one-row viewport it still paints normally.
                if range == (0..1) {
                    let rows = rows.clone();
                    let entity = cx.entity();
                    let slot = canvas(
                        move |bounds, w, cx| {
                            let mut item = entity.update(cx, |chat, cx| rows.row(chat, 0, cx));
                            item.prepaint_as_root(bounds.origin, bounds.size.into(), w, cx);
                            item
                        },
                        |_, mut item, w, cx| item.paint(w, cx),
                    ).w_full().h(px(PITCH));
                    return vec![slot.into_any_element()];
                }
                range.map(|i| rows.row(chat, i, cx)).collect::<Vec<_>>()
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

    fn session_face(&self, selected: bool) -> Stateful<Div> {
        self.row_face(shared::setting_title().w_full()
            .h(px(crate::control_metrics::COMPACT_ROW_HEIGHT)),
            selected.then(|| rgb(theme().selected).into()))
    }

    fn session_project(
        &self,
        index: usize,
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
        let epoch = self.session_search.borrow().controls_epoch;
        let ink = if open { theme().ink } else { theme().quiet };
        let pinned = self.session_search.borrow().project_pinned(project);
        self.session_slot()
            .id(ElementId::Uuid(project))
            .role(Role::Button)
            .aria_expanded(open)
            .aria_label(&name)
            .aria_description(if pinned { format!("Закреплён, чатов: {count}") } else { format!("Чатов: {count}") })
            .group("row-target")
            .child(
                self.session_face(false)
                    .px_2()
                    .text_color(rgb(ink))
                    .child(icon(if open { "folder-open" } else { "folder" }, 14., ink))
                    .when(pinned, |d| d.child(icon("pin", 12., theme().link)))
                    .child(div().flex_1().min_w_0().child(transcript::activity_title(name, busy)))
                    .when(!open, |d| d.child(small().flex_none().child(count.to_string()))),
            )
            .relative()
            .child(self.session_hold(&layout, move || DrawerTarget::Project(project), cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.session_row_live(visit, epoch, &layout) {
                    chat.session_search
                        .get_mut()
                        .toggle(project, &mut chat.session_collapsed);
                    chat.persist_folds(false);
                    chat.animate_sessions(&layout, index, false, cx);
                    cx.notify();
                }
            }))
    }

    fn session_more(&self, index: usize, first: Option<usize>, count: usize, open: bool,
        layout: &Rc<SessionLayout>, cx: &Context<Self>) -> Stateful<Div> {
        let project = first.map(|i| self.sessions[i].project);
        let title = if project.is_none() {
            format!("Архив · {count}")
        } else if open {
            "Свернуть".to_owned()
        } else {
            format!("Показать больше · {count}")
        };
        let visit = self.visit;
        let layout = layout.clone();
        let epoch = self.session_search.borrow().controls_epoch;
        self.session_slot()
            .id(("more-sessions", first.unwrap_or(usize::MAX)))
            .role(Role::Button).aria_label(title.clone()).aria_expanded(open)
            .group("row-target")
            .child(self.session_face(false).px_2().text_color(rgb(theme().quiet))
                .when(project.is_some(), |r| r.pl_7())
                .when(project.is_none(), |r| r.child(icon("archive", 14., theme().quiet))
                    .child(div().flex_1().child(faded("Архив")))
                    .child(small().flex_none().child(count.to_string()))
                    .child(motion::chevron("archive-arrow", open, 13., cx)))
                .when(project.is_some(), |r| r.child(small().min_w_0().child(faded(title)))))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.session_row_live(visit, epoch, &layout) {
                    chat.session_search.get_mut().more(project);
                    chat.persist_folds(false);
                    chat.animate_sessions(&layout, index, project.is_some(), cx);
                    cx.notify();
                }
            }))
    }

    fn session_item(&self, i: usize, rows: &SessionRows, layout: &Rc<SessionLayout>,
        cx: &Context<Self>) -> Stateful<Div> {
        let narrow = rows.narrow;
        let card = &self.sessions[i];
        let id = card.id.clone();
        let held_id = id.clone();
        let layout = layout.clone();
        let epoch = self.session_search.borrow().controls_epoch;
        let pinned = self.session_search.borrow().chat_pinned(id.as_str());
        let selected = self.demo || self.active.as_deref() == Some(id.as_str());
        let draft = self.saved.contains_key(id.as_str());
        let visit = self.visit;
        let title = if card.title.trim().is_empty() {
            SharedString::new_static("Новая сессия")
        } else {
            card.title.clone()
        };
        let face = self
            .session_face(selected)
            .pl_7()
            .pr_1()
            .when(pinned, |s| s.child(icon("pin", 12., theme().link)))
            .child(div().flex_1().min_w_0().child(
                transcript::activity_title(title.clone(), card.running),
            ))
            .when(!draft && card.pending == 0 && !narrow, |s| {
                s.when_some(updated(card.updated_at_ms, &rows.today), |s, stamp| s.child(small().flex_none().text_xs().child(stamp)))
            })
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
            .aria_label(if pinned { SharedString::from(format!("{title}, закреплён")) } else { title })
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
            .group("row-target")
            .child(face)
            .relative()
            .child(self.session_hold(&layout, move || DrawerTarget::Chat(held_id.to_string()), cx))
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.session_row_live(visit, epoch, &layout) && chat.can_select_session() {
                    chat.select_from_sessions(id.as_str(), i, visit, w, cx);
                }
            }))
    }
}

// The catalog has timestamps but never includes the content of other chats.
fn updated(ms: u64, today: &OnceCell<chrono::NaiveDate>) -> Option<String> {
    use chrono::{DateTime, Datelike, Local, Timelike};
    if ms == 0 { return None; }
    let stamp = DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)?.with_timezone(&Local);
    Some(if stamp.date_naive() == *today.get_or_init(|| Local::now().date_naive()) {
        format!("{:02}:{:02}", stamp.hour(), stamp.minute())
    } else {
        format!("{:02}.{:02}", stamp.day(), stamp.month())
    })
}
