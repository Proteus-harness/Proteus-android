//! Context actions belong to one painted drawer, not to the chat editor.
use super::*;
use crate::session_catalog::{DrawerAction, SessionMenu};

impl Chat {
    pub(in crate::ui) fn session_menu_open(&self) -> bool {
        self.session_menu.as_ref().is_some_and(|menu| menu.open)
    }

    pub(in crate::ui) fn close_session_menu(&mut self) -> bool {
        self.session_menu
            .as_mut()
            .is_some_and(|menu| std::mem::take(&mut menu.open))
    }

    fn drawer_query(&self) -> &str {
        if self.show_search {
            &self.search.text
        } else {
            ""
        }
    }

    fn drawer_live(&self, visit: u64, layout: &Rc<SessionLayout>) -> bool {
        self.visit == visit
            && self.panel == Some(Panel::Sessions)
            && self.can_browse()
            && !self.rail.dragging()
            && !self.peers.menu
            && self.session_search.borrow().current(layout)
            && self
                .session_search
                .borrow()
                .matches_query(self.drawer_query())
    }

    pub(super) fn session_row_live(
        &self,
        visit: u64,
        epoch: u64,
        layout: &Rc<SessionLayout>,
    ) -> bool {
        !self.session_menu_open()
            && self.drawer_live(visit, layout)
            && self.session_search.borrow().controls_epoch == epoch
    }

