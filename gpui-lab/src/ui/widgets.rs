//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. Dragging previews an insertion without touching the saved layout.
use super::*;
use crate::control_metrics as metrics;
use crate::layout::{BarMetrics, ModelMenu, Placement, reorder::Strip};
use crate::indicators::{self, UsageFace};
use super::surfaces::model_picker as picker;
use settings::Control;
use std::{cell::Cell, rc::Rc};

mod arrange;
pub(super) use arrange::{Drag, Geometry};
mod metric;
mod quota;
mod volume;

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

// GPUI Mobile has no with_text_edge_fade. Fade the last em of a clipped
// line with shaped text runs so the surface behind it can still change.
#[derive(IntoElement)]
struct Faded(SharedString);

// Measure the *current* neighbouring labels, not an assumed number of
// characters. In particular the live speed and the session volume can both
// change without a change to the widget layout.
#[derive(IntoElement)]
struct DockModel {
    caption: SharedString,
    model_end: usize,
    scale: f32,
    speed: SharedString,
    volume: UsageFace,
    rings: [indicators::Ring; 2],
}

impl RenderOnce for DockModel {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let safe = safe_area(w);
        let width = w.viewport_size().width - safe.left - safe.right;
        let margins = if w.viewport_size().width < w.rem_size() * 30. { 1.5 } else { 3. };
        // chat_column, dock(mx_3 + border), activity_strip(px_2 + gap_1).
        let room = width - w.rem_size() * (margins + 1.5 + 1.25) - px(2.);
        let style = w.text_style();
        let font = style.font_size.to_pixels(w.rem_size());
        let measure = |s: SharedString| {
            let run = style.to_run(s.len());
            w.text_system().shape_line(s, font, &[run], None).width().ceil()
        };
        let scale = self.scale;
        let volume = match self.volume {
            UsageFace::Title => px(18. * scale) + measure("Объём".into()),
            UsageFace::Icon => px(22. * scale),
            UsageFace::Text(value) => measure(value.into()),
        };
        let rings = self.rings.into_iter().map(|ring| {
            if ring == indicators::Ring::Number { measure("100%".into()) } else { px(22. * scale) }
        }).fold(px(0.), |a, b| a + b);
        let slots = px(5. * (2. * metrics::WidgetBar::Composer.inset() + 8. * scale));
        let budget = (room - slots - volume - rings - measure(self.speed))
            .clamp(px(112. * scale), px(240. * scale));
        // Never leave a separator followed by an arbitrary fragment of the
        // effort. The complete level remains on the model's first tap.
        let mut label = self.caption;
        if self.model_end < label.len() && measure(label.clone()) > budget {
            label = SharedString::from(&label[..self.model_end]);
        }
        row().min_w_0().max_w(budget).child(Faded(label))
    }
}

