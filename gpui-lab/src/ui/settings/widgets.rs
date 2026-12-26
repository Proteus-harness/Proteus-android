//! Visibility and pinning stay on the widget row. Hold and drag in chat to move it.
use super::*;
use crate::layout::Layout;

fn name(widget: Widget) -> &'static str {
    match widget {
        Widget::Model => "Модель",
        Widget::Usage => "Cache hit и токены",
        Widget::Speed => "Скорость",
        Widget::Context => "Контекст",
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
