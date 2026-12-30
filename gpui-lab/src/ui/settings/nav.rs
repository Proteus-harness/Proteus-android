//! Client destinations follow Desktop's builtin_page_groups, not the order of
//! declarations in client.rs. Only Android's paired device has a disconnect action.
use crate::layout::Widget;
use crate::slider::Control;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Chat,
    Appearance,
    Widgets,
    Connection,
}

impl Tab {
    const ALL: [Self; 4] = [
        Self::Chat,
        Self::Appearance,
        Self::Widgets,
        Self::Connection,
    ];

    pub(crate) fn available(paired: bool) -> &'static [Self] {
        if paired { &Self::ALL } else { &Self::ALL[..3] }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Chat => "message-square",
            Self::Appearance => "palette",
            Self::Widgets => "blocks",
            Self::Connection => "smartphone",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Chat => "Чат",
            Self::Appearance => "Внешний вид",
            Self::Widgets => "Виджеты",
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
                    Control::Radius | Control::Interface
                )
                | (Self::Tab(Tab::Widgets), Control::Scale)
        )
    }
}

/// Scroll handles live for one settings visit. The index is also the live
/// sidebar on wide screens, so it never shares an offset with the page.
#[derive(Default)]
pub(crate) struct Navigation<S> {
    pub(crate) page: Page,
    pub(crate) index: S,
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
        self.page = page;
        true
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
    fn desktop_client_order_then_mobile_sections() {
        let titles = |paired| {
            Tab::available(paired)
                .iter()
                .map(|tab| tab.title())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(false), ["Чат", "Внешний вид", "Виджеты"]);
        assert_eq!(
            titles(true),
            ["Чат", "Внешний вид", "Виджеты", "Подключение"]
        );
        assert_eq!(
            Tab::ALL.map(Tab::icon),
            ["message-square", "palette", "blocks", "smartphone"]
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
            assert_eq!(nav.scroll().get(), 80);
            assert!(nav.select(nav.page.parent().unwrap(), true));
            assert_eq!(nav.page, Page::Tab(Tab::Widgets));
            assert_eq!(nav.scroll().get(), 3);
        }
        for (i, &tab) in Tab::available(true).iter().enumerate() {
            nav.select(Page::Tab(tab), true);
            assert_eq!(nav.scroll().get(), i + 1);
        }
        nav.index.set(12);
        nav.open(true, true);
        assert_eq!(nav.page, Page::Tab(Tab::Connection));
        assert_eq!(nav.scroll().get(), 4);
        nav.sync_pairing(false);
        assert_eq!(nav.page, Page::Index);
        assert_eq!(nav.scroll().get(), 12);
        assert!(!nav.select(Page::Tab(Tab::Connection), false));
        assert!(nav.select(Page::Tab(Tab::Chat), false));
        assert_eq!(nav.scroll().get(), 1);
        nav.open(false, true);
        assert_eq!(nav.page, Page::default());
        for &tab in Tab::available(true) {
            nav.select(Page::Tab(tab), true);
            assert_eq!(nav.scroll().get(), 0);
        }
        nav.open(true, false);
        assert_eq!(nav.page, Page::default());
        assert!(!nav.select(Page::Tab(Tab::Connection), false));
    }

    #[test]
    fn stale_slider_events_have_no_owner_on_other_pages() {
        for key in [
            Control::Font,
            Control::Interface,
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
                Control::Radius | Control::Interface => assert_eq!(owners, [Tab::Appearance]),
                Control::Scale => assert_eq!(owners, [Tab::Widgets]),
                Control::Effort => assert!(owners.is_empty()),
            }
            assert!(!Page::Index.owns_slider(key));
            assert!(!Page::Theme.owns_slider(key));
            assert!(!Page::Widget(Widget::Quota, None).owns_slider(key));
        }
    }
}
