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

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Chat => "Чат",
            Self::Appearance => "Внешний вид",
            Self::Widgets => "Виджеты",
            Self::Connection => "Подключение",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Tab(Tab),
    // Retain the last selector for its inert closing frame. Back dismisses
    // the menu first; changing selector doesn't start a new detail visit.
    Widget(Widget, Option<usize>),
}

impl Default for Page {
    fn default() -> Self {
        Self::Tab(Tab::Chat)
    }
}

impl Page {
    pub(crate) fn tab(self) -> Tab {
        match self {
            Self::Tab(tab) => tab,
            Self::Widget(..) => Tab::Widgets,
        }
    }

    pub(crate) fn parent(self) -> Option<Self> {
        match self {
            Self::Tab(_) => None,
            Self::Widget(..) => Some(Self::Tab(self.tab())),
        }
    }

    pub(crate) fn owns_slider(self, key: Control) -> bool {
        matches!(
            (self, key),
            (Self::Tab(Tab::Chat), Control::Font)
                | (Self::Tab(Tab::Appearance), Control::Radius)
                | (Self::Tab(Tab::Widgets), Control::Scale)
        )
    }
}

/// Scroll handles live for one settings visit. A widget detail never borrows
/// its parent's offset, and returning from the unpair prompt is not a new visit.
#[derive(Default)]
pub(crate) struct Navigation<S> {
    pub(crate) page: Page,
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
        if !Tab::available(paired).contains(&self.page.tab()) {
            self.page = Page::default();
        }
    }

    pub(crate) fn select(&mut self, page: Page, paired: bool) -> bool {
        if self.page == page || !Tab::available(paired).contains(&page.tab()) {
            return false;
        }
        if let Page::Widget(..) = page {
            self.detail = S::default();
        }
        self.page = page;
        true
    }

    pub(crate) fn scroll(&self) -> &S {
        match self.page {
            Page::Tab(tab) => &self.tabs[tab as usize],
            Page::Widget(..) => &self.detail,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn desktop_client_order_then_mobile_tabs() {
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
        assert_eq!(Page::default(), Page::Tab(Tab::available(false)[0]));
        for &tab in Tab::available(true) {
            assert_eq!(Page::Tab(tab).parent(), None);
        }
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
        nav.open(true, true);
        assert_eq!(nav.page, Page::Tab(Tab::Connection));
        assert_eq!(nav.scroll().get(), 4);
        nav.sync_pairing(false);
        assert_eq!(nav.page, Page::default());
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
            assert!(!Page::Widget(Widget::Quota, None).owns_slider(key));
        }
    }
}
