//! One presenter per visible surface. Unlike action receipts, connection and
//! delivery state must survive a timer, a sheet opening and a copy action.
use super::*;
use crate::primitives::feedback::{RECONNECTING, notice_duration};
use surfaces::feedback::{status, toast};

#[derive(Default)]
pub(super) struct Receipts {
    serial: usize,
    text: Option<&'static str>,
    hide: Option<Task<()>>,
    layer: Layer<(usize, &'static str)>,
    frame: Option<Frame<(usize, &'static str)>>,
}

impl Receipts {
    pub(super) fn sample(&mut self, w: &Window, cx: &App) {
        self.frame = motion::frame(
            &mut self.layer,
            self.text.map(|text| (self.serial, text)),
            w,
            cx,
        );
    }

    pub(super) fn clear(&mut self) {
        self.text = None;
        self.hide = None;
    }

    pub(super) fn clear_if(&mut self, messages: &[&str]) {
        if self.text.is_some_and(|value| messages.contains(&value)) {
            self.clear();
        }
    }

    pub(super) fn reset(&mut self) {
        self.clear();
        self.layer = Layer::default();
        self.frame = None;
    }
}

impl Chat {
    pub(super) fn show_action(&mut self, text: &'static str, cx: &mut Context<Self>) {
        let receipts = &mut self.receipts;
        receipts.serial = receipts.serial.wrapping_add(1);
        let serial = receipts.serial;
        receipts.text = Some(text);
        receipts.hide = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(notice_duration(text)).await;
            let _ = this.update(cx, |chat, cx| {
                if chat.receipts.serial == serial {
                    chat.receipts.text = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn receipt(&self, cx: &Context<Self>) -> Option<Div> {
        let frame = self.receipts.frame?;
        let (serial, text) = frame.value;
        let note = toast(
            rgb(theme().popover).into(),
            rgb(theme().ink).into(),
            self.control_radius(),
        )
        .w_full()
        .line_height(px(18.))
        .occlude()
        .child(div().flex_1().min_w_0().whitespace_normal().child(text))
        .child(
            self.icon_target("copy-action", "Копировать", "copy", theme().dim)
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.receipts.serial == serial {
                        chat.copy(text.to_owned(), usize::MAX, false, cx);
                    }
                })),
        )
        .child(
            self.icon_target("close-action", "Закрыть", "x", theme().dim)
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.receipts.serial == serial {
                        chat.receipts.clear();
                        cx.notify();
                    }
                })),
        );
        Some(
            div()
                .flex_none()
                .min_w_0()
                .px_2()
                .py_1()
                .child(motion::popup(note, frame)),
        )
    }

    fn status_line(text: &'static str) -> Div {
        status(rgb(theme().dim).into())
            .line_height(px(18.))
            .child(div().flex_1().min_w_0().whitespace_normal().child(text))
    }

    pub(super) fn problem(&self, cx: &Context<Self>) -> Option<Div> {
        let text = self.notice?;
        Some(
            Self::status_line(text).child(
                self.icon_target("dismiss-status", "Закрыть", "x", theme().dim)
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if chat.notice == Some(text) {
                            chat.notice = None;
                            cx.notify();
                        }
                    })),
            ),
        )
    }

    pub(super) fn delivery_status(&self, cx: &Context<Self>) -> Div {
        let visit = self.visit;
        Self::status_line("Нет подтверждения. Сверьте переписку перед повтором.").child(
            self.icon_target("ack-delivery", "Проверено, закрыть", "x", theme().dim).size(px(44.))
                .on_click(cx.listener(move |chat, _, _, cx| {
                    if chat.visit == visit {
                        chat.unconfirmed = false;
                        cx.notify();
                    }
                })),
        )
    }

    pub(super) fn connection_status(&self, cx: &Context<Self>) -> Option<Div> {
        let Some(wait) = self.waiting_for_chat() else {
            return self.problem(cx);
        };
        let offline = wait == ChatWait::Offline;
        let retrying = self.retry > 0 && matches!(wait, ChatWait::Connecting | ChatWait::Offline);
        let caption = if retrying {
            RECONNECTING
        } else {
            self.notice.unwrap_or_else(|| wait.label())
        };
        Some(
            Self::status_line(caption)
                .when(
                    retrying || matches!(wait, ChatWait::Connecting | ChatWait::Opening),
                    |d| d.child(motion::spinner(14., theme().dim)),
                )
                .when(offline, |d| {
                    d.child(
                        self.action("retry-link", "Подключиться")
                            .on_click(cx.listener(|chat, _, w, cx| chat.connect(None, w, cx))),
                    )
                })
                .when(wait == ChatWait::Unavailable, |d| {
                    d.child(
                        self.action("choose-session", "Открыть сессии")
                            .on_click(cx.listener(|chat, _, w, cx| chat.show_sessions(w, cx))),
                    )
                }),
        )
    }
}
