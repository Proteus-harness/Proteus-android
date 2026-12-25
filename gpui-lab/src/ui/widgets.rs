//! Widgets belong to their saved lanes, not to particular rows in the render
//! tree. The previous positions stay in place until a long press is released.
use super::*;
use crate::layout::Placement;
use crate::turn_caption;
use settings::Control;
use std::{cell::Cell, rc::Rc};

mod metric;

type Rect = Bounds<Pixels>;
#[derive(Default, Clone)]
pub(super) struct Geometry {
    lanes: [Rc<Cell<Option<Rect>>>; 3],
    badges: [Rc<Cell<Option<Rect>>>; 4],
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
struct ModelFilter<'a> {
    needle: String,
    group: Option<&'a str>,
    group_matches: bool,
    cached_groups: [Option<(&'a str, bool)>; 8],
    next_group: usize,
    ascii: [u8; 128],
}

// Model catalogs commonly contain short ASCII labels. Preserve the full
// Unicode fold for other labels without allocating for every common match.
fn folded_contains(text: &str, needle: &str, ascii: &mut [u8]) -> bool {
    if text.len() <= ascii.len() && text.is_ascii() {
        if !needle.is_ascii() {
            return false;
        }
        let buf = &mut ascii[..text.len()];
        buf.copy_from_slice(text.as_bytes());
        buf.make_ascii_lowercase();
        let needle = needle.as_bytes();
        if needle.is_empty() {
            return true;
        }
        buf.windows(needle.len()).any(|candidate| candidate == needle)
    } else {
        text.to_lowercase().contains(needle)
    }
}

impl<'a> ModelFilter<'a> {
    fn new(query: &str) -> Self {
        Self {
            needle: query.trim().to_lowercase(),
            group: None,
            group_matches: false,
            cached_groups: [None; 8],
            next_group: 0,
            ascii: [0; 128],
        }
    }

    fn includes(&mut self, name: &str, group: Option<&'a str>) -> bool {
        if self.needle.is_empty() {
            return true;
        }
        // Preserve the adjacent-group fast path, but catalogs can alternate
        // providers. Reuse a few recent results for this pass without owning
        // the strings or growing storage with the catalog.
        if self.group != group {
            self.group = group;
            self.group_matches = group.is_some_and(|group| {
                if let Some((_, matches)) = self.cached_groups.iter().flatten()
                    .find(|(cached, _)| *cached == group)
                {
                    return *matches;
                }
                let matches = folded_contains(group, &self.needle, &mut self.ascii);
                self.cached_groups[self.next_group] = Some((group, matches));
                self.next_group = (self.next_group + 1) % self.cached_groups.len();
                matches
            });
        }
        self.group_matches || folded_contains(name, &self.needle, &mut self.ascii)
    }
}

#[cfg(test)]
mod model_filter_tests {
    use super::ModelFilter;

    #[test]
    fn interleaved_provider_labels_do_not_change_model_search_results() {
        let mut search = ModelFilter::new("  тЕсТ ");
        let provider = "Тестовый провайдер".to_string();
        let same_provider = provider.clone();
        for group in [provider.as_str(), same_provider.as_str()] {
            assert!(search.includes("ASCII model", Some(group)));
            assert!(!search.includes("ASCII model", Some("Другой провайдер")));
            assert!(search.includes("Это тест", Some("Другой провайдер")));
        }
    }

    #[test]
    fn model_search_keeps_unicode_and_group_match_semantics() {
        let mut search = ModelFilter::new("  тЕсТ ");
        assert!(search.includes("ASCII model", Some("Тестовый провайдер")));
        assert!(search.includes("Another model", Some("Тестовый провайдер")));
        assert!(!search.includes("OpenAI", Some("Other")));
        assert!(search.includes("Это тест", Some("Other")));

        let mut search = ModelFilter::new("REVIEW");
        assert!(search.includes("GPT Preview", None));
        assert!(search.includes(&format!("{} Preview", "A".repeat(200)), None));
        assert!(!search.includes("GPT Stable", None));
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
) -> (Pixels, Pixels, Pixels, f32) {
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
    // The fitted panel may fill all usable space. Slide only if the
    // entrance offset fits inside the margin on the side it moves toward.
    let travel = if header && pad_bottom >= px(6.) {
        6.
    } else if !header && pad_top >= px(6.) {
        -6.
    } else {
        0.
    };
    (top, bottom, (height - top - bottom).max(px(0.)), travel)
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
            Widget::Context => self.thread.tail.context.is_some(),
            Widget::Usage => turn.is_some_and(|t| {
                t.input_tokens.is_some() || t.output_tokens.is_some()
            }),
            Widget::Speed => self.speed().is_some(),
        }
    }
    pub(super) fn has_widgets(&self, lane: Lane, turn: Option<&wire::TurnInfo>) -> bool {
        self.look
            .widgets
            .0
            .iter()
            .any(|p| p.lane == lane && self.visible(p, turn))
    }
    fn speed(&self) -> Option<f64> {
        self.thread.tail.live_usage.as_ref().and_then(|t| t.tps)
            .or_else(|| self.thread.last_turn().and_then(|t| t.tps))
    }

    fn badge_face(&self, id: Widget, compact: bool, turn: Option<&wire::TurnInfo>) -> Div {
        let scale = self.widget_scale();
        let mut body = row()
            .min_w_0()
            .text_size(px(14. * scale))
            .line_height(px(20. * scale))
            .gap(px(5.));
        let label: SharedString = match id {
            Widget::Model => {
                if self.thread.deferred.is_some() {
                    body = body.text_color(rgb(BLUE));
                }
                self.thread.caption().into()
            }
            Widget::Usage => {
                body = body.child(icon("chart-column", 15. * scale, QUIET));
                if compact {
                    return body;
                }
                // Token usage, not window occupancy. The popup has the exact
                // input/cache/output breakdown. Avoid a static title taking
                // space alongside the model and speed on a small screen.
                let (direction, count) = match turn {
                    Some(wire::TurnInfo { output_tokens: Some(n), .. }) => ("↑", n),
                    Some(wire::TurnInfo { input_tokens: Some(n), .. }) => ("↓", n),
                    _ => return body,
                };
                let count = u32::try_from(*count).map(metric::count).unwrap_or_else(|_| count.to_string());
                format!("{direction}{count}").into()
            }
            Widget::Context => {
                let Some(usage) = self.thread.tail.context else { return body; };
                if let Some(max) = usage.max.filter(|&n| n > 0) {
                    let fraction = usage.used as f64 / max as f64;
                    body = body.child(metric::ring(usage, fraction as f32, scale));
                    if compact { return body; }
                    format!("{:.0}%", 100. * fraction).into()
                } else {
                    body = body.child(icon("database", 14. * scale, QUIET));
                    metric::count(usage.used).into()
                }
            }
            Widget::Speed => self.speed()
                .map(|rate| if rate > 0. && rate < 1. { "<1 TPS".into() } else { format!("{rate:.0} TPS") })
                .unwrap_or_default()
                .into(),
        };
        body.child(div().min_w_0().truncate().child(label))
    }
    pub(super) fn badges(
        &self,
        lane: Lane,
        end: bool,
        turn: Option<&wire::TurnInfo>,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let count = self
            .look
            .widgets
            .0
            .iter()
            .filter(|p| p.lane == lane && self.visible(p, turn))
            .count();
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
                    Widget::Usage => "Токены",
                    Widget::Speed => "Скорость последнего ответа",
                };
                let compact = lane == Lane::Header || (lane == Lane::Controls && count >= 3)
                    || (lane == Lane::Dock && count >= 4 && id == Widget::Usage);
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
                    .child(self.badge_face(id, compact, turn))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        chat.popup_widget = id;
                        chat.popup_anchor = chat.geometry.badges[id as usize].get();
                        if id == Widget::Model {
                            chat.open(Panel::Models, w, cx);
                            if chat.thread.settings.is_empty() {
                                chat.refresh_models(chat.visit, w, cx);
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
                    .rounded(self.corners() * 0.5)
                    .bg(rgb(HOVER))
                    .border_1()
                    .border_color(rgb(if target.is_some() { BLUE } else { EDGE }))
                    .child(self.badge_face(drag.widget, false, turn)),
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
    fn refresh_models(&mut self, visit: u64, w: &mut Window, cx: &mut Context<Self>) {
        if visit == self.visit
            && self.panel == Some(Panel::Models)
            && !self.demo
            && self.active.is_some()
            && self.link.is_some()
        {
            self.queued_catalog = Some(CatalogRefresh::Models);
            self.apply_catalog_refresh(w, cx, false);
            if self.queued_catalog.is_some() {
                cx.notify();
            }
        }
    }

    fn model_menu(&self, cx: &Context<Self>) -> Div {
        let mut body = col().w_full().gap_1();
        let model = self.thread.settings.iter().find(|f| f.id == "model");
        let effort = self
            .thread
            .settings
            .iter()
            .find(|f| f.id == "reasoning_effort");
        if let Some(f) = model {
            let name = f
                .options
                .iter()
                .find(|item| item.value == self.thread.selected(f))
                .map_or("Модель", |v| v.name.as_str());
            body = body.child(
                line("choose-model", name)
                    .min_h(px(36.))
                    .px_1()
                    .child(icon("chevron-right", 14., INK))
                    .child(div().flex_1().truncate().child(name.to_owned()))
                    .when(self.pending || self.loading, |d| {
                        d.child(motion::spinner(14., QUIET))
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
                let view = self.options_view();
                body = body.child(button("effort", "Уровень рассуждений").child(label.to_owned()).on_click(
                    cx.listener(move |chat, _, w, cx| {
                        chat.choose_option(view, "reasoning_effort", 0, w, cx)
                    }),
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
        // Desktop can change its model/catalog while this phone keeps a
        // usable old list. Refresh explicitly without reopening the session.
        let visit = self.visit;
        body.when(!self.demo, |d| {
            d.child(
                action(
                    "reload-options",
                    if self.loading || self.queued_catalog == Some(CatalogRefresh::Models) {
                        "Загрузка…"
                    } else {
                        "Обновить список моделей"
                    },
                )
                .on_click(cx.listener(move |chat, _, w, cx| chat.refresh_models(visit, w, cx))),
            )
        })
    }
    fn model_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let view = self.options_view();
        let visit = self.visit;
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
                            .child("Модель"),
                    )
                    .child(
                        button("filter", "Поиск модели")
                            .child(icon("search", 16., QUIET))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.visit == visit
                                    && chat.panel == Some(Panel::ModelList)
                                    && !chat.show_search
                                {
                                    chat.show_search = true;
                                    chat.focus.focus(w, cx);
                                    cx.notify();
                                }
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
        let mut filter = ModelFilter::new(&self.search.text);
        if let Some(f) = self.thread.settings.iter().find(|f| f.id == "model") {
            for (i, option) in f.options.iter().enumerate() {
                if !filter.includes(&option.name, option.group.as_deref()) {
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
                                chat.choose_option(view, "model", i, w, cx)
                            })),
                    );
            }
        }
        if !any {
            list = list.child(small().p_2().child("Подходящих моделей нет"));
        }
        col().min_h_0().max_h(px(356.)).child(header).child(list)
    }
    fn metrics(&self, turn: Option<&wire::TurnInfo>) -> Div {
        if self.popup_widget == Widget::Context {
            return metric::popup(self.thread.tail.context);
        }
        let speed_fallback = self.popup_widget == Widget::Speed && turn.is_none_or(|t| t.tps.is_none());
        let live = !speed_fallback && self.thread.tail.live_usage.is_some();
        let turn = if speed_fallback { self.thread.last_turn() } else { turn };
        let mut body = col().gap_2().p_1().child(
            div().font_weight(FontWeight::SEMIBOLD)
                .child(if live { "Последний запрос" } else { "Последний ответ" }),
        );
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
        let width = px(282.).min((size.width - safe.left - safe.right - px(16.)).max(px(0.)));
        let left = (anchor.center().x - width * 0.5)
            .min(size.width - safe.right - width - px(8.))
            .max(safe.left + px(8.));
        let (top, bottom, limit, travel) =
            fit_popup_height(anchor, size.height, safe.top, inset, header);
        let body = match panel {
            Panel::Models => self.model_menu(cx),
            Panel::ModelList => self.model_list(w, cx),
            _ => self.metrics(turn),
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
            .when(!frame.closing, |d| d.child(
                div()
                    .absolute()
                    .inset_0()
                    .id("close-popup")
                    .occlude()
                    .on_click(cx.listener(|chat, _, w, cx| chat.dismiss(w, cx))),
            ))
            .child(motion::surface(popup, frame, travel, cx))
            .into_any_element()
    }
}
