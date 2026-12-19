//! Mobile chrome over the same GPUI chat surfaces and data as Desktop.
mod components;
mod composer;
mod link;
mod motion;
mod panels;
mod settings;
mod transcript;
mod widgets;
use crate::appearance::Appearance;
use crate::history::Pager;
use crate::layout::{Lane, Widget};
use crate::{
    draft::Draft,
    platform::Platform,
    remote::{Action, Link, Query, Upload},
    session::{Row, Thread},
    shared, wire,
};
use components::*;
use gpui::{prelude::*, *};
use settings::Page;
use std::{collections::HashMap, ops::Range, sync::Arc, time::Duration};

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
}
struct Selection {
    target: usize,
    range: Range<usize>,
    text: SharedString,
}
type Saved = (Draft, Option<Arc<Upload>>, bool);
pub struct Chat {
    os: Arc<Platform>,
    active: Option<String>,
    sessions: Vec<wire::Chat>,
    folders_supported: bool,
    folders: Option<wire::Folders>,
    thread: Thread,
    items: Vec<Row>,
    ready: bool,
    paired: bool,
    connecting: bool,
    pending: bool,
    pending_send: bool,
    unconfirmed: bool,
    loading: bool,
    picking: bool,
    demo: bool,
    retry: u8,
    notice: Option<&'static str>,
    visit: u64,
    link: Option<Arc<Link>>,
    watch: Option<link::Watch>,
    watching: Option<Task<()>>,
    reconnecting: Option<Task<()>>,
    saved: HashMap<String, Saved>,
    editor: Draft,
    request_draft: Draft,
    question: usize,
    attachment: Option<Arc<Upload>>,
    focus: FocusHandle,
    root: FocusHandle,
    list: ListState,
    show_jump: bool,
    field_scroll: ScrollHandle,
    selected: Option<Selection>,
    panel: Option<Panel>,
    mono: Option<SharedString>,
    look: Appearance,
    page: Page,
    settings_scroll: [ScrollHandle; 3],
    motion_menu: Option<Bounds<Pixels>>,
    motion_anchor: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    effort_thumb: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    disclosures: crate::animation::Disclosures,
    popup_widget: Widget,
    popup_anchor: Option<Bounds<Pixels>>,
    geometry: widgets::Geometry,
    dragging: Option<widgets::Drag>,
    reorder: Option<(usize, usize)>,
    slider: Option<(settings::Control, usize)>,
    search: Draft,
    show_search: bool,
    pager: Pager,
    thinking: Option<Entity<transcript::Activity>>,
    copied: Option<usize>,
    feedback: Option<Task<()>>,
}
impl Chat {
    pub fn new(os: Arc<Platform>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        root.focus(window, cx);
        let list = ListState::new(0, ListAlignment::Top, px(220.));
        list.set_follow_mode(FollowMode::Tail);
        // GPUI calls this with the ListState mutably borrowed. Read the
        // *new* offset after the gesture, not the event's previous range.
        let chat = cx.weak_entity();
        list.set_scroll_handler(move |event, w, cx| {
            if event.visible_range.start <= 3 {
                let chat = chat.clone();
                w.defer(cx, move |w, cx| {
                    let _ = chat.update(cx, |chat, cx| {
                        chat.pager.scrolled();
                        chat.preload(w, cx);
                    });
                });
            }
        });
        let look = Appearance::load(&os.preferences());
        cx.set_global(look.motion);
        let mut chat = Self {
            os,
            active: None,
            sessions: vec![],
            folders_supported: false,
            folders: None,
            thread: Thread::default(),
            items: vec![],
            ready: false,
            paired: false,
            connecting: false,
            pending: false,
            pending_send: false,
            unconfirmed: false,
            loading: false,
            picking: false,
            demo: false,
            retry: 0,
            notice: None,
            visit: 0,
            link: None,
            watch: None,
            watching: None,
            reconnecting: None,
            saved: HashMap::new(),
            editor: Draft::default(),
            request_draft: Draft::default(),
            question: 0,
            attachment: None,
            root,
            focus: cx.focus_handle(),
            list,
            show_jump: false,
            field_scroll: ScrollHandle::new(),
            selected: None,
            panel: None,
            mono: cx
                .text_system()
                .all_font_names()
                .into_iter()
                .find(|name| matches!(name.as_str(), "Droid Sans Mono" | "Roboto Mono"))
                .map(Into::into),
            look,
            page: Page::Chat,
            settings_scroll: Default::default(),
            motion_menu: None,
            motion_anchor: Default::default(),
            effort_thumb: Default::default(),
            disclosures: Default::default(),
            popup_widget: Widget::Model,
            popup_anchor: None,
            geometry: widgets::Geometry::default(),
            dragging: None,
            reorder: None,
            slider: None,
            search: Draft::default(),
            show_search: false,
            pager: Pager::default(),
            thinking: None,
            copied: None,
            feedback: None,
        };
        cx.observe_window_activation(window, |chat, w, cx| {
            if w.is_window_active() && chat.paired && chat.link.is_none() && chat.retry > 0 {
                chat.connect(None, w, cx);
            }
        })
        .detach();
        chat.connect(None, window, cx);
        chat
    }
    fn persist(&self) {
        let _ = self.os.save(&serde_json::to_string(&self.look).unwrap());
    }
    fn corners(&self) -> Pixels {
        px(self.look.corners)
    }
    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = None;
        self.motion_menu = None;
        self.effort_thumb.set(None);
        self.show_search = false;
        self.search = Draft::default();
        self.dragging = None;
        self.reorder = None;
        self.slider = None;
        self.selected = None;
        self.root.focus(window, cx);
        cx.notify();
    }
    fn open(&mut self, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss(window, cx);
        self.panel = Some(panel);
    }
    fn copy(&mut self, text: String, id: usize, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(id);
        self.feedback = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1400))
                .await;
            let _ = this.update(cx, |chat, cx| {
                chat.copied = None;
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn header(&self, cx: &Context<Self>) -> AnyElement {
        let header = row()
            .text_size(px(14.))
            .h(px(44.))
            .flex_none()
            .px(px(4.))
            .gap(px(3.))
            .bg(rgb(RAIL));
        if self.selected.is_some() {
            return header
                .bg(rgb(SURFACE))
                .child(
                    button("cancel-select", "Снять выделение")
                        .child(icon("x", 21., INK))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.selected = None;
                            cx.notify();
                        })),
                )
                .child(
                    button("select-all", "Выделить всё")
                        .child("Выделить всё")
                        .px(px(8.))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = &mut this.selected {
                                s.range = 0..s.text.len();
                                cx.notify();
                            }
                        })),
                )
                .child(div().flex_1())
                .child(
                    button("copy-select", "Копировать")
                        .text_color(rgb(BLUE))
                        .px(px(8.))
                        .gap(px(6.))
                        .child(icon("copy", 17., BLUE))
                        .child("Копировать")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this.selected.take() {
                                this.copy(s.text[s.range].to_owned(), s.target, cx);
                            }
                        })),
                )
                .into_any_element();
        }
        let connected = self.link.is_some();
        let title = self.thread.tail.title.as_str();
        let title = if self.demo {
            "Пример · без подключения"
        } else if title.is_empty() {
            if connected { "Сессии" } else { "Proteus" }
        } else {
            title
        };
        let top = button(
            "sessions",
            if self.demo {
                "Закрыть пример"
            } else {
                "Сессии"
            },
        )
        .child(icon(
            if self.demo {
                "chevron-left"
            } else {
                "messages-square"
            },
            19.,
            INK,
        ))
        .when(self.demo, |d| {
            d.on_click(cx.listener(|chat, _, w, cx| chat.back(w, cx)))
        })
        .when(connected, |d| {
            d.on_click(cx.listener(|chat, _, w, cx| {
                chat.open(Panel::Sessions, w, cx);
                chat.query(Query::List, w, cx)
            }))
        });
        let tab = row()
            .id("tail")
            .min_w_0()
            .relative()
            .h(px(shared::BAR_HEIGHT))
            .gap_2()
            .px_3()
            .max_w(px(240.))
            .child(shared::tab_surface(self.corners() * 0.5).bg(rgb(TAB)))
            .child(icon("message-square", 15., TAB_TEXT))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(rgb(TAB_TEXT))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.to_owned()),
            )
            .when(self.thread.busy(), |d| {
                d.child(div().size(px(6.)).bg(rgb(GREEN)).rounded_full())
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.jump_latest();
                cx.notify()
            }));
        header
            .relative()
            .child(self.lane_bounds(Lane::Header))
            .child(top)
            .children(self.badges(Lane::Header, false, cx))
            .child(tab)
            .child(div().flex_1())
            .children(self.badges(Lane::Header, true, cx))
            .when(connected, |r| {
                r.child(
                    button("new", "Новый чат")
                        .child(icon("plus", 18., INK))
                        .on_click(cx.listener(|chat, _, w, cx| chat.new_panel(w, cx))),
                )
            })
            .child(
                button("appearance", "Настройки")
                    .child(icon("settings", 18., QUIET))
                    .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Appearance, w, cx))),
            )
            .into_any_element()
    }
    fn welcome(&self, cx: &Context<Self>) -> AnyElement {
        let screen = col()
            .flex_1()
            .min_h_0()
            .justify_center()
            .items_center()
            .px(px(26.));
        if self.connecting {
            return screen
                .child(small().child("Подключение к компьютеру…"))
                .into_any_element();
        }
        if self.link.is_some() {
            return screen
                .child(
                    action("show-list", "Открыть сессии")
                        .bg(rgb(FIELD))
                        .on_click(cx.listener(|chat, _, w, cx| chat.open(Panel::Sessions, w, cx))),
                )
                .into_any_element();
        }
        if self.paired {
            return screen
                .child(
                    primary("retry", "Подключиться снова")
                        .on_click(cx.listener(|chat, _, w, cx| chat.connect(None, w, cx))),
                )
                .into_any_element();
        }
        screen.id("connect-scroll").overflow_y_scroll().justify_start().child(col().flex_none().my_auto().py(px(12.)).w_full().max_w(px(430.)).gap(px(14.))
            .child(icon("monitor",29.,QUIET))
            .child(div().text_size(px(21.)).font_weight(FontWeight::SEMIBOLD).child("Подключить компьютер"))
            .child(div().text_color(rgb(QUIET)).child("В Proteus Desktop откройте «Настройки → Телефон» и включите доступ. Вставьте одноразовый код или откройте изображение QR."))
            .child(primary("paste-link","Вставить код").on_click(cx.listener(|chat,_,w,cx|{
                let text=cx.read_from_clipboard().and_then(|item|item.text()).unwrap_or_default();chat.pair(zeroize::Zeroizing::new(text),w,cx);
            })))
            .child(action("qr","Открыть QR из файла").bg(rgb(FIELD)).on_click(cx.listener(|chat,_,w,cx|chat.pick(52,w,cx))))
            .child(action("scan","Снять QR камерой").bg(rgb(FIELD)).on_click(cx.listener(|chat,_,w,cx|chat.pick(53,w,cx))))
            .child(action("example","Посмотреть пример чата").text_color(rgb(QUIET)).on_click(cx.listener(|chat,_,w,cx|chat.preview(w,cx))))).into_any_element()
    }
    fn preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || self.connecting {
            return;
        }
        self.demo = true;
        self.notice = None;
        self.dismiss(w, cx);
        let state = serde_json::from_str(include_str!("../preview.json")).expect("built-in sample");
        self.replace(state, true, cx);
        // The built-in, explicitly offline preview uses the same picker, not
        // a label that looks tappable but never opens.
        self.thread.options(
            serde_json::from_str(include_str!("../preview-options.json")).expect("sample settings"),
        );
    }
}
impl Render for Chat {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A short list can re-engage tail following on every layout while
        // a disclosure grows. Pause through the final frame as well.
        if self.disclosures.active() {
            self.list.pause_following_tail();
            if self
                .disclosures
                .advance(std::time::Instant::now(), motion::moves(cx))
            {
                w.request_animation_frame();
            }
        }
        let safe = safe_area(w);
        let focused = self.focus.is_focused(w);
        let ime = px(gpui_mobile::keyboard_height() / w.scale_factor());
        let bottom = if focused {
            ime.max(safe.bottom)
        } else {
            safe.bottom
        };
        let overlay = self
            .dragging
            .as_ref()
            .map(|drag| self.widget_overlay(drag, w));
        self.geometry.clear();
        let settings = self.panel == Some(Panel::Appearance);
        let can_dismiss = self.dragging.is_some()
            || focused
            || self.panel.is_some()
            || self.selected.is_some()
            || self.demo;
        crate::host::set_back_enabled(can_dismiss);
        col()
            .relative()
            .track_focus(&self.root)
            .size_full()
            .bg(rgb(RAIL))
            .text_color(rgb(INK))
            .text_size(px(16.))
            .line_height(px(24.))
            .pl(safe.left)
            .pr(safe.right)
            .pt(safe.top)
            .when(can_dismiss, |d| {
                d.on_back_gesture(cx.listener(|chat, e: &BackGestureEvent, w, cx| {
                    if e.phase == BackGesturePhase::Committed {
                        chat.back(w, cx);
                    }
                }))
            })
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    this.back(w, cx);
                    cx.stop_propagation();
                }
            }))
            .map(|root| {
                if settings {
                    root.pb(safe.bottom)
                        .child(motion::enter("settings-enter", self.settings(cx), 6., cx))
                        .when_some(self.motion_menu, |d, anchor| {
                            d.child(self.motion_options(anchor, w, cx))
                        })
                } else {
                    root.child(self.header(cx))
                        .child(
                            col()
                                .flex_1()
                                .min_h_0()
                                .overflow_hidden()
                                .bg(rgb(BG))
                                .rounded_t(self.corners())
                                .pb(bottom + px(9.))
                                .when_some(self.notice, |d, n| d.child(self.banner(n, cx)))
                                .when(self.unconfirmed, |d| {
                                    d.child(self.banner(
                                        "Нет подтверждения. Сверьте переписку перед повтором.",
                                        cx,
                                    ))
                                })
                                .when(!self.ready && self.active.is_some(), |d| {
                                    d.child(
                                        row()
                                            .px(px(14.))
                                            .gap(px(12.))
                                            .child(small().child(if self.link.is_some() {
                                                "Загрузка…"
                                            } else {
                                                "Не в сети"
                                            }))
                                            .when(!self.connecting && self.link.is_none(), |r| {
                                                r.child(
                                                    action("retry-link", "Подключиться").on_click(
                                                        cx.listener(|chat, _, w, cx| {
                                                            chat.connect(None, w, cx)
                                                        }),
                                                    ),
                                                )
                                            }),
                                    )
                                })
                                .map(|body| {
                                    if self.active.is_some() || self.demo {
                                        body.child(self.transcript(cx)).child(self.composer(w, cx))
                                    } else {
                                        body.child(self.welcome(cx))
                                    }
                                }),
                        )
                        .when(self.panel.is_none() && self.selected.is_none(), |d| {
                            d.child(self.widget_gestures(cx))
                        })
                        .children(overlay)
                        .when_some(self.panel, |d, p| d.child(self.options(w, p, cx)))
                }
            })
    }
}
impl Chat {
    fn banner(&self, text: &'static str, cx: &Context<Self>) -> Stateful<Div> {
        let uncertain = self.unconfirmed && text.starts_with("Нет подтверждения");
        row()
            .id(if uncertain { "uncertain" } else { "notice" })
            .px(px(12.))
            .flex_none()
            .bg(rgb(SURFACE))
            .child(small().flex_1().text_color(rgb(INK)).child(text))
            .child(
                button("hide", "Закрыть")
                    .child(icon("x", 16., DIM))
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if uncertain {
                            chat.unconfirmed = false;
                        } else {
                            chat.notice = None;
                        }
                        cx.notify();
                    })),
            )
    }
    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.motion_menu.take().is_some() || self.dragging.take().is_some() {
            cx.notify();
            return;
        }
        if self.panel == Some(Panel::ModelList) {
            if self.show_search {
                self.open(Panel::ModelList, w, cx);
            } else {
                self.open(Panel::Models, w, cx);
            }
            return;
        }
        if self.panel == Some(Panel::Forget) {
            self.open(Panel::Appearance, w, cx);
            return;
        }
        if self.panel.is_none() && self.selected.is_none() && self.demo {
            self.demo = false;
            self.thread = Thread::default();
            self.thinking = None;
            self.items.clear();
            self.list.reset(0);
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
