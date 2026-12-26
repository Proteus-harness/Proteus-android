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
            let scale = self.widget_scale();
            let caption = row()
                .min_h(px(44.))
                .flex_1()
                .min_w_0()
                .pl_4()
                .pr_2()
                .gap_2()
                .child(icon(glyph, 16. * scale, QUIET))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14. * scale))
                        .child(title),
                );
            let caption = caption.id(("widget-settings", widget as usize)).when(
                widget != Widget::Model,
                |d| {
                    d.aria_label(title)
                        .active(|d| d.bg(rgb(HOVER)))
                        .child(icon("chevron-right", 14., DIM))
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            if chat.on_settings_page(Page::Root) {
                                chat.settings_page(Page::Widget(widget), cx);
                            }
                        }))
                },
            );
            let pin = button(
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
            .child(icon(
                "pin",
                16.,
                if placement.pinned { BLUE } else { QUIET },
            ))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.on_settings_page(Page::Root) {
                    let p = chat.look.widgets.entry_mut(widget);
                    p.pinned = !p.pinned;
                    chat.persist();
                    cx.notify();
                }
            }));
            let switch = button(
                ("visible", widget as usize),
                &format!("Показывать: {title}"),
            )
            .h(px(44.))
            .pl_3()
            .pr_4()
            .child(toggle(placement.visible, self.corners(), cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if chat.on_settings_page(Page::Root) {
                    let p = chat.look.widgets.entry_mut(widget);
                    p.visible = !p.visible;
                    chat.persist();
                    cx.notify();
                }
            }));
            rows = rows.child(cell(row().child(caption).child(pin).child(switch), true));
        }
        let changed = self.look.widgets != Layout::default();
        shared::section()
            .flex_none()
            .child(
                row()
                    .h(px(32.))
                    .justify_between()
                    .child(heading("Виджеты"))
                    .when(changed, |d| {
                        d.child(
                            button("reset-layout", "Сбросить расположение виджетов")
                                .min_h(px(32.))
                                .child(icon("rotate-cw", 15., QUIET))
                                .on_click(cx.listener(|chat, _, _, cx| {
                                    if chat.on_settings_page(Page::Root) {
                                        chat.look.widgets = Layout::default();
                                        chat.persist();
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .child(rows)
    }
}

use crate::indicators::{Preferences, Ring, Usage};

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
        let empty = |field: fn(&mut Preferences) -> &mut bool| {
            self.widget_choice(
                "При отсутствии данных",
                &[(true, "Скрывать"), (false, "Показывать")],
                field,
                cx,
            )
        };
        let ring = |field: fn(&mut Preferences) -> &mut Ring| {
            self.widget_choice(
                "Вид индикатора",
                &[
                    (Ring::RingNumber, "Кольцо с числом"),
                    (Ring::Ring, "Только кольцо"),
                    (Ring::Number, "Только процент"),
                ],
                field,
                cx,
            )
        };
        match widget {
            Widget::Model => page,
            Widget::Context => page
                .child(empty(|p| &mut p.hide_empty_context))
                .child(ring(|p| &mut p.context)),
            Widget::Quota => page
                .child(empty(|p| &mut p.hide_empty_quota))
                .child(ring(|p| &mut p.quota))
                .child(
                    self.card().child(
                        setting("Скрывать нулевой баланс кредитов")
                            .id("zero-credits")
                            .active(|d| d.bg(rgb(HOVER)))
                            .child(toggle(
                                self.look.indicators.hide_zero_credits,
                                self.corners(),
                                cx,
                            ))
                            .on_click(cx.listener(|chat, _, _, cx| {
                                if chat.on_settings_page(Page::Widget(Widget::Quota)) {
                                    let hide = &mut chat.look.indicators.hide_zero_credits;
                                    *hide = !*hide;
                                    chat.persist();
                                    cx.notify();
                                }
                            })),
                    ),
                ),
            Widget::Speed => page
                .child(self.widget_choice(
                    "Точность",
                    &[(false, "Целое число"), (true, "Один знак после запятой")],
                    |p| &mut p.decimal_speed,
                    cx,
                ))
                .child(empty(|p| &mut p.hide_empty_speed)),
            Widget::Usage => page
                .child(self.widget_choice(
                    "В строке чата",
                    &[
                        (Usage::Title, "Иконка и название"),
                        (Usage::Icon, "Только иконка"),
                        (Usage::Cache, "Cache hit"),
                        (Usage::Input, "Вход"),
                        (Usage::Output, "Выход"),
                        (Usage::All, "Все показатели"),
                    ],
                    |p| &mut p.usage,
                    cx,
                ))
                .child(self.widget_choice(
                    "Длина чисел",
                    &[(false, "Короткие (23m)"), (true, "Точные (23 000 000)")],
                    |p| &mut p.exact_tokens,
                    cx,
                ))
                .child(self.widget_choice(
                    "Все показатели",
                    &[(false, "С подписями"), (true, "Только числа")],
                    |p| &mut p.bare_tokens,
                    cx,
                )),
        }
    }

    fn widget_choice<T: Copy + Eq + 'static>(
        &self,
        title: &'static str,
        choices: &[(T, &'static str)],
        field: fn(&mut Preferences) -> &mut T,
        cx: &Context<Self>,
    ) -> Div {
        let mut snapshot = self.look.indicators;
        let current = *field(&mut snapshot);
        let default = *field(&mut Preferences::default());
        let owner = self.page;
        let choose = move |chat: &mut Chat, value: T, cx: &mut Context<Chat>| {
            if chat.on_settings_page(owner) && *field(&mut chat.look.indicators) != value {
                *field(&mut chat.look.indicators) = value;
                chat.persist();
                cx.notify();
            }
        };
        let header = row()
            .min_h(px(32.))
            .justify_between()
            .child(heading(title))
            .when(current != default, |d| {
                d.child(
                    button((title, choices.len()), "Сбросить")
                        .min_h(px(32.))
                        .child(icon("rotate-cw", 15., QUIET))
                        .on_click(cx.listener(move |chat, _, _, cx| choose(chat, default, cx))),
                )
            });
        let rows = choices.iter().enumerate().map(|(i, &(value, label))| {
            let selected = value == current;
            cell(
                setting(label)
                    .id((title, i))
                    .aria_label(label)
                    .active(|d| d.bg(rgb(HOVER)))
                    .when(selected, |d| {
                        d.bg(choice_fill()).child(icon("check", 16., BLUE))
                    })
                    .on_click(cx.listener(move |chat, _, _, cx| choose(chat, value, cx))),
                i > 0,
            )
        });
        shared::section()
            .flex_none()
            .child(header)
            .child(self.card().children(rows))
    }
}
