//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. Dragging previews an insertion without touching the saved layout.
use super::*;
use crate::control_metrics as metrics;
use crate::layout::{BarMetrics, Placement, reorder::Strip};
use crate::turn_caption;
use settings::Control;
use std::{cell::Cell, rc::Rc};

mod arrange;
pub(super) use arrange::{Drag, Geometry};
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
    // Visibility, labels and the popup all read the same per-frame
    // metadata. Don't scan a long history once per widget placement.
    pub(super) fn badge_turn(&self) -> Option<&wire::TurnInfo> {
        if !self.demo && self.active.is_none() {
            return None;
        }
        let needs_turn = self.panel == Some(Panel::Metrics)
            || self
                .look
                .widgets
                .0
                .iter()
                .any(|p| p.visible && p.widget != Widget::Model);
        needs_turn.then(|| self.thread.tail.live_usage.as_ref().or_else(|| self.thread.last_turn())).flatten()
    }

    pub(super) fn visible(&self, p: &Placement, turn: Option<&wire::TurnInfo>) -> bool {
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

    fn speed(&self) -> Option<f64> {
        self.thread.tail.live_usage.as_ref().and_then(|t| t.tps)
            .or_else(|| self.thread.last_turn().and_then(|t| t.tps))
    }

    pub(super) fn widget_slot(&self, strip: Strip) -> Div {
        strip.bar().slot(self.widget_scale())
            .min_w(px(self.bar_metrics().badge_slot))
            .flex().items_center().justify_center()
    }

    pub(super) fn badge_surface(
        &self, id: Widget, strip: Strip, turn: Option<&wire::TurnInfo>, scrollable: bool,
    ) -> Div {
        let scale = self.widget_scale();
        let header = strip.0 == Lane::Header;
        strip.bar().face(scale)
            .rounded(self.control_radius())
            .line_height(px(20. * scale))
            .text_color(rgb(if header { theme().quiet } else { theme().ink }))
            .child(self.badge_content(id, turn, scrollable)
                .when(id == Widget::Model, |d| d.max_w(px(if header { 124. } else { 240. * scale }))))
    }

    fn badge_content(&self, id: Widget, turn: Option<&wire::TurnInfo>, scrollable: bool) -> Div {
        let scale = self.widget_scale();
        let mut body = row()
            .min_w_0()
            .gap(px(4. * scale));
        let label: SharedString = match id {
            Widget::Model => {
                if self.thread.deferred.is_some() {
                    body = body.text_color(rgb(theme().link));
                }
                self.thread.caption().into()
            }
            Widget::Usage => {
                if matches!(self.look.indicators.usage, Usage::Icon | Usage::Title) {
                    body = body.child(icon("chart-column", 14. * scale, theme().quiet));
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
                        .child(icon("database", 14. * scale, theme().quiet));
                };
                if let Some(max) = usage.max.filter(|&n| n > 0) {
                    let color = match usage.trigger.filter(|&limit| limit > 0) {
                        Some(limit) if usage.used >= limit => theme().danger,
                        Some(limit) if u64::from(usage.used) * 5 >= u64::from(limit) * 4 => theme().warning,
                        _ => theme().quiet,
                    };
                    let fraction = usage.used as f64 / max as f64;
                    return body.child(metric::ring(fraction as f32, scale, color, self.look.indicators.context));
                }
                body = body.child(icon("database", 14. * scale, theme().quiet));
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
            return body.child(row().min_h(px(36.)).justify_center().child(motion::spinner(14., theme().quiet)));
        }
        if let Some(f) = model {
            let name = self.thread.model_menu_label(f).unwrap_or("Модель");
            let (entry, title) = self.labeled_line("choose-model", name);
            body = body.child(
                entry.px_0().min_h(px(self.look.rows().setting))
                    .child(
                        shared::selector_face(row(), self.control_radius())
                            .w_full()
                            .bg(rgb(theme().input))
                            .border_color(selector_border())
                            .child(div().flex_1().min_w_0().whitespace_nowrap().text_ellipsis().child(title))
                            .child(icon("chevron-right", metrics::CARET, theme().quiet))
                            .when(self.pending || self.loading, |d| {
                                d.child(motion::spinner(14., theme().quiet))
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
                        .text_color(rgb(theme().ink))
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
            .child(small().min_w_0().text_color(rgb(theme().quiet)).child(provider.to_owned()))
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
            .when(selected, |d| d.child(icon("check", metrics::CHECK, theme().link)))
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
                    .child(icon("chevron-left", 16., theme().ink))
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
        let popup = shared::popup(
            col(), shared::PopupKind::Panel, rgb(theme().popover).into(),
            rgb(theme().ink).into(), self.corners(),
        )
            .id("widget-popup")
            .on_mouse_down(MouseButton::Left, preserve_editor)
            .min_h_0()
            .max_h(limit)
            .w(width)
            .p(px(7.))
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .when(panel != Panel::ModelList && !map && !quota, |d| d.overflow_y_scroll())
            .when(self.panel == Some(panel), |d| d.children(self.problem(cx)).children(self.receipt(cx)))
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
            .child(motion::popup(popup, frame))
            .into_any_element()
    }
}
