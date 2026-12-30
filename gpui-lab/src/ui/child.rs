//! A saved child uses the same virtual transcript, but never owns a connection,
//! a session address or a composer. The root remains mounted behind the reader.
use super::*;
use crate::remote::{Failure, Reply};
use std::collections::VecDeque;
use wire::{ChildLink, ChildPage, HistoryCursor, HistoryPage, Message};

// While an open child streams, the new text or final indicator is usually
// on the last row. A fixed-width progress update can keep its byte length.
// Reject only a known difference; equality still checks every full row.
fn same_document_rows(current: &VecDeque<Message>, incoming: &[Message]) -> bool {
    if incoming.len() >= 8
        && current.len() == incoming.len()
        && let Some((old, new)) = current.back().zip(incoming.last())
    {
        let len = old.text.len();
        if len != new.text.len() || old.streaming != new.streaming {
            return false;
        }
        const SUFFIX: usize = 16;
        if incoming.len() >= 32 && len >= 64
            && old.text.as_bytes()[len - SUFFIX..] != new.text.as_bytes()[len - SUFFIX..]
        {
            return false;
        }
        if incoming.len() >= 32 && len <= 1024 {
            // A bounded last row can change metadata or an interior byte
            // without changing its size or suffix. Check it before scanning
            // the equal middle, but still reject a replaced first row early.
            return same_document_middle(current, incoming, old, new);
        }
    }
    current.iter().eq(incoming.iter())
}

#[inline(never)]
fn same_document_middle(
    current: &VecDeque<Message>, incoming: &[Message], old: &Message, new: &Message,
) -> bool {
    let mut current = current.iter();
    let mut incoming = incoming.iter();
    if current.next() != incoming.next() || old != new {
        return false;
    }
    current.next_back();
    incoming.next_back();
    current.eq(incoming)
}

// The background task also owns the transport handle. Retiring the view
// must cancel before dropping its copy, not wait for the task's deadline.
struct ChildRead(Arc<proteus_phone::Stream>);
impl Drop for ChildRead {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

pub(super) struct Document {
    parent: WeakEntity<Chat>,
    transport: Option<Arc<Link>>,
    root: String,
    handle: ChildLink,
    read: Option<ChildRead>,
    closing: bool,
    active: bool,
    depth: usize,
    poll: Option<Task<()>>,
    retry: bool,
}

impl Chat {
    pub(super) fn show_child(&mut self, handle: ChildLink, w: &mut Window, cx: &mut Context<Self>) {
        if self.child.is_some() || !(self.ready || self.demo) || self.panel.is_some() {
            return;
        }
        let (transport, root, depth) = match self.document.as_ref() {
            None => (self.link.clone(), self.thread.tail.chat.clone(), 1),
            Some(d) => (d.transport.clone(), d.root.clone(), d.depth + 1),
        };
        if depth > 16 || (transport.is_none() && !self.demo) {
            return;
        }
        self.dismiss(w, cx);
        if let Some(doc) = &mut self.document {
            doc.poll = None;
        }
        self.glide = None;
        let parent = cx.weak_entity();
        self.child = Some(cx.new(|cx| {
            let mut view = Self::view(self.os.clone(), self.look.clone(), w, cx);
            view.demo = self.demo;
            view.document = Some(Document {
                parent,
                transport,
                root,
                handle,
                read: None,
                closing: false,
                active: false,
                depth,
                poll: None,
                retry: false,
            });
            view.read_document(None, w, cx);
            view
        }));
        cx.notify();
    }

    pub(super) fn close_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let doc = self.document.as_mut().unwrap();
        if doc.closing {
            return;
        }
        doc.closing = true;
        doc.read = None;
        doc.poll = None;
        let id = cx.entity_id();
        let parent = doc.parent.clone();
        w.defer(cx, move |w, cx| {
            let _ = parent.update(cx, |chat, cx| {
                if chat
                    .child
                    .as_ref()
                    .is_some_and(|child| child.entity_id() == id)
                {
                    chat.child = None;
                    chat.root.focus(w, cx);
                    if let Some(watch) = &chat.watch {
                        let _ = watch.1.wake();
                    }
                    chat.poll_document(w, cx);
                    cx.notify();
                }
            });
        });
    }

