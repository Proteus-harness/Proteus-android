//! The editor is a projection of the paired window, never a local override.
//! Editing an index requires both the current visit and its original revision.
use super::*;
use crate::appearance::settings_nav::Tab;

impl Chat {
    pub(super) fn model_blocked(&self) -> bool {
        self.blocked && (self.demo || self.active.is_some())
    }

    pub(super) fn providers_open(&self) -> bool {
        self.panel == Some(Panel::Appearance)
            && self.settings_nav.page.tab() == Some(Tab::Providers)
    }

    pub(super) fn load_providers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.providers_open() || self.demo || self.active.is_none() || self.link.is_none() {
            return;
        }
        if !self.picker_supported {
            // Old hosts don't understand the provider RPC. Check the capability
            // with the regular options read, including after reconnecting.
            self.query(Query::Options, w, cx);
            return;
        }
        self.queued_catalog = Some(CatalogRefresh::Providers);
        self.apply_catalog_refresh(w, cx, false);
    }

    pub(super) fn edit_picker(
        &mut self,
        revision: String,
        provider: usize,
        model: usize,
        change: wire::PickerChange,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.providers_open() || self.pending || self.loading || !self.picker_supported {
            return;
        }
        let Some(catalog) = self.providers.as_mut().filter(|c| c.revision == revision) else {
            return;
        };
        let edit = wire::PickerEdit {
            revision,
            provider,
            model,
            change,
        };
        if self.demo {
            if crate::demo_picker::apply(catalog, edit) {
                self.refresh_demo_picker();
                cx.notify();
            }
        } else if self.ready && self.active.is_some() {
            self.query(Query::Do(Action::SetPicker(edit)), w, cx);
        }
    }

    pub(super) fn refresh_demo_picker(&mut self) {
        if self.demo
            && let Some(catalog) = &self.providers
        {
            let (settings, blocked) = crate::demo_picker::options(catalog, &self.thread.settings);
            self.thread.options(settings);
            self.blocked = blocked;
        }
    }
}
