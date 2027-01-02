//! Mobile chrome over the same GPUI chat surfaces and data as Desktop.
#[path = "../../../vendor/proteus-ui/gpui/mod.rs"]
pub(crate) mod surfaces;
mod child;
mod components;
mod composer;
mod fades;
mod feedback;
mod link;
pub(crate) mod motion;
mod panels;
mod peers;
mod providers;
mod settings;
mod transcript;
mod widgets;
use crate::animation::{Frame, Glide, Layer, Step};
use crate::appearance::{Appearance, settings_nav::Navigation};
use crate::history::Pager;
use crate::layout::{Lane, Widget};
use crate::{
    draft::Draft,
    submission::Submissions,
    platform::Platform,
    remote::{Action, Attachments, Link, Query, Upload},
    session::{Row, Thread},
    shared, wire,
};
use components::*;
use gpui::{prelude::*, *};
use std::{
    cell::{Cell, OnceCell},
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    Models,
    ModelList,
    Appearance,
    Sessions,
    New,
    Attach,
    Request,
    Metrics,
    Forget,
    Pair,
}
// These overlays leave the original field mounted. Search is a separate
// editor even though it uses the same FocusHandle as the composer.
fn composer_overlay(panel: Option<Panel>) -> bool {
    matches!(panel, None | Some(Panel::Models | Panel::ModelList | Panel::Metrics))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CatalogRefresh {
    Sessions,
    Providers,
    Models,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChatWait {
    Connecting,
    Offline,
    Opening,
    Unavailable,
}

impl ChatWait {
    fn label(self) -> &'static str {
        match self {
            Self::Connecting => "Подключение…",
            Self::Offline => "Не в сети",
            Self::Opening => "Загрузка…",
            Self::Unavailable => "Сессия не открыта",
        }
    }
}

struct Selection {
    target: usize,
    range: Range<usize>,
    text: SharedString,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct OptionsView {
    visit: u64,
    revision: u64,
}

type SessionCard = crate::session_catalog::SessionEntry<SharedString>;
type Saved = (Draft, Attachments, bool, Submissions);
pub struct Chat {
    child: Option<Entity<Chat>>,
    document: Option<child::Document>,
    os: Arc<Platform>,
    active: Option<String>,
    sessions: Vec<SessionCard>,
    session_summary_hint: crate::session_catalog::SessionSummaryHint,
    watch_summaries: bool,
    session_groups: OnceCell<Vec<crate::catalog::SessionGroup>>,
    session_search: std::cell::RefCell<crate::session_catalog::SessionDrawer>,
    session_collapsed: std::collections::HashSet<uuid::Uuid>,
    session_menu: Option<crate::session_catalog::SessionMenu<Bounds<Pixels>>>,
    rail: crate::drawer::Drawer,
    rail_edge: Option<(u64, bool)>,
    horizontal_pan: Rc<Cell<bool>>,
    rail_momentum: Rc<Cell<bool>>,
    session_viewport: UniformListScrollHandle,
    sessions_scroll: ScrollHandle,
    model_viewport: std::cell::RefCell<widgets::ModelViewport>,
    providers: Option<wire::PickerCatalog>,
    picker_supported: bool,
    blocked: bool,
    folders_supported: bool,
    folders: Option<wire::Folders>,
    folder_revision: u64,
    folder_parent: Option<uuid::Uuid>,
    queued_folder: bool,
    thread: Thread,
    items: Vec<Row>,
    markdown: std::cell::RefCell<crate::markup::Cache<SharedString>>,
    ready: bool,
    peers: peers::Peers,
    paired: bool,
    background: bool,
    connecting: bool,
    pending: bool,
    submissions: Submissions,
    unconfirmed: bool,
    queued_catalog: Option<CatalogRefresh>,
    loading: bool,
    picking: bool,
    tray: crate::attachment_tray::Tray,
    input_inset: Pixels,
    demo: bool,
    retry: u8,
    retry_deadline: Option<Instant>,
    notice: Option<&'static str>,
    receipts: feedback::Receipts,
    visit: u64,
    link: Option<Arc<Link>>,
    watch: Option<link::Watch>,
    watching: Option<Task<()>>,
    reconnecting: Option<Task<()>>,
    saved: HashMap<String, Saved>,
    editor: Draft,
    request_draft: Draft,
    save_failed: std::cell::Cell<bool>,
    pending_choice: Option<String>,
    question: usize,
    attachment: Attachments,
    focus: FocusHandle,
    editor_epoch: u64,
    root: FocusHandle,
    list: ListState,
    show_jump: bool,
    jump_layer: Layer<()>,
    glide: Option<Glide>,
    scroll_revision: Cell<u64>,
    pan: Cell<crate::scroll::Pan>,
    held_pan: Option<crate::scroll::HeldPan>,
    bookmarks: std::collections::VecDeque<(String, transcript::SavedAnchor)>,
    returning: Option<(transcript::SavedAnchor, u8)>,
    copying: Option<(String, u8, std::time::Instant)>,
    tool_pages: HashMap<String, usize>,
    field_scroll: [ScrollHandle; 3],
    input_stack: ScrollHandle,
    selected: Option<Selection>,
    panel: Option<Panel>,
    panel_layer: Layer<Panel>,
    menu_layer: Layer<Bounds<Pixels>>,
    mono: Option<SharedString>,
    look: Appearance,
    settings_nav: Navigation<ScrollHandle>,
    provider_view: settings::ProviderView,
    choice_index: usize,
    choice_cursor: Option<usize>,
    motion_menu: Option<Bounds<Pixels>>,
    motion_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    effort_thumb: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    disclosures: crate::animation::Disclosures,
    archived_tool_status: crate::session::ArchivedToolStatus,
    popup_widget: Widget,
    context_cell: Option<usize>,
    context_chart: crate::context::ChartMemo,
    popup_anchor: widgets::PopupAnchor,
    geometry: widgets::Geometry,
    dragging: Option<Box<widgets::Drag>>,
    reorder: Option<(usize, usize)>,
    slider: Option<(settings::Control, usize, OptionsView)>,
    search: Draft,
    model_search: std::cell::RefCell<crate::catalog::ModelSearch>,
    show_search: bool,
    pager: Pager,
    thinking: Option<Entity<transcript::Activity>>,
    copied: Option<(usize, bool)>,
    feedback: Option<Task<()>>,
}
impl Chat {
    pub fn new(os: Arc<Platform>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut look = Appearance::load(&os.preferences());
        if look.system_theme { look.resolve_theme(os.dark_mode()); }
        crate::host::set_ui_scale_percent(look.ui_percent);
        crate::palette::select(&look.theme);
        os.bar_icons(!theme().dark);
        cx.set_global(look.motion);
        cx.set_global(look.label_truncation);
        let mut chat = Self::view(os, look, window, cx);
        let scheme = crate::platform::night_changes();
        cx.spawn(async move |this, cx| {
            while let Ok(dark) = scheme.recv().await {
                if this.update(cx, |chat, cx| {
                    if chat.look.system_theme { chat.set_palette(dark, cx); }
                }).is_err() { break; }
            }
        }).detach();
        let changes = crate::platform::background_changes();
        cx.spawn(async move |this, cx| {
            while let Ok(enabled) = changes.recv().await {
                if this.update(cx, |chat, cx| {
                    chat.background = enabled;
                    cx.notify();
                }).is_err() { break; }
            }
        }).detach();
        chat.connect(None, window, cx);
        chat
    }

    fn view(os: Arc<Platform>, look: Appearance, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        root.focus(window, cx);
        let list = ListState::new(0, ListAlignment::Top, px(crate::scroll::OVERDRAW));
        list.set_follow_mode(FollowMode::Tail);
        // The IME/search handlers reset the same scroll offset as the virtual list.
        let session_viewport = UniformListScrollHandle::new();
        let sessions_scroll = session_viewport.0.borrow().base_handle.clone();
        let chat = Self {
            child: None,
            document: None,
            os,
            active: None,
            sessions: vec![],
            session_summary_hint: Default::default(),
            watch_summaries: false,
            session_groups: OnceCell::new(),
            session_search: Default::default(),
            session_collapsed: Default::default(),
            session_menu: None,
            rail: Default::default(),
            rail_edge: None,
            horizontal_pan: Default::default(),
            rail_momentum: Default::default(),
            session_viewport,
            sessions_scroll,
            model_viewport: Default::default(),
            providers: None,
            picker_supported: false,
            blocked: false,
            folders_supported: false,
            folders: None,
            folder_revision: 0,
            folder_parent: None,
            queued_folder: false,
            thread: Thread::default(),
            items: vec![],
            markdown: Default::default(),
            ready: false,
            peers: Default::default(),
            paired: false,
            background: false,
            connecting: false,
            pending: false,
            submissions: Submissions::default(),
            unconfirmed: false,
            queued_catalog: None,
            loading: false,
            picking: false,
            tray: Default::default(),
            input_inset: px(0.),
            demo: false,
            retry: 0,
            retry_deadline: None,
            notice: None,
            receipts: Default::default(),
            visit: 0,
            link: None,
            watch: None,
            watching: None,
            reconnecting: None,
            saved: HashMap::new(),
            editor: Draft::default(),
            request_draft: Draft::default(),
            save_failed: Default::default(),
            pending_choice: None,
            question: 0,
            attachment: Attachments::default(),
            root,
            focus: cx.focus_handle(),
            editor_epoch: 0,
            list,
            show_jump: false,
            jump_layer: Layer::default(),
            glide: None,
            scroll_revision: Cell::default(),
            pan: Cell::default(),
            held_pan: None,
            bookmarks: Default::default(),
            returning: None,
            copying: None,
            tool_pages: Default::default(),
            field_scroll: Default::default(),
            input_stack: ScrollHandle::new(),
            selected: None,
            panel: None,
            panel_layer: Layer::default(),
            menu_layer: Layer::default(),
            mono: cx
                .text_system()
                .all_font_names()
                .into_iter()
                .find(|name| matches!(name.as_str(), "Droid Sans Mono" | "Roboto Mono"))
                .map(Into::into),
            look,
            settings_nav: Navigation::default(),
            provider_view: Default::default(),
            choice_index: 0,
            choice_cursor: None,
            motion_menu: None,
            motion_anchor: Default::default(),
            effort_thumb: Default::default(),
            disclosures: Default::default(),
            archived_tool_status: Default::default(),
            popup_widget: Widget::Model,
            context_cell: None,
            context_chart: Default::default(),
            popup_anchor: Default::default(),
            geometry: widgets::Geometry::default(),
            dragging: None,
            reorder: None,
            slider: None,
            search: Draft::default(),
            model_search: Default::default(),
            show_search: false,
            pager: Pager::default(),
            thinking: None,
            copied: None,
            feedback: None,
        };
        cx.observe_window_activation(window, |chat, w, cx| {
            let active = w.is_window_active();
            if active && chat.look.system_theme { chat.set_palette(chat.os.dark_mode(), cx); }
            // List/header titles tick even when the selected chat is idle.
            if !active { chat.rail.cancel(); motion::pause(cx); } else { cx.notify(); }
            if let Some(activity) = &chat.thinking {
                activity.update(cx, |activity, cx| activity.window_activation_changed(active, cx));
            }
            if chat.document.is_some() {
                chat.poll_document(w, cx);
                return;
            }
            if active && let Some(watch) = &chat.watch {
                let _ = watch.1.resume();
            }
            if active && chat.retry > 0 && chat.paired && chat.link.is_none() && !chat.connecting {
                // A real return to the app can bring a different network. Do
                // not make the user wait out the rest of a background backoff.
                chat.reconnecting = None;
                chat.connect(None, w, cx);
            }
        })
        .detach();
        chat
    }
    fn persist(&self) {
        self.save_failed.set(serde_json::to_string(&self.look)
            .map_or(true, |value| self.os.save(&value).is_err()));
    }
    fn clear_search(&mut self) {
        self.show_search = false;
        self.search = Draft::default();
        self.session_search.get_mut().clear_search();
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_panel(false, window, cx);
    }
    fn dismiss_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_panel(composer_overlay(self.panel) && !self.show_search, window, cx);
    }
    fn reset_panel(&mut self, keep_composer: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !keep_composer {
            // A new editor must not inherit an active IME composition.
            self.input_mut().marked = None;
            self.editor_epoch = self.editor_epoch.wrapping_add(1);
            self.root.focus(window, cx);
        }
        if self.panel == Some(Panel::New) {
            // Folder pages belong to this sheet. Reject its late reply
            // even if another New sheet opens without a folder request.
            self.folder_revision = self.folder_revision.wrapping_add(1);
        }
        if !self.demo {
            self.providers = None;
        }
        self.pending_choice = None;
        self.peers.menu = false;
        self.session_menu = None;
        self.panel = None;
        self.context_cell = None;
        self.folders = None;
        self.folder_parent = None;
        self.queued_folder = false;
        self.motion_menu = None;
        self.provider_view = Default::default();
        self.queued_catalog = None;
        self.effort_thumb.set(None);
        self.clear_search();
        *self.model_search.get_mut() = Default::default();
        self.dragging = None;
        self.reorder = None;
        self.slider = None;
        self.selected = None;
        cx.notify();
    }
    fn open(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        // The model list and its parent are two views of the same catalog.
        // Don't lose a queued refresh just because navigation resets the
        // old sheet before an in-flight action completes.
        let model_refresh = self.queued_catalog.filter(|refresh| {
            *refresh == CatalogRefresh::Models
                && matches!(self.panel, Some(Panel::Models | Panel::ModelList))
                && matches!(panel, Panel::Models | Panel::ModelList)
        });
        if panel == Panel::Appearance {
            self.settings_nav.open(self.panel == Some(Panel::Forget), self.paired);
            self.menu_layer = Layer::default();
        }
        let keep = composer_overlay(Some(panel)) && composer_overlay(self.panel) && !self.show_search;
        self.reset_panel(keep, window, cx);
        self.held_pan = None;
        self.panel = Some(panel);
        if panel == Panel::ModelList {
            *self.model_viewport.get_mut() = Default::default();
        }
        self.queued_catalog = model_refresh;
        if panel == Panel::Appearance {
            use crate::appearance::settings_nav::{Page, Tab};
            let safe = safe_area(window);
            let width = window.viewport_size().width - safe.left - safe.right;
            if self.settings_nav.page == Page::Index && width >= window.rem_size() * 42. {
                let provider = self.demo || (self.active.is_some() && self.picker_supported);
                self.settings_page(Page::Tab(if provider { Tab::Providers } else { Tab::Appearance }), cx);
                if provider { self.load_providers(window, cx); }
            }
        }
    }
    fn copy(&mut self, text: String, id: usize, partial: bool, cx: &mut Context<Self>) {
        self.copying = None;
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some((id, partial));
        self.feedback = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(if partial { 3500 } else { 1400 }))
                .await;
            let _ = this.update(cx, |chat, cx| {
                chat.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn waiting_for_chat(&self) -> Option<ChatWait> {
        if self.ready || self.active.is_none() {
            return None;
        }
        Some(if self.link.is_none() {
            if self.connecting {
                ChatWait::Connecting
            } else {
                ChatWait::Offline
            }
        } else if self.watching.is_some() {
            ChatWait::Opening
        } else {
            // The successful reconnect catalog need not contain the previous
            // chat. Keep its transcript/draft available but don't claim a
            // watch is loading when no subscription owns this visit.
            ChatWait::Unavailable
        })
    }

    fn show_sessions(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_browse() { return; }
        self.open(Panel::Sessions, w, cx);
        if self.demo || self.link.is_none() { return; }
        self.queued_catalog = Some(CatalogRefresh::Sessions);
        self.apply_catalog_refresh(w, cx, true);
    }

    fn header_bar(&self) -> Div {
        shared::tab_strip(row(), rgb(theme().rail).into())
            .min_h(px(crate::control_metrics::COMPACT_ROW_HEIGHT))
            .gap_0p5()
            .text_sm()
    }

    fn header(&self, badges: &widgets::Badges, cx: &Context<Self>) -> AnyElement {
        let header = self.header_bar();
        if self.selected.is_some() {
            return header
                .bg(rgb(theme().surface))
                .child(
                    self.header_icon("cancel-select", "Снять выделение", "x", theme().ink)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.selected = None;
                            cx.notify();
                        })),
                )
                .child(
                    self.line("select-all", "Выделить всё", self.line_face().child("Выделить всё"))
                        .h_full()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = &mut this.selected {
                                s.range = 0..s.text.len();
                                cx.notify();
                            }
                        })),
                )
                .child(div().flex_1())
                .child(
                    self.header_icon("copy-select", "Копировать", "copy", theme().link)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this.selected.take() {
                                this.copy(s.text[s.range].to_owned(), s.target, false, cx);
                                this.show_action(crate::primitives::feedback::COPIED, cx);
                            }
                        })),
                )
                .into_any_element();
        }
        let connected = self.link.is_some();
        let title = self.selected_title();
        let title = if self.demo {
            "Пример чата"
        } else if title.is_empty() {
            if connected { "Сессии" } else { "Proteus" }
        } else {
            title
        };
        let top = self.header_icon(
            "sessions",
            "Список чатов",
            "messages-square",
            theme().ink,
        )
        .aria_expanded(self.panel == Some(Panel::Sessions))
        .on_click(cx.listener(|chat, _, w, cx| chat.show_sessions(w, cx)));
        let visit = self.visit;
        let heading = row()
            .id("tail")
            .flex_1()
            // Two scrollable strips must leave a tappable title between them.
            .min_w(px(36.))
            .h_full()
            .gap_1p5()
            .child(
                div()
                    .min_w_0()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(transcript::activity_title(
                        title.to_owned().into(), self.ready && self.thread.busy(),
                    )),
            )
            .on_click(cx.listener(move |chat, _, _, cx| {
                chat.jump_from_rendered_visit(visit, cx);
            }));
        header
            .relative()
            .when_else(connected || self.paired || self.demo, |d| d.child(top), |d| d.pl_4())
            .children(self.badge_strip(Lane::Header, false, badges, cx))
            .child(heading)
            .children(self.badge_strip(Lane::Header, true, badges, cx))
            .when(!connected && !self.paired && !self.demo, |d| d.child(
                self.header_icon("appearance", "Настройки", "settings", theme().quiet)
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Appearance, w, cx))),
            ))
            .into_any_element()
    }
    // Use the same radii/typography as the other actions, but keep the
    // entry screen's larger touch targets even with compact lists.
    fn welcome_button(&self, id: &'static str, main: bool, label: &'static str) -> Stateful<Div> {
        let button = if main { self.primary(id, label) } else { self.action(id, label) };
        button.text_sm().min_h(px(44.))
    }

    fn welcome(&self, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let screen = col()
            .flex_1()
            .min_h_0()
            .justify_center()
            .items_center()
            .when_else(width < px(300.), |d| d.px_3(), |d| d.px_6());
        if self.connecting {
            return screen
                .child(small().child("Подключение к компьютеру…"))
                .into_any_element();
        }
        if self.link.is_some() {
            return screen
                .child(
                    self.welcome_button("show-list", false, "Открыть сессии")
                        .bg(rgb(theme().field))
                        .on_click(cx.listener(|chat, _, w, cx| chat.show_sessions(w, cx))),
                )
                .into_any_element();
        }
        if self.paired {
            return screen
                .child(
                    self.welcome_button("retry", true, "Подключиться снова")
                        .on_click(cx.listener(|chat, _, w, cx| chat.connect(None, w, cx))),
                )
                .into_any_element();
        }
        screen.id("connect-scroll").overflow_y_scroll().justify_start()
            .child(col().flex_none().my_auto().py_3().w_full().max_w(px(430.)).gap_3()
                .child(div().when_else(width < px(240.), |d| d.text_lg(), |d| d.text_xl())
                    .font_weight(FontWeight::SEMIBOLD).child("Подключить компьютер"))
                .child(div().text_color(rgb(theme().quiet))
                    .child("В Proteus Desktop включите доступ в «Настройки → Телефон и ПК»."))
                .child(self.welcome_button("paste-link", true, "Вставить код")
                    .on_click(cx.listener(|chat, _, w, cx| {
                        let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                        chat.pair(zeroize::Zeroizing::new(text), w, cx);
                    })))
                .child(self.welcome_button("qr", false, "QR из файла").bg(rgb(theme().field))
                    .on_click(cx.listener(|chat, _, w, cx| chat.pick(52, w, cx))))
                .child(self.welcome_button("scan", false, "Сканировать QR").bg(rgb(theme().field))
                    .on_click(cx.listener(|chat, _, w, cx| chat.pick(53, w, cx))))
                .child(self.welcome_button("example", false, "Пример чата").text_color(rgb(theme().quiet))
                    .on_click(cx.listener(|chat, _, w, cx| chat.preview(w, cx)))))
            .into_any_element()
    }

    fn preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || self.connecting || self.paired {
            return;
        }
        self.receipts.reset();
        self.demo = true;
        self.notice = None;
        self.dismiss(w, cx);
        let state = serde_json::from_str(include_str!("../preview.json")).expect("built-in sample");
        self.replace(state, true, w, cx);
        // The built-in, explicitly offline preview uses the same picker, not
        // a label that looks tappable but never opens.
        self.picker_supported = true;
        self.providers = Some(crate::demo_picker::catalog());
        self.refresh_demo_picker();
        // Use the very same list, search and selection in the offline example.
        self.replace_session_catalog(vec![wire::Chat {
            id: self.thread.tail.chat.clone(), title: self.thread.tail.title.clone(),
            workspace: "Пример чата".into(), project: uuid::Uuid::nil(),
            running: false, archived: false, pending: 0, updated_at_ms: 0,
        }], false, false);
    }
}
impl Render for Chat {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        w.set_interface_text(px(self.interface_text()));
        let edge = self.can_browse() && self.panel.is_none() && self.selected.is_none();
        let edge_key = (crate::host::activity_id(), edge);
        if self.document.is_none() && self.rail_edge != Some(edge_key) {
            self.rail_edge = Some(edge_key);
            self.os.drawer_edge(edge);
        }
        if self.child.is_some() || self.panel.is_some() {
            self.pan.take();
        }
        if let Some(child) = &self.child {
            self.context_chart.clear();
            crate::host::set_back_enabled(true);
            return div().size_full().child(child.clone());
        }
        // A short list can re-engage tail following on every layout while
        // a disclosure grows. Pause through the final frame as well.
        let animation_time = if self.disclosures.active() {
            let now = std::time::Instant::now();
            self.list.pause_following_tail();
            if self.disclosures.advance(now, motion::moves(cx)) {
                w.request_animation_frame();
            }
            Some(now)
        } else {
            None
        };
        // Keep the output through its closing animation, then release it
        // even if the completed tool stays in an otherwise idle chat.
        self.thread.release_closed_tool_detail(|id| {
            animation_time.is_some_and(|now| self.disclosures.progress(id, false, now).is_some())
        });
        self.tool_pages.retain(|id, _| self.thread.open.contains(id));
        let safe = safe_area(w);
        let focused = self.focus.is_focused(w);
        let ime = px(gpui_mobile::keyboard_height() / w.scale_factor());
        // Focus is released before Android finishes hiding the keyboard.
        // Follow its actual bottom edge on the way down as well as up.

