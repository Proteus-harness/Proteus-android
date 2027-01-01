//! Desktop provider tabs and model controls. Only the picker is editable by
//! a paired device; connection credentials and profile forms stay on Desktop.
mod drag;

use super::*;
use crate::appearance::settings_nav::PickerNav;
use crate::ui::surfaces::providers as paint;
use std::hash::{DefaultHasher, Hash, Hasher};
use wire::{PickerCatalog, PickerChange, PickerModel};

pub(in crate::ui) use drag::ProviderView;
const PAGE: Page = Page::Tab(Tab::Providers);

// UniformList needs the same pitch even when some models have no effort menu.
#[derive(Clone, Copy)]
struct ProviderLayout {
    stacked: bool,
    tight: bool,
    pitch: Pixels,
}

impl ProviderLayout {
    fn new(w: &Window, height: Pixels) -> Self {
        let safe = safe_area(w);
        let width = w.viewport_size().width - safe.left - safe.right;
        // Both breakpoints are well below the two-pane settings threshold.
        let stacked = width < w.rem_size() * 20.;
        let tight = width < w.rem_size() * 14.;
        let pitch = if stacked {
            // One 20px ID line, 4px on either side, controls and separator.
            height + px(28.) + px(1.)
        } else {
            (w.rem_size() * (paint::ROW_HEIGHT / 16.) + px(1.)).max(height)
        };
        Self {
            stacked,
            tight,
            pitch: w.pixel_snap(pitch),
        }
    }
}

// A late gesture must never affect the row that took its place. Keep a
// single immutable ticket per list render, not a clone of the model catalog.
#[derive(Clone, PartialEq, Eq)]
struct Ticket {
    visit: u64,
    revision: String,
    provider: usize,
    name: String,
}

impl Ticket {
    fn current(&self, chat: &Chat) -> bool {
        chat.on_settings_page(PAGE)
            && chat.child.is_none()
            && chat.visit == self.visit
            && chat.picker_supported
            && (chat.demo || chat.ready)
            && chat.providers.as_ref().is_some_and(|catalog| {
                catalog.revision == self.revision
                    && chat.settings_nav.picker.selected(catalog) == Some(self.provider)
                    && catalog.providers[self.provider].name == self.name
            })
    }

    fn button(
        self: &Rc<Self>,
        button: Stateful<Div>,
        cx: &Context<Chat>,
        run: impl Fn(&Ticket, &mut Chat, &mut Window, &mut Context<Chat>) + 'static,
    ) -> Stateful<Div> {
        let ticket = self.clone();
        button.on_click(cx.listener(move |chat, _, w, cx| {
            cx.stop_propagation();
            if chat.settings_idle(PAGE) && ticket.current(chat) && !chat.picker_busy() {
                run(&ticket, chat, w, cx);
            }
        }))
    }

    fn edit(
        &self,
        chat: &mut Chat,
        m: usize,
        change: PickerChange,
        w: &mut Window,
        cx: &mut Context<Chat>,
    ) {
        chat.edit_picker(self.revision.clone(), self.provider, m, change, w, cx);
    }
}

impl Chat {
    fn picker_busy(&self) -> bool {
        self.pending || self.loading || self.queued_catalog == Some(CatalogRefresh::Providers)
    }

