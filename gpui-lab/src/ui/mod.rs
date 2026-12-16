//! A local-only, touch-first GPUI screen. The keyboard proxy never owns the draft.
mod composer;
mod transcript;
use crate::{
    draft::Draft,
    session::{EFFORTS, MODELS, Session},
};
use gpui::{prelude::*, *};
use std::{ops::Range, time::Duration};

const BG: u32 = 0x1d1d1e;
const SURFACE: u32 = 0x282829;
const FIELD: u32 = 0x323234;
const INK: u32 = 0xe0dfe2;
const DIM: u32 = 0xb3b3bb;
const EDGE: u32 = 0x414145;
const BLUE: u32 = 0xa7b9ff;
const GREEN: u32 = 0x69d89d;
const DOWN: &str = "M6 9l6 6 6-6";
const COPY: &str = "M9 5H6a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2h-3M9 3h6v4H9zM8 12h8m-8 5h6";
const CHECK: &str = "M4 13l5 5L20 6";
const CLOSE: &str = "M6 6l12 12M6 18L18 6";
fn icon(path: &str, side: f32, color: u32) -> Svg {
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg()
        .data(source.as_bytes())
        .size(px(side))
        .flex_none()
        .text_color(rgb(color))
}
fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn small() -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(rgb(DIM))
}
fn button(id: impl Into<ElementId>, label: &str) -> Stateful<Div> {
    row()
        .id(id)
        .aria_label(label.to_owned())
        .justify_center()
        .rounded(px(10.))
        .min_h(px(42.))
        .min_w(px(42.))
        .active(|d| d.bg(rgba(0xffffff16)))
}

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    Models,
    Appearance,
}
struct Selection {
    target: usize,
    range: Range<usize>,
    text: SharedString,
}
pub struct Chat {
    session: Session,
    editor: Draft,
    focus: FocusHandle,
    root: FocusHandle,
    list: ScrollHandle,
    field_scroll: ScrollHandle,
    previous_bottom: Pixels,
    selected: Option<Selection>,
    panel: Option<Panel>,
    tools: bool,
    mono: Option<SharedString>,
    corners: f32,
    scale: f32,
    show_tps: bool,
    copied: Option<usize>,
    feedback: Option<Task<()>>,
    generating: Option<Task<()>>,
}
impl Chat {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = cx.focus_handle();
        root.focus(window, cx);
        let list = ScrollHandle::new();
        list.scroll_to_bottom();
        Self {
            session: Session::example(),
            editor: Draft::default(),
            focus: cx.focus_handle(),
            root,
            list,
            field_scroll: ScrollHandle::new(),
            previous_bottom: px(0.),
            selected: None,
            panel: None,
            tools: false,
            mono: cx
                .text_system()
                .all_font_names()
                .into_iter()
                .find(|name| matches!(name.as_str(), "Droid Sans Mono" | "Roboto Mono"))
                .map(Into::into),
            corners: 14.,
            scale: 1.,
            show_tps: true,
            copied: None,
            feedback: None,
            generating: None,
        }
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
        let header = row().h(px(50.)).flex_none().px(px(8.)).gap(px(4.));
        if self.selected.is_some() {
            return header
                .bg(rgb(SURFACE))
                .child(
                    button("cancel-select", "Снять выделение")
                        .child(icon(CLOSE, 21., INK))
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
                        .child(icon(COPY, 17., BLUE))
                        .child("Копировать")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this.selected.take() {
                                this.copy(s.text[s.range].to_owned(), s.target, cx);
                            }
                        })),
                )
                .into_any_element();
        }
        let top = button("history", "Начало чата")
            .child(icon("M3 6h18M3 12h12M3 18h16", 21., INK))
            .on_click(cx.listener(|this, _, w, cx| {
                this.dismiss(w, cx);
                this.list.set_offset(Point::default());
            }));
        let title = col()
            .id("tail")
            .flex_1()
            .min_w_0()
            .aria_label("К последнему ответу")
            .on_click(cx.listener(|this, _, _, cx| {
                this.list.scroll_to_bottom();
                cx.notify();
            }))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Навигация на телефоне"),
            )
            .child(
                row()
                    .gap(px(6.))
                    .child(icon("M3 18V5h7l3 3h7v3M3 19l3-8h16l-3 8z", 15., 0x80cbe3))
                    .child(small().child("Proteus Lab  ·  Локально")),
            );
        let appearance = button("appearance","Оформление")
            .child(icon("M3 7h3m5 0h10M6 7a2.5 2.5 0 1 1 5 0a2.5 2.5 0 1 1-5 0M3 17h10m5 0h3m-8 0a2.5 2.5 0 1 1 5 0a2.5 2.5 0 1 1-5 0",21.,INK))
            .on_click(cx.listener(|this,_,w,cx|this.open(Panel::Appearance,w,cx)));
        header
            .child(top)
            .child(title)
            .child(appearance)
            .into_any_element()
    }
    fn options(&self, window: &Window, panel: Panel, cx: &Context<Self>) -> AnyElement {
        let mut content = col()
            .id("options")
            .overflow_y_scroll()
            .min_h_0()
            .gap(px(6.));
        let title = match panel {
            Panel::Models => {
                for (i, name) in MODELS.iter().enumerate() {
                    let on = i == self.session.choice.model;
                    content = content.child(
                        row()
                            .id(("model", i))
                            .flex_none()
                            .px(px(12.))
                            .h(px(48.))
                            .rounded(px(self.corners))
                            .justify_between()
                            .when(on, |d| d.bg(rgb(0x383c50)).text_color(rgb(BLUE)))
                            .child(*name)
                            .when(on, |d| d.child(icon(CHECK, 20., BLUE)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.session.choice.model = i;
                                cx.notify();
                            })),
                    );
                }
                content = content.child(self.segments(
                    "Уровень рассуждения",
                    EFFORTS,
                    self.session.choice.effort,
                    |chat, i| chat.session.choice.effort = i,
                    cx,
                ));
                if self.session.busy() {
                    content = content.child(small().child("Выбор действует со следующего ответа."));
                }
                "Модель"
            }
            Panel::Appearance => {
                const RADII: [f32; 3] = [0., 14., 24.];
                const SCALE: [f32; 3] = [0.9, 1., 1.2];
                content = content
                    .child(self.segments(
                        "Скругление",
                        ["0 dp", "14 dp", "24 dp"],
                        RADII.iter().position(|v| *v == self.corners).unwrap_or(1),
                        |chat, i| chat.corners = RADII[i],
                        cx,
                    ))
                    .child(self.segments(
                        "Размер виджетов",
                        ["90%", "100%", "120%"],
                        SCALE.iter().position(|v| *v == self.scale).unwrap_or(1),
                        |chat, i| chat.scale = SCALE[i],
                        cx,
                    ))
                    .child(self.segments(
                        "Скорость ответа · TPS",
                        ["Скрыть", "Показать"],
                        self.show_tps as usize,
                        |chat, i| chat.show_tps = i == 1,
                        cx,
                    ));
                "Оформление"
            }
        };
        let safe = window.insets().safe_area;
        let sheet = col()
            .w_full()
            .max_w(px(530.))
            .max_h((window.viewport_size().height - safe.top - safe.bottom - px(12.)).max(px(140.)))
            .px(px(16.))
            .pt(px(6.))
            .pb(safe.bottom + px(12.))
            .gap(px(10.))
            .rounded_t(px(self.corners + 6.))
            .bg(rgb(SURFACE))
            .occlude()
            .child(
                row()
                    .flex_none()
                    .justify_between()
                    .pl(px(8.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(18.))
                            .child(title),
                    )
                    .child(
                        button("close", "Закрыть")
                            .child(icon(CLOSE, 20., DIM))
                            .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
                    ),
            )
            .child(content)
            .child(
                button("done", "Готово")
                    .flex_none()
                    .bg(rgb(BLUE))
                    .text_color(rgb(BG))
                    .rounded(px(self.corners))
                    .child("Готово")
                    .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_end()
            .justify_center()
            .px(safe.left.max(safe.right))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("scrim")
                    .occlude()
                    .bg(rgba(0x00000077))
                    .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
            )
            .child(sheet.with_animation(
                "slide",
                Animation::new(Duration::from_millis(210)).with_easing(ease_out_quint()),
                |el, t| el.relative().top(px((1. - t) * 100.)).opacity(t),
            ))
            .into_any_element()
    }
    fn segments<const N: usize>(
        &self,
        title: &'static str,
        labels: [&'static str; N],
        selected: usize,
        set: fn(&mut Chat, usize),
        cx: &Context<Self>,
    ) -> Div {
        col()
            .flex_none()
            .gap(px(6.))
            .py(px(5.))
            .child(small().pl(px(5.)).child(title))
            .child(
                row()
                    .bg(rgb(BG))
                    .p(px(3.))
                    .rounded(px(self.corners))
                    .children(labels.into_iter().enumerate().map(|(i, name)| {
                        button((title, i), name)
                            .rounded(px(self.corners))
                            .flex_1()
                            .when(i == selected, |d| {
                                d.bg(rgb(0x404455)).text_color(rgb(0xc9d2ff))
                            })
                            .child(name)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                set(this, i);
                                cx.notify();
                            }))
                    })),
            )
    }
}
impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let safe = window.insets().safe_area;
        let focused = self.focus.is_focused(window);
        let ime = px(gpui_mobile::keyboard_height() / window.scale_factor());
        let bottom = if focused {
            ime.max(safe.bottom)
        } else {
            safe.bottom
        };
        if self.previous_bottom != bottom {
            if self.list.offset().y + self.list.max_offset().y < px(24.) {
                self.list.scroll_to_bottom();
            }
            self.previous_bottom = bottom;
        }
        let can_dismiss = focused || self.panel.is_some() || self.selected.is_some();
        col()
            .relative()
            .track_focus(&self.root)
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(INK))
            .text_size(px(15.))
            .line_height(px(21.))
            .pl(safe.left)
            .pr(safe.right)
            .pt(safe.top)
            .pb(bottom + px(5.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape"
                    && (this.focus.is_focused(w) || this.panel.is_some() || this.selected.is_some())
                {
                    this.dismiss(w, cx);
                    cx.stop_propagation();
                }
            }))
            .when(can_dismiss, |d| {
                d.on_back_gesture(cx.listener(|this, e: &BackGestureEvent, w, cx| {
                    if e.phase == BackGesturePhase::Committed {
                        this.dismiss(w, cx);
                    }
                }))
            })
            .child(self.header(cx))
            .child(self.transcript(cx))
            .child(self.composer(window, cx))
            .when_some(self.panel, |el, panel| {
                el.child(self.options(window, panel, cx))
            })
    }
}