impl RenderOnce for Faded {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let text: SharedString = if self.0.contains(['\n', '\r']) {
            self.0.replace(['\n', '\r'], " ").into()
        } else {
            self.0
        };
        let style = w.text_style();
        let font = style.font_size.to_pixels(w.rem_size());
        let height = w.line_height();
        let line = w.text_system().shape_line(text.clone(), font, &[style.to_run(text.len())], None);
        let width = line.width().ceil();
        canvas(|_, _, _| (), move |bounds, _, w, cx| {
            let room = bounds.size.width;
            if room <= px(0.) { return; }
            let fade = font.min(room * 0.25);
            let faded;
            let paint = if line.width() > room + px(1. / w.scale_factor()) && fade > px(0.) {
                let mut runs = Vec::with_capacity(6);
                let mut start = 0;
                for step in 0..=5 {
                    let alpha = 1. - step as f32 / 5.;
                    let end = if step == 5 { text.len() } else {
                        line.closest_index_for_x(room - fade * (alpha - 0.1))
                    };
                    if end > start {
                        let mut run = style.to_run(end - start);
                        run.color = run.color.opacity(alpha);
                        runs.push(run);
                        start = end;
                    }
                }
                faded = w.text_system().shape_line(text.clone(), font, &runs, None);
                &faded
            } else {
                &line
            };
            w.with_content_mask(Some(ContentMask { bounds }), |w| {
                let _ = paint.paint(bounds.origin, height, TextAlign::Left, None, w, cx);
            });
        }).w(width).min_w_0().max_w_full().h(height)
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
    let pad_bottom = px(8.).min(extra - pad_top);
    let top_floor = safe_top + pad_top;
    let bottom_floor = keyboard_inset + pad_bottom;
    let slack = extra - pad_top - pad_bottom;
    let (top, bottom) = if header {
        let anchor_top = anchor.bottom() + px(8.);
        (
            anchor_top.max(top_floor).min(top_floor + slack),
            bottom_floor,
        )
    } else {
        let anchor_bottom = height - anchor.top() + px(8.);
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
    // One selected-model speed sample per frame, shared by visibility, the
    // face and its popup. Volume never reads this sample as a session total.
    pub(super) fn badge_turn(&self) -> Option<&wire::TurnInfo> {
        if (!self.demo && self.active.is_none()) || self.model_blocked()
            || (!self.look.widgets.entry(Widget::Speed).visible && self.panel != Some(Panel::Metrics))
        {
            return None;
        }
        let field = self.thread.settings.iter().find(|f| f.id == "model")?;
        let selected = self.thread.selected(field);
        if self.demo {
            // The authored answer belongs only to route a; the demo also
            // contains a different provider offering the same model name.
            return self.thread.last_turn().filter(|t| selected == "a" && t.tps.is_some());
        }
        // Most frames only need the thread's cached last answer. Search
        // older turns only after a model switch, not across a long tool run.
        let history = self.thread.last_turn().into_iter().flat_map(|last| {
            std::iter::once(last).chain(self.thread.rows.iter().rev()
                .filter_map(|row| row.turn.as_ref()).skip(1))
        });
        indicators::speed_sample(field, selected, self.thread.tail.live_usage.as_ref(), history)
    }

    pub(super) fn visible(&self, p: &Placement, turn: Option<&wire::TurnInfo>) -> bool {
        if !p.visible || (!self.demo && self.active.is_none()) {
            return false;
        }
        match p.widget {
            Widget::Model | Widget::Usage => true,
            Widget::Context => !self.look.indicators.hide_empty_context || self.thread.tail.context.is_some(),
            Widget::Quota => !self.look.indicators.hide_empty_quota || self.thread.tail.quota.as_ref().is_some_and(|q| {
                crate::indicators::quota::visible(q, self.look.indicators.hide_zero_credits)
            }),
            Widget::Speed => !self.look.indicators.hide_empty_speed || turn.is_some(),
        }
    }
    pub(super) fn bar_metrics(&self) -> BarMetrics {
        BarMetrics::new(self.look.rows(), self.widget_scale())
    }

    pub(super) fn widget_slot(&self, strip: Strip) -> Div {
        strip.bar().slot(BarMetrics::SLOT_SCALE)
            .flex().items_center().justify_center()
    }

    pub(super) fn badge_surface(
        &self, id: Widget, strip: Strip, turn: Option<&wire::TurnInfo>, sample: bool,
    ) -> Div {
        let scale = self.widget_scale();
        let header = strip.0 == Lane::Header;
        let dense = strip.0 == Lane::Dock && id == Widget::Model
            && self.look.widgets.0.iter().all(|p| p.lane == Lane::Dock && self.visible(p, turn));
        let body = self.badge_content(id, turn, sample, dense);
        strip.bar().face(scale)
            .rounded(self.control_radius())
            .line_height(px(20. * scale))
            .text_color(rgb(if header { theme().quiet } else { theme().ink }))
            .child(body.when(!header, |d| d.max_w(px(240. * scale))))
            .when(header && id == Widget::Model, |d| {
                d.child(ModelCaret(matches!(self.panel, Some(Panel::Models | Panel::ModelList))))
            })
    }

    fn badge_content(&self, id: Widget, turn: Option<&wire::TurnInfo>, sample: bool, dense: bool) -> Div {
        let scale = self.widget_scale();
        let mut body = row()
            .min_w_0()
            .gap(px(4. * scale));
        let label: SharedString = match id {
            Widget::Model if sample => "gpt-6-astra · high".into(),
            Widget::Model if self.model_blocked() => "Model".into(),
            Widget::Model => {
                let caption = self.thread.caption();
                if let Some(name) = self.thread.settings.iter().find(|f| f.id == "model")
                    .and_then(|field| self.thread.model_menu_label(field))
                    .filter(|name| !name.trim().is_empty())
                {
                    if dense {
                        let prefs = &self.look.indicators;
                        let state = &self.thread.tail;
                        let model_end = crate::layout::model_prefix(&caption, name);
                        return body.child(DockModel {
                            caption: caption.into(), model_end, scale,
                            speed: prefs.speed_label(turn, state.live_usage.as_ref()).into(),
                            volume: prefs.usage_face(state.session_usage.as_ref(), state.cache.as_ref()),
                            rings: [prefs.context, prefs.quota],
                        });
                    }
                    caption.into()
                } else {
                    "Model".into()
                }
            }
            Widget::Usage => {
                let state = &self.thread.tail;
                let face = if sample {
                    self.look.indicators.usage_face(Some(&wire::TurnInfo {
                        input_tokens: Some(5500), output_tokens: Some(270),
                        cached_input_tokens: Some(3600), model: String::new(), tps: None,
                    }), Some(&wire::CacheStats {
                        input: 5500, hits: 3600, requests: 2, unmeasured: 0,
                        mean: None, recent: None, last: None,
                    }))
                } else {
                    self.look.indicators.usage_face(state.session_usage.as_ref(), state.cache.as_ref())
                };
                match face {
                    UsageFace::Text(label) => label.into(),
                    UsageFace::Icon | UsageFace::Title => {
                        body = body.child(icon("chart-column", 14. * scale, theme().quiet));
                        if face == UsageFace::Icon {
                            return body.size(px(22. * scale)).justify_center();
                        }
                        "Объём".into()
                    }
                }
            }
            Widget::Quota if sample => return body.child(metric::ring(0.73, scale, theme().quiet, self.look.indicators.quota)),
            Widget::Context if sample => return body.child(metric::ring(0.42, scale, theme().quiet, self.look.indicators.context)),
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
                body = body.font_weight(FontWeight::MEDIUM);
                metric::count(usage.used).into()
            }
            Widget::Speed if sample => self.look.indicators.speed(Some(48.)).into(),
            Widget::Speed => self.look.indicators.speed_label(turn, self.thread.tail.live_usage.as_ref()).into(),
        };
        body.child(Faded(label))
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
        if self.popup_widget == Widget::Usage {
            return volume::popup(self);
        }
        let live = self.thread.tail.live_usage.as_ref();
        let source = if indicators::is_live(turn, live) {
            "Текущая скорость, оценка"
        } else if turn.is_some() {
            "Последний ответ выбранной модели"
        } else {
            "Появится после завершённого запроса выбранной модели."
        };
        col().gap_1p5().min_w_0()
            .child(div().text_sm().child(self.look.indicators.speed_label(turn, live)))
            .child(metric::note().child(source))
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
        let preferred = match if model { Widget::Model } else { self.popup_widget } {
            Widget::Model => ModelMenu::WIDTH,
            Widget::Context => 288.,
            Widget::Quota => 360.,
            Widget::Speed => 320.,
            Widget::Usage => 390.,
        };
        let pad = picker::popup_padding().to_pixels(w.rem_size());
        let edges = (pad + px(1.)) * 2.; // Panel retains a transparent 1px border.
        let left_edge = (safe.left + px(8.)).min(size.width);
        let right_edge = (size.width - safe.right - px(8.)).max(left_edge);
        let width = px(preferred).min(right_edge - left_edge);
        let left = anchor.left().min(right_edge - width).max(left_edge);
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