        self.advance_glide(w, cx);
        self.receipts.sample(w, cx);
        let drawer = self.rail_frame(w, cx);
        let pc_menu = motion::frame(&mut self.peers.layer, self.peers.menu.then_some(()), w, cx);
        let target = self.panel.filter(|p| *p != Panel::Sessions);
        let panel = motion::frame(&mut self.panel_layer, target, w, cx);
        let attachment = panel.filter(|p| p.value == Panel::Attach);
        let bottom = px(self.tray.sample(
            Instant::now(), self.panel == Some(Panel::Attach), focused && self.panel.is_none(),
            ime.into(), safe.bottom.into(), (w.viewport_size().height - safe.top).into(),
            attachment.map_or(0., |f| f.opacity),
        ));
        self.input_inset = bottom;
        if self.tray.waiting() { w.request_animation_frame(); }
        if panel.is_none_or(|frame| frame.value != Panel::ModelList) {
            *self.model_viewport.get_mut() = Default::default();
        }
        if self.popup_widget != Widget::Context || !panel.is_some_and(|f| f.value == Panel::Metrics) {
            self.context_chart.clear();
        }
        let settings = panel.filter(|f| f.value == Panel::Appearance);
        if settings.is_some() {
            self.settings_nav.sync_pairing(self.paired);
            self.advance_provider_drag(w, cx);
        }
        let menu = motion::frame(&mut self.menu_layer, self.motion_menu, w, cx);
        let jump = motion::frame(
            &mut self.jump_layer,
            (self.show_jump && self.selected.is_none()).then_some(()),
            w,
            cx,
        );
        self.advance_widgets(w, cx);
        let turn = self.badge_turn();
        let badges = self.badges(w, turn);
        let overlay = self
            .dragging
            .as_ref()
            .and_then(|drag| self.widget_overlay(drag, w, &badges));
        self.geometry.clear();
        let can_dismiss = self.document.is_some() || self.dragging.is_some()
            || self.rail.owns_back()
            || focused
            || self.panel.is_some()
            || self.selected.is_some()
            || self.demo;
        crate::host::set_back_enabled(can_dismiss);
        let shell = col()
            .relative()
            .track_focus(&self.root)
            .size_full()
            .bg(rgb(theme().rail))
            .text_color(rgb(theme().ink))
            .text_base()
            .line_height(px(24.))
            .pl(safe.left)
            .pr(safe.right)
            .pt(safe.top)
            .when(can_dismiss, |d| {
                d.on_back_gesture(cx.listener(|chat, e: &BackGestureEvent, w, cx| {
                    if e.phase == BackGesturePhase::Committed {
                        chat.system_back(w, cx);
                    }
                }))
            })
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    // The Android host maps its native Back callback to
                    // Escape; use the same IME-first handling as a gesture.
                    this.system_back(w, cx);
                    cx.stop_propagation();
                }
            }));
        if self.document.is_some() {
            // Selection, disclosure frames and scroll position all settle
            // here. Resume a paused poll on the first eligible tail frame.
            self.reconcile_document_poll(w, cx, false);
            return shell.child(self.document_body(jump, bottom, w, cx));
        }
        shell
            // Keep the underlying chat visible through the settings fade,
            // but don't lay it out behind an opaque full-screen page.
            .when(settings.is_none_or(|f| f.running), |root| {
                    root.child(self.header(&badges, cx))
                        .child(
                            col()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .bg(rgb(theme().bg))
                                .rounded_t(self.corners())
                                .pb(bottom)
                                .map(|body| {
                                    let chat = self.active.is_some() || self.demo;
                                    let body = if chat {
                                        // Place input and transcript in the same Desktop-width
                                        // column. Keep the header and rail at window width.
                                        body.when(w.viewport_size().width > px(820.), |d| d.px((w.viewport_size().width
                                            - safe.left - safe.right - px(820.)).max(px(0.)) / 2.))
                                    } else { body };
                                    body.when(chat, |d| d.child(self.transcript(jump, w, cx)))
                                        .when(self.panel == Some(Panel::Attach), |d| d.child(
                                            div().absolute().inset_0().id("tray-backdrop").occlude()
                                                .on_click(cx.listener(|chat, _, w, cx| {
                                                    if chat.panel == Some(Panel::Attach) { chat.dismiss(w, cx); }
                                                })),
                                        ))
                                        .when(self.panel.is_none(), |d| {
                                            d.children(self.connection_status(cx).map(|status| {
                                                shared::chat_status(w).child(status)
                                            }))
                                        })
                                        .when(self.unconfirmed, |d| {
                                            d.child(shared::chat_status(w).child(self.delivery_status(cx)))
                                        })
                                        .when(chat, |d| d.child(self.composer(w, &badges, cx)))
                                        .when(!chat, |d| d.child(self.welcome(w.viewport_size().width - safe.left - safe.right, cx))
                                            .when(self.panel.is_none(), |d| d.children(self.receipt(cx))))
                                }),
                        )
                        .when(self.panel.is_none() && self.selected.is_none(), |d| {
                            d.child(self.widget_gestures(cx))
                        })
                        .children(overlay)
            })
            .when_some(panel, |root, frame| {
                if frame.value == Panel::Appearance {
                    let width = w.viewport_size().width - safe.left - safe.right;
                    let page = self.settings(width, w, cx).bg(rgb(theme().rail)).occlude();
                    root.child(
                        col()
                            .absolute()
                            .inset_0()
                            .pt(safe.top)
                            .pl(safe.left)
                            .pr(safe.right)
                            .pb(safe.bottom)
                            .child(motion::surface(page, frame, 8., cx)),
                    )
                    .when_some(menu, |root, menu| root.child(self.motion_options(menu, w, cx)))
                } else {
                    root.child(self.options(w, frame, turn, cx))
                }
            })
            .when_some(drawer, |root, progress| root.child(self.session_rail(progress, pc_menu, w, cx)))
            .when(self.can_browse() && (edge || self.panel == Some(Panel::Sessions)), |root| {
                root.child(self.rail_gestures(cx))
            })
    }
}
impl Chat {
    fn system_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.close_session_menu() {
            cx.notify();
            return;
        }
        // Only system Back competes with a swipe. Explicit buttons (including
        // Connect PC in the demo) still call back() directly.
        if self.rail.owns_back() {
            self.rail.cancel();
            self.rail_momentum.set(true);
            cx.notify();
            return;
        }
        // If Android delivered Back to GPUI while the IME is still visible,
        // hide only the keyboard. A later Back can close the sheet or search.
        if (self.motion_menu.is_none() || self.show_search)
            && self.dragging.is_none()
            && self.focus.is_focused(w)
            && gpui_mobile::keyboard_height() > 0.
        {
            self.input_mut().marked = None;
            self.root.focus(w, cx);
            cx.notify();
        } else {
            self.back(w, cx);
        }
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.motion_menu.is_some() {
            if self.show_search && !self.search.text.is_empty() {
                self.clear_picker_query(w, cx);
            } else {
                self.close_choice(w, cx);
            }
            return;
        }
        if std::mem::take(&mut self.peers.menu) || self.dragging.take().is_some()
            || self.provider_view.cancel_drag() {
            cx.notify();
            return;
        }
        if self.panel == Some(Panel::Appearance)
            && let Some(parent) = self.settings_nav.parent()
        {
            self.settings_page(parent, cx);
            return;
        }
        if self.panel == Some(Panel::Sessions) && self.show_search {
            self.sessions_scroll.set_offset(Point::default());
            self.clear_search();
            self.root.focus(w, cx);
            cx.notify();
            return;
        }
        if self.panel == Some(Panel::ModelList) {
            if self.show_search && !self.search.text.is_empty() {
                self.clear_picker_query(w, cx);
            } else if self.model_home() == Panel::Models {
                self.open_model_page(Panel::Models, w, cx);
            } else {
                self.dismiss_popup(w, cx);
            }
            return;
        }
        if self.panel == Some(Panel::Pair) {
            self.show_sessions(w, cx);
            return;
        }
        if self.panel == Some(Panel::Forget) {
            self.open(Panel::Appearance, w, cx);
            return;
        }
        if self.document.is_some() && self.selected.is_none() {
            return self.close_document(w, cx);
        }
        if self.panel.is_some() && composer_overlay(self.panel) {
            return self.dismiss_popup(w, cx);
        }
        if self.panel.is_none() && self.selected.is_none() && self.demo {
            // Nothing edited in the offline preview belongs to a future PC.
            self.visit = self.visit.wrapping_add(1);
            self.editor = Draft::default();
            self.attachment = Default::default();
            self.picking = false;
            self.demo = false;
            self.replace_session_catalog(Vec::new(), false, false);
            self.session_collapsed.clear();
            self.reset_transcript();
        }
        self.dismiss(w, cx);
    }
}

fn safe_area(w: &Window) -> Edges<Pixels> {
    let mut safe = w.insets().safe_area;
    // Some window content-rect events briefly omit a visible bar
    // after SystemUI restarts. Never add the same inset twice.
    let native = crate::platform::bar_insets();
    for (value, raw) in [
        &mut safe.top,
        &mut safe.right,
        &mut safe.bottom,
        &mut safe.left,
    ]
    .into_iter()
    .zip(native)
    {
        *value = (*value).max(px(raw as f32 / w.scale_factor()));
    }
    safe
}