    fn can_poll_document(&self, window_active: bool) -> bool {
        window_active
            && self.document.as_ref().is_some_and(|doc| doc.active)
            && !self.loading
            && self.child.is_none()
            && self.selected.is_none()
            && !self.show_jump
            && !self.disclosures.active()
            && self.thread.retained_history_rows() == 0
    }

    pub(super) fn poll_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // Keep the explicit wake on foreground activation or closing a
        // nested reader, including a retry after a transient failure.
        self.reconcile_document_poll(w, cx, true);
    }

    pub(super) fn reconcile_document_poll(
        &mut self, w: &mut Window, cx: &mut Context<Self>, allow_retry: bool,
    ) {
        let eligible = self.can_poll_document(w.is_window_active());
        let Some(doc) = self.document.as_mut() else {
            return;
        };
        if !eligible {
            doc.poll = None;
            return;
        }
        // A visible tail owns one deadline, not a fresh timer per frame.
        // Reading old pages or selecting text needs no periodic wake at all.
        // A repaint alone must not silently retry a failed read.
        if doc.poll.is_none() && (allow_retry || !doc.retry) {
            doc.poll = Some(cx.spawn_in(w, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update_in(cx, |chat, w, cx| chat.document_poll_due(w, cx));
            }));
        }
    }

    fn document_poll_due(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document.as_mut() else {
            return;
        };
        doc.poll = None;
        // A scroll or selection can arrive after the timer was armed but
        // before its callback, even if a repaint hasn't reconciled it yet.
        if self.can_poll_document(w.is_window_active()) {
            self.read_document(None, w, cx);
        }
    }

    pub(super) fn read_document(
        &mut self,
        earlier: Option<HistoryCursor>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.document.as_mut() else {
            return;
        };
        if self.loading
            || doc.closing
            || self.child.is_some()
            || (earlier.is_some() && earlier != self.thread.previous())
        {
            return;
        }
        doc.poll = None;
        if self.demo && doc.handle.id.is_nil() {
            self.apply_document(
                None,
                serde_json::from_str(include_str!("../preview-child.json"))
                    .expect("sample document"),
                w,
                cx,
            );
            return;
        }
        let Some(link) = doc.transport.clone() else {
            return;
        };
        let retry = std::mem::take(&mut doc.retry);
        let root = doc.root.clone();
        let (watch, child) = (doc.handle.watch, doc.handle.id);
        let stream = link.request_stream();
        doc.read = stream.as_ref().ok().map(|stream| ChildRead(stream.clone()));
        self.loading = true;
        let repaint = self.notice.take().is_some() || retry || !self.ready || earlier.is_some();
        let revision = self.scroll_revision.get();
        if let Some(cursor) = earlier {
            self.pager.begin(cursor);
        }
        if repaint {
            cx.notify();
        }
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let stream = stream?;
                    link.read_child(&stream, &root, watch, child, earlier.map(|at| at.before))
                })
                .await;
            let _ = this.update_in(cx, |chat, w, cx| {
                let doc = chat.document.as_mut().unwrap();
                if doc.closing {
                    return;
                }
                doc.read = None;
                chat.loading = false;
                if let Some(cursor) = earlier
                    && !chat.pager.finish(cursor, chat.thread.previous())
                {
                    chat.poll_document(w, cx);
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Reply::Child { page, .. }) => {
                        // A no-change poll should not notify or remeasure the list.
                        if earlier.is_none()
                            && chat.ready
                            && !chat.pager.stale
                            && chat
                                .document
                                .as_ref()
                                .is_some_and(|d| d.active == page.active)
                            && chat.thread.previous().map(|c| c.before) == page.older
                            && chat.thread.tail.truncated == page.clipped
                            && chat.thread.retained_history_rows() == 0
                            && same_document_rows(&chat.thread.rows, &page.messages)
                        {
                            chat.poll_document(w, cx);
                            return;
                        }
                        // A new reading gesture takes priority over an in-flight poll.
                        if earlier.is_some()
                            || !chat.ready
                            || revision == chat.scroll_revision.get()
                        {
                            chat.apply_document(earlier, page, w, cx);
                        } else {
                            chat.poll_document(w, cx);
                        }
                    }
                    Err(e) => {
                        if let Some(at) = earlier {
                            chat.pager.failed = Some(at);
                            chat.pager.stale = e == Failure::Stale;
                        } else if let Some(doc) = chat.document.as_mut() {
                            // Paging has its own retry on the earlier row. A failed
                            // initial read/poll must remain retryable after dismissal.
                            doc.retry = true;
                        }
                        chat.notice = Some(e.label());
                    }
                    _ => unreachable!("checked child response"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_document(
        &mut self,
        earlier: Option<HistoryCursor>,
        page: ChildPage,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.document.as_mut().unwrap();
        doc.active = page.active;
        // Local cursor identity for the shared Pager; only `before` ever goes
        // to the child endpoint. The Desktop holds the real revision.
        let older = page.older.map(|before| HistoryCursor {
            watch: doc.handle.watch,
            epoch: doc.handle.id,
            before,
            text_end: None,
        });
        if let Some(cursor) = earlier {
            let added = page.messages.len();
            let anchor = self.anchor_after_prepend(added);
            if self.thread.prepend(
                cursor,
                HistoryPage {
                    messages: page.messages,
                    older,
                    clipped: page.clipped,
                },
            ) {
                if added == 0 {
                    self.refresh_empty_history_page(true);
                } else {
                    self.refresh_prepended_rows(anchor, added);
                }
            } else {
                self.pager.failed = Some(cursor);
                self.pager.stale = true;
            }
        } else {
            let state = wire::State {
                chat: doc.handle.id.to_string(),
                title: doc.handle.title.clone(),
                messages: page.messages,
                older,
                truncated: page.clipped,
                ..Default::default()
            };
            let reset = !self.ready || self.thread.retained_history_rows() > 0 || self.pager.stale;
            if reset {
                self.return_to_live();
                self.pager = Pager::default();
            }
            self.replace(state, reset, w, cx);
            self.ready = true;
        }
        self.poll_document(w, cx);
    }

    pub(super) fn document_body(
        &self,
        jump: Option<Frame<()>>,
        bottom: Pixels,
        cx: &Context<Self>,
    ) -> Div {
        let doc = self.document.as_ref().unwrap();
        let header = if self.selected.is_some() {
            self.header(None, cx)
        } else {
            row()
                .h(px(44.))
                .px_1()
                .flex_none()
                .gap_2()
                .child(
                    button("back-child", "Назад")
                        .child(icon("chevron-left", 19., INK))
                        .on_click(cx.listener(|chat, _, w, cx| chat.close_document(w, cx))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(doc.handle.title.clone()),
                )
                .when(doc.active, |d| {
                    d.child(div().size(px(6.)).rounded_full().bg(rgb(GREEN)))
                })
                .when(doc.retry, |d| d.child(
                    button("reload-child", "Повторить загрузку")
                        .child(icon("rotate-cw", 17., DIM))
                        .on_click(cx.listener(|chat, _, w, cx| chat.read_document(None, w, cx))),
                ))
                .into_any_element()
        };
        col().size_full().child(header).child(
            col()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .bg(rgb(BG))
                .rounded_t(self.corners())
                .pb(bottom + px(8.))
                .when_some(self.notice, |d, msg| d.child(self.banner(msg, false, cx)))
                .when(self.items.is_empty() && self.notice.is_none(), |d| {
                    d.child(small().p_4().child(if self.ready {
                        "Нет сообщений"
                    } else {
                        "Загрузка…"
                    }))
                })
                .child(self.transcript(jump, cx)),
        )
    }
}

#[cfg(test)]
mod document_row_tests {
    use super::*;
    use crate::wire::Role;

    fn sample(index: usize) -> Message {
        Message {
            id: index.to_string(), role: Role::Assistant, text: "x 🦀".into(), streaming: true,
            outside_context: false, prefix: None, child: None, timestamp_ms: None,
            tool_name: None, tool_status: None, tool_span: None, tool_layout: None, turn: None,
        }
    }

    #[test]
    fn child_poll_uses_full_equality_for_stable_tail_shape() {
        for len in [0, 1, 7, 8, 9, 100] {
            let rows: Vec<_> = (0..len).map(sample).collect();
            let mut current = VecDeque::from(rows.clone());
            if len > 2 {
                for _ in 0..len / 2 {
                    let row = current.pop_front().unwrap();
                    current.push_back(row);
                }
                assert!(!current.as_slices().1.is_empty());
            }
            let page: Vec<_> = current.iter().cloned().collect();
            assert!(same_document_rows(&current, &page));
            if len == 0 { continue; }
            for at in [0, len / 2, len - 1] {
                let changed = [
                    |m: &mut Message| m.text.push('!'),
                    |m: &mut Message| m.text.replace_range(0..1, "z"),
                    |m: &mut Message| m.streaming = false,
                    |m: &mut Message| m.outside_context = true,
                    |m: &mut Message| m.timestamp_ms = Some(17),
                    |m: &mut Message| m.id.push('x'),
                ];
                for f in changed {
                    let mut incoming = page.clone();
                    f(&mut incoming[at]);
                    assert!(!same_document_rows(&current, &incoming));
                }
            }
            assert!(!same_document_rows(&current, &page[1..]));
        }
    }

    #[test]
    fn long_document_tail_probe_never_replaces_exact_equality() {
        for len in [31, 32, 33, 100] {
            let mut page: Vec<_> = (0..len).map(sample).collect();
            page[len - 1].text = "d".repeat(57) + &"🦀".repeat(4) + "!";
            let now = VecDeque::from(page.clone());
            assert!(same_document_rows(&now, &page));

            let tail = page.last_mut().unwrap();
            let last = tail.text.len() - 1;
            tail.text.replace_range(last.., "?");
            assert!(!same_document_rows(&now, &page));

            let tail = page.last_mut().unwrap();
            tail.text.replace_range(last.., "!");
            tail.text.replace_range(0..1, "e");
            assert!(!same_document_rows(&now, &page));
            page.last_mut().unwrap().text.replace_range(0..1, "d");
            page[len / 2].timestamp_ms = Some(19);
            assert!(!same_document_rows(&now, &page));
        }
    }
    #[test]
    fn bounded_tail_witness_preserves_the_complete_paged_document_comparison() {
        for n in [7, 31, 32, 33, 100] {
            for width in [0, 63, 64, 1023, 1024, 1025, 4096] {
                let mut now: VecDeque<_> = (0..n).map(sample).collect();
                now.back_mut().unwrap().text = "p".repeat(width);
                for _ in 0..n / 2 {
                    let row = now.pop_front().unwrap();
                    now.push_back(row);
                }
                now.back_mut().unwrap().text = "p".repeat(width);
                let incoming: Vec<_> = now.iter().cloned().collect();
                assert!(same_document_rows(&now, &incoming));

                for at in [0, 1, n / 2, n - 2, n - 1] {
                    for change in [
                        |m: &mut Message| m.outside_context = true,
                        |m: &mut Message| m.timestamp_ms = Some(37),
                        |m: &mut Message| m.tool_status = Some("done".into()),
                        |m: &mut Message| m.streaming = false,
                        |m: &mut Message| m.text.insert_str(0, "ℤ"),
                        |m: &mut Message| {
                            if m.text.starts_with('p') { m.text.replace_range(..1, "q"); }
                        },
                    ] {
                        let mut page = incoming.clone();
                        change(&mut page[at]);
                        assert_eq!(same_document_rows(&now, &page), now.iter().eq(page.iter()));
                    }
                }
                assert!(!same_document_rows(&now, &incoming[..n-1]));
            }
        }
    }

}
