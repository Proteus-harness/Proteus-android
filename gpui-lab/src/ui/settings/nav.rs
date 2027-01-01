//! Client destinations follow Desktop's builtin_page_groups, not the order of
//! declarations in client.rs. Only Android's paired device has a disconnect action.
use crate::layout::Widget;
use crate::slider::Control;
use crate::wire::PickerCatalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Chat,
    Appearance,
    Connection,
    Widgets,
    Providers,
}

impl Tab {
    const ALL: [Self; 5] = [
        Self::Chat,
        Self::Appearance,
        Self::Connection,
        Self::Widgets,
        Self::Providers,
    ];

    pub(crate) fn available(paired: bool) -> &'static [Self] {
        if paired {
            &Self::ALL
        } else {
            &[Self::Chat, Self::Appearance, Self::Widgets, Self::Providers]
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Chat => "message-square",
            Self::Appearance => "palette",
            Self::Widgets => "blocks",
            Self::Providers => "server",
            Self::Connection => "smartphone",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Chat => "Чат",
            Self::Appearance => "Внешний вид",
            Self::Widgets => "Виджеты",
            Self::Providers => "Провайдеры",
            Self::Connection => "Подключение",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Index,
    Tab(Tab),
    Theme,
    // Retain the last selector for its inert closing frame. Back dismisses
    // the menu first; changing selector doesn't start a new detail visit.
    Widget(Widget, Option<usize>),
}

impl Page {
    pub(crate) fn tab(self) -> Option<Tab> {
        match self {
            Self::Index => None,
            Self::Tab(tab) => Some(tab),
            Self::Theme => Some(Tab::Appearance),
            Self::Widget(..) => Some(Tab::Widgets),
        }
    }

    pub(crate) fn parent(self) -> Option<Self> {
        match self {
            Self::Index => None,
            Self::Tab(_) => Some(Self::Index),
            Self::Theme | Self::Widget(..) => self.tab().map(Self::Tab),
        }
    }

    fn available(self, paired: bool) -> bool {
        self.tab()
            .is_none_or(|tab| Tab::available(paired).contains(&tab))
    }

    pub(crate) fn owns_slider(self, key: Control) -> bool {
        matches!(
            (self, key),
            (Self::Tab(Tab::Chat), Control::Font)
                | (
                    Self::Tab(Tab::Appearance),
                    Control::Radius
                )
                | (Self::Tab(Tab::Widgets), Control::Scale)
        )
    }
}

/// Anchor the open multi-select to both names. When the tab goes away the
/// *list* falls back to the first provider, but not an edit or an open menu.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct PickerNav {
    pub(crate) provider: Option<String>,
    pub(crate) model: Option<String>,
}

impl PickerNav {
    pub(crate) fn selected(&self, catalog: &PickerCatalog) -> Option<usize> {
        self.locate(catalog)
            .0
            .or_else(|| (!catalog.providers.is_empty()).then_some(0))
    }

    pub(crate) fn locate(&self, catalog: &PickerCatalog) -> (Option<usize>, Option<usize>) {
        let provider = self
            .provider
            .as_ref()
            .and_then(|name| catalog.providers.iter().position(|p| p.name == *name));
        let model = provider.and_then(|p| {
            let id = self.model.as_ref()?;
            catalog.providers[p].models.iter().position(|m| m.id == *id)
        });
        (provider, model)
    }
}

/// Scroll handles live for one settings visit. The index is also the live
/// sidebar on wide screens, so it never shares an offset with the page.
#[derive(Default)]
pub(crate) struct Navigation<S> {
    pub(crate) page: Page,
    pub(crate) index: S,
    // Per opening, independent of the owning page (including provider edits).
    pub(crate) menu: S,
    pub(crate) picker: PickerNav,
    pub(crate) from_widget: bool,
    tabs: [S; Tab::ALL.len()],
    detail: S,
}

impl<S: Default> Navigation<S> {
    pub(crate) fn open(&mut self, returning_from_unpair: bool, paired: bool) {
        if returning_from_unpair && paired {
            self.page = Page::Tab(Tab::Connection);
        } else {
            *self = Self::default();
        }
    }

