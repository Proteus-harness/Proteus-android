//! Desktop's settings surfaces, with a horizontal page bar on narrow phones.
use super::*;
use crate::appearance::tick;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Chat,
    Interface,
    Widgets,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Control {
    Radius,
    Scale,
    Font,
    Effort,
}

fn section(name: &'static str) -> Div {
    shared::section()
        .flex_none()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
}
fn setting(name: &str) -> Div {
    shared::setting_row()
        .items_center()
        .min_h(px(42.))
        .gap_2()
        .child(div().flex_1().min_w_0().child(name.to_owned()))
}
fn toggle(on: bool, radius: Pixels) -> Div {
    // Desktop Switch: 36×20 track, 16px thumb, 2px total inset on both sides.
    let radius = (radius * 0.5).min(px(10.));
    row()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .p(px(1.))
        .border_1()
        .border_color(rgb(if on { PRIMARY } else { QUIET }))
        .bg(rgb(if on { PRIMARY } else { TRACK }))
        .rounded(radius)
        .when(on, |d| d.justify_end())
        .child(
            div()
                .size(px(16.))
                .rounded((radius - px(2.)).max(px(0.)))
                .bg(rgb(if on { BG } else { QUIET })),
        )
}
impl Chat {
    fn card(&self) -> Div {
        shared::card(self.corners()).bg(rgb(GROUP)).flex_none()
    }
    fn flag(
        &self,
        name: &'static str,
        on: bool,
        update: fn(&mut Appearance),
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        setting(name)
            .id(name)
            .aria_label(name)
            .active(|d| d.bg(rgb(HOVER)))
            .child(toggle(on, self.corners()))
            .on_click(cx.listener(move |chat, _, _, cx| {
                update(&mut chat.look);
                if let Some(view) = &chat.thinking {
                    view.update(cx, |activity, cx| {
                        activity.animate = chat.look.animations;
                        cx.notify();
                    });
                }
                if chat.look.autoscroll != chat.list.is_following_tail() && name == "Автопрокрутка"
                {
                    chat.list.set_follow_mode(if chat.look.autoscroll {
                        FollowMode::Tail
                    } else {
                        FollowMode::Normal
                    });
                }
                chat.persist();
                chat.list.remeasure();
                cx.notify();
            }))
    }
    fn chat_options(&self, cx: &Context<Self>) -> Div {
        let mut fields = self.card().relative();
        let mut order = self.look.clone();
        if let Some((from, to)) = self.reorder {
            order.move_field(from, to);
        }
        for (i, field) in order.order.iter().copied().enumerate() {
            let name = field.title();
            fields = fields.child(
                setting(name)
                    .id(("stamp", field as usize))
                    .aria_label(name)
                    .h(px(44.))
                    .when(self.reorder.is_some_and(|(_, at)| at == i), |d| {
                        d.bg(rgb(EDGE))
                    })
                    .active(|d| d.bg(rgb(HOVER)))
                    .child(toggle(self.look.enabled(field), self.corners()))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        let v = chat.look.toggle(field);
                        *v = !*v;
                        chat.persist();
                        chat.list.remeasure();
                        cx.notify();
                    })),
            );
        }
        let entity = cx.entity();
        fields = fields.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, win, _| {
                    let clip = win.content_mask().bounds;
                    win.on_mouse_event(move |event: &LongPressEvent, phase, win, cx| {
                        if !phase.bubble()
                            || (event.phase == TouchPhase::Started
                                && (!clip.contains(&event.start_position)
                                    || !bounds.contains(&event.start_position)))
                        {
                            return;
                        }
                        if event.phase == TouchPhase::Started {
                            win.capture_long_press(&entity);
                        }
                        if !win.has_long_press_capture(&entity) {
                            return;
                        }
                        let index = |p: Point<Pixels>| {
                            ((p.y - bounds.top()) / px(44.)).floor().clamp(0., 5.) as usize
                        };
                        entity.update(cx, |chat, cx| {
                            match event.phase {
                                TouchPhase::Started | TouchPhase::Moved => {
                                    chat.reorder =
                                        Some((index(event.start_position), index(event.position)))
                                }
                                TouchPhase::Ended => {
                                    if let Some((from, _)) = chat.reorder.take() {
                                        if bounds.contains(&event.position) {
                                            chat.look.move_field(from, index(event.position));
                                            chat.persist();
                                            chat.list.remeasure();
                                        }
                                    }
                                }
                                TouchPhase::Cancelled => chat.reorder = None,
                            }
                            cx.notify();
                        });
                        win.prevent_default();
                        cx.stop_propagation();
                    });
                },
            )
            .absolute()
            .inset_0(),
        );
        col()
            .gap(px(22.))
            .child(
                section("Диалог").child(
                    self.card()
                        .child(self.numeric(
                            "Размер текста",
                            Control::Font,
                            12,
                            22,
                            self.look.text_size as usize,
                            "px",
                            cx,
                        ))
                        .child(self.flag(
                            "Компактные цепочки инструментов",
                            self.look.compact_tools,
                            |v| v.compact_tools = !v.compact_tools,
                            cx,
                        ))
                        .child(self.flag(
                            "Автопрокрутка",
                            self.look.autoscroll,
                            |v| v.autoscroll = !v.autoscroll,
                            cx,
                        )),
                ),
            )
            .child(
                section("Подпись ответа")
                    .child(
                        small()
                            .text_color(rgb(QUIET))
                            .child("Удерживайте строку и перетащите её, чтобы изменить порядок."),
                    )
                    .child(fields),
            )
    }
    fn interface_options(&self, cx: &Context<Self>) -> Div {
        col()
            .gap(px(22.))
            .child(
                section("Интерфейс").child(
                    self.card()
                        .child(self.numeric(
                            "Скругление углов",
                            Control::Radius,
                            0,
                            32,
                            self.look.corners as usize,
                            "px",
                            cx,
                        ))
                        .child(self.numeric(
                            "Размер виджетов",
                            Control::Scale,
                            80,
                            125,
                            (self.look.scale * 100.).round() as usize,
                            "%",
                            cx,
                        ))
                        .child(self.flag(
                            "Анимации",
                            self.look.animations,
                            |v| v.animations = !v.animations,
                            cx,
                        )),
                ),
            )
            .child(
                section("Предпросмотр").child(
                    self.card()
                        .p_3()
                        .gap_2()
                        .child(
                            row().justify_end().child(
                                shared::user_surface(
                                    "preview-bubble".into(),
                                    rgb(FIELD).into(),
                                    rgb(INK).into(),
                                    self.corners(),
                                )
                                .child("Проверь историю на телефоне"),
                            ),
                        )
                        .child(
                            small()
                                .text_size(px(14. * self.look.scale))
                                .child("264 TPS"),
                        ),
                ),
            )
    }
    fn widget_options(&self, cx: &Context<Self>) -> Div {
        let mut group = section("Виджеты").child(small().text_color(rgb(QUIET)).child(
            "Для переноса удерживайте виджет в чате. Закреплённые виджеты остаются на месте.",
        ));
        for (i, p) in self.look.widgets.0.iter().copied().enumerate() {
            let (title, glyph) = match p.widget {
                Widget::Model => ("Model", "settings-2"),
                Widget::Usage => ("Объём", "chart-column"),
                Widget::Speed => ("Скорость (TPS)", "gauge"),
            };
            let lane = match p.lane {
                Lane::Dock => "Над полем ввода",
                Lane::Controls => "В поле ввода",
                Lane::Header => "Верхняя панель",
            };
            let side = if p.end { "справа" } else { "слева" };
            group = group.child(
                self.card().child(
                    shared::setting_row()
                        .items_center()
                        .gap_2()
                        .py_2()
                        .child(icon(glyph, 18., INK))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(title)
                                .child(small().child(format!("{lane} · {side}"))),
                        )
                        .child(
                            button(
                                ("pin", i),
                                if p.pinned {
                                    "Открепить"
                                } else {
                                    "Закрепить"
                                },
                            )
                            .when(p.pinned, |d| d.bg(rgb(EDGE)))
                            .child(icon("pin", 16., if p.pinned { BLUE } else { DIM }))
                            .on_click(cx.listener(
                                move |chat, _, _, cx| {
                                    chat.look.widgets.0[i].pinned = !p.pinned;
                                    chat.persist();
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(("visible", i), title)
                                .child(toggle(p.visible, self.corners()))
                                .on_click(cx.listener(move |chat, _, _, cx| {
                                    chat.look.widgets.0[i].visible = !p.visible;
                                    chat.persist();
                                    cx.notify();
                                })),
                        ),
                ),
            );
        }
        group.child(
            action("reset-layout", "Вернуть исходное расположение")
                .text_color(rgb(BLUE))
                .on_click(cx.listener(|chat, _, _, cx| {
                    chat.look.widgets = Default::default();
                    chat.persist();
                    cx.notify()
                })),
        )
    }
    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let pages = [
            (Page::Chat, "Чат", "message-square"),
            (Page::Interface, "Внешний вид", "palette"),
            (Page::Widgets, "Виджеты", "blocks"),
        ];
        let nav = row()
            .flex_none()
            .id("pages")
            .overflow_x_scroll()
            .px_2()
            .gap_0p5()
            .children(pages.into_iter().map(|(page, name, glyph)| {
                let active = self.page == page;
                button(("page", page as usize), name)
                    .relative()
                    .px(px(10.))
                    .gap(px(6.))
                    .when(active, |d| {
                        d.child(shared::tab_surface(self.corners() * 0.5).bg(rgb(TAB)))
                    })
                    .child(icon(glyph, 15., if active { INK } else { QUIET }))
                    .child(
                        div()
                            .relative()
                            .text_color(rgb(if active { INK } else { QUIET }))
                            .child(name),
                    )
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        chat.page = page;
                        chat.slider = None;
                        chat.reorder = None;
                        cx.notify();
                    }))
            }));
        let body = match self.page {
            Page::Chat => self.chat_options(cx),
            Page::Interface => self.interface_options(cx),
            Page::Widgets => self.widget_options(cx),
        };
        let content = col()
            .w_full()
            .max_w(px(752.))
            .flex_none()
            .p_4()
            .gap(px(22.))
            .child(body.flex_none())
            .when(self.paired && self.page == Page::Interface, |d| {
                d.child(
                    section("Подключение").child(
                        self.card().child(
                            line("unpair", "Отвязать устройство")
                                .child(icon("unlink", 16., RED))
                                .child(div().text_color(rgb(RED)).child("Отвязать устройство"))
                                .on_click(
                                    cx.listener(|chat, _, w, cx| chat.open(Panel::Forget, w, cx)),
                                ),
                        ),
                    ),
                )
            })
            .when(self.demo && self.page == Page::Chat, |d| {
                d.child(
                    action("close-example", "Выйти из примера")
                        .bg(rgb(FIELD))
                        .on_click(cx.listener(|chat, _, w, cx| {
                            chat.dismiss(w, cx);
                            chat.back(w, cx);
                        })),
                )
            });
        col()
            .flex_1()
            .min_h_0()
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                row()
                    .h(px(44.))
                    .flex_none()
                    .child(
                        button("back", "Назад")
                            .child(icon("chevron-left", 20., QUIET))
                            .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
                    )
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Настройки"),
                    ),
            )
            .child(nav)
            .child(
                col()
                    .id(("settings", self.page as usize))
                    .bg(rgb(BG))
                    .items_center()
                    .rounded_t(self.corners())
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
    #[allow(clippy::too_many_arguments)]
    fn numeric(
        &self,
        title: &'static str,
        control: Control,
        min: usize,
        max: usize,
        value: usize,
        unit: &str,
        cx: &Context<Self>,
    ) -> Div {
        let pos = self.scrub(control).unwrap_or(value - min).min(max - min);
        setting(title).child(
            row()
                .w(relative(0.53))
                .min_w(px(116.))
                .gap_1()
                .child(self.track(control, Some(pos), max - min + 1, cx))
                .child(
                    div()
                        .flex_none()
                        .min_w(px(46.))
                        .text_right()
                        .child(format!("{} {unit}", pos + min)),
                ),
        )
    }
    pub(super) fn scrub(&self, control: Control) -> Option<usize> {
        self.slider
            .filter(|(key, _)| *key == control)
            .map(|(_, pos)| pos)
    }
    fn adjust(
        &mut self,
        key: Control,
        phase: TouchPhase,
        n: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match phase {
            TouchPhase::Cancelled => self.slider = None,
            TouchPhase::Moved | TouchPhase::Started => self.slider = Some((key, n)),
            TouchPhase::Ended => {
                self.slider = None;
                match key {
                    Control::Radius => self.look.corners = n as f32,
                    Control::Scale => self.look.scale = (n + 80) as f32 / 100.,
                    Control::Font => self.look.text_size = (n + 12) as u8,
                    Control::Effort => {
                        self.choose_option("reasoning_effort", n, w, cx);
                        return;
                    }
                }
                self.persist();
                self.list.remeasure();
            }
        }
        cx.notify();
    }
    // The same 28/3/22 pill geometry as Desktop's declarative/steps.rs,
    // or the narrow 4/3/14 compact track from gpui-component/slider.rs.
    pub(super) fn track(
        &self,
        key: Control,
        pos: Option<usize>,
        count: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let entity = cx.entity();
        let pill = key == Control::Effort;
        let radius = self.corners() * 0.5;
        div()
            .flex_1()
            .id(("track", key as usize))
            .min_w_0()
            .h(px(42.))
            .relative()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, _| {
                        let edge = if pill { px(14.) } else { px(2.) };
                        let width = (b.size.width - edge * 2.).max(px(1.));
                        let at = |i: usize| {
                            b.left()
                                + edge
                                + width * (i as f32 / count.saturating_sub(1).max(1) as f32)
                        };
                        let middle = b.center().y;
                        let mut bar = |x: Pixels,
                                       y: Pixels,
                                       width: Pixels,
                                       height: Pixels,
                                       r: Pixels,
                                       color: u32| {
                            w.paint_quad(
                                fill(
                                    Bounds::new(point(x, y - height * 0.5), size(width, height)),
                                    rgb(color),
                                )
                                .corner_radii(r),
                            );
                        };
                        if pill {
                            bar(b.left(), middle, b.size.width, px(28.), radius, EDGE);
                            if let Some(n) = pos {
                                bar(
                                    b.left(),
                                    middle,
                                    at(n) - b.left() + edge,
                                    px(28.),
                                    radius,
                                    PROGRESS,
                                );
                            }
                            for n in 0..count {
                                if Some(n) != pos {
                                    bar(
                                        at(n) - px(1.),
                                        middle,
                                        px(2.),
                                        px(10.),
                                        px(0.),
                                        if pos.is_some_and(|i| i > n) {
                                            TRACK
                                        } else {
                                            QUIET
                                        },
                                    );
                                }
                            }
                            if let Some(n) = pos {
                                bar(
                                    at(n) - px(11.),
                                    middle,
                                    px(22.),
                                    px(22.),
                                    (radius - px(3.)).max(px(0.)),
                                    0x494c5b,
                                );
                            }
                        } else {
                            let x = at(pos.unwrap_or(0));
                            bar(b.left(), middle, b.size.width, px(4.), px(2.), TRACK);
                            bar(b.left(), middle, x - b.left(), px(4.), px(2.), DIM);
                            bar(x - px(1.5), middle, px(3.), px(14.), px(1.5), THUMB);
                        }
                        let clip = w.content_mask().bounds;
                        w.on_mouse_event(move |e: &TouchDragEvent, phase, w, cx| {
                            if !phase.bubble()
                                || !b.contains(&e.start_position)
                                || !clip.contains(&e.start_position)
                            {
                                return;
                            }
                            let index = tick((e.position.x - b.left() - edge) / width, count);
                            entity.update(cx, |chat, cx| chat.adjust(key, e.phase, index, w, cx));
                            w.prevent_default();
                            cx.stop_propagation();
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}
