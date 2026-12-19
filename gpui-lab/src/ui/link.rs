//! One connection per device, one cancellable watch per selected chat. Ignore
//! replies from a previous visit even if the user reopens the same chat.
use super::*;
use crate::platform::Pick;
use crate::remote::{Action, Failure, Frames, Identity, Link, Query, Reply, Ticket};
use std::sync::Arc;
use zeroize::Zeroizing;

pub(super) struct Watch(pub Arc<proteus_phone::Stream>);
impl Drop for Watch {
    fn drop(&mut self) {
        self.0.cancel()
    }
}
impl Drop for Chat {
    fn drop(&mut self) {
        if let Some(link) = &self.link {
            link.cancel()
        }
    }
}

impl Chat {
    pub(super) fn pick(&mut self, kind: i32, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking || self.pending || self.connecting {
            return;
        }
        self.dismiss(w, cx);
        let Ok(rx) = self.os.pick(kind) else {
            self.notice = Some("Не удалось открыть приложение Android");
            return;
        };
        self.picking = true;
        let visit = self.visit;
        cx.spawn_in(w, async move |this, cx| {
            let item = rx.recv().await;
            let _ = this.update_in(cx, |chat, w, cx| {
                chat.picking = false;
                if visit != chat.visit {
                    return;
                }
                match item {
                    Ok(Pick::Code(s)) => chat.pair(s, w, cx),
                    Ok(Pick::File(file))
                        if !file.bytes.is_empty()
                            && !file.name.is_empty()
                            && file.name.len() <= 200
                            && !file
                                .name
                                .chars()
                                .any(|c| c.is_control() || matches!(c, '/' | '\\')) =>
                    {
                        chat.attachment = Some(Arc::new(file))
                    }
                    Ok(Pick::Error(Failure::TooLarge)) => {
                        chat.notice = Some("Выберите файл меньше 5 МБ")
                    }
                    Ok(Pick::Cancel) => {}
                    _ => {
                        chat.notice = Some(if kind == 51 {
                            "Не удалось прочитать файл"
                        } else {
                            "Не удалось прочитать QR-код. Можно вставить ссылку."
                        })
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn pair(&mut self, s: Zeroizing<String>, w: &mut Window, cx: &mut Context<Self>) {
        match Ticket::parse(&s) {
            Ok(ticket) => self.connect(Some(ticket), w, cx),
            Err(e) => {
                self.notice = Some(e.label());
                cx.notify();
            }
        }
    }
    pub(super) fn connect(
        &mut self,
        ticket: Option<Ticket>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connecting || self.link.is_some() || self.demo {
            return;
        }
        self.connecting = true;
        self.notice = None;
        let os = self.os.clone();
        let generation = self.visit;
        let restoring = ticket.is_none();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let (identity, code) = match ticket {
                        Some(t) => (t.identity, Some(t.code)),
                        None => {
                            let bytes = os.identity(None)?;
                            if bytes.is_empty() {
                                return Ok(None);
                            }
                            (Identity::decode(&bytes)?, None)
                        }
                    };
                    let link = Arc::new(Link::connect(
                        &identity,
                        code.as_ref().map(|s| s.as_str()),
                        0,
                    )?);
                    if code.is_some() && os.identity(Some(&identity.encode())).is_err() {
                        let _ = link.query("", &Query::Do(Action::Forget));
                        return Err(Failure::Storage);
                    }
                    let list = link.query("", &Query::List);
                    Ok(Some((link, list)))
                })
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if chat.visit != generation {
                    return;
                }
                chat.connecting = false;
                match result {
                    Ok(Some((link, list))) => {
                        chat.paired = true;
                        let (chats, folders) = match list {
                            Ok(Reply::Chats { chats, folders }) => (chats, folders),
                            Ok(_) => unreachable!("checked list response"),
                            Err(e) => {
                                chat.lost(e, w, cx);
                                return;
                            }
                        };
                        chat.link = Some(link);
                        chat.sessions = chats;
                        chat.folders_supported = folders;
                        chat.retry = 0;
                        // Only restore an existing visit on reconnect. A different
                        // session must never inherit an unconfirmed draft.
                        if let Some(id) = chat
                            .active
                            .clone()
                            .filter(|id| chat.sessions.iter().any(|s| s.id == *id))
                        {
                            chat.select(id, w, cx);
                        } else {
                            chat.open(Panel::Sessions, w, cx);
                        }
                    }
                    Ok(None) => chat.paired = false,
                    Err(e) => {
                        // A failed cold reconnect must not look like a fresh
                        // installation. Keep the saved peer and offer retry.
                        if restoring || matches!(e, Failure::Storage) {
                            chat.paired = true;
                        }
                        chat.notice = Some(e.label());
                        if matches!(e, Failure::Link) && chat.paired {
                            chat.schedule_retry(w, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn schedule_retry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let visit = self.visit;
        self.retry = (self.retry + 1).min(5);
        let seconds = 1u64 << self.retry;
        self.reconnecting = Some(cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(seconds))
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if chat.visit == visit && chat.paired && w.is_window_active() && chat.link.is_none()
                {
                    chat.connect(None, w, cx);
                }
            });
        }));
    }
    pub(super) fn forget_local(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending || self.connecting {
            return;
        }
        self.stop_link();
        self.sessions.clear();
        self.active = None;
        self.thread = Thread::default();
        self.thinking = None;
        self.request_draft = Draft::default();
        self.question = 0;
        self.items.clear();
        self.list.reset(0);
        self.saved.clear();
        self.editor = Draft::default();
        self.attachment = None;
        self.unconfirmed = false;
        self.demo = false;
        self.paired = false;
        self.retry = 0;
        self.connecting = true;
        self.notice = None;
        self.dismiss(w, cx);
        let os = self.os.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { os.identity(Some(&[])) })
                .await;
            let _ = this.update(cx, |chat, cx| {
                chat.connecting = false;
                if res.is_err() {
                    chat.paired = true;
                    chat.notice = Some(Failure::Storage.label());
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn stop_link(&mut self) {
        self.watch = None;
        self.visit += 1;
        if let Some(link) = self.link.take() {
            link.cancel();
        }
        if self.pending_send {
            self.unconfirmed = true;
        }
        self.pending = false;
        self.pending_send = false;
        self.ready = false;
        self.thinking = None;
        self.loading = false;
        self.pager = Pager::default();
        self.thread.deferred = None;
        self.watching = None;
        self.picking = false;
        self.reconnecting = None;
    }
    fn lost(&mut self, error: Failure, w: &mut Window, cx: &mut Context<Self>) {
        self.stop_link();
        self.notice = Some(error.label());
        self.dismiss(w, cx);
        if error == Failure::Link {
            self.schedule_retry(w, cx);
        }
    }
    pub(super) fn select(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        if self.pending || self.picking {
            return;
        }
        if self.active.as_ref() == Some(&id) && self.ready {
            self.dismiss(w, cx);
            return;
        }
        if let Some(old) = self.active.take()
            && (!self.editor.text.is_empty() || self.attachment.is_some())
        {
            self.saved.insert(
                old,
                (
                    std::mem::take(&mut self.editor),
                    self.attachment.take(),
                    self.unconfirmed,
                ),
            );
        }
        (self.editor, self.attachment, self.unconfirmed) =
            self.saved.remove(&id).unwrap_or_default();
        self.dismiss(w, cx);
        self.notice = None;
        self.active = Some(id.clone());
        self.ready = false;
        self.visit += 1;
        self.thread = Thread::default();
        self.thinking = None;
        self.request_draft = Draft::default();
        self.question = 0;
        self.items.clear();
        self.list.reset(0);
        self.list.set_follow_mode(FollowMode::Tail);
        self.watch = None;
        self.loading = false;
        self.pager = Pager::default();
        self.copied = None;
        let visit = self.visit;
        let (tx, rx) = async_channel::bounded(2);
        // Blocking Iroh calls are cancellable and never occupy the GPUI executor
        // for the lifetime of a watch. A bounded mailbox limits slow renders.
        std::thread::spawn(move || {
            let run = || -> std::result::Result<(), Failure> {
                let stream = link.watch(&id)?;
                tx.send_blocking(Ok(WatchEvent::Started(Watch(stream.clone()))))
                    .map_err(|_| Failure::Link)?;
                let mut frames = Frames::default();
                loop {
                    let chunk = stream.read().map_err(|_| Failure::Link)?;
                    frames.feed(&chunk, &id, |s| {
                        tx.send_blocking(Ok(WatchEvent::State(s)))
                            .map_err(|_| Failure::Link)
                    })?;
                }
            };
            if let Err(e) = run() {
                let _ = tx.send_blocking(Err(e));
            }
        });
        self.watching = Some(cx.spawn_in(w, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if !this
                    .update_in(cx, |chat, w, cx| {
                        if visit != chat.visit {
                            return false;
                        }
                        match event {
                            Ok(WatchEvent::Started(watch)) => chat.watch = Some(watch),
                            Ok(WatchEvent::State(state)) => {
                                let reset = !chat.ready;
                                if state.requests.first().map(crate::session::prompt_id)
                                    != chat.thread.request_id()
                                {
                                    if chat.panel == Some(Panel::Request) {
                                        chat.dismiss(w, cx)
                                    }
                                    chat.request_draft = Draft::default();
                                    chat.question = 0;
                                }
                                if let Some(summary) =
                                    chat.sessions.iter_mut().find(|s| s.id == state.chat)
                                {
                                    summary.title.clone_from(&state.title);
                                    summary.running = state.run_id.is_some();
                                    summary.pending = state.requests.len();
                                }
                                chat.replace(state, reset, cx);
                                chat.ready = true;
                                chat.retry = 0;
                                chat.apply_deferred(w, cx);
                            }
                            Err(e) => {
                                chat.lost(e, w, cx);
                                return false;
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
        self.query(Query::Options, w, cx);
    }
    pub(super) fn apply_deferred(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ready
            && self.thread.idle()
            && !self.pending
            && !self.loading
            && let Some((id, value)) = self.thread.deferred.take()
        {
            self.query(Query::Do(Action::Set(id, value)), w, cx);
        }
    }
    pub(super) fn load_earlier(
        &mut self,
        cursor: wire::HistoryCursor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.ready || self.thread.previous() != Some(cursor) || self.pager.loading.is_some() {
            return;
        }
        if self.pager.failed == Some(cursor) && self.pager.stale {
            // Replaying the same stale cursor can never work. Renew just this
            // watch on an explicit tap, preserving the editor and its upload.
            if !self.pending
                && !self.picking
                && let Some(id) = self.active.clone()
            {
                self.ready = false;
                self.select(id, w, cx);
            }
        } else {
            self.query(Query::History(cursor), w, cx);
        }
    }
    pub(super) fn query(&mut self, q: Query, w: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        let write = matches!(q, Query::Do(_));
        // A speculative page owns a single independent read slot. It must
        // never swallow a tap on the model picker or clear a send error.
        let history = if let Query::History(cursor) = &q {
            Some(*cursor)
        } else {
            None
        };
        if let Some(cursor) = history {
            if self.pager.loading.is_some() || !self.ready || self.thread.previous() != Some(cursor)
            {
                return;
            }
            self.pager.begin(cursor);
        } else if write {
            if self.pending
                || (!self.ready && !matches!(q, Query::Do(Action::New(_) | Action::Forget)))
            {
                return;
            }
            self.pending = true;
            self.pending_send = matches!(q, Query::Do(Action::Send(..)));
        } else {
            if self.loading || self.pending {
                return;
            }
            self.loading = true;
        }
        let id = self.active.clone().unwrap_or_default();
        let visit = self.visit;
        if history.is_none() {
            self.notice = None;
        }
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let (q, result) = cx
                .background_executor()
                .spawn(async move {
                    let r = link.query(&id, &q);
                    (q, r)
                })
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                if visit != chat.visit {
                    return;
                }
                if let Some(cursor) = history {
                    if !chat.pager.finish(cursor, chat.thread.previous()) {
                        cx.notify();
                        return;
                    }
                } else if write {
                    chat.pending = false;
                    chat.pending_send = false;
                } else {
                    chat.loading = false;
                }
                match result {
                    Ok(Reply::Chats { chats, folders }) => {
                        chat.sessions = chats;
                        chat.folders_supported = folders;
                    }
                    Ok(Reply::Folders(page)) => chat.folders = Some(page),
                    Ok(Reply::Options { settings, .. }) => chat.thread.options(settings),
                    Ok(Reply::History { cursor, page, .. }) => {
                        let anchor = chat.anchor();
                        if chat.thread.prepend(cursor, page) {
                            chat.refresh_rows(anchor, true);
                        } else {
                            chat.pager.failed = Some(cursor);
                            chat.pager.stale = true;
                        }
                    }
                    Ok(Reply::ToolDetail {
                        row, watch, detail, ..
                    }) => {
                        if chat.thread.rows.iter().any(|m| {
                            m.id == row
                                && m.tool_layout.as_ref().and_then(|l| l.watch) == Some(watch)
                        }) {
                            // A remote tool can grow again after its reveal has settled.
                            if chat.thread.open.contains(&row) {
                                chat.list.pause_following_tail();
                            }
                            chat.thread.detail = Some((row, detail));
                            chat.refresh_rows(chat.anchor(), false);
                        }
                    }
                    Ok(Reply::Created { chat: id }) => {
                        chat.select(id, w, cx);
                    }
                    Ok(Reply::Ok) => match q {
                        Query::Do(Action::Forget) => chat.forget_local(w, cx),
                        Query::Do(Action::Send(text, _)) => {
                            if chat.editor.text == text {
                                chat.editor = Draft::default();
                                w.notify_text_input_changed(&chat.focus);
                            }
                            chat.attachment = None;
                            chat.unconfirmed = false;
                            chat.jump_latest();
                        }
                        _ => {}
                    },
                    Err(e) => {
                        let sending = matches!(q, Query::Do(Action::Send(..)));
                        if sending && matches!(e, Failure::Link | Failure::Protocol) {
                            chat.unconfirmed = true;
                        }
                        if matches!(e, Failure::Link | Failure::Denied) {
                            chat.lost(e, w, cx);
                            return;
                        }
                        if let Some(cursor) = history {
                            chat.pager.failed = Some(cursor);
                            chat.pager.stale = e == Failure::Stale;
                        } else {
                            chat.notice = Some(e.label());
                        }
                    }
                    _ => unreachable!(),
                }
                chat.apply_deferred(w, cx);
                cx.notify();
            });
        })
        .detach();
    }
}

enum WatchEvent {
    Started(Watch),
    State(crate::wire::State),
}
