//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. The previous positions stay in place until a long press is released.
use super::*;
use crate::control_metrics as metrics;
use crate::layout::{BarMetrics, Placement, wrapped_end};
use crate::turn_caption;
use settings::Control;
use std::{cell::Cell, rc::Rc};

mod metric;
mod quota;
use crate::indicators::Usage;

#[derive(Default)]
pub(super) struct ModelViewport {
    projection: crate::catalog::ModelProjection,
    list: Option<ListState>,
}

impl ModelViewport {
    fn rows(
        &mut self,
        view: OptionsView,
        query: &str,
        options: &[wire::SettingChoice],
        height: Pixels,
    ) -> Option<(Rc<[crate::catalog::ModelLine]>, Option<ListState>)> {
        let Some((rows, changed)) = self.projection.rows((view.visit, view.revision), query, options) else {
            self.list = None;
            return None;
        };
        if changed {
            self.list = (rows.len() > crate::catalog::ModelProjection::EAGER_ROWS).then(|| {
                ListState::new(rows.len(), ListAlignment::Top, px(72.))
                    .with_uniform_item_height(height)
            });
        }
        Some((rows, self.list.clone()))
    }
}

type Rect = Bounds<Pixels>;
#[derive(Default, Clone)]
pub(super) struct Geometry {
    lanes: [Rc<Cell<Option<Rect>>>; 3],
    badges: [Rc<Cell<Option<Rect>>>; crate::layout::Layout::COUNT],
}
fn measure(target: Rc<Cell<Option<Rect>>>) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            // Long presses use our own geometry, not GPUI's clipped hitboxes.
            // Scrolled-out badges must not catch touches on Attach or Send.
            let visible = bounds.intersect(&window.content_mask().bounds);
            target.set((!visible.is_empty()).then_some(visible));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}
impl Geometry {
    pub fn clear(&self) {
        for slot in self.badges.iter().chain(&self.lanes) {
            slot.set(None);
        }
    }
    fn hit(&self, p: Point<Pixels>, look: &Appearance) -> Option<Widget> {
        look.widgets
            .0
            .iter()
            .find(|entry| {
                !entry.pinned
                    && self.badges[entry.widget as usize]
                        .get()
                        .is_some_and(|b| b.contains(&p))
            })
            .map(|e| e.widget)
    }
    fn target(&self, drag: &Drag, look: &Appearance) -> Option<(Lane, bool, Option<Widget>, Rect)> {
        for lane in [Lane::Header, Lane::Dock, Lane::Controls] {
            let Some(mut rect) = self.lanes[lane as usize].get() else {
                continue;
            };
            if !rect.dilate(px(6.)).contains(&drag.at) {
                continue;
            }
            let mut end = drag.at.x > rect.center().x;
            let mut rows = [None; 2];
            for p in look.widgets.0 {
                if p.lane == lane && let Some(b) = self.badges[p.widget as usize].get() {
                    rows[p.end as usize] = Some(b);
                    if b.contains(&drag.at) {
                        end = p.end;
                    }
                }
            }
            if let Some(side) = wrapped_end(
                drag.at.y.into(),
                rows[0].map(|b| b.bottom().into()),
                rows[1].map(|b| b.top().into()),
            ) {
                end = side;
            }
            if let Some(row) = rows[end as usize] {
                rect.origin.y = row.top();
                rect.size.height = row.size.height;
            }
            let mut before = None;
            let mut x = if end {
                rect.right() - px(7.)
            } else {
                rect.left() + px(7.)
            };
            for p in look.widgets.0 {
                if p.lane == lane
                    && p.end == end
                    && p.widget != drag.widget
                    && let Some(b) = self.badges[p.widget as usize].get()
                {
                    if drag.at.x < b.center().x {
                        before = Some(p.widget);
                        x = b.left() - px(2.);
                        break;
                    }
                    x = b.right() + px(2.);
                }
            }
            rect.origin.x = x;
            rect.size.width = px(3.);
            return Some((lane, end, before, rect));
        }
        None
    }
}