    fn picker_ticket(&self) -> Result<(&PickerCatalog, Rc<Ticket>), &'static str> {
        if !self.demo {
            if self.connecting {
                return Err("Подключение к ПК…");
            }
            if self.link.is_none() {
                return Err(
                    "Нет связи с ПК. Проверьте подключение и запустите Proteus на компьютере.",
                );
            }
            if self.active.is_none() {
                return Err("Откройте чат, чтобы настроить список моделей для его окна.");
            }
            if !self.ready {
                return Err("Дождитесь открытия чата или выберите другой чат.");
            }
        }
        if self.picker_busy() && (self.providers.is_none() || !self.picker_supported) {
            return Err("Загрузка списка моделей…");
        }
        if !self.picker_supported {
            return Err("Обновите Proteus на ПК, затем нажмите «Обновить».");
        }
        let catalog = self
            .providers
            .as_ref()
            .ok_or("Не удалось загрузить каталог. Нажмите «Обновить».")?;
        let provider = self
            .settings_nav
            .picker
            .selected(catalog)
            .ok_or("Нет провайдеров. Добавьте подключение на ПК.")?;
        Ok((
            catalog,
            Rc::new(Ticket {
                visit: self.visit,
                revision: catalog.revision.clone(),
                provider,
                name: catalog.providers[provider].name.clone(),
            }),
        ))
    }

    fn provider_tabs(
        &self,
        catalog: &PickerCatalog,
        ticket: &Rc<Ticket>,
        layout: ProviderLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let scroll = &self.provider_view.tabs;
        shared::tab_strip(row(), rgb(theme().rail).into())
            .id("settings-tabs")
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(scroll)
            .children(catalog.providers.iter().enumerate().map(|(p, provider)| {
                let active = p == ticket.provider;
                let name = SharedString::from(provider.name.as_str());
                let tab = shared::tab_target(row(), false, rgb(theme().tab_ink).into())
                    .when(layout.stacked, |d| d.max_w_full().px_2().gap_1())
                    .id(("provider-tab", p))
                    .group("provider-tab")
                    .role(Role::Tab)
                    .aria_label(&name)
                    .aria_selected(active)
                    .child(
                        shared::tab_surface(self.control_radius())
                            .id("tab-surface")
                            .when(active, |d| d.bg(rgb(theme().tab_active)))
                            .when(!active, |d| {
                                d.group_active("provider-tab", |d| d.bg(rgb(theme().hover)))
                            }),
                    )
                    .child(icon("server", 14., theme().tab_ink))
                    .child(
                        div()
                            .min_w_0()
                            .when(active, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(faded(name.clone())),
                    );
                ticket.button(tab, cx, move |_, chat, _, cx| {
                    if !active {
                        chat.settings_nav.picker = PickerNav {
                            provider: Some(name.to_string()),
                            model: None,
                        };
                        chat.provider_view.select(p);
                        cx.notify();
                    }
                })
            }))
    }

    pub(super) fn provider_options(&self, w: &Window, cx: &Context<Self>) -> Div {
        let layout = ProviderLayout::new(w, self.form_height());
        let busy = self.picker_busy() || self.connecting;
        let reload = (!self.demo && self.link.is_some() && self.active.is_some()).then(|| {
            let item = self.setting_icon(
                "reload-providers",
                "Обновить",
                "rotate-cw",
                false,
                metrics::FACE_HEIGHT,
            );
            if busy {
                return row()
                    .flex_none()
                    .size(self.form_height())
                    .justify_center()
                    .child(motion::spinner(14., theme().quiet))
                    .into_any_element();
            }
            item.on_click(cx.listener(|chat, _, w, cx| {
                if chat.settings_idle(PAGE) && !chat.picker_busy() {
                    chat.load_providers(w, cx);
                }
            }))
            .into_any_element()
        });
        let pane = col().flex_1().min_w_0().min_h_0().overflow_hidden();
        let body = col()
            .flex_1()
            .min_h_0()
            .w_full()
            .max_w(px(752.))
            .p_4()
            .gap_1p5()
            .when(layout.stacked, |d| d.p_2())
            .when(layout.tight, |d| d.p_1().gap_1())
            .children(self.problem(cx))
            .children(self.receipt(cx));
        let surface = col()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .rounded_t(self.corners())
            .bg(rgb(theme().bg));
        let (catalog, ticket) = match self.picker_ticket() {
            Ok(result) => result,
            Err(note) => {
                return pane.child(
                    surface.child(
                        body.child(
                            row()
                                .gap_2()
                                .child(small().flex_1().min_w_0().child(note))
                                .children(reload),
                        ),
                    ),
                );
            }
        };
        let tabs = self.provider_tabs(catalog, &ticket, layout, cx);
        let count = catalog.providers[ticket.provider].models.len();
        let header = shared::section_header(
            paint::TITLE,
            // The fixed header must leave vertical space for the scrolling list.
            (count > 0 && !layout.stacked).then(|| paint::HINT.into()),
            None::<Div>,
            rgb(theme().quiet).into(),
        );
        let list = if count == 0 {
            self.card().child(small().px_4().py_2().child(paint::EMPTY))
        } else {
            self.provider_list(ticket, count, layout, cx)
        };
        pane.child(
            row()
                .flex_none()
                .w_full()
                .min_w_0()
                .pr_1()
                .child(tabs.flex_1())
                .children(reload),
        )
        .child(surface.child(body.child(header).child(list)))
    }

    fn model_label(&self, id: &str) -> Div {
        div()
            .min_w_0()
            .when_some(self.mono.clone(), |d, f| d.font_family(f))
            .child(faded(SharedString::from(id)))
    }

    fn provider_row(
        &self,
        ticket: &Rc<Ticket>,
        model: &PickerModel,
        m: usize,
        layout: ProviderLayout,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let mut hash = DefaultHasher::new();
        ("picker-id", &ticket.name, &model.id).hash(&mut hash);
        let key = hash.finish() as usize;
        let copied = self.copied == Some((key, false));
        let id = model.id.clone();
        let copy = self
            .setting_icon(
                "copy-id",
                paint::COPY,
                if copied { "check" } else { "copy" },
                copied,
                metrics::FACE_HEIGHT,
            )
            .size(px(metrics::FACE_HEIGHT))
            .when(layout.stacked, |d| d.h(self.form_height()));
        let copy = ticket.button(copy, cx, move |_, chat, _, cx| {
            chat.copy(id.clone(), key, false, cx)
        });
        let effort = (!model.efforts.is_empty()).then(|| {
            let count = model.efforts.iter().filter(|e| e.visible).count();
            let label = if layout.tight {
                format!("{count}/{}", model.efforts.len())
            } else {
                paint::effort_label(count, model.efforts.len())
            };
            let nav = PickerNav {
                provider: Some(ticket.name.clone()),
                model: Some(model.id.clone()),
            };
            let open = self.motion_menu.is_some() && self.settings_nav.picker == nav;
            let anchor = if open {
                self.motion_anchor.clone()
            } else {
                Rc::default()
            };
            let trigger = self
                .selector_trigger("model-effort", label.into(), "Effort", open, anchor.clone(), cx)
                .when(layout.tight, |d| d.aria_label(paint::effort_label(count, model.efforts.len())));
            ticket.button(trigger, cx, move |_, chat, _, cx| {
                chat.settings_nav.picker = nav.clone();
                chat.settings_nav.menu = ScrollHandle::new();
                chat.motion_anchor = anchor.clone();
                chat.motion_menu = Some(anchor.get());
                cx.notify();
            })
        });
        let visible = model.visible;
        let toggle = row()
            .id("model-visible")
            .group("switch-target")
            .flex_none()
            .role(Role::Switch)
            .aria_label(format!("{}: {}", paint::VISIBLE, model.id))
            .aria_toggled(visible.into())
            .h(px(metrics::FACE_HEIGHT))
            .when(layout.stacked, |d| d.h(self.form_height()))
            .child(toggle(visible, self.radii(), cx));
        let toggle = ticket.button(toggle, cx, move |t, chat, w, cx| {
            t.edit(chat, m, PickerChange::Visible { visible: !visible }, w, cx);
        });
        let controls = paint::model_controls(copy, effort, toggle)
            .min_w_0()
            .when(!layout.stacked, |d| d.flex_initial())
            .when(layout.stacked, |d| d.w_full().gap_1().justify_between());
        let label = self.model_label(&model.id);
        let label = if layout.stacked {
            row().w_full().child(label.w_full())
        } else {
            label
        };
        let label = self.drag_label(ticket, m, label, layout, cx);
        paint::model_row(label, controls, visible, rgb(theme().quiet).into())
            .when(layout.stacked, |d| d.flex_col().gap_0().px_2().py_0())
            .id(("provider-model", key))
            .aria_label(model.id.clone())
    }

    pub(super) fn effort_options(
        &self,
        frame: Frame<Bounds<Pixels>>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let Ok((catalog, ticket)) = self.picker_ticket() else {
            return div();
        };
        let (Some(p), Some(m)) = self.settings_nav.picker.locate(catalog) else {
            return div();
        };
        let model = &catalog.providers[p].models[m];
        let natural = w.rem_size() * (paint::EFFORT_WIDTH / 16.);
        let tight = ProviderLayout::new(w, self.form_height()).tight;
        let opening = self.motion_anchor.clone();
        self.settings_popup(
            frame,
            w,
            cx,
            (m, "Effort", model.efforts.len(), natural),
            None,
            false,
            |index, _, _| {
                let opening = opening.clone();
                let level = &model.efforts[index];
                let visible = level.visible;
                let ticket = ticket.clone();
                // Keep the switch pinned, but let every line of a long
                // level name toggle the same source index.
                let label = div().min_w_0().whitespace_normal()
                    .when_some(self.mono.clone(), |d, f| d.font_family(f))
                    .child(level.name.clone());
                let slot = paint::effort_row(label, toggle(visible, self.radii(), cx))
                    .when(tight, |d| d.gap_1());
                self.settings_option(("effort-visible", index), slot)
                    .role(Role::MenuItemCheckBox)
                    .aria_label(level.name.clone())
                    .aria_toggled(visible.into())
                    .aria_selected(visible)
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        cx.stop_propagation();
                        if chat.owns_settings_menu(PAGE, &opening)
                            && ticket.current(chat)
                            && !chat.picker_busy()
                            && chat.providers.as_ref().is_some_and(|c| {
                                chat.settings_nav.picker.locate(c) == (Some(p), Some(m))
                            })
                        {
                            // Multi-select: a write refreshes the live switches, it does not close the menu.
                            ticket.edit(
                                chat,
                                m,
                                PickerChange::Effort {
                                    index,
                                    visible: !visible,
                                },
                                w,
                                cx,
                            );
                        }
                    }))
            },
        )
    }
}
