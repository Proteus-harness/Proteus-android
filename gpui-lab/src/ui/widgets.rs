//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. Dragging previews an insertion without touching the saved layout.
use super::*;
use crate::control_metrics as metrics;
use crate::layout::{BarMetrics, ModelMenu, Placement, reorder::Strip};
use crate::turn_caption;
use super::surfaces::model_picker as picker;
use settings::Control;
use std::{cell::Cell, rc::Rc};

mod arrange;
pub(super) use arrange::{Drag, Geometry};
mod metric;
mod quota;
use crate::indicators::Usage;

mod model;
pub(super) use model::ModelViewport;

// Keep the header caret in the same face for the sample, drag preview and
// live badge. Composer selectors deliberately have no caret on Desktop.
#[derive(IntoElement)]
struct ModelCaret(bool);

impl RenderOnce for ModelCaret {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        motion::selector_caret(self.0, cx)
    }
}

fn fit_popup_height(
    anchor: Bounds<Pixels>,
    height: Pixels,
    safe_top: Pixels,
    keyboard_inset: Pixels,
    header: bool,
    minimum: Pixels,
) -> (Pixels, Pixels, Pixels) {
    let safe_top = safe_top.min(height);
    let keyboard_inset = keyboard_inset.min(height - safe_top);
    let room = height - safe_top - keyboard_inset;
    // Preserve a minimum usable body when it fits. Drop the surrounding
    // margins before drawing over the keyboard on a short viewport.
    let min_body = room.min(minimum);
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
pub(super) fn preserve_editor(_: &MouseDownEvent, w: &mut Window, _: &mut App) {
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
        strip.bar().slot(BarMetrics::SLOT_SCALE)
            .flex().items_center().justify_center()
    }

    pub(super) fn badge_surface(
        &self, id: Widget, strip: Strip, turn: Option<&wire::TurnInfo>, scrollable: bool,
    ) -> Div {
        let scale = self.widget_scale();
        let header = strip.0 == Lane::Header;
        strip.bar().face(scale)
            .when(header && id == Widget::Model, |d| d.max_w(px(146.)))
            .rounded(self.control_radius())
            .line_height(px(20. * scale))
            .text_color(rgb(if header { theme().quiet } else { theme().ink }))
            .child(self.badge_content(id, turn, scrollable)
                .when(id == Widget::Model && !header, |d| d.max_w(px(240. * scale))))
            .when(header && id == Widget::Model, |d| {
                d.child(ModelCaret(matches!(self.panel, Some(Panel::Models | Panel::ModelList))))
            })
    }

    fn badge_content(&self, id: Widget, turn: Option<&wire::TurnInfo>, scrollable: bool) -> Div {
        let scale = self.widget_scale();
        let mut body = row()
            .min_w_0()
            .gap(px(4. * scale));
        let label: SharedString = match id {
            Widget::Model if self.model_blocked() => "Модель".into(),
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

    pub(super) fn open_widget(
        &mut self, id: Widget, anchor: Bounds<Pixels>, header: bool,
        w: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.panel.is_some() || self.child.is_some() || self.dragging.is_some()
            || self.selected.is_some() || (!self.demo && self.active.is_none())
        {
            return;
        }
        self.popup_widget = id;
        self.popup_anchor = Some(anchor);
        self.geometry.popup_header = header;
        if id == Widget::Model {
            self.open_model_page(self.model_home(), w, cx);
            if !self.demo && self.link.is_some() {
                self.queued_catalog = Some(CatalogRefresh::Models);
                self.apply_catalog_refresh(w, cx, true);
            }
        } else {
            self.geometry.popup_revision = self.geometry.popup_revision.wrapping_add(1);
            self.open(Panel::Metrics, w, cx);
        }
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
        let header = self.geometry.popup_header;
        let model = matches!(panel, Panel::Models | Panel::ModelList);
        let map = panel == Panel::Metrics && self.popup_widget == Widget::Context;
        let quota = panel == Panel::Metrics && self.popup_widget == Widget::Quota;
        let preferred = if model { ModelMenu::WIDTH } else if map { 296. } else if quota { 360. } else { 282. };
        let pad = if model { picker::popup_padding().to_pixels(w.rem_size()) } else { px(7.) };
        let edges = (pad + px(1.)) * 2.; // Panel retains a transparent 1px border.
        let left_edge = (safe.left + px(8.)).min(size.width);
        let right_edge = (size.width - safe.right - px(8.)).max(left_edge);
        let width = px(preferred).min(right_edge - left_edge);
        let left = (anchor.center().x - width * 0.5).min(right_edge - width).max(left_edge);
        let minimum = if panel == Panel::ModelList {
            // Keep a whole hit row below the search header, even in Large rows.
            edges + picker::row_height(w, px(self.look.rows().picker)) * 2. + rems(0.25).to_pixels(w.rem_size())
        } else {
            px(76.)
        };
        let (top, bottom, limit) = fit_popup_height(anchor, size.height, safe.top, inset, header, minimum);
        let event = self.widget_event();
        let body = match panel {
            Panel::Models => self.model_summary(w, cx),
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
            .p(pad)
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .when(!map && !quota, |d| d.overflow_y_scroll())
            .when(self.panel == Some(panel), |d| d.children(self.problem(cx)).children(self.receipt(cx)))
            .child(
                motion::PageTransition::new(
                    "widget-page",
                    page,
                    body.max_h((limit - edges).max(px(0.)))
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
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, panel) {
                            chat.dismiss_popup(w, cx);
                        }
                    })),
            ))
            .child(motion::popup(popup, frame))
            .into_any_element()
    }
}
