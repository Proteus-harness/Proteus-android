//! Model summary and its optional child picker. The catalog owns option order;
//! both list paths keep source indices, not indices into the search results.
use super::*;
use crate::catalog::{ModelLine, ModelProjection};

#[derive(Default)]
pub(in crate::ui) struct ModelViewport {
    projection: ModelProjection,
    page: Option<ModelPage>,
    child: bool,
}

// Keep the compact catalog fast path. Short catalogs and oversized inputs
// also virtualize, without narrowing their source indices.
enum Rows {
    Compact(Rc<[ModelLine]>),
    Other(Vec<Line>),
}

#[derive(Clone, Copy)]
enum Line {
    Heading(usize),
    Choice(usize),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Self::Compact(rows) => rows.len(),
            Self::Other(rows) => rows.len(),
        }
    }

    fn get(&self, row: usize) -> Line {
        match self {
            Self::Compact(rows) => match rows[row] {
                ModelLine::Provider(i) => Line::Heading(i as usize),
                ModelLine::Choice(i) => Line::Choice(i as usize),
            },
            Self::Other(rows) => rows[row],
        }
    }

    fn choice(&self, row: usize) -> Option<usize> {
        match self.get(row) {
            Line::Choice(i) => Some(i),
            Line::Heading(_) => None,
        }
    }
}

struct ModelPage {
    view: OptionsView,
    query: u64,
    rows: Rc<Rows>,
    scroll: UniformListScrollHandle,
    cursor: usize,
    value: String,
}

