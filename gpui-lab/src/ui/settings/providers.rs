//! The paired window owns the picker. Keep only disclosure and navigation
//! state here, never a second copy of the visibility or order preferences.
use super::*;
use crate::appearance::settings_nav::PickerNav;
use std::hash::{DefaultHasher, Hash, Hasher};
use wire::{PickerCatalog, PickerChange};

impl Chat {
    fn picker_busy(&self) -> bool {
        self.pending || self.loading || self.queued_catalog == Some(CatalogRefresh::Providers)
    }

    pub(super) fn provider_options(&self, cx: &Context<Self>) -> Div {
        let page = self.settings_nav.page;
        let connected = self.link.is_some() && self.active.is_some();
        let busy = self.picker_busy() || self.connecting;
        let header = row().min_h(self.form_height()).gap_2()
            .child(small().flex_1().min_w_0().child(if self.demo {
                "Изменения видны только в примере чата."
            } else {
                "Список моделей общий с этим окном на ПК."
            }))
            .when(busy && !connected, |d| d.child(motion::spinner(14., theme().quiet)))
            .when(!self.demo && connected, |d| {
                // Keep the header height stable while a switch write is in flight.
                let refresh = self.action("reload-providers", "Обновить").min_h(self.form_height());
                if busy {
                    return d.child(refresh.child(motion::spinner(14., theme().quiet)));
                }
                d.child(refresh.child(icon("rotate-cw", 14., theme().quiet))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.settings_idle(page) && !chat.picker_busy() {
                            chat.load_providers(w, cx);
                        }
                    })))
            });
        let body = col().gap_3().child(header).children(self.problem(cx)).children(self.receipt(cx));
        let message = if !self.demo && self.connecting {
            Some("Подключение к ПК…")
        } else if !self.demo && self.link.is_none() {
            Some("Нет связи с ПК. Проверьте подключение и запустите Proteus на компьютере.")
        } else if !self.demo && self.active.is_none() {
            Some("Откройте чат, чтобы настроить список моделей для его окна.")
        } else if busy && (self.providers.is_none() || !self.picker_supported) {
            Some("Загрузка списка моделей…")
        } else if !self.demo && !self.ready {
            Some("Дождитесь открытия чата или выберите другой чат.")
        } else if !self.picker_supported {
            Some("Обновите Proteus на ПК, затем нажмите «Обновить».")
        } else {
            None
        };
        if let Some(text) = message {
            return body.child(small().child(text));
        }
        let Some(catalog) = &self.providers else {
            return body.child(small().child("Не удалось загрузить каталог. Нажмите «Обновить»."));
        };
        if catalog.providers.is_empty() {
            return body.child(small().child("Нет провайдеров. Добавьте подключение на ПК."));
        }
        let picker = Picker {
            chat: self,
            catalog,
            nav: Rc::new(self.settings_nav.picker.clone()),
        };
        let (provider, model) = picker.nav.locate(catalog);
        if page == Page::ProviderModel {
            return body.child(match (provider, model) {
                (Some(p), Some(m)) => picker.detail(p, m, cx),
                _ => small().child("Модель больше недоступна. Вернитесь к списку провайдеров."),
            });
        }
        body.child(picker.groups(provider, model, cx))
    }
}

struct Picker<'a> {
    chat: &'a Chat,
    catalog: &'a PickerCatalog,
    nav: Rc<PickerNav>,
}

// Limit all three levels, including a single provider with thousands of IDs.
const PAGE_SIZE: usize = 24;

