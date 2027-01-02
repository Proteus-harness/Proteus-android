//! A small menu and a searchable list use the same paint and metrics as
//! Desktop. The outer settings row is allowed to grow, not the popup pitch.
use super::*;

pub(in crate::ui) struct MenuBox {
    pub width: Pixels,
    pub pad: Pixels,
    pub gap: Pixels,
    pub slot: Pixels,
    pub edges: Pixels,
    pub limit: Pixels,
}

impl Chat {
    /// The shared measurement uses a single rem. On Android only the text
    /// scales; marker, gap and the rest of the layout grid stay unchanged.
    pub(in crate::ui) fn option_width(label: SharedString, w: &Window) -> Pixels {
        if w.interface_text() == w.rem_size() {
            return shared::menu_option_width(label, w);
        }
        let run = w.text_style().to_run(label.len());
        w.text_system().shape_line(label, w.interface_text() * (14. / 16.), &[run], None)
            .width().ceil() + w.rem_size() * ((metrics::CHECK + metrics::CHECK_GAP) / 16.)
    }

    pub(in crate::ui) fn menu_box(&self, w: &Window, label: Pixels, searchable: bool) -> MenuBox {
        let snap = |n: f32| w.pixel_snap(w.rem_size() * (n / 16.));
        let (pad, gap, slot, width, limit) = if searchable {
            let pad = w.pixel_snap(picker::popup_padding().to_pixels(w.rem_size()));
            let row = picker::row_height(w);
            (
                pad,
                px(0.),
                row,
                snap(metrics::PICKER_WIDTH),
                picker::list_height(row, picker::VISIBLE),
            )
        } else {
            let padding = snap(self.radii().menu_padding());
            let width = w.pixel_snap(label) + snap(metrics::OPTION_PAD_X) * 2.;
            let base = snap(metrics::MENU_PAD) * 2.;
            (
                padding,
                snap(metrics::OPTION_GAP),
                snap(metrics::OPTION_HEIGHT),
                width.min(snap(metrics::MENU_MAX_WIDTH) - base) + padding * 2.,
                snap(metrics::MENU_MAX_HEIGHT) - base,
            )
        };
        let edge = w.pixel_snap(px(1.)) * 2.;
        MenuBox {
            width: width + edge,
            pad,
            gap,
            slot,
            edges: pad * 2. + edge,
            limit,
        }
    }

    pub(in crate::ui) fn menu_choice(
        &self,
        id: impl Into<ElementId>,
        label: SharedString,
        checked: bool,
        wrapped: bool,
    ) -> Stateful<Div> {
        let caption = div().min_w_0().when_else(
            wrapped,
            |d| d.whitespace_normal().child(label.clone()),
            |d| d.child(faded(label.clone())),
        );
        let content = shared::menu_option(caption, checked.then(|| self.menu_mark()));
        self.settings_option(id, content)
            .role(Role::MenuItemRadio)
            .aria_label(label)
            .aria_selected(checked)
            .aria_toggled(checked.into())
    }

    pub(super) fn settings_option(&self, id: impl Into<ElementId>, content: Div) -> Stateful<Div> {
        row()
            .id(id)
            .group("settings-option")
            .flex_none()
            .min_w_0()
            .w_full()
            .child(
                row()
                    .id("option-paint")
                    .flex_1()
                    .min_w_0()
                    .px(rems(metrics::OPTION_PAD_X / 16.))
                    .rounded(self.control_radius())
                    .group_active("settings-option", |d| d.bg(rgb(theme().menu_hover)))
                    .child(content),
            )
    }

