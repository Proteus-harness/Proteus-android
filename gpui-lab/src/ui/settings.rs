//! Desktop's settings surfaces, with a horizontal page bar on narrow phones.
use super::*;
use crate::appearance::{Motion, tick};
use std::{cell::Cell, rc::Rc};
#[path = "../../../branding/contrast.rs"]
mod contrast;
use contrast::readable_on;
include!("../../../branding/stepper.rs");

// Desktop steps.rs: composite the same Graphite tokens over the actual
// popover rather than hardcoding a different thumb on the phone.
fn effort_colors() -> Colors {
    let surface: Hsla = rgb(POPOVER).into();
    let ink: Hsla = rgb(INK).into();
    let thumb: Hsla = rgb(THUMB).into();
    let rest = surface.blend(ink.opacity(0.1));
    let fill = rest.blend(readable_on(rgb(SLIDER).into(), &[rest], ink, 3.));
    Colors {
        rest,
        fill,
        tick_on: readable_on(thumb.opacity(0.6), &[fill], surface, 3.),
        tick_off: readable_on(Hsla::from(rgb(QUIET)).opacity(0.65), &[rest], ink, 3.),
        thumb: readable_on(thumb, &[fill], surface, 3.),
    }
}

const MOTIONS: [(Motion, &str); 3] = [
    (Motion::Full, "Полные"),
    (Motion::Reduced, "Уменьшенные"),
    (Motion::Off, "Выключены"),
];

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

#[derive(Clone, Copy)]
enum TranscriptFlag {
    CompactTools,
    AutoScroll,
}

enum WidgetSetting {
    Pinned,
    Visible,
}