impl Picker<'_> {
    fn bind(
        &self,
        button: Stateful<Div>,
        cx: &Context<Chat>,
        run: impl Fn(&mut Chat, String, &mut Window, &mut Context<Chat>) + 'static,
    ) -> Stateful<Div> {
        if self.chat.picker_busy() {
            return button.opacity(0.55);
        }
        let page = self.chat.settings_nav.page;
        let visit = self.chat.visit;
        let nav = self.nav.clone();
        let revision = self.catalog.revision.clone();
        button.on_click(cx.listener(move |chat, _, w, cx| {
            if chat.settings_idle(page) && chat.visit == visit && chat.child.is_none()
                && chat.settings_nav.picker == *nav && !chat.picker_busy()
                && chat.picker_supported && (chat.demo || chat.ready)
                && chat.providers.as_ref().is_some_and(|c| c.revision == revision)
            {
                run(chat, revision.clone(), w, cx);
            }
        }))
    }

    fn pager(
        &self, key: &'static str, count: usize, page: usize, cx: &Context<Chat>,
        target: impl Fn(usize) -> PickerNav,
    ) -> (Range<usize>, Option<Div>) {
        let last = count.saturating_sub(1) / PAGE_SIZE;
        let page = page.min(last);
        let start = page * PAGE_SIZE;
        let range = start..count.min(start + PAGE_SIZE);
        let bar = (last > 0).then(|| {
            let arrow = |id, label: &'static str, glyph, to: Option<usize>| {
                let button = self.chat.setting_icon((key, id), label, glyph, false, metrics::FACE_HEIGHT);
                let Some(to) = to else { return button.opacity(0.3) };
                let next = target(to);
                self.bind(button, cx, move |chat, _, _, cx| {
                    chat.settings_nav.picker = next.clone();
                    cx.notify();
                })
            };
            row().flex_none().justify_center().gap_2()
                .child(arrow(0usize, "Предыдущая страница", "chevron-left", page.checked_sub(1)))
                .child(small().child(format!("{}–{} из {count}", start + 1, range.end)))
                .child(arrow(1usize, "Следующая страница", "chevron-right", (page < last).then_some(page + 1)))
        });
        (range, bar)
    }

    fn groups(&self, provider: Option<usize>, model: Option<usize>, cx: &Context<Chat>) -> Div {
        let groups = &self.catalog.providers;
        let page = provider.unwrap_or(0) / PAGE_SIZE;
        let (range, pager) = self.pager("provider-page", groups.len(), page, cx, |page| PickerNav {
            provider: Some(groups[page * PAGE_SIZE].name.clone()),
            ..PickerNav::default()
        });
        let mut list = self.chat.card().children(pager);
        for p in range {
            let group = &groups[p];
            let open = self.nav.expanded && provider == Some(p);
            let name = group.name.clone();
            let visible = group.models.iter().filter(|m| m.visible).count();
            let line = form_line(self.chat.form_height()).id(format!("provider:{name}"))
                .role(Role::Button).aria_label(name.clone()).aria_expanded(open)
                .rounded(self.chat.control_radius()).active(|d| d.bg(rgb(theme().hover)))
                .child(motion::chevron("expand", open, metrics::CARET, cx))
                .child(div().min_w_0().flex_1().truncate().font_weight(FontWeight::MEDIUM).child(name.clone()))
                .child(small().child(format!("{visible}/{}", group.models.len())));
            let button = self.bind(line, cx, move |chat, _, _, cx| {
                chat.settings_nav.picker = PickerNav {
                    provider: Some(name.clone()), expanded: !open, ..PickerNav::default()
                };
                cx.notify();
            });
            list = list.child(cell(button, p > 0));
            if open {
                list = list.child(self.models(p, model, cx).id(format!("models:{}", group.name)));
            }
        }
        list
    }

    fn models(&self, p: usize, model: Option<usize>, cx: &Context<Chat>) -> Div {
        let group = &self.catalog.providers[p];
        let height = self.chat.form_height();
        if group.models.is_empty() {
            return small().px_4().py_2().child("У этого провайдера пока нет моделей.");
        }
        let page = model.unwrap_or(0) / PAGE_SIZE;
        let (range, pager) = self.pager("model-page", group.models.len(), page, cx, |page| PickerNav {
            model: Some(group.models[page * PAGE_SIZE].id.clone()),
            ..(*self.nav).clone()
        });
        let mut rows = col().flex_none().children(pager);
        for m in range {
            let model = &group.models[m];
            let id = model.id.clone();
            let line = shared::setting_title().flex_1().min_h(height).id("model-settings")
                .role(Role::Button).aria_label(format!("Настроить модель: {id}"))
                .rounded(self.chat.control_radius()).active(|d| d.bg(rgb(theme().hover)))
                .child(div().flex_1().min_w_0().truncate().text_sm()
                    .when_some(self.chat.mono.clone(), |d, f| d.font_family(f))
                    .when(!model.visible, |d| d.text_color(rgb(theme().dim)))
                    .child(id.clone()))
                .child(icon("settings-2", 16., theme().quiet));
            let line = self.bind(line, cx, move |chat, _, _, cx| {
                chat.settings_nav.picker.model = Some(id.clone());
                chat.settings_nav.picker.effort_page = 0;
                chat.settings_page(Page::ProviderModel, cx);
            });
            let visible = model.visible;
            let switch = self.chat.button("visible", format!("Показывать: {}", model.id))
                .role(Role::Switch).aria_toggled(visible.into())
                .size(height).min_w(height.max(px(metrics::SWITCH_WIDTH))).min_h(height)
                .justify_end().child(toggle(visible, self.chat.radii(), cx));
            let switch = self.bind(switch, cx, move |chat, revision, w, cx| {
                chat.edit_picker(revision, p, m, PickerChange::Visible { visible: !visible }, w, cx);
            });
            let row = form_line(height).id(format!("model:{}", model.id)).child(line).child(switch);
            rows = rows.child(cell(row, true));
        }
        rows
    }

    fn detail(&self, p: usize, m: usize, cx: &Context<Chat>) -> Div {
        let group = &self.catalog.providers[p];
        let model = &group.models[m];
        let height = self.chat.form_height();
        let mut hash = DefaultHasher::new();
        ("picker-id", &group.name, &model.id).hash(&mut hash);
        let key = hash.finish() as usize;
        let copied = self.chat.copied == Some((key, false));
        let copy = self.chat.setting_icon("copy-id", "Скопировать ID модели",
            if copied { "check" } else { "copy" }, copied, metrics::FACE_HEIGHT);
        let id = model.id.clone();
        let info = form_line(height)
            .child(small().child("ID"))
            .child(row().flex_1().min_w_0().id(("model-id", key))
                .overflow_x_scroll().restrict_scroll_to_axis()
                .child(div().flex_none().whitespace_nowrap().text_sm()
                    .when_some(self.chat.mono.clone(), |d, f| d.font_family(f)).child(id.clone())))
            .child(self.bind(copy, cx, move |chat, _, _, cx| chat.copy(id.clone(), key, false, cx)));
        let edit = |button, change: PickerChange| {
            self.bind(button, cx, move |chat, revision, w, cx| {
                chat.edit_picker(revision, p, m, change.clone(), w, cx);
            })
        };
        let arrow = |glyph: &'static str, label: &'static str, to: Option<usize>| {
            let button = self.chat.setting_icon(glyph, label, glyph, false, metrics::FACE_HEIGHT);
            match to {
                Some(to) => edit(button, PickerChange::Move { to }),
                None => button.opacity(0.3),
            }
        };
        let total = group.models.len();
        let order = setting(&format!("Порядок: {} из {total}", m + 1), height)
            .child(shared::item_controls().flex_none()
                .child(arrow("arrow-up", "Переместить выше", m.checked_sub(1)))
                .child(arrow("arrow-down", "Переместить ниже", (m + 1 < total).then_some(m + 1))));
        let switch = |id: ElementId, name: &str, on: bool, change| {
            let button = setting(name, height).id(id).role(Role::Switch)
                .aria_label(name.to_owned()).aria_toggled(on.into())
                .rounded(self.chat.control_radius()).active(|d| d.bg(rgb(theme().hover)))
                .child(toggle(on, self.chat.radii(), cx));
            edit(button, change)
        };
        let visible = switch("picker-visible".into(), "Показывать в списке моделей", model.visible,
            PickerChange::Visible { visible: !model.visible });
        let mut body = col().gap_5().child(shared::section()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(group.name.clone()))
            .child(self.chat.card().child(info).child(cell(visible, true)).child(cell(order, true))));
        let levels = &model.efforts;
        if !levels.is_empty() {
            let (range, pager) = self.pager("effort-page", levels.len(), self.nav.effort_page, cx,
                |effort_page| PickerNav { effort_page, ..(*self.nav).clone() });
            let mut rows = self.chat.card().children(pager);
            for index in range {
                let level = &levels[index];
                let toggle = switch(format!("effort:{index}:{}", level.name).into(), &level.name, level.visible,
                    PickerChange::Effort { index, visible: !level.visible });
                rows = rows.child(cell(toggle, index > 0));
            }
            body = body.child(section("Уровни рассуждений").child(rows));
        }
        body
    }
}