pub(super) struct Drag {
    widget: Widget,
    at: Point<Pixels>,
}
fn fit_popup_height(
    anchor: Bounds<Pixels>,
    height: Pixels,
    safe_top: Pixels,
    keyboard_inset: Pixels,
    header: bool,
) -> (Pixels, Pixels, Pixels) {
    let safe_top = safe_top.min(height);
    let keyboard_inset = keyboard_inset.min(height - safe_top);
    let room = height - safe_top - keyboard_inset;
    // Preserve a minimum usable body when it fits. Drop the surrounding
    // margins before drawing over the keyboard on a short viewport.
    let min_body = room.min(px(76.));
    let extra = room - min_body;
    let pad_top = px(8.).min(extra);
    let pad_bottom = px(if header { 8. } else { 12. }).min(extra - pad_top);
    let top_floor = safe_top + pad_top;
    let bottom_floor = keyboard_inset + pad_bottom;
    let slack = extra - pad_top - pad_bottom;
    let (top, bottom) = if header {
        let anchor_top = anchor.bottom().max(safe_top + px(40.)) + px(4.);
        (
            anchor_top.max(top_floor).min(top_floor + slack),
            bottom_floor,
        )
    } else {
        let anchor_bottom = height - anchor.top() + px(5.);
        (
            top_floor,
            anchor_bottom.max(bottom_floor).min(bottom_floor + slack),
        )
    };
    (top, bottom, (height - top - bottom).max(px(0.)))
}

// The surrounding chat tracks root focus on mouse-down. Keep taps on the
// anchored menu from blurring the current editor before on_click runs.
fn preserve_editor(_: &MouseDownEvent, w: &mut Window, _: &mut App) {
    w.prevent_default();
}

impl Chat {
    pub(super) fn lane_bounds(&self, lane: Lane) -> impl IntoElement + use<> {
        measure(self.geometry.lanes[lane as usize].clone())
    }
    // Visibility, labels and the popup all read the same per-frame
    // metadata. Don't scan a long history once per widget placement.
    pub(super) fn badge_turn(&self) -> Option<&wire::TurnInfo> {
        if !self.demo && self.active.is_none() {
            return None;
        }
        let needs_turn = self.panel == Some(Panel::Metrics)
            || self.dragging.as_ref().is_some_and(|d| d.widget != Widget::Model)
            || self
                .look
                .widgets
                .0
                .iter()
                .any(|p| p.visible && p.widget != Widget::Model);
        needs_turn.then(|| self.thread.tail.live_usage.as_ref().or_else(|| self.thread.last_turn())).flatten()
    }

    fn visible(&self, p: &Placement, turn: Option<&wire::TurnInfo>) -> bool {
        if !p.visible || (!self.demo && self.active.is_none()) {
            return false;
        }
        match p.widget {
            Widget::Model => true,
            Widget::Context => !self.look.indicators.hide_empty_context || self.thread.tail.context.is_some(),
            Widget::Quota => !self.look.indicators.hide_empty_quota || self.thread.tail.quota.as_ref().is_some_and(|q| {
                crate::indicators::quota::visible(q, self.look.indicators.hide_zero_credits)
            }),
            Widget::Usage => matches!(self.look.indicators.usage, Usage::Title | Usage::Icon) || turn.is_some_and(|t| {
                t.input_tokens.is_some() || t.output_tokens.is_some()
            }),
            Widget::Speed => !self.look.indicators.hide_empty_speed || self.speed().is_some(),
        }
    }
    pub(super) fn bar_metrics(&self) -> BarMetrics {
        BarMetrics::new(self.look.rows(), self.widget_scale())
    }

    // Match Desktop's two independent composer strips. Only the items pan;
    // the lane drop surface, pending request and action buttons stay put.
    pub(super) fn badge_strip(
        &self,
        lane: Lane,
        end: bool,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let badges = self.badges(lane, end, turn, cx);
        (!badges.is_empty()).then(|| {
            row()
                .id((if end { "badges-end" } else { "badges-start" }, lane as usize))
                .min_w_0()
                .max_w_full()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .children(badges)
        })
    }

