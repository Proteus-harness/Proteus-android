//! Model summary and its optional child picker. The catalog owns option order;
//! both list paths keep source indices, not indices into the search results.
use super::*;
use crate::catalog::{ModelLine, ModelProjection};

#[derive(Default)]
pub(in crate::ui) struct ModelViewport {
    projection: ModelProjection,
    scroll: Option<(OptionsView, u64, UniformListScrollHandle)>,
}

// A view revision alone cannot distinguish a reopened popup, or a replaced
// search in the same catalog. Don't retain the query or option strings here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) struct WidgetEvent {
    view: OptionsView,
    page: u64,
    editor: u64,
    query: u64,
}

impl Chat {
    pub(in crate::ui) fn options_view(&self) -> OptionsView {
        OptionsView { visit: self.visit, revision: self.thread.options_revision() }
    }

    pub(in crate::ui) fn widget_event(&self) -> WidgetEvent {
        WidgetEvent {
            view: self.options_view(),
            page: self.geometry.popup_revision,
            editor: self.editor_epoch,
            query: self.search.text_revision(),
        }
    }

    pub(in crate::ui) fn owns_widget(&self, event: WidgetEvent, panel: Panel) -> bool {
        self.child.is_none() && self.panel == Some(panel) && event == self.widget_event()
    }