fn fit_motion_menu(
    anchor: Bounds<Pixels>,
    size: Size<Pixels>,
    safe: Edges<Pixels>,
) -> (Pixels, Pixels, Pixels, Pixels, bool) {
    let left_edge = (safe.left + px(8.)).min(size.width);
    let right_edge = (size.width - safe.right - px(8.)).max(left_edge);
    let width = (right_edge - left_edge).min(px(172.));
    let left = (anchor.right() - width)
        .min(right_edge - width)
        .max(left_edge);

    let top = (safe.top + px(4.)).min(size.height);
    let bottom = (size.height - safe.bottom - px(4.)).max(top);
    let above_end = (anchor.top() - px(4.)).min(bottom).max(top);
    let below_start = (anchor.bottom() + px(4.)).min(bottom).max(top);
    let above = above_end - top;
    let below = bottom - below_start;
    let up = below < px(138.) && above > below;

    // Keep the anchor relationship where it fits. In a very short window
    // overlap the anchor if necessary, rather than hiding the menu offscreen.
    let height = (if up { above } else { below })
        .max(px(44.))
        .min(bottom - top);
    let offset = if up {
        size.height - above_end.max(top + height)
    } else {
        below_start.min(bottom - height)
    };
    (width, left, height, offset, up)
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
fn toggle(on: bool, radius: Pixels, cx: &App) -> Div {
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
        .child(motion::thumb(
            div()
                .size(px(16.))
                .rounded((radius - px(2.)).max(px(0.)))
                .bg(rgb(if on { BG } else { QUIET })),
            on,
            cx,
        ))
}
impl Chat {
    fn card(&self) -> Div {
        shared::card(self.corners()).bg(rgb(GROUP)).flex_none()
    }
    fn toggle_transcript_flag(&mut self, flag: TranscriptFlag, cx: &mut Context<Self>) {
        match flag {
            TranscriptFlag::CompactTools => self.look.compact_tools = !self.look.compact_tools,
            TranscriptFlag::AutoScroll => {
                self.look.autoscroll = !self.look.autoscroll;
                self.list.set_follow_mode(if self.look.autoscroll {
                    FollowMode::Tail
                } else {
                    FollowMode::Normal
                });
            }
        }
        self.persist();
        if matches!(flag, TranscriptFlag::CompactTools) {
            self.reproject_tool_rows();
        }
        cx.notify();
    }

    fn flag(&self, flag: TranscriptFlag, cx: &Context<Self>) -> Stateful<Div> {
        let (name, on) = match flag {
            TranscriptFlag::CompactTools => (
                "Компактные цепочки инструментов",
                self.look.compact_tools,
            ),
            TranscriptFlag::AutoScroll => ("Автопрокрутка", self.look.autoscroll),
        };
        setting(name)
            .id(name)
            .aria_label(name)
            .active(|d| d.bg(rgb(HOVER)))
            .child(toggle(on, self.corners(), cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                chat.toggle_transcript_flag(flag, cx);
            }))
    }
    fn update_caption_reorder(
        &mut self,
        phase: TouchPhase,
        start: usize,
        at: usize,
        inside: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.panel != Some(Panel::Appearance) || self.page != Page::Chat {
            return false;
        }
        match phase {
            TouchPhase::Started => self.reorder = Some((start, at)),
            TouchPhase::Moved => {
                // Layout can shift between animation/scroll frames. Preserve
                // the source row from the captured start, not today's bounds.
                let Some((_, target)) = self.reorder.as_mut() else {
                    return false;
                };
                *target = at;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some((from, _)) = self.reorder.take() else {
                    return false;
                };
                if phase == TouchPhase::Ended && inside && from != at {
                    self.look.move_field(from, at);
                    self.persist();
                    self.list.remeasure();
                }
            }
        }
        cx.notify();
        true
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
                    .child(toggle(self.look.enabled(field), self.corners(), cx))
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
                        let starts = event.phase == TouchPhase::Started;
                        if !starts && !win.has_long_press_capture(&entity) {
                            return;
                        }
                        let index = |p: Point<Pixels>| {
                            ((p.y - bounds.top()) / px(44.)).floor().clamp(0., 5.) as usize
                        };
                        let claimed = entity.update(cx, |chat, cx| {
                            chat.update_caption_reorder(
                                event.phase,
                                index(event.start_position),
                                index(event.position),
                                bounds.contains(&event.position) && clip.contains(&event.position),
                                cx,
                            )
                        });
                        if claimed {
                            if starts {
                                win.capture_long_press(&entity);
                            }
                            win.prevent_default();
                            cx.stop_propagation();
                        }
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
                        .child(self.flag(TranscriptFlag::CompactTools, cx))
                        .child(self.flag(TranscriptFlag::AutoScroll, cx)),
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
    fn motion_selector(&self, cx: &Context<Self>) -> Div {
        let label = MOTIONS
            .into_iter()
            .find(|&(m, _)| m == self.look.motion)
            .unwrap()
            .1;
        let anchor = self.motion_anchor.clone();
        setting("Анимации").child(
            button("pref-motion", label)
                .child(
                    row()
                        .relative()
                        .min_w_0()
                        .gap_1p5()
                        .px_2()
                        .min_h(px(29.))
                        .bg(rgb(INPUT))
                        .rounded(self.corners() * 0.5)
                        .border_1()
                        .border_color(rgb(INK).opacity(0.14))
                        .child(
                            canvas(move |b, _, _| anchor.set(b), |_, _, _, _| {})
                                .absolute()
                                .inset_0(),
                        )
                        .child(div().truncate().child(label))
                        .child(motion::selector_caret(self.motion_menu.is_some(), cx)),
                )
                .on_click(cx.listener(|chat, _, _, cx| {
                    chat.motion_menu = Some(chat.motion_anchor.get());
                    cx.notify();
                })),
        )
    }
    pub(super) fn motion_options(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let anchor = frame.value;
        let safe = safe_area(w);
        let size = w.viewport_size();
        let (width, left, height, offset, up) = fit_motion_menu(anchor, size, safe);
        let travel = if size.height - safe.top - safe.bottom - height < px(12.) {
            0.
        } else if up {
            -6.
        } else {
            6.
        };
        let menu = col()
            .id("motion-options")
            .w(width)
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .rounded(self.corners())
            .p_1()
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(POPOVER))
            .text_size(px(14.))
            .occlude()
            .children(MOTIONS.into_iter().map(|(value, label)| {
                let selected = self.look.motion == value;
                line(("motion", value as usize), label)
                    .min_h(px(42.))
                    .rounded(self.corners() * 0.5)
                    .when(selected, |d| d.bg(rgb(FIELD)))
                    .child(div().flex_1().child(label))
                    .when(selected, |d| d.child(icon("check", 15., INK)))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        chat.motion_menu = None;
                        chat.look.motion = value;
                        cx.set_global(value);
                        if let Some(view) = &chat.thinking {
                            view.update(cx, |_, cx| cx.notify());
                        }
                        chat.persist();
                        cx.notify();
                    }))
            }));
        col()
            .absolute()
            .inset_0()
            .pl(left)
            .when(up, |d| d.justify_end().pb(offset))
            .when(!up, |d| d.pt(offset))
            .when(!frame.closing, |d| d.child(
                div()
                    .absolute()
                    .inset_0()
                    .id("motion-dismiss")
                    .occlude()
                    .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
            ))
            .when(width > px(0.) && height > px(0.), |d| {
                d.child(motion::surface(menu, frame, travel, cx))
            })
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
                        .child(self.motion_selector(cx)),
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
    fn toggle_widget(&mut self, widget: Widget, setting: WidgetSetting, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Appearance) || self.page != Page::Widgets {
            return;
        }
        // A retained settings row owns the widget it displayed, not a slot
        // that may now belong to another widget after a reorder or reset.
        let Some(placement) = self.look.widgets.0.iter_mut().find(|p| p.widget == widget) else {
            return;
        };
        let value = match setting {
            WidgetSetting::Pinned => &mut placement.pinned,
            WidgetSetting::Visible => &mut placement.visible,
        };
        *value = !*value;
        self.persist();
        cx.notify();
    }

    fn widget_options(&self, cx: &Context<Self>) -> Div {
        let mut group = section("Виджеты").child(small().text_color(rgb(QUIET)).child(
            "Для переноса удерживайте виджет в чате. Закреплённые виджеты остаются на месте.",
        ));
        for p in self.look.widgets.0.iter().copied() {
            let widget = p.widget;
            let (title, glyph) = match widget {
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
                                ("pin", widget as usize),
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
                                    chat.toggle_widget(widget, WidgetSetting::Pinned, cx);
                                },
                            )),
                        )
                        .child(
                            button(("visible", widget as usize), title)
                                .child(toggle(p.visible, self.corners(), cx))
                                .on_click(cx.listener(move |chat, _, _, cx| {
                                    chat.toggle_widget(widget, WidgetSetting::Visible, cx);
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
        let (key, body) = match self.page {
            Page::Chat => ("chat", self.chat_options(cx)),
            Page::Interface => ("appearance", self.interface_options(cx)),
            Page::Widgets => ("widgets", self.widget_options(cx)),
        };
        let content = col()
            .w_full()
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
                    .id("settings-scroll")
                    .bg(rgb(BG))
                    .items_center()
                    .rounded_t(self.corners())
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.settings_scroll[self.page as usize])
                    // The centered scroller must constrain the transition host,
                    // not shrink-wrap its sliders to their minimum widths.
                    .child(col().flex_none().w_full().max_w(px(752.)).child(
                        motion::PageTransition::new(
                            "settings-page",
                            key,
                            content.into_any_element(),
                        ),
                    )),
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
            .filter(|(key, _, view)| {
                *key == control && (*key != Control::Effort || *view == self.options_view())
            })
            .map(|(_, pos, _)| pos)
    }
    fn slider_surface_is_open(&self, key: Control) -> bool {
        let page = match key {
            Control::Font => Page::Chat,
            Control::Radius | Control::Scale => Page::Interface,
            Control::Effort => return self.panel == Some(Panel::Models),
        };
        self.panel == Some(Panel::Appearance) && self.page == page
    }

    fn adjust(
        &mut self,
        key: Control,
        view: OptionsView,
        phase: TouchPhase,
        n: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let owns = self.slider.is_some_and(|(active, _, started)| {
            active == key && (key != Control::Effort || started == view)
        });
        if !self.slider_surface_is_open(key) || (phase != TouchPhase::Started && !owns) {
            return false;
        }
        if key == Control::Effort && view != self.options_view() {
            // Retire only this drag. A stale callback must not cancel a drag
            // already started on the replacement catalog or settings page.
            if owns {
                self.slider = None;
                cx.notify();
            }
            return false;
        }
        match phase {
            TouchPhase::Cancelled => self.slider = None,
            TouchPhase::Moved | TouchPhase::Started => self.slider = Some((key, n, view)),
            TouchPhase::Ended => {
                self.slider = None;
                let changed = match key {
                    Control::Radius => {
                        let value = n as f32;
                        std::mem::replace(&mut self.look.corners, value) != value
                    }
                    Control::Scale => {
                        let value = (n + 80) as f32 / 100.;
                        std::mem::replace(&mut self.look.scale, value) != value
                    }
                    Control::Font => {
                        let value = (n + 12) as u8;
                        std::mem::replace(&mut self.look.text_size, value) != value
                    }
                    Control::Effort => {
                        self.choose_option(view, "reasoning_effort", n, w, cx);
                        return true;
                    }
                };
                // Tapping the current tick or dragging away and back still
                // clears the preview, but does not change the transcript.
                if changed {
                    self.persist();
                    // Radius changes paint/clip shape only. Keep measurements
                    // for all archived rows; the regular notify repaints them.
                    if key != Control::Radius {
                        self.list.remeasure();
                    }
                }
            }
        }
        cx.notify();
        true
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
        let view = self.options_view();
        let radius = self.corners() * 0.5;
        let thumb = self.effort_thumb.clone();
        div()
            .flex_1()
            .id(("track", key as usize))
            .min_w_0()
            .h(px(42.))
            .relative()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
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
                        let track = Bounds::new(
                            point(b.left(), middle - edge),
                            size(b.size.width, edge * 2.),
                        );
                        if pill {
                            let shown = pos.map(|n| glide(&thumb, n as f32, w, cx));
                            if shown.is_none() {
                                thumb.set(None);
                            }
                            paint_pill(track, count, shown, effort_colors(), radius, w);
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
                            let index = if pill {
                                nearest(track, count, e.position.x)
                            } else {
                                tick((e.position.x - b.left() - edge) / width, count)
                            };
                            let claimed = entity.update(cx, |chat, cx| {
                                chat.adjust(key, view, e.phase, index, w, cx)
                            });
                            if claimed {
                                w.prevent_default();
                                cx.stop_propagation();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
    }
}

#[cfg(test)]
mod motion_geometry_tests {
    use super::*;

    fn fit(
        w: f32,
        h: f32,
        top: f32,
        right: f32,
        bottom: f32,
        left: f32,
        anchor: Bounds<Pixels>,
    ) -> (Pixels, Pixels, Pixels, Pixels, bool) {
        fit_motion_menu(
            anchor,
            size(px(w), px(h)),
            Edges {
                top: px(top),
                right: px(right),
                bottom: px(bottom),
                left: px(left),
            },
        )
    }

    #[test]
    fn normal_motion_menu_remains_anchored() {
        let anchor = Bounds::new(point(px(160.), px(180.)), size(px(80.), px(40.)));
        assert_eq!(
            fit(350., 700., 20., 0., 20., 0., anchor),
            (px(172.), px(68.), px(452.), px(224.), false)
        );
    }

    #[test]
    fn stale_anchor_after_rotation_keeps_menu_on_screen() {
        let anchor = Bounds::new(point(px(500.), px(320.)), size(px(80.), px(40.)));
        let (width, left, height, offset, up) = fit(180., 110., 20., 15., 11., 9., anchor);
        assert!(up);
        assert_eq!(height, px(71.));
        assert_eq!(px(110.) - offset, px(95.));
        assert_eq!(left + width, px(157.));
        assert_eq!(left, px(17.));
    }

    #[test]
    fn narrow_insets_and_short_room_never_create_negative_or_offscreen_geometry() {
        let anchor = Bounds::new(point(px(12.), px(24.)), size(px(16.), px(35.)));
        let (width, left, height, offset, up) = fit(28., 70., 20., 12., 18., 12., anchor);
        assert!(!up);
        assert_eq!(width, px(0.));
        assert_eq!(left, px(20.));
        assert_eq!(height, px(24.));
        assert_eq!(offset, px(24.));
    }
}
