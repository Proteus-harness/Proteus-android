//! One feature list with details for the caption and individual widgets.
mod widgets;
use super::*;
use crate::appearance::{Motion, tick};
pub(super) use crate::slider::Control;
use crate::slider::write_size;
use crate::turn_caption::TurnField;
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
    Root,
    Caption,
    Widget(Widget),
}
#[derive(Clone, Copy)]
enum TranscriptFlag {
    CompactTools,
    AutoScroll,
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

fn heading(title: &'static str) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}
fn section(title: &'static str) -> Div {
    shared::section().flex_none().child(heading(title))
}
fn cell(content: impl IntoElement, divider: bool) -> Div {
    col()
        .relative()
        .flex_none()
        .when(divider, |d| {
            d.child(
                div()
                    .absolute()
                    .left_4()
                    .right_4()
                    .top_0()
                    .h(px(1.))
                    .bg(rgb(INK).opacity(0.065)),
            )
        })
        .child(content)
}
fn setting(name: &str) -> Div {
    shared::setting_row()
        .flex_row()
        .items_center()
        .min_h(px(44.))
        .gap_2()
        .child(div().flex_1().min_w_0().child(name.to_owned()))
}
// Like Desktop's SettingsRow::Fill, wrap the control as a unit instead of
// squeezing its track. Reserve the reset slot even at the default so a drag
// never moves the track out from under the finger.
fn adjustable_row(
    title: &'static str,
    reset: Option<Stateful<Div>>,
    control_width: f32,
    control: impl IntoElement,
) -> Div {
    shared::setting_row()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_x_2()
        .child(
            row()
                .min_w_0()
                .max_w_full()
                .child(div().min_w_0().child(title))
                .child(div().flex_none().size(px(44.)).children(reset)),
        )
        .child(
            row()
                .flex_1()
                .flex_basis(px(control_width))
                .min_w_0()
                .min_h(px(44.))
                .justify_end()
                .child(control),
        )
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
    // The reset is a separate touch target, even inside a tappable switch row.
    fn reset_mark(
        &self,
        id: impl Into<ElementId>,
        title: &'static str,
        cx: &Context<Self>,
        reset: impl Fn(&mut Chat, &mut Context<Chat>) + 'static,
    ) -> Stateful<Div> {
        let owner = self.page;
        button(id, format!("Сбросить: {title}"))
            .size(px(44.))
            .child(icon("rotate-cw", 16., QUIET))
            .on_click(cx.listener(move |chat, _, _, cx| {
                cx.stop_propagation();
                if chat.on_settings_page(owner)
                    && chat.slider.is_none()
                    && chat.reorder.is_none()
                    && chat.motion_menu.is_none()
                {
                    reset(chat, cx);
                }
            }))
    }

    fn switch_row(
        &self,
        line: Stateful<Div>,
        name: &'static str,
        current: bool,
        default: bool,
        cx: &Context<Self>,
        set: impl Fn(&mut Chat, bool) + Copy + 'static,
    ) -> Stateful<Div> {
        let owner = self.page;
        let apply = move |chat: &mut Chat, value, cx: &mut Context<Chat>| {
            if chat.on_settings_page(owner) && chat.reorder.is_none() {
                set(chat, value);
                chat.persist();
                cx.notify();
            }
        };
        line.aria_label(name)
            .active(|d| d.bg(rgb(HOVER)))
            .when(current != default, |d| {
                d.child(
                    self.reset_mark(format!("reset-{name}"), name, cx, move |chat, cx| {
                        apply(chat, default, cx);
                    }),
                )
            })
            .child(toggle(current, self.corners(), cx))
            .on_click(cx.listener(move |chat, _, _, cx| apply(chat, !current, cx)))
    }

    fn flag(&self, flag: TranscriptFlag, cx: &Context<Self>) -> Stateful<Div> {
        let defaults = Appearance::default();
        let (name, on, default) = match flag {
            TranscriptFlag::CompactTools => (
                "Группировать вызовы",
                self.look.compact_tools,
                defaults.compact_tools,
            ),
            TranscriptFlag::AutoScroll => {
                ("Автопрокрутка", self.look.autoscroll, defaults.autoscroll)
            }
        };
        self.switch_row(
            setting(name).id(name),
            name,
            on,
            default,
            cx,
            move |chat, value| match flag {
                TranscriptFlag::CompactTools => {
                    chat.look.compact_tools = value;
                    chat.reproject_tool_rows();
                }
                TranscriptFlag::AutoScroll => {
                    chat.look.autoscroll = value;
                    chat.list.set_follow_mode(if value {
                        FollowMode::Tail
                    } else {
                        FollowMode::Normal
                    });
                }
            },
        )
    }

    fn update_caption_reorder(
        &mut self,
        phase: TouchPhase,
        start: usize,
        at: usize,
        inside: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.on_settings_page(Page::Caption) {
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
                if *target == at {
                    // The slot still looks the same. Keep the long press
                    // claimed without invalidating the chat view again.
                    return true;
                }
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

    fn caption_options(&self, cx: &Context<Self>) -> Div {
        let mut fields = self.card().relative();
        let defaults = Appearance::default();
        let mut order = self.look.clone();
        if let Some((from, to)) = self.reorder {
            order.move_field(from, to);
        }
        for (i, field) in order.order.iter().copied().enumerate() {
            let name = field.title();
            let line = shared::setting_row()
                .flex_row()
                .items_center()
                .gap_2()
                .id(("stamp", field as usize))
                .child(
                    col()
                        .flex_none()
                        .gap(px(3.))
                        .children((0..3).map(|_| div().h(px(1.)).w(px(12.)).bg(rgb(DIM)))),
                )
                .child(div().flex_1().min_w_0().line_clamp(2).child(name))
                .h(px(44.))
                .when(self.reorder.is_some_and(|(_, at)| at == i), |d| {
                    d.bg(rgb(EDGE))
                });
            fields = fields.child(cell(
                self.switch_row(
                    line,
                    name,
                    self.look.enabled(field),
                    defaults.enabled(field),
                    cx,
                    move |chat, value| {
                        *chat.look.toggle(field) = value;
                        chat.list.remeasure();
                    },
                ),
                i > 0,
            ));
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
        // Only the fixed-height rows belong to the long-press hit map.
        let hint = row()
            .min_h(px(44.))
            .gap_2()
            .child(
                small()
                    .flex_1()
                    .min_w_0()
                    .child("Удерживайте строку и перетащите её, чтобы изменить порядок."),
            )
            .when(self.look.order != TurnField::DEFAULT, |d| {
                d.child(self.reset_mark(
                    "turn-order-reset",
                    "Порядок полей подписи",
                    cx,
                    |chat, cx| {
                        chat.look.order = TurnField::DEFAULT;
                        chat.persist();
                        chat.list.remeasure();
                        cx.notify();
                    },
                ))
            });
        shared::section().flex_none().child(hint).child(fields)
    }

    fn set_motion(&mut self, value: Motion, cx: &mut Context<Self>) {
        self.motion_menu = None;
        if self.look.motion != value {
            self.look.motion = value;
            cx.set_global(value);
            if let Some(view) = &self.thinking {
                view.update(cx, |_, cx| cx.notify());
            }
            self.persist();
        }
        cx.notify();
    }

    fn motion_selector(&self, cx: &Context<Self>) -> Div {
        let label = MOTIONS
            .into_iter()
            .find(|&(m, _)| m == self.look.motion)
            .unwrap()
            .1;
        let anchor = self.motion_anchor.clone();
        let default = Appearance::default().motion;
        let reset = (self.look.motion != default).then(|| {
            self.reset_mark("reset-motion", "Анимации", cx, move |chat, cx| {
                chat.set_motion(default, cx)
            })
        });
        adjustable_row(
            "Анимации",
            reset,
            150.,
            button("pref-motion", label)
                .max_w_full()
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
                    if chat.on_settings_page(Page::Root) {
                        chat.motion_menu = Some(chat.motion_anchor.get());
                        cx.notify();
                    }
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
                    .when(selected, |d| d.bg(choice_fill()))
                    .child(div().flex_1().child(label))
                    .when(selected, |d| d.child(icon("check", 15., BLUE)))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if chat.on_settings_page(Page::Root) && chat.motion_menu.is_some() {
                            chat.set_motion(value, cx);
                        }
                    }))
            }));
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
                        .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
                )
            })
            .when(width > px(0.) && height > px(0.), |d| {
                d.child(motion::surface(menu, frame, travel, cx))
            })
    }
    pub(super) fn on_settings_page(&self, page: Page) -> bool {
        self.panel == Some(Panel::Appearance) && self.page == page
    }

    pub(super) fn settings_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Appearance) || self.page == page {
            return;
        }
        self.slider = None;
        self.motion_menu = None;
        self.reorder = None;
        if page != Page::Root {
            self.settings_scroll[1].set_offset(Point::default());
        }
        self.page = page;
        cx.notify();
    }

    fn settings_home(&self, cx: &Context<Self>) -> Div {
        let chat = self
            .card()
            .child(self.numeric("Размер текста", Control::Font, cx))
            .child(cell(self.flag(TranscriptFlag::AutoScroll, cx), true))
            .child(cell(self.flag(TranscriptFlag::CompactTools, cx), true))
            .child(cell(
                setting("Подпись ответа")
                    .id("caption-settings")
                    .aria_label("Подпись ответа")
                    .active(|d| d.bg(rgb(HOVER)))
                    .child(icon("chevron-right", 14., DIM))
                    .on_click(cx.listener(|chat, _, _, cx| chat.settings_page(Page::Caption, cx))),
                true,
            ));
        let appearance = self
            .card()
            .child(self.numeric("Скругление", Control::Radius, cx))
            .child(cell(self.motion_selector(cx), true));
        col()
            .gap_5()
            .child(section("Чат").child(chat))
            .child(section("Внешний вид").child(appearance))
            .child(self.widget_options(cx))
            .when(self.paired, |d| {
                d.child(
                    section("Подключение").child(
                        self.card().child(
                            setting("Отвязать устройство")
                                .id("unpair")
                                .aria_label("Отвязать устройство")
                                .text_color(rgb(RED))
                                .active(|d| d.bg(rgb(HOVER)))
                                .child(icon("unlink", 16., RED))
                                .on_click(
                                    cx.listener(|chat, _, w, cx| chat.open(Panel::Forget, w, cx)),
                                ),
                        ),
                    ),
                )
            })
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let (title, body) = match self.page {
            Page::Root => ("Настройки", self.settings_home(cx)),
            Page::Caption => ("Подпись ответа", self.caption_options(cx)),
            Page::Widget(widget) => (widgets::name(widget), self.widget_preferences(widget, cx)),
        };
        let scroll = &self.settings_scroll[usize::from(self.page != Page::Root)];
        let content = col()
            .w_full()
            .max_w(px(752.))
            .flex_none()
            .p_4()
            .child(body.flex_none());
        col()
            .flex_1()
            .min_h_0()
            .text_size(px(14.))
            .line_height(px(20.))
            .child(
                row()
                    .h(px(46.))
                    .flex_none()
                    .child(
                        button("back", "Назад")
                            .child(icon("chevron-left", 20., QUIET))
                            .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
                    )
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .rounded_t(self.corners())
                    .overflow_hidden()
                    .bg(rgb(BG))
                    .child(
                        col()
                            .id("settings-scroll")
                            .min_h_0()
                            .flex_1()
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .child(
                                col()
                                    .flex_none()
                                    .w_full()
                                    .child(motion::PageTransition::new(
                                        "settings-page",
                                        title,
                                        col()
                                            .w_full()
                                            .items_center()
                                            .child(content)
                                            .into_any_element(),
                                    )),
                            ),
                    )
                    .child(fades::panel(scroll.clone(), BG)),
            )
    }

    // Live values are sampled by the actual controls, not copied into a
    // separate preview. Only Ended commits; Cancelled discards the sample.
    pub(super) fn corners(&self) -> Pixels {
        px(self
            .scrub(Control::Radius)
            .map_or(self.look.corners, |n| n as f32))
    }
    pub(super) fn chat_size(&self) -> f32 {
        self.scrub(Control::Font)
            .map_or(self.look.text_size as f32, |n| (n + 12) as f32)
    }
    pub(super) fn widget_scale(&self) -> f32 {
        self.scrub(Control::Scale)
            .map_or(self.look.scale, |n| (n + 80) as f32 / 100.)
    }

    fn numeric(&self, title: &'static str, control: Control, cx: &Context<Self>) -> Div {
        let defaults = Appearance::default();
        let (min, max, value, unit, changed) = match control {
            Control::Font => (
                12,
                22,
                self.chat_size() as usize,
                "px",
                self.look.text_size != defaults.text_size,
            ),
            Control::Scale => (
                80,
                125,
                (self.widget_scale() * 100.).round() as usize,
                "%",
                self.look.scale != defaults.scale,
            ),
            Control::Radius => (
                0,
                32,
                (self.corners() / px(1.)) as usize,
                "px",
                self.look.corners != defaults.corners,
            ),
            Control::Effort => unreachable!("effort is a model setting"),
        };
        let reset = changed.then(|| {
            self.reset_mark(
                ("reset-size", control as usize),
                title,
                cx,
                move |chat, cx| {
                    chat.commit_size(control, None);
                    cx.notify();
                },
            )
        });
        adjustable_row(
            title,
            reset,
            192.,
            row()
                .w_full()
                .max_w(px(280.))
                .min_w_0()
                .gap_2()
                .child(self.track(control, Some(value - min), max - min + 1, cx))
                .child(
                    div()
                        .flex_none()
                        .w(px(64.))
                        .text_right()
                        .text_color(rgb(QUIET))
                        .when(control == Control::Font, |d| {
                            d.text_size(px(self.chat_size()))
                        })
                        .child(format!("{value} {unit}")),
                ),
        )
    }

    fn commit_size(&mut self, key: Control, position: Option<usize>) {
        if write_size(&mut self.look, key, position) {
            self.persist();
            if key == Control::Font {
                self.list.remeasure();
            }
        }
    }

    pub(super) fn scrub(&self, control: Control) -> Option<usize> {
        self.slider
            .filter(|(key, _, view)| {
                *key == control && (*key != Control::Effort || *view == self.options_view())
            })
            .map(|(_, pos, _)| pos)
    }
    fn slider_surface_is_open(&self, key: Control) -> bool {
        match key {
            Control::Effort => self.panel == Some(Panel::Models),
            _ => self.on_settings_page(Page::Root),
        }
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
            TouchPhase::Moved
                if self
                    .slider
                    .is_some_and(|(_, old, started)| old == n && started == view) =>
            {
                // This move already owns the slider. Keep it claimed
                // without invalidating the unchanged preview.
                return true;
            }
            TouchPhase::Moved | TouchPhase::Started => self.slider = Some((key, n, view)),
            TouchPhase::Ended => {
                self.slider = None;
                if key == Control::Effort {
                    self.choose_option(view, "reasoning_effort", n, w, cx);
                    return true;
                }
                self.commit_size(key, Some(n));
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
                                || (e.phase == TouchPhase::Started
                                    && (!b.contains(&e.start_position)
                                        || !clip.contains(&e.start_position)))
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
