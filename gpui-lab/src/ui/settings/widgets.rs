//! Visibility and pinning stay on the widget row. Hold and drag in chat to move it.
use super::*;
use crate::layout::Layout;

pub(super) fn name(widget: Widget) -> &'static str {
    match widget {
        Widget::Model => "Модель",
        Widget::Usage => "Cache hit и токены",
        Widget::Speed => "Скорость",
        Widget::Context => "Контекст",
        Widget::Quota => "Лимиты модели",
    }
}

impl Chat {
    pub(super) fn widget_options(&self, cx: &Context<Self>) -> Div {
        let mut rows = self
            .card()
            .child(self.numeric("Масштаб", Control::Scale, cx));
        // Dragging in chat changes placement, never the order of settings.
        for (widget, glyph) in [
            (Widget::Model, "settings-2"),
            (Widget::Usage, "chart-column"),
            (Widget::Speed, "gauge"),
            (Widget::Context, "database"),
            (Widget::Quota, "gauge"),
        ] {
            let placement = self.look.widgets.entry(widget);
            let title = name(widget);
            // Widget scale belongs to the preview and the dock, not form labels.
            let caption = row()
                .min_h(px(44.))
                .flex_1()
                .flex_basis(px(148.))
                .max_w_full()
                .min_w_0()
                .gap_2()
                .child(icon(glyph, 16., QUIET))
                .child(div().flex_1().min_w_0().child(title));
            let caption = caption.id(("widget-settings", widget as usize)).when(
                widget != Widget::Model,
                |d| {
                    d.role(Role::Button)
                        .aria_label(title)
                        .rounded(self.control_radius())
                        .active(|d| d.bg(rgb(HOVER)))
                        .child(icon("chevron-right", 14., DIM))
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            if chat.settings_idle(Page::Root) {
                                chat.settings_page(Page::Widget(widget, None), cx);
                            }
                        }))
                },
            );
            let pin = self.button(
                ("pin-widget", widget as usize),
                &format!(
                    "{}: {title}",
                    if placement.pinned {
                        "Открепить"
                    } else {
                        "Закрепить"
                    }
                ),
            )
            .size(px(44.))
            .aria_toggled(placement.pinned.into())
            .when(placement.pinned, |d| d.bg(choice_fill()))
            .child(icon(
                "pin",
                16.,
                if placement.pinned { BLUE } else { QUIET },
            ))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.settings_idle(Page::Root) {
                    let p = chat.look.widgets.entry_mut(widget);
                    p.pinned = !p.pinned;
                    chat.persist();
                    cx.notify();
                }
            }));
            let switch = self.button(
                ("visible", widget as usize),
                &format!("Показывать: {title}"),
            )
            .role(Role::Switch)
            .aria_toggled(placement.visible.into())
            .size(px(44.))
            .justify_end()
            .child(toggle(placement.visible, self.radii(), cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.settings_idle(Page::Root) {
                    let p = chat.look.widgets.entry_mut(widget);
                    p.visible = !p.visible;
                    chat.persist();
                    cx.notify();
                }
            }));
            rows = rows.child(cell(
                shared::setting_row()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap_x_2()
                    .child(caption)
                    .child(row().flex_1().flex_basis(px(96.)).min_w_0().flex_wrap()
                        .justify_end().gap_2().child(pin).child(switch)),
                true,
            ));
        }
        let changed = self.look.widgets != Layout::default();
        shared::section()
            .flex_none()
            .child(
                row()
                    .min_h(px(44.))
                    .justify_between()
                    .child(heading("Виджеты").min_w_0())
                    .when(changed, |d| {
                        d.child(self.reset_mark(
                            "reset-layout",
                            "Расположение виджетов",
                            cx,
                            |chat, cx| {
                                chat.look.widgets = Layout::default();
                                chat.persist();
                                cx.notify();
                            },
                        ))
                    }),
            )
            .child(rows)
    }
}

use crate::indicators::Preferences;

impl Chat {
    // Keep variant-specific settings out of the scrollable list of widgets.
    // The preview reads the very same measurement and format as the dock.
    pub(super) fn widget_preferences(&self, widget: Widget, cx: &Context<Self>) -> Div {
        let mut page = col().gap_4();
        let turn = self
            .thread
            .tail
            .live_usage
            .as_ref()
            .or_else(|| self.thread.last_turn());
        if self.demo || self.active.is_some() {
            page = page.child(
                self.card().child(
                    row()
                        .min_h(px(48.))
                        .px_3()
                        .justify_center()
                        .child(self.badge_face(widget, turn)),
                ),
            );
        }
        let mut controls = self.card();
        for (i, &field) in choices::for_widget(widget).iter().enumerate() {
            controls = controls.child(cell(self.selector(i, field, cx), i > 0));
        }
        if widget == Widget::Quota {
            let name = "Скрывать нулевой баланс кредитов";
            controls = controls.child(cell(
                self.switch_row(
                    switch_line(name, false).id("zero-credits"),
                    name,
                    self.look.indicators.hide_zero_credits,
                    Preferences::default().hide_zero_credits,
                    cx,
                    |chat, value| chat.look.indicators.hide_zero_credits = value,
                ),
                true,
            ));
        }
        page.child(controls)
    }
}
