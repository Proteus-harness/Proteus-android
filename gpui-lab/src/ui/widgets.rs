//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. The previous positions stay in place until a long press is released.
use super::*;
use crate::layout::Placement;
use crate::turn_caption;
use settings::Control;
use std::{cell::Cell, rc::Rc};

type Rect = Bounds<Pixels>;
#[derive(Default, Clone)]
pub(super) struct Geometry {
    lanes: [Rc<Cell<Option<Rect>>>; 3],
    badges: [Rc<Cell<Option<Rect>>>; 3],
}
fn measure(target: Rc<Cell<Option<Rect>>>) -> impl IntoElement {
    canvas(
        move |bounds, _, _| target.set(Some(bounds)),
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
            for p in look.widgets.0 {
                if p.lane == lane
                    && let Some(b) = self.badges[p.widget as usize].get()
                    && b.contains(&drag.at)
                {
                    end = p.end;
                }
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
impl Chat {
    pub(super) fn lane_bounds(&self, lane: Lane) -> impl IntoElement + use<> {
        measure(self.geometry.lanes[lane as usize].clone())
    }
    fn visible(&self, p: &Placement) -> bool {
        if !p.visible || (!self.demo && self.active.is_none()) {
            return false;
        }
        match p.widget {
            Widget::Model => true,
            Widget::Usage => self.thread.last_turn().is_some_and(|t| {
                t.input_tokens.is_some() || t.output_tokens.is_some() || !t.model.is_empty()
            }),
            Widget::Speed => self.thread.last_turn().and_then(|t| t.tps).is_some(),
        }
    }
    pub(super) fn has_widgets(&self, lane: Lane) -> bool {
        self.look
            .widgets
            .0
            .iter()
            .any(|p| p.lane == lane && self.visible(p))
    }
    fn badge_face(&self, id: Widget, compact: bool) -> Div {
        let scale = self.look.scale;
        let mut body = row()
            .min_w_0()
            .text_size(px(14. * scale))
            .line_height(px(20. * scale))
            .gap(px(5.));
        let label = match id {
            Widget::Model => {
                if self.thread.deferred.is_some() {
                    body = body.text_color(rgb(BLUE));
                }
                self.thread.caption()
            }
            Widget::Usage => {
                body = body.child(icon("chart-column", 15. * scale, QUIET));
                if compact {
                    return body;
                }
                "Объём".to_owned()
            }
            Widget::Speed => self
                .thread
                .last_turn()
                .and_then(|t| t.tps)
                .map(|rate| format!("{rate:.0} TPS"))
                .unwrap_or_default(),
        };
        body.child(div().min_w_0().truncate().child(label))
    }
    pub(super) fn badges(&self, lane: Lane, end: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let count = self
            .look
            .widgets
            .0
            .iter()
            .filter(|p| p.lane == lane && self.visible(p))
            .count();
        self.look
            .widgets
            .0
            .into_iter()
            .filter(|p| p.lane == lane && p.end == end && self.visible(p))
            .map(|p| {
                let id = p.widget;
                let title = match id {
                    Widget::Model => "Модель и рассуждения",
                    Widget::Usage => "Объём последнего ответа",
                    Widget::Speed => "Скорость последнего ответа",
                };
                let compact = lane == Lane::Header || (lane == Lane::Controls && count >= 3);
                let active = match self.panel {
                    Some(Panel::Models | Panel::ModelList) => id == Widget::Model,
                    Some(Panel::Metrics) => self.popup_widget == id,
                    _ => false,
                };
                row()
                    .relative()
                    .id(("badge", id as usize))
                    .aria_label(title)
                    .min_w_0()
                    .min_h(px(34.))
                    .justify_center()
                    .max_w(px(if compact { 148. } else { 260. }))
                    .px(px(4.))
                    .when(id != Widget::Model, |d| d.flex_none())
                    .when(
                        self.dragging.as_ref().is_some_and(|drag| drag.widget == id),
                        |d| d.opacity(0.42),
                    )
                    .active(|d| d.bg(rgb(HOVER)))
                    .rounded(self.corners() * 0.5)
                    .when(active, |d| d.bg(rgb(FIELD)))
                    .child(measure(self.geometry.badges[id as usize].clone()))
                    .child(self.badge_face(id, compact))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.popup_widget = id;
                        chat.popup_anchor = chat.geometry.badges[id as usize].get();
                        if id == Widget::Model {
                            chat.open(Panel::Models, w, cx);
                            if chat.thread.settings.is_empty() && !chat.demo {
                                chat.query(Query::Options, w, cx);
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
    pub(super) fn widget_overlay(&self, drag: &Drag, w: &Window) -> Div {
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
                    .rounded(self.corners() * 0.5)
                    .bg(rgb(HOVER))
                    .border_1()
                    .border_color(rgb(if target.is_some() { BLUE } else { EDGE }))
                    .child(self.badge_face(drag.widget, false)),
            )
    }
    pub(super) fn choose_option(
        &mut self,
        id: &str,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending || self.loading || (!self.ready && !self.demo) {
            return;
        }
        let Some(field) = self.thread.settings.iter_mut().find(|f| f.id == id) else {
            return;
        };
        let Some(choice) = field.options.get(i) else {
            return;
        };
        if self.demo {
            field.value = choice.value.clone();
        } else {
            let value = choice.value.clone();
            self.thread.choose(id, &value);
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
        if model.is_none() && effort.is_none() {
            return body.child(
                action(
                    "reload-options",
                    if self.loading {
                        "Загрузка…"
                    } else {
                        "Обновить список моделей"
                    },
                )
                .on_click(cx.listener(|chat, _, w, cx| chat.query(Query::Options, w, cx))),
            );
        }
        if let Some(f) = model {
            let name = f
                .options
                .iter()
                .find(|item| item.value == self.thread.selected(f))
                .map_or("Model", |v| v.name.as_str());
            body = body.child(
                line("choose-model", name)
                    .min_h(px(36.))
                    .px_1()
                    .child(icon("chevron-right", 14., INK))
                    .child(div().flex_1().truncate().child(name.to_owned()))
                    .when(self.pending || self.loading, |d| {
                        d.child(icon("loader-circle", 14., QUIET))
                    })
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::ModelList, w, cx))),
            );
        }
        if self.thread.deferred.is_some() {
            body = body.child(small().child("Выбор применится после ответа"));
        }
        if let Some(field) = effort.filter(|_| {
            !self
                .thread
                .deferred
                .as_ref()
                .is_some_and(|(id, _)| id == "model")
        }) {
            let selected = self.scrub(Control::Effort).or_else(|| {
                field
                    .options
                    .iter()
                    .position(|o| o.value == self.thread.selected(field))
            });
            let label = selected
                .and_then(|n| field.options.get(n))
                .map_or("Уровень выбирает провайдер", |v| {
                    v.name.as_str()
                });
            if field.options.len() == 1 {
                body = body.child(action("effort", "Effort").child(label.to_owned()).on_click(
                    cx.listener(|chat, _, w, cx| chat.choose_option("reasoning_effort", 0, w, cx)),
                ));
            } else {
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
        }
        body
    }
    fn model_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let header = row()
            .flex_none()
            .child(
                button("back-model", "Назад")
                    .min_w(px(32.))
                    .child(icon("chevron-left", 16., INK))
                    .on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx))),
            )
            .map(|h| {
                if self.show_search {
                    h.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(self.corners() * 0.5)
                            .bg(rgb(INPUT))
                            .child(self.field(w, cx)),
                    )
                } else {
                    h.child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Model"),
                    )
                    .child(
                        button("filter", "Поиск Model")
                            .child(icon("search", 16., QUIET))
                            .on_click(cx.listener(|chat, _, w, cx| {
                                chat.show_search = true;
                                chat.focus.focus(w, cx);
                                cx.notify();
                            })),
                    )
                }
            });
        let mut list = col()
            .id("choices")
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(1.));
        let mut group = None;
        let mut any = false;
        let needle = self.search.text.trim().to_lowercase();
        if let Some(f) = self.thread.settings.iter().find(|f| f.id == "model") {
            for (i, option) in f.options.iter().enumerate() {
                if !needle.is_empty()
                    && !option.name.to_lowercase().contains(&needle)
                    && !option
                        .group
                        .as_deref()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&needle)
                {
                    continue;
                }
                any = true;
                if group != option.group.as_deref() {
                    group = option.group.as_deref();
                    if let Some(provider) = group {
                        list = list.child(
                            small()
                                .text_color(rgb(QUIET))
                                .px_1()
                                .py_1()
                                .child(provider.to_owned()),
                        );
                    }
                }
                list =
                    list.child(
                        line(("choice", i), &option.name)
                            .min_h(px(36.))
                            .px_1()
                            .rounded(self.corners() * 0.5)
                            .when(option.value == self.thread.selected(f), |d| {
                                d.bg(rgb(FIELD))
                            })
                            .child(col().min_w_0().child(option.name.clone()).when_some(
                                option.description.as_ref().filter(|s| !s.is_empty()),
                                |d, v| d.child(small().child(v.clone())),
                            ))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                chat.choose_option("model", i, w, cx)
                            })),
                    );
            }
        }
        if !any {
            list = list.child(small().p_2().child("Подходящих моделей нет"));
        }
        col().min_h_0().max_h(px(356.)).child(header).child(list)
    }
    fn metrics(&self) -> Div {
        let mut body = col().gap_2().p_1().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Последний ответ"),
        );
        if let Some(t) = self.thread.last_turn() {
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
            if let Some(hit) = t
                .cached_input_tokens
                .zip(t.input_tokens)
                .and_then(|(c, n)| turn_caption::cache_hit(c, n))
            {
                body = body.child(hit);
            }
            if let Some(tps) = t.tps {
                body = body.child(turn_caption::speed(tps));
            }
        }
        body
    }
    pub(super) fn widget_popup(&self, panel: Panel, w: &Window, cx: &Context<Self>) -> AnyElement {
        let safe = safe_area(w);
        let size = w.viewport_size();
        let inset = safe
            .bottom
            .max(px(gpui_mobile::keyboard_height() / w.scale_factor()));
        let anchor = self.popup_anchor.unwrap_or_default();
        let header = self.look.widgets.entry(self.popup_widget).lane == Lane::Header;
        let width = px(282.).min(size.width - safe.left - safe.right - px(16.));
        let left = (anchor.center().x - width * 0.5)
            .min(size.width - safe.right - width - px(8.))
            .max(safe.left + px(8.));
        let top = if header {
            anchor.bottom().max(safe.top + px(40.)) + px(4.)
        } else {
            safe.top + px(8.)
        };
        let bottom = if header {
            inset + px(8.)
        } else {
            (size.height - anchor.top() + px(5.)).max(inset + px(12.))
        };
        let limit = (size.height - top - bottom).max(px(76.));
        let body = match panel {
            Panel::Models => self.model_menu(cx),
            Panel::ModelList => self.model_list(w, cx),
            _ => self.metrics(),
        };
        let page = match panel {
            Panel::Models => "model",
            Panel::ModelList => "list",
            _ => "metrics",
        };
        let popup = col()
            .id("widget-popup")
            .min_h_0()
            .max_h(limit)
            .w(width)
            .p_2()
            .bg(rgb(POPOVER))
            .rounded(self.corners())
            .border_1()
            .border_color(rgb(EDGE))
            .text_size(px(14.))
            .line_height(px(20.))
            .occlude()
            .when(panel != Panel::ModelList, |d| d.overflow_y_scroll())
            .when_some(self.notice, |d, n| {
                d.child(small().text_color(rgb(RED)).child(n))
            })
            .child(
                motion::PageTransition::new(
                    "widget-page",
                    page,
                    body.max_h((limit - px(18.)).max(px(0.))).into_any_element(),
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
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("close-popup")
                    .occlude()
                    .on_click(cx.listener(|chat, _, w, cx| chat.dismiss(w, cx))),
            )
            .child(motion::enter(
                "show-popup",
                popup,
                if header { 6. } else { -6. },
                cx,
            ))
            .into_any_element()
    }
}