impl ModelPage {
    fn reveal(&mut self, row: usize, field: &wire::Setting) {
        let Some(i) = self.rows.choice(row) else { return };
        self.cursor = row;
        self.value.clone_from(&field.options[i].value);
        let first = row == 1 && self.rows.choice(0).is_none();
        self.scroll.scroll_to_item(if first { 0 } else { row }, ScrollStrategy::Nearest);
    }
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
        let child = self.panel == Some(Panel::Models) && self.model_menu().summary();
        self.open(page, w, cx);
        if page == Panel::ModelList {
            self.model_viewport.get_mut().child = child;
        }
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
        // The extension closes only the child page. A root picker stays open.
        if id == "model" && self.model_home() == Panel::Models {
            self.open_model_page(Panel::Models, w, cx);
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
            let name = self.thread.model_menu_label(field).filter(|s| !s.trim().is_empty()).unwrap_or("Model");
            let (entry, title) = self.labeled_line("choose-model", name);
            // Content-sized ghost button, not the outlined Settings selector.
            // Only the invisible hit slot grows with Large rows.
            body = body.child(row().min_w_0().flex_none().gap_1().child(
                entry.px_0().max_w_full().flex_shrink(1.)
                    .child(row().min_w_0().h(px(metrics::FACE_HEIGHT))
                        .px(px(metrics::FACE_PAD_X)).gap(px(metrics::CARET_GAP))
                        .child(Faded(title))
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
            body = body.child("Model");
        }
        if let Some(key) = menu.queued {
            body = body.child(div().text_xs().text_color(rgb(theme().quiet)).child(if key == "model" {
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
            if selected.is_none() && self.thread.selected(field) == "_default" {
                body = body.child(metric::note().child("Уровень выбирает провайдер"));
            }
            if let [only] = field.options.as_slice() {
                let name = format!("Effort · {}", only.name);
                let (button, label) = self.labeled_line("only-effort", &name);
                return body.child(button.text_sm().child(div().truncate().child(label))
                    .when(selected.is_some(), |d| d.opacity(0.5))
                    .when(selected.is_none(), |d| d.on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, Panel::Models) {
                            chat.choose_option(event.view, "reasoning_effort", 0, w, cx);
                        }
                    }))));
            }
            let label = selected.and_then(|n| field.options.get(n))
                .map_or("Effort не выбран", |v| v.name.as_str());
            body = body.child(picker::steps(
                Faded(SharedString::from(label)),
                row().w_full().child(self.track(Control::Effort, selected, field.options.len(), cx)),
            ).flex_none());
            let count = field.options.len();
            body = body.capture_key_down(cx.listener(move |chat, key: &KeyDownEvent, w, cx| {
                if !chat.owns_widget(event, Panel::Models) || chat.pending || chat.refreshing_models()
                    || key.keystroke.modifiers.modified() || chat.scrub(Control::Effort).is_some()
                {
                    return;
                }
                let next = match key.keystroke.key.as_str() {
                    "left" => selected.map_or(count - 1, |at| at.saturating_sub(1)),
                    "right" => selected.map_or(0, |at| (at + 1).min(count - 1)),
                    _ => return,
                };
                if Some(next) != selected {
                    chat.choose_option(event.view, "reasoning_effort", next, w, cx);
                }
                cx.stop_propagation();
            }));
        }
        body
    }

    pub(in crate::ui) fn clear_model_query(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.editor_epoch = self.editor_epoch.wrapping_add(1);
        self.search = Draft::default();
        self.model_viewport.get_mut().page = None;
        self.changed(w, cx);
    }

    pub(in crate::ui) fn model_search_field(
        &self, title: &'static str, w: &Window, cx: &Context<Self>,
    ) -> Div {
        let event = self.widget_event();
        let editing = self.show_search && self.panel == Some(Panel::ModelList);
        let hint = picker::hint(Some(title), "Поиск Model");
        // The whole input is present at rest. Only a tap transfers the IME
        // from the composer; opening the popup must not summon a keyboard.
        let field = row().id("picker-search").role(Role::SearchInput).aria_label(hint)
            .w_full().min_w_0().h(px(self.look.rows().picker)).relative()
            .child(div().absolute().left_0().right_0().h(px(metrics::FACE_HEIGHT))
                .rounded(self.control_radius()).bg(rgb(theme().input)))
            .child(div().pl_2().flex_none().child(icon("search", 14., theme().ink)))
            .child(if editing {
                div().flex_1().min_w_0().child(self.field(w, cx))
            } else {
                div().flex_1().min_w_0().px_2().truncate().text_sm().text_color(rgb(theme().quiet)).child(hint)
            })
            .when(editing && !self.search.text.is_empty(), |d| d.child(
                self.sheet_control(button("clear-model-search", "Очистить поиск"))
                    .child(icon("x", 14., theme().quiet))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, Panel::ModelList) {
                            chat.clear_model_query(w, cx);
                            chat.focus.focus(w, cx);
                        }
                        cx.stop_propagation();
                    })),
            ))
            .on_click(cx.listener(move |chat, _, w, cx| {
                if !chat.owns_widget(event, Panel::ModelList) { return; }
                if !chat.show_search {
                    chat.input_mut().marked = None;
                    chat.show_search = true;
                    chat.editor_epoch = chat.editor_epoch.wrapping_add(1);
                    w.notify_text_input_changed(&chat.focus);
                }
                if !chat.focus.is_focused(w) {
                    chat.focus.focus(w, cx);
                } else if gpui_mobile::keyboard_height() == 0. {
                    gpui_mobile::show_keyboard();
                }
                cx.notify();
            }));
        picker::search_slot().child(field)
    }

    fn model_rows(&self, viewport: &mut ModelViewport, field: &wire::Setting, query: &str) -> Rows {
        let view = self.options_view();
        let scope = (view.visit, view.revision);
        if let Some((rows, _)) = viewport.projection.rows(scope, query, &field.options) {
            return Rows::Compact(rows);
        }
        let mut previous = None;
        let mut rows = Vec::new();
        let mut search = self.model_search.borrow_mut();
        for i in search.matching(scope, query, &field.options) {
            let group = crate::catalog::model_group(&field.options[i]);
            if group.is_some() && group != previous {
                rows.push(Line::Heading(i));
            }
            previous = group;
            rows.push(Line::Choice(i));
        }
        Rows::Other(rows)
    }

    pub(in crate::ui) fn model_keys(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Some(Panel::ModelList) || self.refreshing_models() || self.search.marked.is_some() {
            return;
        }
        let Some(field) = self.model_menu().model else { return };
        let mut viewport = self.model_viewport.borrow_mut();
        let Some(page) = viewport.page.as_mut() else { return };
        // A late IME command must not act on a row from an earlier query.
        if page.query != self.search.text_revision() || page.view != self.options_view() || page.rows.len() == 0 {
            return;
        }
        let rows = &page.rows;
        let count = rows.len();
        let at = page.cursor;
        let row = match key {
            "up" => (0..at).rev().chain((at..count).rev()).find(|&r| rows.choice(r).is_some()),
            "down" => (at+1..count).chain(0..=at).find(|&r| rows.choice(r).is_some()),
            "pageup" => (at.saturating_sub(picker::VISIBLE)..=at).find(|&r| rows.choice(r).is_some()),
            "pagedown" => (at..=(at + picker::VISIBLE).min(count - 1)).rev().find(|&r| rows.choice(r).is_some()),
            "enter" => {
                let i = rows.choice(at);
                let view = page.view;
                drop(viewport);
                if let Some(i) = i { self.choose_option(view, "model", i, w, cx); }
                return;
            }
            _ => return,
        };
        if let Some(row) = row {
            page.reveal(row, field);
            cx.notify();
        }
    }

    pub(super) fn model_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let menu = self.model_menu();
        let event = self.widget_event();
        let searching = self.panel == Some(Panel::ModelList) && self.show_search;
        let refreshing = self.refreshing_models();
        let mut viewport = self.model_viewport.borrow_mut();
        viewport.child &= menu.summary() && menu.model.is_some();
        // A catalog reply can install a summary after opening a root list.
        if !refreshing && menu.summary() && !viewport.child && self.panel == Some(Panel::ModelList) {
            let chat = cx.weak_entity();
            w.on_next_frame(move |w, cx| {
                let _ = chat.update(cx, |chat, cx| {
                    if chat.owns_widget(event, Panel::ModelList) && chat.model_home() == Panel::Models {
                        chat.open_model_page(Panel::Models, w, cx);
                    }
                });
            });
            return loading();
        }
        if !refreshing && menu.model.is_none() {
            *viewport = ModelViewport::default();
            *self.model_search.borrow_mut() = Default::default();
            return picker::body().gap_1p5().child("Model")
                .child(div().text_sm().text_color(rgb(theme().quiet)).child(menu.empty_label()));
        }
        let header = picker::header().flex_none()
            .when(viewport.child, |d| d.child(
                self.sheet_control(button("picker-back", picker::BACK))
                    .child(icon("chevron-left", 14., theme().ink))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.owns_widget(event, Panel::ModelList) && chat.model_menu().summary() {
                            chat.open_model_page(Panel::Models, w, cx);
                        }
                    })),
            ))
            .child(self.catalog_header(Panel::ModelList, "Model", w, cx));
        let surface = picker::body().min_h_0().child(header);
        if refreshing { return surface.child(loading()); }
        let Some(field) = menu.model else { return surface };
        let query = if searching { self.search.text.as_str() } else { "" };
        let height = picker::row_height(w, px(self.look.rows().picker));
        if viewport.page.as_ref().is_none_or(|p| p.view != event.view || p.query != event.query) {
            let rows = Rc::new(self.model_rows(&mut viewport, field, query));
            let previous = viewport.page.take().filter(|p| p.query == event.query && p.view.visit == event.view.visit);
            let find = |value: &str| (0..rows.len()).find(|&r| {
                rows.choice(r).is_some_and(|i| field.options[i].value == value)
            });
            let cursor = previous.as_ref().filter(|p| p.rows.len() > 0).and_then(|p| find(&p.value))
                .or_else(|| if query.trim().is_empty() { find(self.thread.selected(field)) } else { None })
                .or_else(|| (0..rows.len()).find(|&r| rows.choice(r).is_some()));
            let mut page = ModelPage {
                view: event.view, query: event.query, rows, cursor: 0, value: String::new(),
                scroll: previous.map_or_else(UniformListScrollHandle::new, |p| p.scroll),
            };
            if let Some(row) = cursor { page.reveal(row, field); }
            viewport.page = Some(page);
        }
        let page = viewport.page.as_ref().unwrap();
        let rows = page.rows.clone();
        let count = rows.len();
        if count == 0 { return surface.child(picker::empty(menu.empty_label(), rgb(theme().quiet).into())); }
        let cursor = (searching && self.focus.is_focused(w)).then_some(page.cursor);
        let handle = page.scroll.0.borrow().base_handle.clone();
        let list = uniform_list("models", count, cx.processor(move |chat, range: Range<usize>, _, cx| {
            let current = if chat.owns_widget(event, Panel::ModelList) && !chat.refreshing_models() {
                chat.model_menu().model
            } else { None };
            range.map(|index| {
                // A retired list must still measure one non-zero uniform row.
                let Some(field) = current else { return div().h(height).into_any_element() };
                match rows.get(index) {
                    Line::Heading(i) => {
                        let label = SharedString::from(field.options[i].group.as_deref().unwrap_or_default());
                        picker::heading(index, height, label.clone(), Faded(label),
                            rgb(theme().quiet).into(), rgb(theme().edge).into()).into_any_element()
                    }
                    Line::Choice(i) => {
                        let option = &field.options[i];
                        let label = SharedString::from(option.name.as_str());
                        let selected = option.value == chat.thread.selected(field);
                        let fill = if selected {
                            Some(picker::marked_background(chat.control_radius(), rgb(theme().marked).into()))
                        } else if cursor == Some(index) {
                            Some(picker::cursor_background(chat.control_radius(), rgb(theme().hover).into()))
                        } else { None };
                        picker::choice(index, height, label.clone(), selected, fill,
                            Faded(label),
                            selected.then(|| icon("check", metrics::CHECK, theme().link)))
                            .rounded(chat.control_radius())
                            .active(|d| d.bg(rgb(theme().ink).opacity(0.08)))
                            .on_click(cx.listener(move |chat, _, w, cx| {
                                if chat.owns_widget(event, Panel::ModelList) {
                                    chat.choose_option(event.view, "model", i, w, cx);
                                }
                            })).into_any_element()
                    }
                }
            }).collect::<Vec<_>>()
        })).track_scroll(&page.scroll).w_full().min_h_0().h(picker::list_height(height, count));
        surface.capture_key_down(cx.listener(move |chat, key: &KeyDownEvent, w, cx| {
            if chat.owns_widget(event, Panel::ModelList) && !chat.refreshing_models()
                && !key.keystroke.modifiers.modified() && chat.search.marked.is_none()
                && matches!(key.keystroke.key.as_str(), "up" | "down" | "pageup" | "pagedown" | "enter")
            {
                chat.model_keys(&key.keystroke.key, w, cx);
                cx.stop_propagation();
            }
        })).child(col().relative().min_h_0().overflow_hidden().child(list).child(fades::panel(handle, theme().popover)))
    }
}

fn loading() -> Div {
    row().min_h(px(metrics::COMPACT_ROW_HEIGHT)).justify_center().child(motion::spinner(14., theme().quiet))
}
