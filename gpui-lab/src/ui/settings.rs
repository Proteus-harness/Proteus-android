//! One feature list with details for the caption and individual widgets.
mod widgets;
use super::*;
use crate::appearance::{CornersFor, choices, tick};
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

// The shared stepper has a 1px minimum thumb radius and fully rounded ticks.
// For square/small themes reuse its geometry but remove those paint minima.
fn paint_effort(
    track: Bounds<Pixels>, count: usize, shown: Option<f32>, radius: Pixels, w: &mut Window,
) {
    let colors = effort_colors();
    if radius >= px(INSET + 1.) {
        return paint_pill(track, count, shown, colors, radius, w);
    }
    let thumb = shown.map(|at| {
        let [rest, filled, thumb] = pill_quads(track, count, at, colors, radius);
        w.paint_quad(rest);
        w.paint_quad(filled);
        thumb.corner_radii((radius - px(INSET)).max(px(0.)))
    });
    if thumb.is_none() {
        w.paint_quad(fill(track, colors.rest).corner_radii(radius));
    }
    let center_x = thumb.as_ref().map(|q| q.bounds.center().x);
    let tick = size(px(TICK.0), px(TICK.1));
    for i in 0..count {
        let x = center(track, count, i as f32);
        if center_x.is_some_and(|at| (x - at).abs() < track.size.height / 2.) {
            continue;
        }
        let color = if center_x.is_some_and(|at| x < at) { colors.tick_on } else { colors.tick_off };
        w.paint_quad(centered(point(x, track.center().y), tick, color)
            .corner_radii(radius.min(tick.width / 2.)));
    }
    if let Some(thumb) = thumb {
        w.paint_quad(thumb);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Root,
    Caption,
    // Retain the last trigger for the inert closing frame. As for Motion,
    // only motion_menu owns visibility and Back dismisses it before the page.
    Widget(Widget, Option<usize>),
}
#[derive(Clone, Copy)]
enum TranscriptFlag {
    CompactTools,
    AutoScroll,
}

fn fit_menu(
    preferred: Size<Pixels>,
    anchor: Bounds<Pixels>,
    size: Size<Pixels>,
    safe: Edges<Pixels>,
) -> (Pixels, Pixels, Pixels, Pixels, bool) {
    let left_edge = (safe.left + px(8.)).min(size.width);
    let right_edge = (size.width - safe.right - px(8.)).max(left_edge);
    let width = (right_edge - left_edge).min(preferred.width);
    let left = (anchor.right() - width)
        .min(right_edge - width)
        .max(left_edge);

    let top = (safe.top + px(4.)).min(size.height);
    let bottom = (size.height - safe.bottom - px(4.)).max(top);
    let above_end = (anchor.top() - px(4.)).min(bottom).max(top);
    let below_start = (anchor.bottom() + px(4.)).min(bottom).max(top);
    let above = above_end - top;
    let below = bottom - below_start;
    let up = below < preferred.height && above > below;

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
        .flex_none()
        .when(divider, |d| d.border_t_1().border_color(transparent_black()))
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
// Keep the grip with its caption. On a narrow row the reset and switch move
// together, right-aligned below it, without clipping either touch target.
fn switch_line(name: &'static str, grip: bool) -> Div {
    shared::setting_row()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_end()
        .gap_x_2()
        .min_h(px(44.))
        .child(
            row()
                .flex_1()
                .flex_basis(px(132.))
                .min_w_0()
                .gap_2()
                .when(grip, |d| d.child(
                    col().flex_none().gap(px(3.))
                        .children((0..3).map(|_| div().h(px(1.)).w(px(12.)).bg(rgb(DIM)))),
                ))
                .child(div().flex_1().min_w_0().child(name)),
        )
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

fn toggle(on: bool, radii: CornersFor, cx: &App) -> Div {
    // Desktop Switch: 36×20 track, 16px thumb, 2px total inset on both sides.
    let (track, thumb) = radii.switch();
    row()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .p(px(1.))
        .border_1()
        .border_color(if on { transparent_black() } else { rgb(QUIET).into() })
        .bg(rgb(if on { PRIMARY } else { TRACK }))
        .rounded(px(track))
        .child(motion::thumb(
            div()
                .size(px(16.))
                .rounded(px(thumb))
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
        self.button(id, format!("Сбросить: {title}"))
            .size(px(44.))
            .child(icon("rotate-cw", 16., QUIET))
            .on_click(cx.listener(move |chat, _, _, cx| {
                cx.stop_propagation();
                if chat.settings_idle(owner) {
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
            if chat.settings_idle(owner) {
                set(chat, value);
                chat.persist();
                cx.notify();
            }
        };
        let reset = (current != default).then(|| {
            self.reset_mark(format!("reset-{name}"), name, cx, move |chat, cx| {
                apply(chat, default, cx);
            })
        });
        line.role(Role::Switch)
            .aria_label(name)
            .aria_toggled(current.into())
            .rounded(self.control_radius())
            .active(|d| d.bg(rgb(HOVER)))
            .child(row().flex_none().min_h(px(44.)).gap_2()
                .children(reset).child(toggle(current, self.radii(), cx)))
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
            switch_line(name, false).id(name),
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
        // A caption can wrap to several lines on a narrow phone. Hit test the
        // actual rows, including their transparent top rules, not y / 44.
        let slots = Rc::new(Cell::new([px(0.); TurnField::DEFAULT.len()]));
        let measured = slots.clone();
        let mut fields = self.card().relative().on_children_prepainted(move |rows, _, _| {
            measured.set(std::array::from_fn(|i| rows[i].bottom()));
        });
        let defaults = Appearance::default();
        let mut order = self.look.clone();
        if let Some((from, to)) = self.reorder {
            order.move_field(from, to);
        }
        for (i, field) in order.order.iter().copied().enumerate() {
            let name = field.title();
            let line = switch_line(name, true)
                .id(("stamp", field as usize))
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
                    let bottoms = slots.get();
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
                            bottoms.partition_point(|&end| end <= p.y).min(bottoms.len() - 1)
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
        // Only the field rows belong to the long-press hit map.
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

    fn settings_idle(&self, page: Page) -> bool {
        self.on_settings_page(page) && self.slider.is_none()
            && self.reorder.is_none() && self.motion_menu.is_none()
    }

    fn apply_selection(&mut self, field: &dyn choices::Choice, index: usize, cx: &mut Context<Self>) {
        self.motion_menu = None;
        let motion = self.look.motion;
        if field.set(&mut self.look, index) {
            if self.look.motion != motion {
                cx.set_global(self.look.motion);
                if let Some(view) = &self.thinking {
                    view.update(cx, |_, cx| cx.notify());
                }
            }
            self.persist();
        }
        cx.notify();
    }

    fn selector(&self, index: usize, field: &'static dyn choices::Choice, cx: &Context<Self>) -> Div {
        let owner = self.page;
        let target = match owner {
            Page::Widget(widget, _) => Page::Widget(widget, Some(index)),
            _ => Page::Root,
        };
        let open = owner == target && self.motion_menu.is_some();
        let title = field.title();
        let current = field.current(&self.look);
        let label = field.label(current);
        let default = field.current(&Appearance::default());
        let reset = (current != default).then(|| {
            self.reset_mark(("reset-choice", index), title, cx, move |chat, cx| {
                chat.apply_selection(field, default, cx);
            })
        });
        // Each trigger measures its own visible face, not the larger touch target.
        let anchor = if open { self.motion_anchor.clone() } else { Rc::default() };
        let measured = anchor.clone();
        let fill = Hsla::from(rgb(INPUT));
        let pressed = fill.blend(rgba(0xffffff14).into());
        let trigger = row()
            .id(("settings-choice", index))
            .role(Role::Button)
            .aria_label(label)
            .aria_description(title)
            .aria_expanded(open)
            .min_h(px(44.))
            .min_w_0()
            .max_w_full()
            .child(
                row()
                    .id("selector-face")
                    .relative()
                    .min_w_0()
                    .max_w_full()
                    .gap_1p5()
                    .px_1p5()
                    .py_1()
                    .min_h(px(29.))
                    .bg(if open { pressed } else { fill })
                    .active(move |d| d.bg(pressed))
                    .rounded(self.control_radius())
                    .border_1()
                    .border_color(selector_border())
                    .child(canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                        .absolute().inset_0())
                    .child(div().min_w_0().child(label))
                    .child(motion::selector_caret(open, cx)),
            )
            .on_click(cx.listener(move |chat, _, _, cx| {
                cx.stop_propagation();
                if chat.settings_idle(owner) {
                    chat.page = target;
                    chat.motion_anchor = anchor.clone();
                    chat.motion_menu = Some(anchor.get());
                    cx.notify();
                }
            }));
        adjustable_row(title, reset, 150., trigger)
    }

    // The existing animated menu layer and Back handling serve every short
    // selector. Its identity is the page + trigger, never a translated label.
    pub(super) fn motion_options(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let owner = self.page;
        let (field, key) = match owner {
            Page::Root => (choices::MOTION, 0),
            Page::Widget(widget, Some(i)) => (choices::for_widget(widget)[i], i + 1),
            _ => return div(),
        };
        let selected = field.current(&self.look);
        let pad = px(self.radii().menu_padding());
        let outer = (pad + px(1.)) * 2.;
        // Desktop selection::menu_option reserves the check and gap even on
        // unchecked rows. Include both in the intrinsic width before fitting.
        let style = w.text_style();
        let natural = (0..field.len()).map(|i| {
            let label = field.label(i);
            w.text_system().shape_line(label.into(), px(14.), &[style.to_run(label.len())], None)
                .width().ceil()
        }).max().unwrap_or_default();
        let preferred = size(
            (natural + px(16. + 14. + 8.) + outer).max(frame.value.size.width).max(px(128.)),
            px(46. * field.len() as f32 - 2.) + outer,
        );
        let safe = safe_area(w);
        let size = w.viewport_size();
        let anchor = if frame.closing { frame.value } else { self.motion_anchor.get() };
        let (width, left, height, offset, up) = fit_menu(preferred, anchor, size, safe);
        let inner = self.control_radius();
        let hover = px(self.radii().menu_hover());
        let menu = col()
            .id(("settings-options", key))
            .role(Role::Menu)
            .aria_label(field.title())
            .w(width)
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .rounded(self.corners())
            .p(pad)
            .gap(px(2.))
            .border_1()
            .border_color(selector_border())
            .bg(rgb(POPOVER))
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .children((0..field.len()).map(|i| {
                let checked = i == selected;
                let label = field.label(i);
                self.line(("choice", i), label)
                    .role(Role::MenuItemRadio)
                    .aria_selected(checked)
                    .aria_toggled(checked.into())
                    .px(px(8.))
                    .rounded(if checked { inner } else { hover })
                    .when(checked, |d| d.bg(rgb(FIELD)))
                    .child(div().flex_1().min_w_0().child(label))
                    .child(div().size(px(14.)).flex_none().children(checked.then(|| icon("check", 14., INK))))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        cx.stop_propagation();
                        if chat.on_settings_page(owner) && chat.motion_menu == Some(frame.value) {
                            chat.apply_selection(field, i, cx);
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
                d.child(div().absolute().inset_0().id("motion-dismiss").occlude()
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        cx.stop_propagation();
                        if chat.on_settings_page(owner) && chat.motion_menu == Some(frame.value) {
                            chat.motion_menu = None;
                            cx.notify();
                        }
                    })))
            })
            .when(width > px(0.) && height > px(0.), |d| {
                d.child(motion::surface(menu, frame, 0., cx))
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
                    .role(Role::Button)
                    .rounded(self.control_radius())
                    .aria_label("Подпись ответа")
                    .active(|d| d.bg(rgb(HOVER)))
                    .child(icon("chevron-right", 14., DIM))
                    .on_click(cx.listener(|chat, _, _, cx| chat.settings_page(Page::Caption, cx))),
                true,
            ));
        let appearance = self
            .card()
            .child(self.numeric("Скругление", Control::Radius, cx))
            .child(cell(self.selector(0, choices::MOTION, cx), true));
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
                                .role(Role::Button)
                                .rounded(self.control_radius())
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
            Page::Widget(widget, _) => (widgets::name(widget), self.widget_preferences(widget, cx)),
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
                    .min_h(px(46.))
                    .flex_none()
                    .child(
                        self.button("back", "Назад")
                            .child(icon("chevron-left", 20., QUIET))
                            .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
                    )
                    .child(
                        div()
                            .min_w_0()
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
        let step = |increase: bool| {
            let entity = cx.entity();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                entity.update(cx, |chat, cx| {
                    if chat.settings_idle(Page::Root) {
                        let next = if increase { (value + 1).min(max) } else { value.saturating_sub(1).max(min) };
                        chat.commit_size(control, Some(next - min));
                        cx.notify();
                    }
                });
            }
        };
        adjustable_row(
            title,
            reset,
            192.,
            row()
                .w_full()
                .max_w(px(280.))
                .min_w_0()
                .flex_wrap()
                .justify_end()
                .gap_x_2()
                .child(self.track(control, Some(value - min), max - min + 1, cx)
                    .flex_basis(px(96.))
                    .role(Role::Slider)
                    .aria_label(title)
                    .aria_numeric_value_step(1.)
                    .on_a11y_action(AccessibleAction::Increment, step(true))
                    .on_a11y_action(AccessibleAction::Decrement, step(false))
                    .aria_min_numeric_value(min as f64)
                    .aria_max_numeric_value(max as f64)
                    .aria_numeric_value(value as f64)
                    .aria_value(format!("{value} {unit}")))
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
            _ => self.on_settings_page(Page::Root) && self.motion_menu.is_none(),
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
        let radius = self.control_radius();
        let (rail, marker) = self.radii().slider();
        let thumb = self.effort_thumb.clone();
        div()
            .flex_1()
            .id(("track", key as usize))
            .min_w_0()
            .h(px(44.))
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
                            paint_effort(track, count, shown, radius, w);
                        } else {
                            let x = at(pos.unwrap_or(0));
                            bar(b.left(), middle, b.size.width, px(4.), px(rail), TRACK);
                            bar(b.left(), middle, x - b.left(), px(4.), px(rail), DIM);
                            bar(x - px(1.5), middle, px(3.), px(14.), px(marker), THUMB);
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
        fit_menu(
            size(px(172.), px(148.)),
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
    fn long_widget_menu_flips_and_fits_where_a_short_menu_opens_below() {
        let anchor = Bounds::new(point(px(80.), px(240.)), size(px(100.), px(32.)));
        let fit = |height| fit_menu(
            size(px(300.), px(height)), anchor, size(px(200.), px(440.)), Edges::default(),
        );
        assert!(!fit(104.).4);
        assert_eq!(fit(286.), (px(184.), px(8.), px(232.), px(204.), true));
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