    fn model_menu(&self) -> ModelMenu<'_> {
        ModelMenu::new(
            &self.thread.settings,
            self.thread.deferred.as_ref().map(|(id, _)| id.as_str()),
            self.model_blocked(),
        )
    }

    pub(in crate::ui) fn model_home(&self) -> Panel {
        if self.model_menu().summary() { Panel::Models } else { Panel::ModelList }
    }

    pub(in crate::ui) fn open_model_page(&mut self, page: Panel, w: &mut Window, cx: &mut Context<Self>) {
        self.geometry.popup_revision = self.geometry.popup_revision.wrapping_add(1);
        self.open(page, w, cx);
    }

    fn refreshing_models(&self) -> bool {
        !self.demo && !self.pending && (self.loading || self.queued_catalog == Some(CatalogRefresh::Models))
    }

    pub(in crate::ui) fn choose_option(
        &mut self,
        view: OptionsView,
        id: &str,
        i: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view != self.options_view() || self.child.is_some() || self.pending || (!self.ready && !self.demo) {
            return;
        }
        // Do not accept a late tap on a catalog whose visibility is being
        // refreshed, or a scrub belonging to the previous model.
        let menu = self.model_menu();
        let allowed = match id {
            "model" => self.panel == Some(Panel::ModelList) && !self.refreshing_models() && menu.model.is_some(),
            "reasoning_effort" => self.panel == Some(Panel::Models) && menu.effort.is_some(),
            _ => false,
        };
        if !allowed || !self.thread.choose_at(id, i, self.demo) {
            return;
        }
        if self.demo && id == "model" {
            self.refresh_demo_picker();
        }
        if !self.demo {
            self.apply_deferred(w, cx);
        }
        if id == "model" {
            if self.model_home() == Panel::Models {
                self.open_model_page(Panel::Models, w, cx);
            } else {
                self.dismiss_popup(w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn model_summary(&self, w: &Window, cx: &Context<Self>) -> Div {
        let menu = self.model_menu();
        let event = self.widget_event();
        if !menu.summary() {
            // A refresh can remove the last adjustable level. Retire the
            // summary (and its slider) instead of showing a dead intermediary.
            if self.panel == Some(Panel::Models) {
                let chat = cx.weak_entity();
                w.on_next_frame(move |w, cx| {
                    let _ = chat.update(cx, |chat, cx| {
                        if chat.owns_widget(event, Panel::Models) && chat.model_home() == Panel::ModelList {
                            chat.open_model_page(Panel::ModelList, w, cx);
                        }
                    });
                });
            }
            return loading();
        }
        let mut body = col().w_full().min_w_0().gap_1p5();
        if let Some(field) = menu.model {
            let name = self.thread.model_menu_label(field).unwrap_or("Модель");
            let (entry, title) = self.labeled_line("choose-model", name);
            // Content-sized ghost button, not the outlined Settings selector.
            // Only the invisible hit slot grows with Large rows.
            body = body.child(row().min_w_0().flex_none().gap_1().child(
                entry.px_0().max_w_full().flex_shrink(1.)
                    .child(row().min_w_0().h(px(metrics::FACE_HEIGHT))
                        .px(px(metrics::FACE_PAD_X)).gap(px(metrics::CARET_GAP))
                        .child(div().min_w_0().truncate().child(title))
                        .child(icon("chevron-right", 14., theme().quiet)))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, Panel::Models) && chat.model_menu().model.is_some() {
                            chat.open_model_page(Panel::ModelList, w, cx);
                        }
                    })),
            ).when(self.pending || self.loading, |d| d.child(motion::spinner(14., theme().quiet))));
        } else if self.refreshing_models() {
            body = body.child(loading());
        } else {
            body = body.child(empty(menu));
        }
        if let Some(key) = menu.queued {
            body = body.child(small().px_2().child(if key == "model" {
                "Модель сменится после ответа"
            } else {
                "Выбор применится после ответа"
            }));
        }
        if let Some(field) = menu.effort {
            let selected = self.scrub(Control::Effort).or_else(|| {
                let value = self.thread.selected(field);
                field.options.iter().position(|o| o.value == value)
            });
            let label = selected.and_then(|n| field.options.get(n))
                .map_or("Уровень выбирает провайдер", |v| v.name.as_str());
            body = body.child(col().w_full().flex_none().gap_1()
                .child(div().text_xs().line_height(px(16.)).text_center().truncate().child(label.to_owned()))
                .child(row().w_full().child(self.track(Control::Effort, selected, field.options.len(), cx))));
        }
        body
    }

    fn model_choice(
        &self, field: &wire::Setting, i: usize, height: Pixels, event: WidgetEvent, cx: &Context<Self>,
    ) -> Stateful<Div> {
        let option = &field.options[i];
        let selected = option.value == self.thread.selected(field);
        let (entry, title) = self.labeled_line(("choice", i), &option.name);
        entry.role(Role::ListBoxOption).aria_selected(selected)
            .relative().w_full().h(height).min_h(height).px_2().gap(px(metrics::CHECK_GAP))
            .when(selected, |d| d.child(
                div().absolute().left(px(3.)).right(px(3.)).top(px(2.)).bottom(px(2.))
                    .rounded(self.control_radius()).bg(choice_fill()),
            ))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .when(selected, |d| d.child(icon("check", metrics::CHECK, theme().link)))
            .on_click(cx.listener(move |chat, _, w, cx| {
                if chat.owns_widget(event, Panel::ModelList) {
                    chat.choose_option(event.view, "model", i, w, cx);
                }
            }))
    }

    pub(super) fn model_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let menu = self.model_menu();
        let event = self.widget_event();
        let searching = self.panel == Some(Panel::ModelList) && self.show_search;
        let refreshing = self.refreshing_models();
        // Preserve an active editor through a refresh, but never expose stale
        // choices while waiting for the desktop's current visibility policy.
        if !searching && refreshing {
            return loading();
        }
        let height = w.pixel_snap(px(self.look.rows().picker));
        let header = row().w_full().min_w_0().flex_none().gap_1()
            .when(menu.summary() || searching, |d| d.child(
                self.sheet_control(button("back-model", "Назад"))
                    .child(icon("chevron-left", 14., theme().quiet))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, Panel::ModelList) {
                            chat.back(w, cx);
                        }
                    })),
            ))
            .child(self.catalog_header(Panel::ModelList, "Модель", w, cx));
        let surface = col().min_w_0().min_h_0().gap_1().child(header);
        if refreshing {
            return surface.child(loading());
        }
        let Some(field) = menu.model else {
            *self.model_viewport.borrow_mut() = ModelViewport::default();
            *self.model_search.borrow_mut() = Default::default();
            return if searching || menu.summary() { surface.child(empty(menu)) } else { empty(menu) };
        };
        let query = if searching { self.search.text.as_str() } else { "" };
        let view = event.view;
        let mut viewport = self.model_viewport.borrow_mut();
        let scope = (view.visit, view.revision);
        let plan = viewport.projection.rows(scope, query, &field.options);
        let fresh = viewport.scroll.as_ref().is_none_or(|(v, q, _)| *v != view || *q != event.query);
        if fresh {
            viewport.scroll = Some((view, event.query, UniformListScrollHandle::new()));
        }
        let scroll = &viewport.scroll.as_ref().unwrap().2;
        let handle = scroll.0.borrow().base_handle.clone();
        let reveal = fresh && query.trim().is_empty();
        let list_area = col().relative().min_h_0().max_h(height * ModelMenu::VISIBLE as f32).overflow_hidden();
        let rows = if let Some((rows, _)) = plan {
            if rows.is_empty() { return surface.child(empty(menu)); }
            if reveal {
                let selected = self.thread.selected(field);
                if let Some(index) = rows.iter().position(|line| matches!(line,
                    ModelLine::Choice(i) if field.options[*i as usize].value == selected))
                {
                    scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                }
            }
            uniform_list("models", rows.len(), cx.processor(move |chat, range: Range<usize>, _, cx| {
                let current = if chat.owns_widget(event, Panel::ModelList) && !chat.refreshing_models() {
                    chat.model_menu().model
                } else {
                    None
                };
                range.map(|index| {
                    if let Some(field) = current && let Some(&line) = rows.get(index) {
                        match line {
                            ModelLine::Provider(i) => {
                                if let Some(group) = field.options.get(i as usize).and_then(|o| o.group.as_deref()) {
                                    return provider(group, index, height).into_any_element();
                                }
                            }
                            ModelLine::Choice(i) if (i as usize) < field.options.len() => {
                                return chat.model_choice(field, i as usize, height, event, cx).into_any_element();
                            }
                            _ => {}
                        }
                    }
                    // Even a retired list must measure one non-zero uniform row.
                    div().h(height).into_any_element()
                }).collect::<Vec<_>>()
            }))
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .track_scroll(scroll).w_full().min_h_0().into_any_element()
        } else {
            // Keep the bounded search cache and exact usize indices on short
            // catalogs and inputs over the compact projection budget.
            let mut body = col().id("choices").min_h_0().overflow_y_scroll().track_scroll(&handle);
            let mut group = None;
            let mut count = 0;
            let mut search = self.model_search.borrow_mut();
            for i in search.matching(scope, query, &field.options) {
                let option = &field.options[i];
                if group != option.group.as_deref() {
                    group = option.group.as_deref();
                    if let Some(name) = group {
                        body = body.child(provider(name, count, height));
                        count += 1;
                    }
                }
                if reveal && option.value == self.thread.selected(field) {
                    handle.scroll_to_item(count);
                }
                body = body.child(self.model_choice(field, i, height, event, cx));
                count += 1;
            }
            if count == 0 { return surface.child(empty(menu)); }
            body.into_any_element()
        };
        surface.child(list_area.child(rows).child(fades::panel(handle, theme().popover)))
    }
}

fn provider(name: &str, index: usize, height: Pixels) -> Stateful<Div> {
    let label = SharedString::from(name);
    row().id(("model-heading", index)).role(Role::Heading).aria_label(&label)
        .w_full().min_w_0().flex_none().h(height).px_2()
        .when(index > 0, |d| d.border_t_1().border_color(rgb(theme().edge)))
        .text_xs().text_color(rgb(theme().quiet))
        .child(div().min_w_0().truncate().child(label))
}

fn empty(menu: ModelMenu<'_>) -> Div {
    div().p_2().text_sm().text_color(rgb(theme().quiet)).child(menu.empty_label())
}

fn loading() -> Div {
    row().min_h(px(metrics::COMPACT_ROW_HEIGHT)).justify_center().child(motion::spinner(14., theme().quiet))
}