    // A reconnect can lose the peer while the settings panel is mounted.
    pub(crate) fn sync_pairing(&mut self, paired: bool) {
        if !self.page.available(paired) {
            self.page = Page::Index;
        }
    }

    pub(crate) fn select(&mut self, page: Page, paired: bool) -> bool {
        if self.page == page || !page.available(paired) {
            return false;
        }
        if let Page::Theme | Page::Widget(..) = page {
            self.detail = S::default();
        }
        if page.tab() != Some(Tab::Providers) {
            self.from_widget = false;
        }
        self.page = page;
        true
    }

    pub(crate) fn parent(&self) -> Option<Page> {
        if self.from_widget && self.page == Page::Tab(Tab::Providers) {
            Some(Page::Tab(Tab::Widgets))
        } else {
            self.page.parent()
        }
    }

    pub(crate) fn scroll(&self) -> &S {
        match self.page {
            Page::Index => &self.index,
            Page::Tab(tab) => &self.tabs[tab as usize],
            Page::Theme | Page::Widget(..) => &self.detail,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn model_shortcut_returns_to_the_widgets_tab_only_in_that_visit() {
        let mut nav = Navigation::<()>::default();
        let models = Page::Tab(Tab::Providers);
        let widgets = Page::Tab(Tab::Widgets);
        assert!(nav.select(widgets, false));
        nav.from_widget = true;
        assert!(nav.select(models, false));
        assert_eq!(nav.parent(), Some(widgets));
        assert!(nav.select(widgets, false));
        assert!(nav.select(models, false));
        assert_eq!(nav.parent(), Some(Page::Index));
    }

    #[test]
    fn desktop_client_order_then_mobile_sections() {
        let titles = |paired| {
            Tab::available(paired)
                .iter()
                .map(|tab| tab.title())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(false),
            ["Чат", "Внешний вид", "Виджеты", "Провайдеры"]
        );
        assert_eq!(
            titles(true),
            ["Чат", "Внешний вид", "Подключение", "Виджеты", "Провайдеры"]
        );
        assert_eq!(
            Tab::ALL.map(Tab::icon),
            [
                "message-square",
                "palette",
                "smartphone",
                "blocks",
                "server"
            ]
        );
        let mut nav = Navigation::<()>::default();
        assert_eq!(nav.page, Page::Index);
        assert_eq!(nav.page.tab(), None);
        assert_eq!(nav.page.parent(), None);
        for &tab in Tab::available(true) {
            assert!(nav.select(Page::Tab(tab), true));
            assert_eq!(nav.page.parent(), Some(Page::Index));
        }
    }

    #[test]
    fn back_returns_to_section_then_index_without_moving_either_list() {
        let mut nav = Navigation::<Cell<usize>>::default();
        nav.scroll().set(20);
        for (tab, detail) in [
            (Tab::Widgets, Page::Widget(Widget::Context, Some(1))),
            (Tab::Appearance, Page::Theme),
        ] {
            assert!(nav.select(Page::Tab(tab), false));
            nav.scroll().set(40);
            assert!(nav.select(detail, false));
            assert_eq!(nav.page.tab(), Some(tab));
            assert_eq!(nav.scroll().get(), 0);
            nav.scroll().set(80);
            assert_eq!(nav.index.get(), 20);
            assert!(nav.select(nav.page.parent().unwrap(), false));
            assert_eq!(nav.page, Page::Tab(tab));
            assert_eq!(nav.scroll().get(), 40);
            assert!(nav.select(nav.page.parent().unwrap(), false));
            assert_eq!(nav.page, Page::Index);
            assert_eq!(nav.scroll().get(), 20);
            assert_eq!(nav.page.parent(), None);
        }
        nav.open(false, false);
        assert_eq!(nav.scroll().get(), 0);
    }

    #[test]
    fn scroll_is_local_to_tab_and_detail_visit() {
        let mut nav = Navigation::<Cell<usize>>::default();
        for (i, &tab) in Tab::available(true).iter().enumerate() {
            nav.select(Page::Tab(tab), true);
            assert_eq!(nav.scroll().get(), 0);
            nav.scroll().set(i + 1);
        }
        nav.select(Page::Tab(Tab::Widgets), true);
        for widget in [Widget::Usage, Widget::Speed, Widget::Context, Widget::Quota] {
            assert!(nav.select(Page::Widget(widget, None), true));
            assert_eq!(nav.scroll().get(), 0);
            nav.scroll().set(80);
            nav.page = Page::Widget(widget, Some(0));
            nav.menu.set(2);
            assert_eq!(nav.scroll().get(), 80);
            assert!(nav.select(nav.page.parent().unwrap(), true));
            assert_eq!(nav.page, Page::Tab(Tab::Widgets));
            assert_eq!(nav.scroll().get(), 4);
        }
        for (i, &tab) in Tab::available(true).iter().enumerate() {
            nav.select(Page::Tab(tab), true);
            assert_eq!(nav.scroll().get(), i + 1);
        }
        nav.index.set(12);
        nav.open(true, true);
        assert_eq!(nav.page, Page::Tab(Tab::Connection));
        assert_eq!(nav.scroll().get(), 3);
        nav.sync_pairing(false);
        assert_eq!(nav.page, Page::Index);
        assert_eq!(nav.scroll().get(), 12);
        assert!(!nav.select(Page::Tab(Tab::Connection), false));
        assert!(nav.select(Page::Tab(Tab::Chat), false));
        assert_eq!(nav.scroll().get(), 1);
        nav.open(false, true);
        assert_eq!(nav.page, Page::default());
        assert_eq!(nav.menu.get(), 0);
        for &tab in Tab::available(true) {
            nav.select(Page::Tab(tab), true);
            assert_eq!(nav.scroll().get(), 0);
        }
        nav.open(true, false);
        assert_eq!(nav.page, Page::default());
        assert!(!nav.select(Page::Tab(Tab::Connection), false));
    }

    #[test]
    fn model_follows_both_names_after_moves_and_never_falls_back_to_a_neighbour() {
        let mut catalog = crate::demo_picker::catalog();
        let mut nav = Navigation::<()>::default();
        let group = &catalog.providers[0];
        // The demo deliberately has the same model ID in two groups.
        assert_eq!(group.models[0].id, catalog.providers[1].models[0].id);
        nav.picker.provider = Some(group.name.clone());
        nav.picker.model = Some(group.models[0].id.clone());
        catalog.providers.swap(0, 1);
        catalog.providers[1].models.swap(0, 1);
        assert_eq!(nav.picker.locate(&catalog), (Some(1), Some(1)));
        catalog.providers[1].models.remove(1);
        assert_eq!(nav.picker.locate(&catalog), (Some(1), None));
        catalog.providers.pop();
        assert_eq!(nav.picker.locate(&catalog), (None, None));
        assert_eq!(nav.picker.selected(&catalog), Some(0));
        catalog.providers.clear();
        assert_eq!(nav.picker.selected(&catalog), None);
        nav.open(false, false);
        assert_eq!(
            nav.picker.locate(&crate::demo_picker::catalog()),
            (None, None)
        );
    }

    #[test]
    fn stale_slider_events_have_no_owner_on_other_pages() {
        for key in [
            Control::Font,
            Control::Radius,
            Control::Scale,
            Control::Effort,
        ] {
            let owners = Tab::available(true)
                .iter()
                .copied()
                .filter(|&tab| Page::Tab(tab).owns_slider(key))
                .collect::<Vec<_>>();
            match key {
                Control::Font => assert_eq!(owners, [Tab::Chat]),
                Control::Radius => assert_eq!(owners, [Tab::Appearance]),
                Control::Scale => assert_eq!(owners, [Tab::Widgets]),
                Control::Effort => assert!(owners.is_empty()),
            }
            assert!(!Page::Index.owns_slider(key));
            assert!(!Page::Theme.owns_slider(key));
            assert!(!Page::Widget(Widget::Quota, None).owns_slider(key));
        }
    }
}
