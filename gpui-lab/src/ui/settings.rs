//! Android client tabs, with inline turn fields and per-widget detail pages.
mod widgets;
mod themes;
mod providers;
pub(super) use providers::ProviderView;
use super::*;
use super::surfaces::model_picker as picker;
use crate::appearance::settings_nav::{Page, Tab};
use crate::appearance::{CornersFor, choices, tick};
use crate::control_metrics as metrics;
pub(super) use crate::slider::Control;
use crate::slider::write_size;
use crate::turn_caption::TurnField;
use std::{cell::Cell, rc::Rc};
#[path = "../../../branding/contrast.rs"]
mod contrast;
use contrast::readable_on;
include!("../../../branding/stepper.rs");

impl Global for choices::LabelTruncation {}

// Desktop steps.rs: composite the same Graphite tokens over the actual
// popover rather than hardcoding a different thumb on the phone.
fn effort_colors() -> Colors {
    let surface: Hsla = rgb(theme().popover).into();
    let ink: Hsla = rgb(theme().ink).into();
    let thumb: Hsla = rgb(theme().thumb).into();
    let rest = surface.blend(ink.opacity(0.1));
    let fill = rest.blend(readable_on(rgb(theme().slider).into(), &[rest], ink, 3.));
    Colors {
        rest,
        fill,
        tick_on: readable_on(thumb.opacity(0.6), &[fill], surface, 3.),
        tick_off: readable_on(Hsla::from(rgb(theme().quiet)).opacity(0.65), &[rest], ink, 3.),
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

#[derive(Clone, Copy)]
enum TranscriptFlag {
    CompactTools,
    AutoScroll,
}

fn fit_menu(
    preferred: Size<Pixels>,
    minimum_height: Pixels,
    anchor: Bounds<Pixels>,
    size: Size<Pixels>,
    safe: Edges<Pixels>,
) -> (Pixels, Pixels, Pixels, Pixels, bool) {
    // Desktop motion/popup.rs: end-aligned, 8px from the *face*, 12px
    // inside the viewport. Give up the margin before covering a system bar.
    let gap = px(8.);
    let margin = px(12.);
    let left_edge = (safe.left + margin).min(size.width);
    let right_edge = (size.width - safe.right - margin).max(left_edge);
    let width = (right_edge - left_edge).min(preferred.width);
    let left = (anchor.right() - width)
        .min(right_edge - width)
        .max(left_edge);

    let room = (size.height - safe.top - safe.bottom).max(px(0.));
    let margin = margin.min(((room - minimum_height) / 2.).max(px(0.)));
    let top = (safe.top + margin).min(size.height);
    let bottom = (size.height - safe.bottom - margin).max(top);
    let above_end = (anchor.top() - gap).min(bottom).max(top);
    let below_start = (anchor.bottom() + gap).min(bottom).max(top);
    let above = above_end - top;
    let below = bottom - below_start;
    let up = below < preferred.height && above > below;

    // Keep the anchor relationship where it fits. In a very short window
    // overlap the anchor if necessary, rather than hiding the menu offscreen.
    let height = (if up { above } else { below })
        .max(minimum_height)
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
// Touch slots already include the space above and below the visual control.
fn form_line(height: Pixels) -> Div {
    shared::setting_line().min_h(height).py_0()
}
fn setting(name: &str, height: Pixels) -> Div {
    form_line(height).child(shared::setting_title().flex_1().child(name.to_owned()))
}
// Keep the grip with its caption. On a narrow row the reset and switch move
// together, right-aligned below it, without clipping either touch target.
fn switch_line(name: &'static str, grip: bool, height: Pixels) -> Div {
    form_line(height)
        .flex_wrap()
        .justify_end()
        .child(
            shared::setting_title()
                .flex_1()
                .flex_basis(px(132.))
                .when(grip, |d| d.child(
                    col().flex_none().gap(px(3.))
                        .children((0..3).map(|_| div().h(px(1.)).w(px(12.)).bg(rgb(theme().dim)))),
                ))
                .child(div().flex_1().min_w_0().child(name)),
        )
}
// Like Desktop's SettingsRow::Fill, wrap the control as a unit instead of
// squeezing its track. Reserve the reset slot even at the default so a drag
// never moves the track out from under the finger.
fn slider_row(
    title: &'static str,
    reset: Option<Stateful<Div>>,
    height: Pixels,
    control: impl IntoElement,
) -> Div {
    form_line(height)
        .flex_wrap()
        .child(
            shared::setting_title()
                .gap_1()
                .max_w_full()
                .flex_wrap()
                .child(div().min_w_0().child(title))
                .child(div().flex_none().size(height).children(reset)),
        )
        .child(
            row()
                .flex_1()
                .flex_basis(px(120.))
                .min_w_0()
                .min_h(height)
                .justify_end()
                .child(control),
        )
}

fn toggle(on: bool, radii: CornersFor, cx: &App) -> Div {
    // Desktop Switch: 36×20 track, 16px thumb, 2px total inset on both sides.
    let (track, thumb) = radii.switch();
    row()
        .flex_none()
        .w(px(metrics::SWITCH_WIDTH))
        .h(px(20.))
        .p(px(1.))
        .border_1()
        .border_color(if on { transparent_black() } else { rgb(theme().quiet).into() })
        .bg(rgb(if on { theme().primary } else { theme().track }))
        .rounded(px(track))
        .child(motion::thumb(
            div()
                .size(px(16.))
                .rounded(px(thumb))
                .bg(rgb(if on { theme().bg } else { theme().quiet })),
            on,
            cx,
        ))
}
impl Chat {
    fn form_height(&self) -> Pixels {
        px(self.look.rows().setting)
    }

    fn card(&self) -> Div {
        shared::card(self.corners()).bg(rgb(theme().group)).flex_none()
    }
    // Press feedback belongs to the icon face, not to the whole touch slot.
    fn setting_icon(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: &'static str,
        selected: bool,
        size: f32,
    ) -> Stateful<Div> {
        let slot = self.form_height();
        row().id(id).role(Role::Button).aria_label(label)
            .flex_none().size(slot).justify_center().group("setting-icon")
            .child(row().id("icon-face").size(px(size)).justify_center()
                .rounded(self.control_radius())
                .when(selected, |d| d.bg(choice_fill()))
                .when(!selected, |d| d.group_active("setting-icon", |d| d.bg(rgb(theme().hover))))
                .child(icon(glyph, 14., if selected { theme().link } else { theme().quiet })))
    }

    // The reset is a separate touch target, even inside a tappable switch row.
    fn reset_mark(
        &self,
        id: impl Into<ElementId>,
        title: &'static str,
        cx: &Context<Self>,
        reset: impl Fn(&mut Chat, &mut Context<Chat>) + 'static,
    ) -> Stateful<Div> {
        let owner = self.settings_nav.page;
        self.setting_icon(id, format!("Сбросить: {title}"), "undo-2", false, 20.)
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
        let owner = self.settings_nav.page;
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
            .active(|d| d.bg(rgb(theme().hover)))
            .child(row().flex_none().min_h(self.form_height()).gap_2()
                .children(reset).child(toggle(current, self.radii(), cx)))
            .on_click(cx.listener(move |chat, _, _, cx| apply(chat, !current, cx)))
    }

    fn flag(&self, flag: TranscriptFlag, cx: &Context<Self>) -> Stateful<Div> {
        let defaults = Appearance::default();
        let (name, on, default) = match flag {
            TranscriptFlag::CompactTools => (
                "Компактные цепочки инструментов",
                self.look.compact_tools,
                defaults.compact_tools,
            ),
            TranscriptFlag::AutoScroll => {
                ("Автопрокрутка", self.look.autoscroll, defaults.autoscroll)
            }
        };
        self.switch_row(
            switch_line(name, false, self.form_height()).id(name),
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
                    // GPUI's Tail setter itself jumps to the end. Arm it but
                    // restore the exact top unless the last row is already here.
                    let top = chat.list.logical_scroll_top();
                    let viewport = chat.list.viewport_bounds();
                    let at_end = viewport.size.height > px(0.) && chat.list.item_count()
                        .checked_sub(1).and_then(|i| chat.list.bounds_for_item(i))
                        .is_some_and(|b| b.bottom() <= viewport.bottom() + px(0.5));
                    chat.list.set_follow_mode(if value { FollowMode::Tail } else { FollowMode::Normal });
                    if value && !at_end && top.item_ix < chat.items.len() {
                        chat.list.scroll_to(top);
                    }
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
        if !self.on_settings_page(Page::Tab(Tab::Chat)) || self.slider.is_some() {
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
            let line = switch_line(name, true, self.form_height())
                .id(("stamp", field as usize))
                .when(self.reorder.is_some_and(|(_, at)| at == i), |d| {
                    d.bg(choice_fill())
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
        let header = row()
            .gap_2()
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(heading("Подпись ответа"))
                    .child(small().child(
                        "Удерживайте строку и перетащите её, чтобы изменить порядок.",
                    )),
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
        shared::section().flex_none().child(header).child(fields)
    }

    fn settings_idle(&self, page: Page) -> bool {
        self.on_settings_page(page) && self.slider.is_none()
            && self.reorder.is_none() && self.motion_menu.is_none() && !self.provider_view.dragging()
    }

    fn apply_selection(&mut self, field: &dyn choices::Choice, index: usize, cx: &mut Context<Self>) {
        self.motion_menu = None;
        let truncation = self.look.label_truncation;
        let system = self.look.system_theme;
        let motion = self.look.motion;
        let scale = self.look.ui_percent;
        if field.set(&mut self.look, index) {
            if system != self.look.system_theme || self.look.theme != theme().name {
                let dark = if self.look.system_theme {
                    self.os.dark_mode()
                } else {
                    crate::palette::find(&self.look.theme).dark
                };
                return self.set_palette(dark, cx);
            }
            if truncation != self.look.label_truncation {
                cx.set_global(self.look.label_truncation);
                cx.refresh_windows();
            }
            if self.look.ui_percent != scale {
                crate::host::set_ui_scale_percent(self.look.ui_percent);
                self.list.remeasure();
            }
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
        self.selector_row(index, field, false, cx)
    }

    fn selector_row(&self, index: usize, field: &'static dyn choices::Choice, narrow: bool, cx: &Context<Self>) -> Div {
        let owner = self.settings_nav.page;
        let target = match owner {
            Page::Widget(widget, _) => Page::Widget(widget, Some(index)),
            Page::Tab(Tab::Chat) => owner,
            _ => Page::Tab(Tab::Appearance),
        };
        let open = owner == target && self.motion_menu.is_some() && self.choice_index == index;
        let title = field.title();
        let current = field.current(&self.look);
        let label: SharedString = if current == field.len() { format!("{}%", self.look.ui_percent).into() } else { field.label(current).into() };
        let default = field.current(&Appearance::default());
        let reset = (current != default).then(|| {
            self.reset_mark(("reset-choice", index), title, cx, move |chat, cx| {
                chat.apply_selection(field, default, cx);
            })
        });
        // Each trigger measures its own visible face, not the larger touch target.
        let anchor = if open { self.motion_anchor.clone() } else { Rc::default() };
        let trigger = self.selector_trigger(("settings-choice", index), label, title, open, anchor.clone(), cx)
            .on_click(cx.listener(move |chat, _, _, cx| {
                cx.stop_propagation();
                if chat.settings_idle(owner) {
                    chat.choice_index = index;
                    chat.settings_nav.page = target;
                    chat.settings_nav.menu = ScrollHandle::new();
                    chat.motion_anchor = anchor.clone();
                    chat.motion_menu = Some(anchor.get());
                    cx.notify();
                }
            }));
        if narrow {
            // In a magnified form the reset belongs beside its value, not on
            // a row by itself between a wrapped caption and the selector.
            return form_line(self.form_height()).flex_col().items_start().gap_1().py_1()
                .child(div().w_full().min_w_0().text_sm().line_height(px(metrics::CAPTION_LINE)).child(title))
                .child(row().w_full().min_w_0().flex_wrap().justify_end().gap_1().children(reset).child(trigger));
        }
        // Preserve the full title and reset at phone widths. Move the
        // intrinsic face as a unit rather than squeezing both labels.
        form_line(self.form_height())
            .flex_wrap()
            .child(shared::setting_title().gap_1().max_w_full().flex_wrap()
                .child(div().min_w_0().child(title)).children(reset))
            .child(trigger.ml_auto())
    }

    pub(super) fn selector_trigger(&self, id: impl Into<ElementId>, label: SharedString, title: &'static str, open: bool,
        measured: Rc<Cell<Bounds<Pixels>>>, cx: &Context<Self>) -> Stateful<Div> {
        let fill = Hsla::from(rgb(theme().input));
        let pressed = fill.blend(rgb(theme().ink).opacity(0.02).into());
        // Measuring an inset canvas inside a bordered div loses its outer
        // pixel. The slot sees the whole child, including both frame edges.
        row().on_children_prepainted(move |faces, _, _| measured.set(faces[0]))
            .id(id)
            .group("choice-trigger")
            .role(Role::Button)
            .aria_label(&label)
            .aria_description(title)
            .aria_expanded(open)
            .min_h(self.form_height())
            .min_w(px(metrics::SWITCH_WIDTH))
            .max_w_full()
            .justify_end()
            .child(
                shared::selector_face(row(), self.control_radius())
                    .id("selector-face")
                    .justify_center()
                    .overflow_hidden()
                    .line_height(relative(1.25))
                    .bg(if open { pressed } else { fill })
                    .group_active("choice-trigger", move |d| d.bg(pressed))
                    .border_color(selector_border())
                    .text_color(rgb(theme().ink))
                    .child(div().min_w_0().child(faded(label)))
                    .child(motion::selector_caret(open, cx)),
            )
    }

    // The animated layer and Back handling serve both menu and picker rows.
    // Identity is the page + trigger, never a translated label.
    pub(super) fn motion_options(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let owner = self.settings_nav.page;
        let (field, key) = match owner {
            Page::Tab(Tab::Providers) => return self.effort_options(frame, w, cx),
            Page::Tab(Tab::Chat) => (choices::SEND, 0),
            Page::Tab(Tab::Appearance) => (choices::APPEARANCE[self.choice_index], self.choice_index),
            Page::Widget(widget, Some(i)) => (choices::for_widget(widget)[i], i + 1),
            _ => return div(),
        };
        let selected = field.current(&self.look);
        let opening = self.motion_anchor.clone();
        let widths: Vec<_> = (0..field.len())
            .map(|i| shared::menu_option_width(field.label(i).into(), w))
            .collect();
        let natural = widths.iter().copied().max().unwrap_or_default();
        let radius = self.control_radius();
        let menu = (key, field.title(), field.len(), natural);
        self.settings_popup(frame, w, cx, menu, Some(selected), |i, picker_height, wrapped| {
            let opening = opening.clone();
            let checked = i == selected;
            let label = field.label(i);
            // Android has no hover tooltip. When constrained, show the full
            // choice on as many lines as needed inside the same tap target.
            let caption = div().min_w_0().when_else(wrapped,
                |d| d.whitespace_normal().child(label), |d| d.child(faded(label)));
            let item = if let Some(height) = picker_height {
                let fill = self.picker_background(checked, false);
                picker::choice(
                    i, height, label.into(), checked, Some(fill), caption,
                    checked.then(|| icon("check", metrics::CHECK, theme().link)),
                )
                .flex_none()
                .when(wrapped, |d| d.h_auto().min_h(height).py_1())
            } else {
                let content = shared::menu_option(
                    caption,
                    checked.then(|| icon("check", metrics::CHECK, theme().ink)),
                    radius,
                    rgb(theme().selected).into(),
                ).w(widths[i]);
                self.settings_option(("choice", i), content)
                    .role(Role::MenuItemRadio)
                    .aria_label(label)
                    .aria_selected(checked)
                    .aria_toggled(checked.into())
            };
            item.on_click(cx.listener(move |chat, _, _, cx| {
                cx.stop_propagation();
                if chat.owns_settings_menu(owner, &opening) {
                    chat.apply_selection(field, i, cx);
                }
            }))
        })
    }

    // Bounds alone cannot distinguish a rapid reopen of the same trigger.
    fn owns_settings_menu(&self, page: Page, opening: &Rc<Cell<Bounds<Pixels>>>) -> bool {
        self.on_settings_page(page) && self.motion_menu.is_some()
            && Rc::ptr_eq(opening, &self.motion_anchor)
    }

    // A picker marks the saved value with an inset accent and a check. The
    // transient cursor/press belongs underneath *unselected* rows only.
    pub(super) fn picker_background(&self, selected: bool, cursor: bool) -> Div {
        let radius = self.control_radius();
        if selected {
            return picker::marked_background(radius, rgb(theme().marked).into());
        }
        let hover = rgb(theme().hover).into();
        picker::cursor_background(radius, if cursor { hover } else { transparent_black() })
            .child(div().id("picker-press").absolute().inset_0().rounded(radius)
                .group_active(picker::GROUP, move |d| d.bg(hover)))
    }

    // The native PopupMenu row supplies the horizontal padding exactly once.
    // Both menu_option and providers::effort_row own their 26px face; only
    // the transparent hit slot grows with the large-rows preference.
    fn settings_option(&self, id: impl Into<ElementId>, content: Div) -> Stateful<Div> {
        row().id(id)
            .group("settings-option")
            .flex_none()
            .min_w_0()
            .min_h(rems(self.look.rows().option / 16.))
            .child(
                row().id("option-paint").flex_1().min_w_0()
                    .px(rems(metrics::OPTION_PAD_X / 16.))
                    .rounded(px(self.radii().menu_hover()))
                    .group_active("settings-option", |d| d.bg(rgb(theme().hover)))
                    .child(content),
            )
    }

    fn settings_popup(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
        (key, title, len, natural): (usize, &'static str, usize, Pixels),
        selected: Option<usize>,
        item: impl Fn(usize, Option<Pixels>, bool) -> Stateful<Div>,
    ) -> Div {
        let owner = self.settings_nav.page;
        let rem = w.rem_size();
        // Like gpui-pre's Taffy adapter, snap each length before adding it.
        // Rounding only the total makes the final inset drift at 125%.
        let scaled = |n: f32| w.pixel_snap(rem * (n / 16.));
        // Desktop switches to Picker above VISIBLE (the nine scale steps).
        // On touch there is no search editor, so size to the values rather
        // than reserving the Desktop search field's 300px column.
        let picker_height = (selected.is_some() && len > picker::VISIBLE)
            .then(|| picker::row_height(w, px(self.look.rows().picker)));
        let (pad, gap, slot, limit) = if let Some(row) = picker_height {
            let pad = w.pixel_snap(picker::popup_padding().to_pixels(rem));
            (pad, px(0.), row, picker::list_height(row, len))
        } else {
            // PopupMenu's own limits include p_1, not the extra corner inset.
            (
                scaled(metrics::MENU_PAD + self.radii().menu_inset()),
                scaled(metrics::OPTION_GAP),
                scaled(self.look.rows().option),
                scaled(metrics::MENU_MAX_HEIGHT) - scaled(metrics::MENU_PAD) * 2.,
            )
        };
        let content_height = slot * len + gap * len.saturating_sub(1);
        let outer = (pad + w.pixel_snap(px(1.))) * 2.;
        // context.rs explicitly clears PopupMenu's default 8rem minimum.
        let ideal_width = w.pixel_snap(natural) + scaled(metrics::OPTION_PAD_X) * 2.;
        let max_width = scaled(metrics::MENU_MAX_WIDTH) - scaled(metrics::MENU_PAD) * 2.;
        let preferred = size(ideal_width.min(max_width) + outer, content_height.min(limit) + outer);
        // The measured face follows layout while open. It is no longer
        // written after dismissal: freeze the last position, not the one
        // before a rotation or scroll at the start of the interaction.
        let opening = self.motion_anchor.clone();
        let anchor = opening.get();
        let (width, left, room, offset, up) = fit_menu(
            preferred, slot + outer, anchor, w.viewport_size(), safe_area(w),
        );
        // A constrained widget caption may need two lines. Let the native
        // row grow and scroll the actual content, not a fixed count of slots.
        let wrapped = selected.is_none() || width < ideal_width + outer;
        let height = preferred.height.min(room);
        let scrollable = wrapped || content_height + outer > height;
        let scroll = &self.settings_nav.menu;
        let viewport = (height - outer).max(px(0.));
        // Fixed-height pickers can jump immediately. Wrapped labels have
        // variable heights: let GPUI reveal the actual row after the first
        // layout. Never reapply the initial position on subsequent swipes.
        if !frame.closing && scrollable && scroll.bounds().is_empty()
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
            .role(if picker_height.is_some() { Role::ListBox } else { Role::Menu })
            .aria_label(title)
            .min_h_0()
            .min_w_0()
            .gap(gap)
            .when(scrollable, |d| d.overflow_y_scroll().track_scroll(scroll))
            .children((0..len).map(|i| item(i, picker_height, wrapped)));
        let menu = shared::popup(
            col(), shared::PopupKind::Selector, rgb(theme().popover).into(),
            rgb(theme().ink).into(), self.corners(),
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
            .child(items)
            .when(frame.closing, |d| d.child(
                div().absolute().inset_0().occlude()
                    .capture_any_mouse_down(|_, win, cx| {
                        win.prevent_default();
                        cx.stop_propagation();
                    })
                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            ));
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
                        if chat.owns_settings_menu(owner, &opening) {
                            chat.motion_menu = None;
                            cx.notify();
                        }
                    })))
            })
            .when(width > px(0.) && height > px(0.), |d| {
                // Fade the complete stationary outline and body, including
                // the inert exit above. No expanding clip or moving edge.
                d.child(shared::popup_fade(menu.relative(), frame.opacity))
            })
    }
    pub(super) fn on_settings_page(&self, page: Page) -> bool {
        self.panel == Some(Panel::Appearance) && self.settings_nav.page == page
    }

    pub(super) fn settings_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::Appearance) || !self.settings_nav.select(page, self.paired) {
            return;
        }
        if !self.demo && page.tab() != Some(Tab::Providers) {
            self.providers = None;
        }
        self.slider = None;
        self.reorder = None;
        self.provider_view.cancel_drag();
        self.settings_nav.picker.model = None;
        self.motion_menu = None;
        // Don't replay a closing selector against another page's trigger.
        self.menu_layer = Layer::default();
        cx.notify();
    }

    fn chat_options(&self, cx: &Context<Self>) -> Div {
        let dialog = self
            .card()
            .child(self.numeric("Размер текста", Control::Font, cx))
            .child(cell(self.flag(TranscriptFlag::CompactTools, cx), true))
            .child(cell(self.flag(TranscriptFlag::AutoScroll, cx), true));
        col()
            .gap_5()
            .child(section("Диалог").child(dialog))
            .child(self.caption_options(cx))
            .child(section("Поле ввода")
                .child(self.card().child(self.selector(0, choices::SEND, cx)))
                .child(small().child("Для внешней клавиатуры. Shift+Enter и клавиша ввода на экране переносят строку.")))
    }

    fn appearance_options(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let choice = |i: usize| self.selector_row(i, choices::APPEARANCE[i], narrow, cx);
        let themes = self.card()
            .child(choice(0))
            .child(cell(choice(1), true))
            .child(cell(choice(2), true));
        let appearance = self.card()
            .child(choice(3))
            .child(cell(self.numeric("Скругление углов", Control::Radius, cx), true))
            .child(cell(choice(4), true))
            .child(cell(choice(5), true))
            .child(cell(
                self.switch_row(
                    switch_line("Крупные строки", false, self.form_height()).id("large-rows"),
                    "Крупные строки",
                    self.look.large_rows,
                    Appearance::default().large_rows,
                    cx,
                    |chat, value| {
                        chat.look.large_rows = value;
                        chat.list.remeasure();
                    },
                ),
                true,
            ));
        col().gap_5()
            .child(section("Тема").child(themes))
            .child(section("Интерфейс").child(appearance))
    }

    fn connection_options(&self, cx: &Context<Self>) -> Div {
        let label = "Связь в фоне";
        let background = switch_line(label, false, self.form_height())
            .id("background-link").role(Role::Switch)
            .aria_label(label).aria_toggled(self.background.into())
            .rounded(self.control_radius()).active(|d| d.bg(rgb(theme().hover)))
            .child(toggle(self.background, self.radii(), cx))
            .on_click(cx.listener(|chat, _, _, _| {
                if chat.paired && chat.settings_idle(Page::Tab(Tab::Connection)) {
                    chat.os.set_background(!chat.background);
                }
            }));
        let unpair = setting("Отвязать устройство", self.form_height())
            .id("unpair")
            .role(Role::Button)
            .rounded(self.control_radius())
            .aria_label("Отвязать устройство")
            .text_color(rgb(theme().danger))
            .active(|d| d.bg(rgb(theme().hover)))
            .child(icon("unlink", 16., theme().danger))
            .on_click(cx.listener(|chat, _, w, cx| {
                if chat.paired && chat.settings_idle(Page::Tab(Tab::Connection)) {
                    chat.open(Panel::Forget, w, cx);
                }
            }));
        section(Tab::Connection.title()).child(self.card()
            .child(background)
            .child(small().px_4().pb_2().child("Сохранять соединение с компьютером и показывать ход работы в тихом уведомлении. На Android 16 и новее таймер может появиться в строке состояния."))
            .child(cell(unpair, true)))
    }

    // Desktop settings/nav.rs: the list contains sections only. The same
    // list fills a compact screen or stays mounted beside the current page.
    fn settings_list(&self, sidebar: bool, narrow: bool, cx: &Context<Self>) -> Div {
        let owner = self.settings_nav.page;
        let scroll = &self.settings_nav.index;
        let list = col()
            .id("settings-pages")
            .role(Role::Navigation)
            .aria_label("Разделы настроек")
            .flex_1()
            .min_h_0()
            .px_2()
            .pb_3()
            .gap(px(metrics::COMPACT_ROW_GAP))
            .overflow_y_scroll()
            .track_scroll(scroll)
            .child(shared::navigation_heading("Клиент", rgb(theme().quiet).into()).flex_none())
            .children(Tab::available(self.paired).iter().flat_map(|&tab| {
                let selected = owner.tab() == Some(tab);
                let item = self.line(("settings-nav", tab as usize), tab.title());
                let target = shared::navigation_item(item, self.control_radius())
                    .aria_selected(selected)
                    .line_height(px(metrics::CAPTION_LINE))
                    .text_color(rgb(theme().ink))
                    .when(selected, |d| d.bg(rgb(theme().selected)))
                    .when(!selected, |d| d.hover(|s| s.bg(rgb(theme().hover))))
                    .child(icon(tab.icon(), 14., theme().quiet))
                    .when(narrow, |d| d.h_auto().py_1())
                    .child(div().flex_1().min_w_0().when_else(narrow,
                        |d| d.child(tab.title()), |d| d.child(faded(tab.title()))))
                    .when(!sidebar, |d| {
                        d.child(icon("chevron-right", metrics::CARET, theme().dim))
                    })
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.settings_idle(owner) {
                            chat.settings_page(Page::Tab(tab), cx);
                            if tab == Tab::Providers {
                                chat.load_providers(w, cx);
                            }
                        }
                    }));
                (tab == Tab::Providers).then(|| {
                    shared::navigation_heading("Профиль", rgb(theme().quiet).into()).flex_none().into_any_element()
                }).into_iter().chain(std::iter::once(target.into_any_element()))
            }));
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(list)
            .child(fades::panel(scroll.clone(), theme().rail))
    }

    fn settings_header(&self, title: &'static str, cx: &Context<Self>) -> Div {
        self.header_bar().pr_4()
            .child(
                self.header_icon("back", "Назад", "chevron-left", theme().quiet)
                    .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
            )
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(faded(title)),
            )
    }

    pub(super) fn settings(&self, width: Pixels, w: &Window, cx: &Context<Self>) -> Div {
        let rem = w.rem_size();
        // The caller already subtracted both safe insets. Leave at least
        // 29rem for the form and cap both columns on tablet-sized windows.
        let sidebar = (width >= rem * 42.).then(|| (width * 0.3).max(rem * 13.).min(rem * 17.));
        let shell = col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .text_size(px(14.))
            .line_height(px(20.));
        let shell = shell.when(self.save_failed.get(), |d| d.child(
            small().px_3().py_1().text_color(rgb(theme().danger))
                .child("Не удалось сохранить оформление на телефоне"),
        ));
        let shell = if let Some(rail) = sidebar {
            shell.flex_row().child(
                col()
                    .w(rail)
                    .flex_none()
                    .min_h_0()
                    .child(self.settings_header("Настройки", cx))
                    .child(self.settings_list(true, false, cx)),
            )
        } else {
            shell
        };
        let (title, body) = match self.settings_nav.page {
            Page::Index if sidebar.is_some() => {
                return shell.child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .rounded_t(self.corners())
                        .bg(rgb(theme().bg))
                        .child(icon("settings", 24., theme().dim))
                        .child(small().child("Выберите раздел")),
                );
            }
            Page::Index => {
                return shell
                    .child(self.settings_header("Настройки", cx))
                    .child(self.settings_list(false, width < px(224.), cx));
            }
            Page::Tab(tab) => {
                let body = match tab {
                    Tab::Chat => self.chat_options(cx),
                    Tab::Appearance => self.appearance_options(width < rem * 16., cx),
                    Tab::Widgets => self.widget_options(width, cx),
                    Tab::Providers => {
                        let title = tab.title();
                        return shell.when(sidebar.is_none(), |d| d.child(self.settings_header(title, cx)))
                            .child(self.provider_options(w, cx));
                    }
                    Tab::Connection => self.connection_options(cx),
                };
                (tab.title(), body)
            }
            Page::Widget(widget, _) => (widget.title(), self.widget_preferences(widget, cx)),
        };
        let scroll = self.settings_nav.scroll();
        let content = col()
            .w_full()
            .max_w(px(752.))
            .flex_none()
            .py_4()
            .when_else(width < rem * 16., |d| d.px_1(), |d| d.px_4())
            .when(sidebar.is_some(), |d| {
                d.gap_5().child(
                    div().text_xl().font_weight(FontWeight::SEMIBOLD).child(title),
                )
            })
            .child(body.flex_none());
        let pane = col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .rounded_t(self.corners())
            .overflow_hidden()
            .bg(rgb(theme().bg))
            .child(
                col()
                    .id("settings-scroll")
                    .role(Role::Region)
                    .aria_label(title)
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
                                col().w_full().items_center().child(content).into_any_element(),
                            )),
                    ),
            )
            .child(fades::panel(scroll.clone(), theme().bg));
        shell
            .when(sidebar.is_none(), |d| d.child(self.settings_header(title, cx)))
            .child(pane)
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
        let owner = self.settings_nav.page;
        let stride = 1;
        let step = |increase: bool| {
            let entity = cx.entity();
            move |_: Option<&accesskit::ActionData>, _: &mut Window, cx: &mut App| {
                entity.update(cx, |chat, cx| {
                    if chat.settings_idle(owner) {
                        let next = if increase { (value + stride).min(max) } else { value.saturating_sub(stride).max(min) };
                        chat.commit_size(control, Some((next - min) / stride));
                        cx.notify();
                    }
                });
            }
        };
        let track = self.track(control, Some((value - min) / stride), (max - min) / stride + 1, cx)
            .w_full()
            .role(Role::Slider)
            .aria_label(title)
            .aria_numeric_value_step(stride as f64)
            .on_a11y_action(AccessibleAction::Increment, step(true))
            .on_a11y_action(AccessibleAction::Decrement, step(false))
            .aria_min_numeric_value(min as f64)
            .aria_max_numeric_value(max as f64)
            .aria_numeric_value(value as f64)
            .aria_value(format!("{value} {unit}"));
        // Keep numeric controls at the interface size, not the chat font size.
        let slider = shared::settings_slider(
            track,
            div().child(format!("{value} {unit}")),
            div().child(format!("{} {unit}", "0".repeat(max.to_string().len()))),
        )
        .font_features(FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
        slider_row(title, reset, self.form_height(), slider)
    }

    fn commit_size(&mut self, key: Control, position: Option<usize>) {
        if write_size(&mut self.look, key, position) {
            self.persist();
            if matches!(key, Control::Font) {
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
            _ => {
                self.panel == Some(Panel::Appearance)
                    && self.settings_nav.page.owns_slider(key)
                    && self.motion_menu.is_none()
                    && self.reorder.is_none()
            }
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
        let effort_event = pill.then(|| self.widget_event());
        let radius = self.control_radius();
        let thumb = self.effort_thumb.clone();
        div()
            .flex_1()
            .id(("track", key as usize))
            .min_w_0()
            .h(if pill { px(self.look.rows().picker) } else { self.form_height() })
            .relative()
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, w, cx| {
                        let edge = if pill { px(PILL / 2.) } else { px(0.) };
                        let width = (b.size.width - edge * 2.).max(px(1.));
                        let at = |i: usize| {
                            b.left()
                                + edge
                                + width * (i as f32 / count.saturating_sub(1).max(1) as f32)
                        };
                        let middle = b.center().y;
                        let rem = w.rem_size();
                        let mut bar = |x: Pixels,
                                       y: Pixels,
                                       width: Pixels,
                                       height: Pixels,
                                       r: Pixels,
                                       color: Hsla| {
                            w.paint_quad(
                                fill(
                                    Bounds::new(point(x, y - height * 0.5), size(width, height)),
                                    color,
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
                            // Native compact sliders remain pills even on square cards.
                            let rail = rems(4. / 16.).to_pixels(rem);
                            let marker = rems(3. / 16.).to_pixels(rem);
                            let thumb = rems(14. / 16.).to_pixels(rem);
                            bar(b.left(), middle, b.size.width, rail, rail / 2., rgb(theme().edge).into());
                            bar(b.left(), middle, x - b.left(), rail, rail / 2., Hsla::from(rgb(theme().ink)).opacity(0.6));
                            bar(x - marker / 2., middle, marker, thumb, marker / 2., rgb(theme().ink).into());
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
                                if let Some(event) = effort_event
                                    && (!chat.owns_widget(event, Panel::Models) || chat.pending || chat.model_blocked())
                                {
                                    return false;
                                }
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
            px(38.),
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
            (px(172.), px(68.), px(440.), px(228.), false)
        );
    }

    #[test]
    fn compact_selector_has_no_eight_rem_floor_and_aligns_to_the_outer_face() {
        let face = Bounds::new(point(px(211.), px(96.)), size(px(72.), px(24.)));
        let fit = fit_menu(
            size(px(92.), px(238.)), px(42.), face, size(px(360.), px(700.)), Edges::default(),
        );
        assert_eq!(fit, (px(92.), px(191.), px(560.), px(128.), false));
    }

    #[test]
    fn long_widget_menu_flips_and_fits_where_a_short_menu_opens_below() {
        let anchor = Bounds::new(point(px(80.), px(240.)), size(px(100.), px(32.)));
        let fit = |height| fit_menu(
            size(px(300.), px(height)), px(38.), anchor, size(px(200.), px(440.)), Edges::default(),
        );
        assert!(!fit(104.).4);
        assert_eq!(fit(286.), (px(176.), px(12.), px(220.), px(208.), true));
    }

    #[test]
    fn stale_anchor_after_rotation_keeps_menu_on_screen() {
        let anchor = Bounds::new(point(px(500.), px(320.)), size(px(80.), px(40.)));
        let (width, left, height, offset, up) = fit(180., 110., 20., 15., 11., 9., anchor);
        assert!(up);
        assert_eq!(height, px(55.));
        assert_eq!(px(110.) - offset, px(87.));
        assert_eq!(left + width, px(153.));
        assert_eq!(left, px(21.));
    }

    #[test]
    fn narrow_insets_and_short_room_never_create_negative_or_offscreen_geometry() {
        let anchor = Bounds::new(point(px(12.), px(24.)), size(px(16.), px(35.)));
        let (width, left, height, offset, up) = fit(28., 70., 20., 12., 18., 12., anchor);
        assert!(!up);
        assert_eq!(width, px(0.));
        assert_eq!(left, px(24.));
        assert_eq!(height, px(32.));
        assert_eq!(offset, px(20.));
    }
}