    pub(in crate::ui) fn close_choice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.motion_menu = None;
        if self.show_search {
            self.show_search = false;
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
            self.search.marked = None;
            self.root.focus(w, cx);
        }
        cx.notify();
    }

    fn choice_field(&self) -> Option<(&'static dyn choices::Choice, usize)> {
        match self.settings_nav.page {
            Page::Tab(Tab::Chat) => Some((choices::SEND, 0)),
            Page::Tab(Tab::Appearance) => Some((
                *choices::APPEARANCE.get(self.choice_index)?,
                self.choice_index,
            )),
            Page::Widget(widget, Some(i)) => Some((*choices::for_widget(widget).get(i)?, i + 1)),
            _ => None,
        }
    }

    pub(in crate::ui) fn setting_keys(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel != Some(Panel::Appearance)
            || self.motion_menu.is_none()
            || !self.show_search
            || self.search.marked.is_some()
        {
            return;
        }
        let Some((field, _)) = self.choice_field() else {
            return;
        };
        if !metrics::searchable(field.len()) {
            return;
        }
        let rows = choices::matching(field, &self.search.text);
        let Some(at) = choices::cursor(
            &rows,
            field.current(&self.look),
            &self.search.text,
            self.choice_cursor,
        ) else {
            return;
        };
        let count = rows.len();
        let row = match key {
            "enter" => {
                self.close_choice(w, cx);
                self.apply_selection(field, rows[at], cx);
                return;
            }
            "up" => (at + count - 1) % count,
            "down" => (at + 1) % count,
            "pageup" => at.saturating_sub(picker::VISIBLE),
            "pagedown" => (at + picker::VISIBLE).min(count - 1),
            _ => return,
        };
        self.choice_cursor = Some(rows[row]);
        self.settings_nav.menu.scroll_to_item(row);
        cx.notify();
    }

    pub(in crate::ui) fn motion_options(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let owner = self.settings_nav.page;
        if owner == Page::Tab(Tab::Providers) {
            return self.effort_options(frame, w, cx);
        }
        let Some((field, key)) = self.choice_field() else {
            return div();
        };
        let searchable = metrics::searchable(field.len());
        let query = if searchable {
            self.search.text.as_str()
        } else {
            ""
        };
        let rows = choices::matching(field, query);
        let selected = field.current(&self.look);
        let cursor = choices::cursor(&rows, selected, query, self.choice_cursor);
        let opening = self.motion_anchor.clone();
        let revision = self.search.text_revision();
        let natural = (0..field.len())
            .map(|i| Self::option_width(field.label(i).into(), w))
            .max()
            .unwrap_or_default();
        self.settings_popup(
            frame,
            w,
            cx,
            (key, field.title(), rows.len(), natural),
            cursor,
            searchable,
            |row, height, wrapped| {
                let opening = opening.clone();
                let i = rows[row];
                let checked = i == selected;
                let label = field.label(i);
                let item = if let Some(height) = height {
                    let highlighted =
                        cursor == Some(row) && self.show_search && self.focus.is_focused(w);
                    let caption = div().min_w_0().when_else(
                        wrapped,
                        |d| d.whitespace_normal().child(label),
                        |d| d.child(faded(label)),
                    );
                    picker::choice(
                        i,
                        height,
                        label.into(),
                        caption,
                        checked.then(|| self.menu_mark()),
                        || self.picker_cursor(highlighted),
                    )
                    .flex_none()
                    .when(wrapped, |d| d.h_auto().min_h(height).py_1())
                } else {
                    self.menu_choice(("choice", i), label.into(), checked, wrapped)
                };
                item.on_click(cx.listener(move |chat, _, w, cx| {
                    cx.stop_propagation();
                    if chat.owns_settings_menu(owner, &opening)
                        && chat.search.text_revision() == revision
                    {
                        chat.close_choice(w, cx);
                        chat.apply_selection(field, i, cx);
                    }
                }))
            },
        )
    }
    pub(super) fn settings_popup(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
        (key, title, len, natural): (usize, &'static str, usize, Pixels),
        selected: Option<usize>,
        searchable: bool,
        item: impl Fn(usize, Option<Pixels>, bool) -> Stateful<Div>,
    ) -> Div {
        let owner = self.settings_nav.page;
        let MenuBox {
            width: preferred_width,
            pad,
            gap,
            slot,
            edges,
            limit,
        } = self.menu_box(w, natural, searchable);
        let picker_height = searchable.then_some(slot);
        let header = if searchable {
            w.pixel_snap(px(metrics::FACE_HEIGHT))
                + w.pixel_snap(rems(metrics::PICKER_GAP / 16.).to_pixels(w.rem_size()))
        } else {
            px(0.)
        };
        let outer = edges + header;
        let content_height = slot * len.max(1) + gap * len.saturating_sub(1);
        let preferred = size(preferred_width, content_height.min(limit) + outer);
        let opening = self.motion_anchor.clone();
        let mut safe = safe_area(w);
        safe.bottom = safe
            .bottom
            .max(px(gpui_mobile::keyboard_height() / w.scale_factor()));
        // Choose a side against a full page. Typing must not move the search field
        // from above the trigger to below it as the result count changes.
        let full = if searchable {
            size(preferred_width, limit + outer)
        } else {
            preferred
        };
        let (width, left, room, offset, up) =
            fit_menu(full, slot + outer, opening.get(), w.viewport_size(), safe);
        let ideal = w.pixel_snap(natural) + w.pixel_snap(px(metrics::OPTION_PAD_X)) * 2. + edges;
        let wrapped = owner == Page::Tab(Tab::Providers) || width < ideal;
        let height = preferred.height.min(room);
        let scrollable = wrapped || content_height + outer > height;
        let scroll = &self.settings_nav.menu;
        let viewport = (height - outer).max(px(0.));
        // Fixed-height pickers can jump immediately. Wrapped labels have
        // variable heights: let GPUI reveal the actual row after the first
        // layout. Never reapply the initial position on subsequent swipes.
        if !frame.closing
            && scrollable
            && scroll.bounds().is_empty()
            && let Some(i) = selected.filter(|&i| i < len)
        {
            if wrapped {
                let scroll = scroll.clone();
                let view = cx.weak_entity();
                w.on_next_frame(move |_, cx| {
                    if scroll.bounds_for_item(i).is_some() {
                        scroll.scroll_to_item(i);
                        let _ = view.update(cx, |_, cx| cx.notify());
                    }
                });
            } else {
                let bottom = (slot + gap) * i + slot;
                scroll.set_offset(point(px(0.), (viewport - bottom).min(px(0.))));
            }
        }
        // Keep the only outline and all four insets stationary. A fitting
        // menu has no scroll container (and no padding-induced overscroll).
        let items = col()
            .id(("settings-options", key))
            .role(if picker_height.is_some() {
                Role::ListBox
            } else {
                Role::Menu
            })
            .aria_label(title)
            .min_h_0()
            .max_h((room - outer).max(px(0.)).min(limit))
            .min_w_0()
            .gap(gap)
            .when(scrollable, |d| d.overflow_y_scroll().track_scroll(scroll))
            .when(len == 0, |d| {
                d.child(
                    row()
                        .h(slot)
                        .px_2()
                        .text_color(rgb(theme().quiet))
                        .child(metrics::NO_MATCHES),
                )
            })
            .children((0..len).map(|i| item(i, picker_height, wrapped)));
        let body = if searchable {
            picker::body()
                .min_h_0()
                .child(picker::header().flex_none().child(self.picker_search_field(
                    Panel::Appearance,
                    metrics::SEARCH,
                    w,
                    cx,
                )))
                .child(
                    col()
                        .relative()
                        .min_h_0()
                        .overflow_hidden()
                        .child(items)
                        .when(scrollable, |d| {
                            d.child(fades::panel(scroll.clone(), theme().popover))
                        }),
                )
                .capture_key_down(cx.listener(|chat, key: &KeyDownEvent, w, cx| {
                    if chat.show_search
                        && !key.keystroke.modifiers.modified()
                        && chat.search.marked.is_none()
                        && matches!(
                            key.keystroke.key.as_str(),
                            "up" | "down" | "pageup" | "pagedown" | "enter"
                        )
                    {
                        chat.setting_keys(&key.keystroke.key, w, cx);
                        cx.stop_propagation();
                    }
                }))
        } else {
            col().min_h_0().child(items)
        };
        let menu = shared::popup(
            col(),
            shared::PopupKind::Selector,
            rgb(theme().popover).into(),
            rgb(theme().ink).into(),
            self.corners(),
        )
        .flex_none()
        .w(width)
        .max_h(room.min(limit + outer))
        .when(!wrapped, |d| d.h(height))
        .overflow_hidden()
        .p(pad)
        .text_sm()
        .line_height(px(20.))
        .occlude()
        .child(body)
        .when(frame.closing, |d| {
            d.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .capture_any_mouse_down(|_, win, cx| {
                        win.prevent_default();
                        cx.stop_propagation();
                    })
                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            )
        });
        col()
            .absolute()
            .inset_0()
            .pl(left)
            .when(up, |d| d.justify_end().pb(offset))
            .when(!up, |d| d.pt(offset))
            .when(!frame.closing, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .id("motion-dismiss")
                        .occlude()
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            cx.stop_propagation();
                            if chat.owns_settings_menu(owner, &opening) {
                                chat.close_choice(w, cx);
                            }
                        })),
                )
            })
            .when(width > px(0.) && height > px(0.), |d| {
                // Fade the complete stationary outline and body, including
                // the inert exit above. No expanding clip or moving edge.
                d.child(shared::popup_fade(menu.relative(), frame.opacity))
            })
    }
}