    pub(super) fn session_hold<F: Fn() -> DrawerTarget + 'static>(
        &self,
        layout: &Rc<SessionLayout>,
        target: F,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<F> {
        let entity = cx.entity();
        let visit = self.visit;
        let epoch = self.session_search.borrow().controls_epoch;
        let layout = layout.clone();
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let clip = window.content_mask().bounds;
                window.on_mouse_event(move |event: &LongPressEvent, phase, w, cx| {
                    if !phase.bubble()
                        || event.phase != TouchPhase::Started
                        || !bounds.contains(&event.start_position)
                        || !clip.contains(&event.start_position)
                    {
                        return;
                    }
                    entity.update(cx, |chat, cx| {
                        if !chat.session_row_live(visit, epoch, &layout) {
                            return;
                        }
                        chat.rail.cancel();
                        chat.session_menu = Some(SessionMenu {
                            visit,
                            target: Rc::new(target()),
                            layout: layout.clone(),
                            anchor: bounds,
                            open: true,
                            layer: Layer::default(),
                        });
                        // Keep the query, but retire IME submissions from before
                        // the hold. An Enter must not open the first hit behind us.
                        if chat.show_search {
                            chat.search.marked = None;
                            chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                            chat.root.focus(w, cx);
                        }
                        w.capture_long_press(&entity);
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }

    fn owns_session_menu(&self, target: &Rc<DrawerTarget>) -> bool {
        self.session_menu.as_ref().is_some_and(|menu| {
            menu.open
                && Rc::ptr_eq(&menu.target, target)
                && self.drawer_live(menu.visit, &menu.layout)
        })
    }

    fn can_create_in_project(&self, id: uuid::Uuid) -> bool {
        !self.demo
            && self.folders_supported
            && !id.is_nil()
            && self.link.is_some()
            && !self.pending
            && !self.picking
    }

    fn session_action(
        &mut self,
        target: &Rc<DrawerTarget>,
        action: DrawerAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.owns_session_menu(target) {
            return;
        }
        self.close_session_menu();
        cx.notify();
        let Some(index) = target.resolve(&self.sessions) else {
            return;
        };
        let card = &self.sessions[index];
        let project = card.project;
        match (action, target.as_ref()) {
            (DrawerAction::Pin, _) => {
                let Some(groups) = self.session_groups.get() else {
                    return;
                };
                let mut drawer = self.session_search.borrow_mut();
                drawer.toggle_pin(target);
                let rows = drawer.rows(
                    &self.sessions,
                    groups,
                    self.drawer_query(),
                    &self.session_collapsed,
                );
                drop(drawer);
                self.persist_folds(true);
                let item = matches!(target.as_ref(), DrawerTarget::Chat(_)).then_some(index);
                if let Some(row) = rows.position(&self.sessions, groups, project, item) {
                    self.session_viewport
                        .scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            (DrawerAction::Copy, DrawerTarget::Chat(_)) => {
                let title = if card.title.trim().is_empty() {
                    "Новая сессия"
                } else {
                    card.title.as_str()
                };
                cx.write_to_clipboard(ClipboardItem::new_string(title.to_owned()));
            }
            (DrawerAction::Last, DrawerTarget::Project(_)) if self.can_select_session() => {
                let id = card.id.clone();
                self.select_from_sessions(id.as_str(), index, self.visit, w, cx);
            }
            (DrawerAction::New, DrawerTarget::Project(id)) if self.can_create_in_project(*id) => {
                self.query(Query::Do(Action::New(Some(*id))), w, cx);
            }
            _ => {}
        }
    }

    pub(in crate::ui) fn session_popup(
        &mut self,
        drawer_width: Pixels,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let menu = self.session_menu.as_ref()?;
        if !self.drawer_live(menu.visit, &menu.layout) {
            self.session_menu = None;
            return None;
        }
        let menu = self.session_menu.as_mut()?;
        let Some(frame) = motion::frame(&mut menu.layer, menu.open.then_some(()), w, cx) else {
            self.session_menu = None;
            return None;
        };
        let target = menu.target.clone();
        let anchor = menu.anchor;
        let (title, pinned, create) = match target.as_ref() {
            DrawerTarget::Project(id) => (
                "Действия с проектом",
                self.session_search.borrow().project_pinned(*id),
                self.can_create_in_project(*id),
            ),
            DrawerTarget::Chat(id) => (
                "Действия с чатом",
                self.session_search.borrow().chat_pinned(id),
                false,
            ),
        };
        let actions = target.actions(pinned, create);
        let natural = actions
            .iter()
            .map(|(_, label)| Self::option_width((*label).into(), w))
            .max()
            .unwrap_or_default();
        let layout = self.menu_box(w, natural, false);
        // Use the same gap, safe margins and vertical flip as the settings
        // menus. This viewport ends at the drawer, not the far screen edge.
        let mut safe = safe_area(w);
        let size = w.viewport_size();
        safe.bottom = safe
            .bottom
            .max(px(gpui_mobile::keyboard_height() / w.scale_factor()));
        safe.right = (size.width - safe.left - drawer_width).max(safe.right);
        let height = layout.edges
            + layout.slot * actions.len()
            + layout.gap * actions.len().saturating_sub(1);
        let (width, _, room, offset, above) = crate::ui::settings::fit_menu(
            gpui::size(layout.width, height),
            layout.edges + layout.slot,
            anchor,
            size,
            safe,
        );
        let wrapped = width < layout.width;
        let left = safe.left + (drawer_width - width) * 0.5;
        let items = col()
            .id("drawer-actions")
            .role(Role::Menu)
            .aria_label(title)
            .min_h_0()
            .min_w_0()
            .gap(layout.gap)
            .when(wrapped || height > room, |d| d.overflow_y_scroll())
            .children(actions.into_iter().enumerate().map(|(i, (action, label))| {
                let target = target.clone();
                self.menu_choice(("drawer-action", i), label.into(), false, wrapped)
                    .role(Role::MenuItem)
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        cx.stop_propagation();
                        chat.session_action(&target, action, w, cx);
                    }))
            }));
        let popup = shared::popup(
            col(),
            shared::PopupKind::Selector,
            rgb(theme().popover).into(),
            rgb(theme().ink).into(),
            self.corners(),
        )
        .occlude()
        .text_sm()
        .line_height(px(20.))
        .w(width)
        .max_h(room)
        .p(layout.pad)
        .child(items);
        Some(
            col()
                .absolute()
                .inset_0()
                .pl(left)
                .when(above, |d| d.justify_end().pb(offset))
                .when(!above, |d| d.pt(offset))
                .when(!frame.closing, |d| {
                    d.child(
                        div()
                            .absolute()
                            .inset_0()
                            .id("drawer-dismiss")
                            .occlude()
                            .on_scroll(|_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                cx.stop_propagation();
                                if chat.owns_session_menu(&target) {
                                    chat.close_session_menu();
                                    cx.notify();
                                }
                            })),
                    )
                })
                .child(motion::popup(popup, frame)),
        )
    }
}
