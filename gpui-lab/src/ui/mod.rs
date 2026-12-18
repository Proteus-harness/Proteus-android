//! Mobile chrome over the same GPUI chat surfaces and data as Desktop.
mod components;
mod composer;
mod link;
mod panels;
mod transcript;
use crate::{
    draft::Draft,
    platform::Platform,
    remote::{Action, Link, Query, Upload},
    session::{Row, Thread},
    shared, wire,
};
use components::*;
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ops::Range, sync::Arc, time::Duration};

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    Models,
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
#[derive(Deserialize, Serialize)]
#[serde(default)]
struct Appearance {
    corners: f32,
    scale: f32,
    show_tps: bool,
    show_model: bool,
    show_tokens: bool,
    show_cache: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            corners: 16.,
            scale: 1.,
            show_tps: true,
            show_model: true,
            show_tokens: false,
            show_cache: false,
        }
    }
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
    field_scroll: ScrollHandle,
    selected: Option<Selection>,
    panel: Option<Panel>,
    mono: Option<SharedString>,
    look: Appearance,
    copied: Option<usize>,
    feedback: Option<Task<()>>,
}
impl Chat {
    pub fn new(os: Arc<Platform>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        root.focus(window, cx);
        let list = ListState::new(0, ListAlignment::Top, px(220.));
        list.set_follow_mode(FollowMode::Tail);
        let look = serde_json::from_str::<Appearance>(&os.preferences()).unwrap_or_default();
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
            .h(px(46.))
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
            .h(px(32.))
            .gap(px(7.))
            .px(px(10.))
            .rounded(px(8.))
            .bg(rgb(TAB))
            .child(icon("message-square", 15., QUIET))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(rgb(QUIET))
                    .child(title.to_owned()),
            )
            .when(self.thread.busy(), |d| {
                d.child(div().size(px(6.)).bg(rgb(GREEN)).rounded_full())
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.list.set_follow_mode(FollowMode::Tail);
                cx.notify()
            }));
        header
            .child(top)
            .child(tab)
            .child(div().flex_1())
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
        self.replace(state, true);
    }
}
impl Render for Chat {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = w.insets().safe_area;
        let focused = self.focus.is_focused(w);
        let ime = px(gpui_mobile::keyboard_height() / w.scale_factor());
        let bottom = if focused {
            ime.max(safe.bottom)
        } else {
            safe.bottom
        };
        let can_dismiss = focused || self.panel.is_some() || self.selected.is_some() || self.demo;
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
            .child(self.header(cx))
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
                        d.child(
                            self.banner("Нет подтверждения. Сверьте переписку перед повтором.", cx),
                        )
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
                                    r.child(action("retry-link", "Подключиться").on_click(
                                        cx.listener(|chat, _, w, cx| chat.connect(None, w, cx)),
                                    ))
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
            .when_some(self.panel, |d, p| d.child(self.options(w, p, cx)))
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
        if self.panel.is_none() && self.selected.is_none() && self.demo {
            self.demo = false;
            self.thread = Thread::default();
            self.items.clear();
            self.list.reset(0);
        }
        self.dismiss(w, cx);
    }
}
