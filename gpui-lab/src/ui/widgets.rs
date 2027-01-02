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

mod dock;
pub(super) use dock::Badges;
pub(super) use dock::Face;

// The OS moves the dock while showing/hiding the keyboard. A screen-space
// rectangle captured by the original tap would be left floating in the chat.
// Project the last measured face onto this frame's viewport *before* layout;
// a new measurement also corrects wrapping, rotation and changes in draft size.
#[derive(Default, Clone)]
pub(super) struct PopupAnchor {
    face: Rc<Cell<Bounds<Pixels>>>,
    lane: Option<Lane>, // None: the hidden-model warning, not the model badge.
    pub(super) draft_revision: u64,
}

impl PopupAnchor {
    fn edge(&self, w: &Window) -> Pixels {
        let safe = safe_area(w);
        if self.lane == Some(Lane::Header) {
            safe.top
        } else {
            w.viewport_size().height - safe.bottom.max(px(gpui_mobile::keyboard_height() / w.scale_factor()))
        }
    }

    fn record(&self, mut face: Bounds<Pixels>, w: &Window) -> bool {
        face.origin.y -= self.edge(w);
        self.face.replace(face) != face
    }

    // Only prepaint owns a GPUI view to invalidate. The initial click is
    // outside a render pass and already notifies via Chat::open.
    pub(super) fn measure(&self, lane: Option<Lane>, face: Bounds<Pixels>, w: &Window) {
        if lane == self.lane && !face.is_empty() && self.record(face, w) {
            w.request_animation_frame();
        }
    }

    fn current(&self, w: &Window) -> Bounds<Pixels> {
        let mut face = self.face.get();
        face.origin.y += self.edge(w);
        face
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
        BarMetrics::new(self.widget_scale())
    }

    pub(super) fn widget_slot(&self, strip: Strip) -> Div {
        strip.bar().slot(BarMetrics::SLOT_SCALE)
            .flex().items_center().justify_center()
    }

    pub(super) fn badge_surface(&self, id: Widget, strip: Strip, face: &Face) -> Div {
        let scale = self.widget_scale();
        let header = strip.0 == Lane::Header;
        let body = face.body(scale);
        strip.bar().face(scale)
            .rounded(self.control_radius())
            .line_height(px(20. * scale))
            .text_color(rgb(if header { theme().quiet } else { theme().ink }))
            .child(body.when(!header, |d| d.max_w(px(dock::MAX_LABEL * scale))))
            .when(header && id == Widget::Model, |d| {
                d.child(ModelCaret(matches!(self.panel, Some(Panel::Models | Panel::ModelList))))
            })
    }

    pub(super) fn badge_content(&self, id: Widget, turn: Option<&wire::TurnInfo>, sample: bool) -> Face {
        let label: SharedString = match id {
            Widget::Model if sample => "gpt-6-astra · high".into(),
            Widget::Model if self.model_blocked() => "Model".into(),
            Widget::Model => {
                let caption = self.thread.caption();
                if let Some(name) = self.thread.settings.iter().find(|f| f.id == "model")
                    .and_then(|field| self.thread.model_menu_label(field))
                    .filter(|name| !name.trim().is_empty())
                {
                    let end = crate::layout::model_prefix(&caption, name);
                    return Face::Model(caption.into(), end, None);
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
                    UsageFace::Icon => return Face::Icon("chart-column", theme().quiet),
                    UsageFace::Title => return Face::Title,
                }
            }
            Widget::Quota if sample => return Face::Ring(0.73, theme().quiet, self.look.indicators.quota),
            Widget::Context if sample => return Face::Ring(0.42, theme().quiet, self.look.indicators.context),
            Widget::Quota => return quota::face(self),
            Widget::Context => {
                let Some(usage) = self.thread.tail.context.as_ref() else {
                    return Face::Icon("database", theme().quiet);
                };
                if let Some(max) = usage.max.filter(|&n| n > 0) {
                    let color = match usage.trigger.filter(|&limit| limit > 0) {
                        Some(limit) if usage.used >= limit => theme().danger,
                        Some(limit) if u64::from(usage.used) * 5 >= u64::from(limit) * 4 => theme().warning,
                        _ => theme().quiet,
                    };
                    let fraction = usage.used as f64 / max as f64;
                    return Face::Ring(fraction as f32, color, self.look.indicators.context);
                }
                return Face::Count(metric::count(usage.used).into());
            }
            Widget::Speed if sample => self.look.indicators.speed(Some(48.)).into(),
            Widget::Speed => self.look.indicators.speed_label(turn, self.thread.tail.live_usage.as_ref()).into(),
        };
        Face::Label(label)
    }

    pub(super) fn open_widget(
        &mut self, id: Widget, anchor: Bounds<Pixels>, lane: Option<Lane>,
        w: &mut Window, cx: &mut Context<Self>,
    ) {
        if self.panel.is_some() || self.child.is_some() || self.dragging.is_some()
            || self.selected.is_some() || (!self.demo && self.active.is_none())
        {
            return;
        }
        self.popup_widget = id;
        self.popup_anchor = PopupAnchor {
            lane,
            draft_revision: self.editor.text_revision(),
            ..Default::default()
        };
        self.popup_anchor.record(anchor, w);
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
        let anchor = self.popup_anchor.current(w);
        let header = self.popup_anchor.lane == Some(Lane::Header);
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
        let left_edge = (safe.left + px(12.)).min(size.width);
        let right_edge = (size.width - safe.right - px(12.)).max(left_edge);
        let width = px(preferred).min(right_edge - left_edge);
        let left = (anchor.center().x - width / 2.).min(right_edge - width).max(left_edge);
        let minimum = if panel == Panel::ModelList {
            // Results scroll independently under the search header.
            edges + picker::row_height(w) * 2. + rems(0.25).to_pixels(w.rem_size())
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
            .text_sm()
            .line_height(px(20.))
            .occlude()
            .when(!map && !quota && panel != Panel::ModelList, |d| d.overflow_y_scroll())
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
