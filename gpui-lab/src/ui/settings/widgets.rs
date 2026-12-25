//! A switch changes visibility. The rest of the row opens the widget's own
//! settings. A missing measurement never removes a widget from this list.
use super::*;
use crate::layout::Layout;

pub(super) fn name(widget: Widget) -> &'static str {
    match widget {
        Widget::Model => "Модель",
        Widget::Usage => "Токены",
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
                .id(("widget-settings", widget as usize))
                .aria_label(format!("Настроить: {title}"))
                .min_h(px(44.))
                .flex_1()
                .min_w_0()
                .pl_4()
                .pr_2()
                .gap_2()
                .active(|d| d.bg(rgb(HOVER)))
                .child(icon(glyph, 16. * scale, QUIET))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14. * scale))
                        .child(title),
                )
                .when(placement.pinned, |d| d.child(icon("pin", 13., DIM)))
                .child(icon("chevron-right", 14., DIM))
                .on_click(cx.listener(move |chat, _, _, cx| {
                    chat.settings_page(Page::Widget(widget), cx);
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
            rows = rows.child(cell(row().child(caption).child(switch), true));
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

    pub(super) fn widget_detail(&self, widget: Widget, cx: &Context<Self>) -> Div {
        let p = self.look.widgets.entry(widget);
        let mut places = self.card();
        for (i, (lane, title)) in [
            (Lane::Header, "Верхняя панель"),
            (Lane::Dock, "Над полем ввода"),
            (Lane::Controls, "В поле ввода"),
        ]
        .into_iter()
        .enumerate()
        {
            places = places.child(cell(
                self.position_row(widget, title, Some(lane), None, cx),
                i > 0,
            ));
        }
        let mut sides = self.card();
        for (end, title) in [(false, "Слева"), (true, "Справа")] {
            sides = sides.child(cell(
                self.position_row(widget, title, None, Some(end), cx),
                end,
            ));
        }
        col()
            .gap_5()
            .child(section("Расположение").child(places))
            .child(section("Выравнивание").child(sides))
            .child(
                self.card().child(
                    setting("Закрепить виджет")
                        .id("pin-widget")
                        .aria_label("Закрепить виджет")
                        .active(|d| d.bg(rgb(HOVER)))
                        .child(toggle(p.pinned, self.corners(), cx))
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            if chat.on_settings_page(Page::Widget(widget)) {
                                let p = chat.look.widgets.entry_mut(widget);
                                p.pinned = !p.pinned;
                                chat.persist();
                                cx.notify();
                            }
                        })),
                ),
            )
    }

    fn position_row(
        &self,
        widget: Widget,
        title: &'static str,
        lane: Option<Lane>,
        end: Option<bool>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.look.widgets.entry(widget);
        let selected = lane.is_none_or(|l| p.lane == l) && end.is_none_or(|e| p.end == e);
        setting(title)
            .id(title)
            .aria_label(title)
            .active(|d| d.bg(rgb(HOVER)))
            .when(selected, |d| d.child(icon("check", 16., BLUE)))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if !chat.on_settings_page(Page::Widget(widget)) {
                    return;
                }
                let p = chat.look.widgets.entry(widget);
                chat.look.widgets.set_position(
                    widget,
                    lane.unwrap_or(p.lane),
                    end.unwrap_or(p.end),
                );
                chat.persist();
                cx.notify();
            }))
    }
}