    fn speed(&self) -> Option<f64> {
        self.thread.tail.live_usage.as_ref().and_then(|t| t.tps)
            .or_else(|| self.thread.last_turn().and_then(|t| t.tps))
    }

    pub(super) fn badge_face(&self, id: Widget, turn: Option<&wire::TurnInfo>) -> Div {
        self.badge_content(id, turn, false)
    }

    fn badge_content(&self, id: Widget, turn: Option<&wire::TurnInfo>, scrollable: bool) -> Div {
        let scale = self.widget_scale();
        let mut body = row()
            .min_w_0()
            .text_size(px(14. * scale))
            .line_height(px(20. * scale))
            .gap(px(4. * scale));
        let label: SharedString = match id {
            Widget::Model => {
                if self.thread.deferred.is_some() {
                    body = body.text_color(rgb(BLUE));
                }
                self.thread.caption().into()
            }
            Widget::Usage => {
                if matches!(self.look.indicators.usage, Usage::Icon | Usage::Title) {
                    body = body.child(icon("chart-column", 14. * scale, QUIET));
                    if self.look.indicators.usage == Usage::Icon {
                        return body.size(px(22. * scale)).justify_center();
                    }
                }
                self.look.indicators.tokens(turn).into()
            }
            Widget::Quota => return body.child(quota::face(self, scale)),
            Widget::Context => {
                let Some(usage) = self.thread.tail.context.as_ref() else {
                    return body.size(px(22. * scale)).justify_center()
                        .child(icon("database", 14. * scale, QUIET));
                };
                if let Some(max) = usage.max.filter(|&n| n > 0) {
                    let color = match usage.trigger.filter(|&limit| limit > 0) {
                        Some(limit) if usage.used >= limit => RED,
                        Some(limit) if u64::from(usage.used) * 5 >= u64::from(limit) * 4 => 0xeab96a,
                        _ => QUIET,
                    };
                    let fraction = usage.used as f64 / max as f64;
                    return body.child(metric::ring(fraction as f32, scale, color, self.look.indicators.context));
                }
                body = body.child(icon("database", 14. * scale, QUIET));
                metric::count(usage.used).into()
            }
            Widget::Speed => self.look.indicators.speed(self.speed()).into(),
        };
        // Let the viewport clip a wide metric, not the text element. In
        // particular All + exact counts must remain readable by panning.
        let text = if scrollable && id != Widget::Model {
            div().flex_none().whitespace_nowrap()
        } else {
            div().min_w_0().truncate()
        };
        body.child(text.child(label))
    }
    pub(super) fn badges(
        &self,
        lane: Lane,
        end: bool,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let bar = self.bar_metrics();
        let scale = self.widget_scale();
        self.look
            .widgets
            .0
            .into_iter()
            .filter(|p| p.lane == lane && p.end == end && self.visible(p, turn))
            .map(|p| {
                let id = p.widget;
                let title = match id {
                    Widget::Model => "Модель и рассуждения",
                    Widget::Context => "Контекст",
                    Widget::Quota => "Лимиты модели",
                    Widget::Usage => "Cache hit и токены",
                    Widget::Speed => "Скорость последнего ответа",
                };
                let active = match self.panel {
                    Some(Panel::Models | Panel::ModelList) => id == Widget::Model,
                    Some(Panel::Metrics) => self.popup_widget == id,
                    _ => false,
                };
                let mut face = self.badge_content(id, turn, lane != Lane::Header);
                if lane != Lane::Header {
                    // Limit provider-supplied model names, not exact token totals.
                    // Desktop item_box adds 2px per side outside the h_7 badge.
                    face = row()
                        .min_h(px(bar.badge))
                        .px(px(4. * scale))
                        .rounded(self.control_radius())
                        .when(active, |d| d.bg(choice_fill()))
                        .child(face.when(id == Widget::Model, |d| d.max_w(px(240. * scale))));
                }
                row()
                    .relative()
                    .id(("badge", id as usize))
                    .on_mouse_down(MouseButton::Left, preserve_editor)
                    .aria_label(title)
                    .justify_center()
                    .map(|d| {
                        if lane == Lane::Header {
                            d.min_w_0().min_h(px(34.)).max_w(px(148.)).px(px(4.))
                                .when(!matches!(id, Widget::Model | Widget::Usage), |d| d.flex_none())
                                .when(active, |d| d.bg(choice_fill()))
                        } else {
                            d.flex_none().min_w(px(bar.badge_slot)).min_h(px(bar.badge_slot))
                                .px(px(2. * scale))
                        }
                    })
                    .when(
                        self.dragging.as_ref().is_some_and(|drag| drag.widget == id),
                        |d| d.opacity(0.42),
                    )
                    .active(|d| d.bg(rgb(HOVER)))
                    .rounded(self.control_radius())
                    .child(measure(self.geometry.badges[id as usize].clone()))
                    .child(face)
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.popup_widget = id;
                        chat.popup_anchor = chat.geometry.badges[id as usize].get();
                        if id == Widget::Model {
                            chat.open(Panel::Models, w, cx);
                            // Keep cached choices interactive while Desktop refreshes the catalog.
                            if !chat.demo && chat.active.is_some() && chat.link.is_some() {
                                chat.queued_catalog = Some(CatalogRefresh::Models);
                                chat.apply_catalog_refresh(w, cx, true);
                            }
                        } else {
                            chat.open(Panel::Metrics, w, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect()
    }
    pub(super) fn widget_gestures(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let entity = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, win, _| {
                win.on_mouse_event(move |event: &LongPressEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let claimed = entity.update(cx, |chat, cx| {
                        if event.phase == TouchPhase::Started {
                            let Some(widget) = chat.geometry.hit(event.start_position, &chat.look)
                            else {
                                return false;
                            };
                            w.capture_long_press(&cx.entity());
                            chat.dragging = Some(Drag {
                                widget,
                                at: event.position,
                            });
                        } else {
                            let Some(drag) = &mut chat.dragging else {
                                return false;
                            };
                            drag.at = event.position;
                            if event.phase == TouchPhase::Ended
                                || event.phase == TouchPhase::Cancelled
                            {
                                let drag = chat.dragging.take().unwrap();
                                if event.phase == TouchPhase::Ended
                                    && let Some((lane, end, before, _)) =
                                        chat.geometry.target(&drag, &chat.look)
                                {
                                    chat.look.widgets.place(drag.widget, lane, end, before);
                                    chat.persist();
                                }
                            }
                        }
                        cx.notify();
                        true
                    });
                    if claimed {
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
    pub(super) fn widget_overlay(
        &self,
        drag: &Drag,
        w: &Window,
        turn: Option<&wire::TurnInfo>,
    ) -> Div {
        let target = self.geometry.target(drag, &self.look);
        let at = drag.at;
        let size = w.viewport_size();
        let safe = safe_area(w);
        let left = (at.x - px(50.))
            .min(size.width - px(170.) - safe.right)
            .max(safe.left);
        let y = if at.y < safe.top + px(60.) {
            at.y + px(28.)
        } else {
            at.y - px(57.)
        };
        div()
            .absolute()
            .inset_0()
            .when_some(target, |d, (_, _, _, rect)| {
                d.child(
                    div()
                        .absolute()
                        .left(rect.left())
                        .top(rect.top())
                        .h(rect.size.height)
                        .w(px(3.))
                        .bg(rgb(BLUE)),
                )
            })
            .child(
                row()
                    .absolute()
                    .left(left)
                    .top(y)
                    .max_w(px(166.))
                    .px_2()
                    .py_1p5()
                    .rounded(self.control_radius())
                    .bg(rgb(HOVER))
                    .border_1()
                    .border_color(rgb(if target.is_some() { BLUE } else { EDGE }))
                    .child(self.badge_face(drag.widget, turn)),
            )
    }
    pub(super) fn options_view(&self) -> OptionsView {
        OptionsView {
            visit: self.visit,
            revision: self.thread.options_revision(),
        }
    }

    pub(super) fn choose_option(
        &mut self,
        view: OptionsView,
        id: &str,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The index belongs to the view that drew the row, never its successor.
        // An in-flight read needn't swallow a tap: record its choice by value.
        // apply_deferred waits for the read and options() revalidates the value.
        // A dismissed sheet can still have an event in flight even
        // though the active chat and catalog revision are unchanged.
        let surface = match id {
            "model" => Panel::ModelList,
            "reasoning_effort" => Panel::Models,
            _ => return,
        };
        if self.panel != Some(surface)
            || view != self.options_view()
            || self.pending
            || (!self.ready && !self.demo)
        {
            return;
        }
        if !self.thread.choose_at(id, i, self.demo) {
            return;
        }
        if !self.demo {
            self.apply_deferred(w, cx);
        }
        if id == "model" {
            self.open(Panel::Models, w, cx);
        }
        cx.notify();
    }
    fn model_menu(&self, cx: &Context<Self>) -> Div {
        let mut body = col().w_full().gap_1();
        let model = self.thread.settings.iter().find(|f| f.id == "model");
        let effort = self
            .thread
            .settings
            .iter()
            .find(|f| f.id == "reasoning_effort");
        if model.is_none() && self.loading {
            return body.child(row().min_h(px(36.)).justify_center().child(motion::spinner(14., QUIET)));
        }
        if let Some(f) = model {
            let name = if f.options.is_empty() {
                "Модель"
            } else {
                let selected = self.thread.selected(f);
                f.options
                    .iter()
                    .find(|item| item.value == selected)
                    .map_or("Модель", |v| v.name.as_str())
            };
            let (entry, title) = self.labeled_line("choose-model", name);
            body = body.child(
                entry.px_0().min_h(px(self.look.rows().setting))
                    .child(
                        shared::selector_face(row(), self.control_radius())
                            .w_full()
                            .bg(rgb(INPUT))
                            .border_color(selector_border())
                            .child(div().flex_1().min_w_0().whitespace_nowrap().text_ellipsis().child(title))
                            .child(icon("chevron-right", metrics::CARET, QUIET))
                            .when(self.pending || self.loading, |d| {
                                d.child(motion::spinner(14., QUIET))
                            }),
                    )
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::ModelList, w, cx))),
            );
        }
        if self.thread.deferred.is_some() {
            body = body.child(small().child("Выбор применится после ответа"));
        }
        if let Some(field) = effort.filter(|field| {
            field.options.len() > 1 && !self
                .thread
                .deferred
                .as_ref()
                .is_some_and(|(id, _)| id == "model")
        }) {
            let selected = self.scrub(Control::Effort).or_else(|| {
                let value = self.thread.selected(field);
                field.options.iter().position(|o| o.value == value)
            });
            let label = selected
                .and_then(|n| field.options.get(n))
                .map_or("Уровень выбирает провайдер", |v| {
                    v.name.as_str()
                });
            body = body
                .child(
                    small()
                        .text_center()
                        .text_color(rgb(INK))
                        .child(label.to_owned()),
                )
                .child(row().w_full().child(self.track(
                    Control::Effort,
                    selected,
                    field.options.len(),
                    cx,
                )));
        }
        body
    }
    fn model_provider(&self, provider: &str) -> Div {
        row().flex_none().min_h(px(self.look.rows().picker)).px_2()
            .child(small().min_w_0().text_color(rgb(QUIET)).child(provider.to_owned()))
    }

    fn model_choice(&self, f: &wire::Setting, i: usize, view: OptionsView, cx: &Context<Self>) -> Stateful<Div> {
        let option = &f.options[i];
        let selected = option.value == self.thread.selected(f);
        let (entry, title) = self.labeled_line(("choice", i), &option.name);
        // Desktop picker.rs uses an inset selection, not the full-width
        // committed surface of a settings menu. Long model names can wrap.
        entry
            .relative()
            .min_h(px(self.look.rows().picker))
            .px_2()
            .aria_selected(selected)
            .when(selected, |d| d.child(
                div().absolute().left(px(3.)).right(px(3.)).top(px(2.)).bottom(px(2.))
                    .rounded(self.control_radius()).bg(choice_fill()),
            ))
            .child(div().flex_1().min_w_0().child(title))
            .when(selected, |d| d.child(icon("check", metrics::CHECK, BLUE)))
            .on_click(cx.listener(move |chat, _, w, cx| chat.choose_option(view, "model", i, w, cx)))
    }

    fn model_line(
        &self, f: &wire::Setting, item: crate::catalog::ModelLine, view: OptionsView, cx: &Context<Self>,
    ) -> AnyElement {
        match item {
            crate::catalog::ModelLine::Provider(i) => {
                if let Some(provider) = f.options.get(i as usize).and_then(|o| o.group.as_deref()) {
                    self.model_provider(provider).into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            crate::catalog::ModelLine::Choice(i) if (i as usize) < f.options.len() => {
                self.model_choice(f, i as usize, view, cx).into_any_element()
            }
            _ => div().into_any_element(),
        }
    }

    fn model_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let view = self.options_view();
        let header = row()
            .flex_none()
            .child(
                self.button("back-model", "Назад")
                    .child(icon("chevron-left", 16., INK))
                    .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
            )
            .child(self.catalog_header(Panel::ModelList, "Модель", w, cx));
        let height = px(self.look.rows().picker);
        // Keep the searchable header and up to eight choices visible.
        let surface = col().min_h_0().max_h(px(44.) + height * 8.).child(header);
        let eager = col().id("choices").min_h_0().overflow_y_scroll();
        let Some(f) = self.thread.settings.iter().find(|f| f.id == "model") else {
            *self.model_viewport.borrow_mut() = ModelViewport::default();
            *self.model_search.borrow_mut() = Default::default();
            return surface.child(eager.child(small().p_2().child("Подходящих моделей нет")));
        };
        let projection = self.model_viewport.borrow_mut().rows(view, &self.search.text, &f.options, height);
        if let Some((rows, state)) = projection {
            let count = rows.len();
            return match state {
                Some(state) => surface.child(
                    list(state, cx.processor(move |chat, index, _, cx| {
                        let mut wrapper = div().w_full();
                        if chat.options_view() == view
                            && let Some(field) = chat.thread.settings.iter().find(|f| f.id == "model")
                            && let Some(&item) = rows.get(index)
                        {
                            wrapper = wrapper.child(chat.model_line(field, item, view, cx));
                        } else {
                            // A retired layout must not collapse to zero height
                            // and measure its entire old range before replacement.
                            wrapper = wrapper.min_h(height);
                        }
                        wrapper.into_any_element()
                    }))
                    .with_sizing_behavior(ListSizingBehavior::Infer)
                    .w_full()
                    .min_h_0(),
                ),
                None if count != 0 => surface.child(eager.children(
                    rows.iter().map(|&item| self.model_line(f, item, view, cx)),
                )),
                None => surface.child(eager.child(small().p_2().child("Подходящих моделей нет"))),
            };
        }

        // Short catalogs and inputs over the projection budget keep the
        // ordinary eager list, including its exact search and click behavior.
        let mut body = eager;
        let mut group = None;
        let mut any = false;
        let mut search = self.model_search.borrow_mut();
        for i in search.matching((view.visit, view.revision), &self.search.text, &f.options) {
            let option = &f.options[i];
            any = true;
            if group != option.group.as_deref() {
                group = option.group.as_deref();
                if let Some(provider) = group {
                    body = body.child(self.model_provider(provider));
                }
            }
            body = body.child(self.model_choice(f, i, view, cx));
        }
        surface.child(body.when(!any, |d| d.child(small().p_2().child("Подходящих моделей нет"))))
    }
    fn metrics(&self, turn: Option<&wire::TurnInfo>, cx: &Context<Self>) -> Div {
        if self.popup_widget == Widget::Context {
            return metric::popup(self, cx);
        }
        if self.popup_widget == Widget::Quota {
            return quota::popup(self);
        }
        let speed_fallback = self.popup_widget == Widget::Speed && turn.is_none_or(|t| t.tps.is_none());
        let live = !speed_fallback && self.thread.tail.live_usage.is_some();
        let turn = if speed_fallback { self.thread.last_turn() } else { turn };
        let mut body = col().gap_2().p_1().child(
            div().font_weight(FontWeight::SEMIBOLD)
                .child(if live { "Последний запрос" } else { "Последний ответ" }),
        );
        if self.popup_widget == Widget::Speed {
            return body.child(self.look.indicators.speed(self.speed()));
        }
        if let Some(t) = turn {
            if !t.model.is_empty() {
                body = body.child(small().child(t.model.clone()));
            }
            for (label, n) in [
                ("Вход", t.input_tokens),
                ("Из кэша", t.cached_input_tokens),
                ("Выход", t.output_tokens),
            ] {
                if let Some(n) = n {
                    body = body.child(row().justify_between().child(label).child(n.to_string()));
                }
            }
            for field in [turn_caption::TurnField::Cache, turn_caption::TurnField::Tps] {
                let value = turn_caption::Caption {
                    time: None, tps: t.tps, input: t.input_tokens,
                    cached: t.cached_input_tokens, output: t.output_tokens,
                }.render(turn_caption::TurnField::DEFAULT, |f| f == field, |_| {}).0;
                if !value.is_empty() {
                    body = body.child(value);
                }
            }
        }
        body
    }
    pub(super) fn widget_popup(
        &self,
        frame: Frame<Panel>,
        w: &Window,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let panel = frame.value;
        let safe = safe_area(w);
        let size = w.viewport_size();
        let inset = safe
            .bottom
            .max(px(gpui_mobile::keyboard_height() / w.scale_factor()));
        let anchor = self.popup_anchor.unwrap_or_default();
        let header = self.look.widgets.entry(self.popup_widget).lane == Lane::Header;
        let map = panel == Panel::Metrics && self.popup_widget == Widget::Context;
        let quota = panel == Panel::Metrics && self.popup_widget == Widget::Quota;
        let width = px(if map { 296. } else if quota { 360. } else { 282. }).min((size.width - safe.left - safe.right - px(16.)).max(px(0.)));
        let left = (anchor.center().x - width * 0.5)
            .min(size.width - safe.right - width - px(8.))
            .max(safe.left + px(8.));
        let (top, bottom, limit) =
            fit_popup_height(anchor, size.height, safe.top, inset, header);
        let body = match panel {
            Panel::Models => self.model_menu(cx),
            Panel::ModelList => self.model_list(w, cx),
            _ => self.metrics(turn, cx),
        };
        let page = match panel {
            Panel::Models => "model",
            Panel::ModelList => "list",
            _ => "metrics",
        };
        let popup = col()
            .id("widget-popup")
            .on_mouse_down(MouseButton::Left, preserve_editor)
            .min_h_0()
            .max_h(limit)
            .w(width)
            .p(px(7.))
            .border_1()
            .border_color(selector_border())
            .bg(rgb(POPOVER))
            .rounded(self.corners())
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .when(panel != Panel::ModelList && !map && !quota, |d| d.overflow_y_scroll())
            .when_some(self.notice, |d, n| {
                d.child(small().text_color(rgb(RED)).child(n))
            })
            .child(
                motion::PageTransition::new(
                    "widget-page",
                    page,
                    body.max_h((limit - px(16.)).max(px(0.)))
                        .map(|d| if map || quota {
                            d.id(if quota { "quota-scroll" } else { "context-scroll" }).overflow_y_scroll().into_any_element()
                        } else {
                            d.into_any_element()
                        }),
                )
                .resize(true),
            );
        col()
            .absolute()
            .inset_0()
            .pl(left)
            .pt(top)
            .pb(bottom)
            .when(!header, |d| d.justify_end())
            .when(!frame.closing, |d| d.child(
                div()
                    .absolute()
                    .inset_0()
                    .id("close-popup")
                    .on_mouse_down(MouseButton::Left, preserve_editor)
                    .occlude()
                    .on_click(cx.listener(|chat, _, w, cx| chat.dismiss_popup(w, cx))),
            ))
            .child(motion::surface(popup, frame, 0., cx))
            .into_any_element()
    }
}
