//! A look-ahead window for the current watch, not a second transcript. Keep
//! deeper pages as exact bounded frames, with at most one prepared head.
//! Only a normal foreground History read can admit a page to the UI.
use super::*;
use std::{
    collections::VecDeque,
    sync::{
        Mutex, OnceLock,
        mpsc::{self, SyncSender},
    },
    time::Duration,
};

const GAP: Duration = Duration::from_millis(500);
// Even earned credit is speculative: keep a short runway, not another
// archive if the reader stops scrolling. Reserve one full frame per RPC.
const MAX_PAGES: usize = 8;
const INITIAL_CREDIT: usize = 2;
const CREDIT_PER_READ: usize = 2;
const MAX_BYTES: usize = 2 * MAX_FRAME;

// A text prefix temporarily takes precedence over the row cursor. The last
// fragment has no `older` of its own; resume the saved row cursor then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Step {
    cursor: HistoryCursor,
    rows: Option<HistoryCursor>,
}

impl Step {
    fn after(self, page: &HistoryPage) -> Option<Self> {
        self.follow(HistoryContinuation::from_page(page))
    }

    fn follow(self, page: HistoryContinuation) -> Option<Self> {
        let rows = if self.cursor.text_end.is_some() {
            self.rows
        } else {
            page.older
        };
        let cursor = page.prefix.or(rows)?;
        Some(Self { cursor, rows })
    }
}

// The worker decoded this page to discover its next cursor anyway. Keep
// that verified reply instead of its raw frame only if the exact owned
// allocations fit the original charge. At most the currently first page
// can use this variant; retiring a watch never drops a queue of row trees.
const MAX_DECODED_HEAD_FRAME: usize = 512 * 1024;

enum BufferedPage {
    Wire(Box<[u8]>),
    Decoded { reply: Box<Reply>, charged_bytes: usize },
}

impl BufferedPage {
    fn wire_len(&self) -> usize {
        match self {
            Self::Wire(bytes) => bytes.len(),
            Self::Decoded { charged_bytes, .. } => *charged_bytes,
        }
    }

    fn deliver(self, chat: &str, query: &Query) -> Result<Reply> {
        match self {
            Self::Wire(bytes) => query.decode(chat, &bytes),
            Self::Decoded { reply, .. } if query.accepts(chat, &reply) => Ok(*reply),
            Self::Decoded { .. } => Err(Failure::Protocol),
        }
    }
}

impl Message {
    // Both a prepared head and Thread's archive own these allocations.
    // Their inline storage is charged separately (Vec capacity vs. rows).
    pub(crate) fn heap_bytes(&self) -> usize {
        fn optional(value: &Option<String>) -> usize {
            value.as_ref().map_or(0, String::capacity)
        }
        let Message {
            id, text, child, tool_name, tool_status, tool_layout, tool_span: _, turn,
            role: _, streaming: _, outside_context: _, prefix: _, timestamp_ms: _,
        } = self;
        let layout = tool_layout.as_ref().map_or(0, |layout| {
            let ToolLayout { chain, parent, watch: _, calls: _, patch: _, lines: _ } = layout;
            optional(chain) + optional(parent)
        });
        let child = child.as_ref().map_or(0, |child| {
            let ChildLink { title, watch: _, id: _ } = child;
            title.capacity()
        });
        let turn = turn.as_ref().map_or(0, |turn| {
            let TurnInfo { model, input_tokens: _, cached_input_tokens: _, output_tokens: _, tps: _ } = turn;
            model.capacity()
        });
        id.capacity() + text.capacity() + optional(tool_name) + optional(tool_status) + layout + child + turn
    }
}

fn fits_decoded_page(chat: &String, page: &HistoryPage, charged_bytes: usize) -> bool {
    // The same decoder bounds the input bytes and row count before this
    // accounting; the Vec backing includes all inline optional metadata.
    let inline = std::mem::size_of::<Reply>() + chat.capacity()
        + page.messages.capacity() * std::mem::size_of::<Message>();
    charged_bytes.checked_sub(inline).is_some_and(|after_inline| {
        page.messages.iter().try_fold(after_inline, |remaining, row| {
            remaining.checked_sub(row.heap_bytes())
        }).is_some()
    })
}

fn buffer_page(step: Step, chat: &str, bytes: Vec<u8>, first: bool) -> Result<(BufferedPage, Option<Step>)> {
    let query = Query::History(step.cursor);
    // Large heads can never be retained in decoded form. Deeper row
    // pages also keep only their wire bytes. Both only need the validated
    // continuation, not a second complete decoded page.
    if step.cursor.text_end.is_none()
        && ((!first && bytes.len() >= 16 * 1024) || bytes.len() > MAX_DECODED_HEAD_FRAME)
    {
        let next = step.follow(prefetch_history_continuation(&query, chat, &bytes)?);
        return Ok((BufferedPage::Wire(bytes.into_boxed_slice()), next));
    }
    let reply = query.decode(chat, &bytes)?;
    let Reply::History { chat, page, .. } = &reply else {
        return Err(Failure::Protocol);
    };
    let next = step.after(page);
    let charged_bytes = bytes.len();
    if first && charged_bytes <= MAX_DECODED_HEAD_FRAME && fits_decoded_page(chat, page, charged_bytes) {
        Ok((BufferedPage::Decoded { reply: Box::new(reply), charged_bytes }, next))
    } else {
        Ok((BufferedPage::Wire(bytes.into_boxed_slice()), next))
    }
}

struct Window {
    chat: String,
    pages: VecDeque<(Step, BufferedPage)>,
    bytes: usize,
    // A watch can arrive long before anyone scrolls or even show up in the
    // viewport. Warm a short head; earn deeper speculation by actually
    // consuming older pages on this same watch.
    credit: usize,
    next: Option<Step>,
    failed: bool,
}

impl Window {
    fn head(&self) -> Option<Step> {
        self.pages.front().map(|(step, _)| *step).or(self.next)
    }

    fn wanted(&self) -> Option<Step> {
        // Reserve room for even a maximum-size response before starting it.
        if self.failed
            || self.credit == 0
            || self.pages.len() >= MAX_PAGES
            || self.bytes > MAX_BYTES - MAX_FRAME
        {
            return None;
        }
        self.next
    }

    fn push(&mut self, step: Step, bytes: BufferedPage, next: Option<Step>) {
        self.bytes += bytes.wire_len();
        self.credit -= 1;
        self.pages.push_back((step, bytes));
        self.next = next;
    }

    fn allow_after_read(&mut self) {
        self.credit = (self.credit + CREDIT_PER_READ).min(MAX_PAGES);
    }

    fn matching(&self, chat: &str, query: &Query) -> Option<Step> {
        let head = self.head()?;
        (self.chat == chat && matches!(query, Query::History(c) if *c == head.cursor))
            .then_some(head)
    }

    fn take(&mut self, chat: &str, query: &Query) -> Option<BufferedPage> {
        self.matching(chat, query)?;
        let (_, bytes) = self.pages.pop_front()?;
        self.bytes -= bytes.wire_len();
        // Either representation already passed normal decode of this exact query.
        self.allow_after_read();
        Some(bytes)
    }
}

#[derive(Default)]
struct Scheduler {
    window: Option<Window>,
    in_flight: Option<Arc<Stream>>,
    interactive: usize,
}

impl Scheduler {
    fn interrupt(&mut self) {
        if let Some(stream) = self.in_flight.take() {
            stream.cancel();
        }
    }

    fn select(&mut self, chat: &str, head: Option<Step>) -> (bool, Option<Window>) {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.chat == chat && w.head() == head)
        {
            return (false, None);
        }
        self.interrupt();
        let next = head.map(|_| Window {
            chat: chat.to_owned(),
            pages: VecDeque::new(),
            bytes: 0,
            credit: INITIAL_CREDIT,
            next: head,
            failed: false,
        });
        let wanted = next.is_some();
        (wanted, std::mem::replace(&mut self.window, next))
    }

    fn stop(&mut self) -> Option<Window> {
        // Preserve select("", None)'s same-window no-op edge.
        if self.window.as_ref().is_some_and(|w| w.chat.is_empty() && w.head().is_none()) {
            return None;
        }
        self.interrupt();
        self.window.take()
    }

    fn wanted(&self) -> Option<Step> {
        if self.interactive != 0 || self.in_flight.is_some() {
            return None;
        }
        self.window.as_ref()?.wanted()
    }
}

#[derive(Default)]
pub(super) struct ReadAhead {
    state: Mutex<Scheduler>,
    wake: OnceLock<Option<SyncSender<()>>>,
}

impl ReadAhead {
    fn wake(&self) {
        if let Some(Some(tx)) = self.wake.get() {
            let _ = tx.try_send(());
        }
    }

    pub(super) fn foreground(
        &self,
        chat: &str,
        query: &Query,
        fetch: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<Reply> {
        self.foreground_with(chat, query, fetch)
    }

    pub(super) fn foreground_with<B: std::ops::Deref<Target = [u8]>>(
        &self,
        chat: &str,
        query: &Query,
        fetch: impl FnOnce() -> Result<B>,
    ) -> Result<Reply> {
        let hit = {
            let mut state = self.state.lock().unwrap();
            let hit = state.window.as_mut().and_then(|w| w.take(chat, query));
            if hit.is_none() {
                state.interrupt();
            }
            state.interactive += 1;
            hit
        };
        // Never hold the lock across transport, parsing or user-sized copies.
        let was_buffered = hit.is_some();
        let result = match hit {
            Some(page) => page.deliver(chat, query),
            None => fetch().and_then(|bytes| query.decode(chat, &bytes)),
        };
        let mut state = self.state.lock().unwrap();
        state.interactive -= 1;
        if !was_buffered
            && let Some(window) = &mut state.window
            && let Some(step) = window.matching(chat, query)
        {
            // A scroll caught up to the worker. Continue behind that read;
            // don't download the same page again, or retry a failed read.
            if let Ok(Reply::History { page, .. }) = &result {
                window.next = step.after(page);
                window.failed = false;
                window.allow_after_read();
            } else {
                window.failed = true;
            }
        }
        if state.wanted().is_some() {
            self.wake();
        }
        result
    }
}

impl Link {
    #[cfg(test)]
    pub(super) fn prefetched_pages(&self) -> usize {
        self.ahead
            .state
            .lock()
            .unwrap()
            .window
            .as_ref()
            .map_or(0, |w| w.pages.len())
    }

    pub(crate) fn stop_prefetch(&self) {
        // Cancel and unpublish under the lock, but don't keep an interactive
        // request waiting for allocator teardown of the retired page queue.
        let retired = self.ahead.state.lock().unwrap().stop();
        drop(retired);
    }

    pub(crate) fn prefetch(
        self: &Arc<Self>,
        chat: &str,
        previous: Option<HistoryCursor>,
        older: Option<HistoryCursor>,
    ) {
        let head = previous.map(|cursor| Step {
            cursor,
            rows: older,
        });
        let (wanted, retired) = self.ahead.state.lock().unwrap().select(chat, head);
        // The old speculative queue can own several MiB of wire buffers.
        // Like stop_prefetch, retire it before allocator teardown so a
        // foreground request never waits for that teardown under the lock.
        drop(retired);
        if !wanted {
            return;
        }
        // One worker per link, including across rapid watch changes. No GPUI
        // executor slot, strong link reference while asleep or queued pages.
        self.ahead.wake.get_or_init(|| {
            let link = Arc::downgrade(self);
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("history".into())
                .spawn(move || {
                    while rx.recv().is_ok() {
                        loop {
                            match rx.recv_timeout(GAP) {
                                Ok(()) => continue,
                                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                                Err(mpsc::RecvTimeoutError::Timeout) => {}
                            }
                            let Some(link) = link.upgrade() else { return };
                            if !link.prefetch_one() {
                                break;
                            }
                        }
                    }
                })
                .ok()
                .map(|_| tx)
        });
        self.ahead.wake();
    }

    fn prefetch_one(&self) -> bool {
        let (chat, step, stream, first) = {
            let mut state = self.ahead.state.lock().unwrap();
            let Some(step) = state.wanted() else {
                return false;
            };
            let Ok(stream) = self.client.stream() else {
                return false;
            };
            let stream = Arc::new(stream);
            state.in_flight = Some(stream.clone());
            let window = state.window.as_ref().unwrap();
            (window.chat.clone(), step, stream, window.pages.is_empty())
        };
        let fetch = || -> Result<_> {
            let query = Query::History(step.cursor);
            let request = query.encode(&chat)?;
            let bytes = rpc(&stream, &request.header, request.payload)?;
            buffer_page(step, &chat, bytes, first)
        };
        let result = fetch();
        let mut state = self.ahead.state.lock().unwrap();
        // Only this worker can install a stream. Cancellation takes it even
        // when a complete reply is already being decoded.
        if state.in_flight.take().is_some() {
            let window = state.window.as_mut().unwrap();
            match result {
                Ok((bytes, next)) => window.push(step, bytes, next),
                Err(_) => window.failed = true,
            }
        }
        state.wanted().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_retires_the_old_queue_without_dropping_it_under_the_lock() {
        let ahead = ReadAhead::default();
        let old_head = rows(301);
        let new_head = rows(601);
        {
            let mut state = ahead.state.lock().unwrap();
            assert!(state.select("old", Some(old_head)).0);
            state.window.as_mut().unwrap().push(
                old_head, BufferedPage::Wire(vec![7; 256 * 1024].into_boxed_slice()), None,
            );
        }
        let (wanted, retired) = ahead.state.lock().unwrap().select("new", Some(new_head));
        assert!(wanted);
        let retired = retired.expect("old queue detached");
        assert_eq!(retired.bytes, 256 * 1024);
        assert_eq!(retired.head(), Some(old_head));
        {
            let mut state = ahead.state.lock().unwrap();
            assert_eq!(state.wanted(), Some(new_head));
            assert_eq!(state.window.as_ref().unwrap().bytes, 0);
            let (wanted, retired) = state.select("new", Some(new_head));
            assert!(!wanted && retired.is_none());
        }
        drop(retired);
    }

    #[test]
    fn stopping_detaches_the_same_pages_before_dropping_them() {
        let ahead = ReadAhead::default();
        let step = rows(101);
        let mut state = ahead.state.lock().unwrap();
        assert!(state.select("old", Some(step)).0);
        let window = state.window.as_mut().unwrap();
        window.push(step, BufferedPage::Wire(vec![7; 256 * 1024].into_boxed_slice()), None);
        state.interactive = 1;
        drop(state);

        let retired = ahead.state.lock().unwrap().stop();
        let retired = retired.unwrap();
        let state = ahead.state.try_lock().unwrap();
        assert!(state.window.is_none());
        assert!(state.wanted().is_none());
        assert_eq!(state.interactive, 1);
        drop(state);
        assert_eq!(retired.chat, "old");
        assert_eq!(retired.bytes, 256 * 1024);
        assert_eq!(retired.head(), Some(step));
        assert!(matches!(&retired.pages[0].1, BufferedPage::Wire(bytes) if bytes.iter().all(|&b| b == 7)));
    }

    #[test]
    fn inline_ack_holds_and_releases_the_same_foreground_permit() {
        let ahead = ReadAhead::default();
        let step = rows(101);
        assert!(ahead.state.lock().unwrap().select("a", Some(step)).0);
        let q = Query::Do(Action::Cancel("run".into()));
        for reply in [
            b"{\"type\":\"ok\"}\n".as_slice(),
            b"{\"type\":\"ok\"}".as_slice(),
        ] {
            let mut rest = reply;
            let got = ahead.foreground_with("a", &q, || {
                let state = ahead.state.lock().unwrap();
                assert_eq!(state.interactive, 1);
                assert!(state.wanted().is_none());
                drop(state);
                read_small_rpc_bytes(|out| {
                    let n = rest.len().min(out.len());
                    out[..n].copy_from_slice(&rest[..n]);
                    rest = &rest[n..];
                    Ok(n)
                })
            });
            assert_eq!(matches!(got, Ok(Reply::Ok)), reply.ends_with(b"\n"));
            let state = ahead.state.lock().unwrap();
            assert_eq!(state.interactive, 0);
            assert_eq!(state.wanted(), Some(step));
        }
    }

    #[test]
    fn cursor_only_speculation_leaves_the_full_history_payload_for_foreground() {
        let step = rows(808);
        let previous = rows(800);
        let text = "Earlier assistant output with a literal substring. 🦀 ".repeat(118);
        let messages: Vec<_> = (0..8).map(|i| json!({
            "id": format!("row-{i}"), "role": "assistant",
            "text": text, "streaming": false,
        })).collect();
        let mut bytes = serde_json::to_vec(&json!({
            "type":"history","chat":"a","cursor":step.cursor,
            "page":{"messages":messages,"older":previous.cursor,"clipped":false},
        })).unwrap();
        bytes.push(b'\n');
        let (page, next) = buffer_page(step, "a", bytes, false).unwrap();
        assert_eq!(next, Some(previous));
        assert!(matches!(&page, BufferedPage::Wire(_)));
        let Reply::History { page, .. } = page.deliver("a", &Query::History(step.cursor)).unwrap()
            else { panic!("expected history page"); };
        assert_eq!(page.messages.len(), 8);
        assert!(page.messages.iter().all(|row| row.text == text));
    }

    fn rows(before: usize) -> Step {
        let cursor = HistoryCursor {
            watch: Uuid::from_u128(1),
            epoch: Uuid::from_u128(2),
            before,
            text_end: None,
        };
        Step {
            cursor,
            rows: Some(cursor),
        }
    }

    fn frame(step: Step, next: Option<Step>) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(&json!({
            "type":"history", "chat":"a", "cursor":step.cursor,
            "page":{"messages":[], "older":next.map(|s| s.cursor), "clipped":false}
        }))
        .unwrap();
        bytes.push(b'\n');
        bytes
    }

    fn escapey_page(step: Step, next: Option<Step>, rows: usize, text: &str) -> Vec<u8> {
        let mut bytes = serde_json::to_vec(&json!({
            "type":"history", "chat":"a", "cursor":step.cursor,
            "page":{
                "messages":(0..rows).map(|n| json!({
                    "id": format!("row-{n}"), "role": "assistant", "text":text, "streaming":false
                })).collect::<Vec<_>>(),
                "older":next.map(|s| s.cursor), "clipped":false
            }
        })).unwrap();
        bytes.push(b'\n');
        bytes
    }

    #[test]
    fn prepared_head_is_bounded_and_preserves_exact_reply_and_cursor_binding() {
        let first = rows(201);
        let next = rows(101);
        let raw = escapey_page(first, Some(next), 8, &"a\n".repeat(2_048));
        let expected = Query::History(first.cursor).decode("a", &raw).unwrap();
        let (prepared, following) = buffer_page(first, "a", raw.clone(), true).unwrap();
        assert_eq!(following, Some(next));
        assert_eq!(prepared.wire_len(), raw.len());
        let BufferedPage::Decoded { reply, charged_bytes } = &prepared else { panic!("eligible first head"); };
        let Reply::History { chat, page, .. } = &**reply else { panic!("history"); };
        assert!(fits_decoded_page(chat, page, *charged_bytes));
        assert!(matches!(prepared.deliver("wrong", &Query::History(first.cursor)), Err(Failure::Protocol)));

        let (prepared, following) = buffer_page(first, "a", raw.clone(), true).unwrap();
        let ahead = ReadAhead::default();
        {
            let mut state = ahead.state.lock().unwrap();
            assert!(state.select("a", Some(first)).0);
            state.window.as_mut().unwrap().push(first, prepared, following);
        }
        let actual = ahead.foreground("a", &Query::History(first.cursor), || panic!("cached")).unwrap();
        let Reply::History { page: actual, .. } = actual else { panic!("history"); };
        let Reply::History { page: expected, .. } = expected else { panic!("history"); };
        assert_eq!(serde_json::to_vec(&actual).unwrap(), serde_json::to_vec(&expected).unwrap());
        assert_eq!(ahead.state.lock().unwrap().wanted(), Some(next));

        assert!(matches!(buffer_page(first, "a", raw, false).unwrap().0, BufferedPage::Wire(_)));
        let short = escapey_page(first, Some(next), 20, "plain short text");
        assert!(matches!(buffer_page(first, "a", short, true).unwrap().0, BufferedPage::Wire(_)));
        let large = escapey_page(first, Some(next), 8, &"a\n".repeat(26_214));
        assert!(large.len() > MAX_DECODED_HEAD_FRAME);
        assert!(matches!(buffer_page(first, "a", large, true).unwrap().0, BufferedPage::Wire(_)));
    }

    #[test]
    fn large_wire_only_rows_do_not_keep_decoded_text_during_prefetch() {
        let first = rows(201);
        let next = rows(101);
        let raw = escapey_page(first, Some(next), 32, &"a\nя".repeat(7_000));
        assert!(raw.len() > MAX_DECODED_HEAD_FRAME && raw.len() <= MAX_FRAME);
        let query = Query::History(first.cursor);
        let expected = query.decode("a", &raw).unwrap();
        let Reply::History { page: expected, .. } = expected else { panic!("history") };
        let Reply::History { page: projected, .. } = parse_wide_cursor_history(&raw).unwrap()
            else { panic!("projected history") };
        assert!(projected.messages.iter().all(|row| row.text.is_empty()));
        assert_eq!(HistoryContinuation::from_page(&expected), HistoryContinuation::from_page(&projected));

        for first_page in [true, false] {
            let (page, following) = buffer_page(first, "a", raw.clone(), first_page).unwrap();
            assert!(matches!(&page, BufferedPage::Wire(_)));
            assert_eq!(following, Some(next));
            let Reply::History { page: delivered, .. } = page.deliver("a", &query).unwrap()
                else { panic!("history") };
            assert_eq!(serde_json::to_vec(&expected).unwrap(), serde_json::to_vec(&delivered).unwrap());
        }

        let mut malformed: serde_json::Value = serde_json::from_slice(&raw).unwrap();
        malformed["page"]["messages"][3]["text"] = json!(123);
        let mut bad = serde_json::to_vec(&malformed).unwrap();
        bad.push(b'\n');
        for first_page in [true, false] {
            assert!(matches!(buffer_page(first, "a", bad.clone(), first_page), Err(Failure::Protocol)));
            assert!(matches!(buffer_page(first, "wrong", raw.clone(), first_page), Err(Failure::Protocol)));
        }
    }

    #[test]
    fn cursor_projection_keeps_exact_wire_size_boundaries() {
        let first = rows(201);
        let next = rows(101);
        let base = escapey_page(first, Some(next), 8, "plain text");
        for len in [
            16 * 1024 - 1, 16 * 1024,
            MAX_DIRECT_HISTORY_FRAME + 1, MAX_DIRECT_HISTORY_FRAME + 2,
            MAX_DECODED_HEAD_FRAME, MAX_DECODED_HEAD_FRAME + 1,
            MAX_FRAME, MAX_FRAME + 1,
        ] {
            let mut raw = base.clone();
            assert_eq!(raw.pop(), Some(b'\n'));
            raw.resize(len - 1, b' ');
            raw.push(b'\n');
            for first_page in [true, false] {
                let result = buffer_page(first, "a", raw.clone(), first_page);
                if len > MAX_FRAME {
                    assert!(matches!(result, Err(Failure::Protocol)));
                    continue;
                }
                let (page, following) = result.unwrap();
                assert_eq!(page.wire_len(), len);
                assert_eq!(following, Some(next));
                assert_eq!(matches!(&page, BufferedPage::Decoded{..}),
                    first_page && len <= MAX_DECODED_HEAD_FRAME);
                let Reply::History { page, .. } = page.deliver("a", &Query::History(first.cursor)).unwrap()
                    else { panic!("history") };
                assert!(page.messages.iter().all(|row| row.text == "plain text"));
            }
        }
    }

    #[test]
    fn large_text_fragment_prefetch_preserves_length_validation() {
        let mut step = rows(201);
        let text = "я\n".repeat(200_000);
        let left = 123;
        step.cursor.text_end = Some(text.len() + left);
        let continuation = HistoryCursor { text_end: Some(left), ..step.cursor };
        let mut raw = serde_json::to_vec(&json!({
            "type":"history","chat":"a","cursor":step.cursor,
            "page":{"messages":[{"id":"part","role":"assistant","text":text,"streaming":false,"prefix":continuation}],
                "clipped":true},
        })).unwrap();
        raw.push(b'\n');
        assert!(raw.len() > MAX_DECODED_HEAD_FRAME);
        for first_page in [true, false] {
            let (page, next) = buffer_page(step, "a", raw.clone(), first_page).unwrap();
            assert!(matches!(&page, BufferedPage::Wire(_)));
            assert_eq!(next, Some(Step { cursor: continuation, rows: step.rows }));
            let Reply::History { page, .. } = page.deliver("a", &Query::History(step.cursor)).unwrap()
                else { panic!("history") };
            assert_eq!(page.messages[0].text, text);
        }
    }

    #[test]
    fn prepared_text_fragment_keeps_its_exact_utf8_cursor_and_saved_rows() {
        let mut step = rows(201);
        let text = "я\n".repeat(2_048);
        let left = 123;
        step.cursor.text_end = Some(text.len() + left);
        let continuation = HistoryCursor { text_end: Some(left), ..step.cursor };
        let mut raw = serde_json::to_vec(&json!({
            "type":"history", "chat":"a", "cursor":step.cursor,
            "page":{"messages":[{"id":"part","role":"assistant","text":text,"streaming":false,"prefix":continuation}],
                "clipped":true},
        })).unwrap();
        raw.push(b'\n');
        let (prepared, next) = buffer_page(step, "a", raw, true).unwrap();
        assert!(matches!(&prepared, BufferedPage::Decoded { .. }));
        assert_eq!(next, Some(Step { cursor: continuation, rows: step.rows }));
        let Reply::History { page, .. } = prepared.deliver("a", &Query::History(step.cursor)).unwrap() else { panic!("history"); };
        assert_eq!(page.messages[0].text, text);
        assert_eq!(page.messages[0].prefix, Some(continuation));
    }

    #[test]
    fn invalid_reply_never_becomes_a_prepared_head() {
        let first = rows(201);
        let raw = escapey_page(first, None, 8, &"a\n".repeat(2_048));
        assert!(matches!(buffer_page(first, "b", raw.clone(), true), Err(Failure::Protocol)));
        assert!(matches!(buffer_page(rows(191), "a", raw, true), Err(Failure::Protocol)));
        let mut duplicate = serde_json::from_slice::<serde_json::Value>(&escapey_page(first, None, 8, "text")).unwrap();
        duplicate["page"]["messages"][1]["id"] = json!("row-0");
        let mut raw = serde_json::to_vec(&duplicate).unwrap();
        raw.push(b'\n');
        assert!(matches!(buffer_page(first, "a", raw, true), Err(Failure::Protocol)));
    }

    #[test]
    fn prefix_chain_resumes_the_outer_rows_then_stops() {
        let first = rows(105);
        let prefix = HistoryCursor {
            text_end: Some(2),
            ..rows(5).cursor
        };
        let page: HistoryPage = serde_json::from_value(json!({
            "messages":[{"id":"x", "role":"assistant", "text":"end", "prefix":prefix, "streaming":false}],
            "older":rows(4).cursor, "clipped":true
        })).unwrap();
        let part = first.after(&page).unwrap();
        assert_eq!(part.cursor, prefix);
        let last: HistoryPage = serde_json::from_value(json!({
            "messages":[{"id":"x", "role":"assistant", "text":"я", "streaming":false}],
            "clipped":false
        }))
        .unwrap();
        assert_eq!(part.after(&last), Some(rows(4)));
        assert_eq!(rows(4).after(&last), None);
    }

    #[test]
    fn only_the_active_head_is_consumed_and_repeated_snapshots_keep_it() {
        let ahead = ReadAhead::default();
        let first = rows(201);
        let next = rows(101);
        {
            let mut state = ahead.state.lock().unwrap();
            assert!(state.select("a", Some(first)).0);
            let w = state.window.as_mut().unwrap();
            w.push(
                first,
                BufferedPage::Wire(frame(first, Some(next)).into_boxed_slice()),
                Some(next),
            );
            assert!(!state.select("a", Some(first)).0);
        }
        let query = Query::History(first.cursor);
        assert!(matches!(
            ahead.foreground("b", &query, || Err(Failure::Busy)),
            Err(Failure::Busy)
        ));
        assert!(
            matches!(ahead.foreground("a", &query, || panic!("unexpected RPC")), Ok(Reply::History { page, .. }) if page.older == next.rows)
        );
        assert_eq!(ahead.state.lock().unwrap().wanted(), Some(next));
        // A foreground miss that completes the chain must not be fetched again.
        ahead
            .foreground("a", &Query::History(next.cursor), || Ok(frame(next, None)))
            .unwrap();
        assert_eq!(ahead.state.lock().unwrap().wanted(), None);
    }

    #[test]
    fn foreground_owns_priority_and_a_retired_reply_cannot_advance_a_new_visit() {
        let ahead = ReadAhead::default();
        let first = rows(301);
        let mut replacement = first;
        replacement.cursor.epoch = Uuid::from_u128(3);
        replacement.rows = Some(replacement.cursor);
        let _ = ahead.state.lock().unwrap().select("a", Some(first));
        ahead
            .foreground("a", &Query::History(first.cursor), || {
                let mut state = ahead.state.lock().unwrap();
                assert_eq!(state.wanted(), None);
                let _ = state.select("", None);
                assert!(state.window.is_none());
                let _ = state.select("a", Some(replacement));
                Ok(frame(first, None))
            })
            .unwrap();
        assert_eq!(ahead.state.lock().unwrap().wanted(), Some(replacement));
    }

    #[test]
    fn idle_watch_warms_two_pages_and_actual_reads_authorize_more() {
        let ahead = ReadAhead::default();
        let first = rows(401);
        let second = rows(301);
        let third = rows(201);
        {
            let mut state = ahead.state.lock().unwrap();
            assert!(state.select("a", Some(first)).0);
            let w = state.window.as_mut().unwrap();
            w.push(first, BufferedPage::Wire(frame(first, Some(second)).into_boxed_slice()), Some(second));
            assert_eq!(w.wanted(), Some(second));
            w.push(second, BufferedPage::Wire(frame(second, Some(third)).into_boxed_slice()), Some(third));
            assert_eq!(state.wanted(), None);
            assert!(!state.select("a", Some(first)).0);
        }
        // Non-history traffic and repeated watch snapshots earn nothing.
        assert!(matches!(
            ahead.foreground("a", &Query::Options, || Err(Failure::Busy)),
            Err(Failure::Busy)
        ));
        assert_eq!(ahead.state.lock().unwrap().wanted(), None);

        // A real hit unlocks the next prefetch without dropping the second
        // warm page. Its normal decoder still owns reply admission.
        ahead.foreground("a", &Query::History(first.cursor), || panic!("unexpected RPC")).unwrap();
        assert_eq!(ahead.state.lock().unwrap().wanted(), Some(third));

        // Consume the next warm page, then catch up before the worker. A
        // completed foreground miss continues from the supplied older cursor.
        ahead.foreground("a", &Query::History(second.cursor), || panic!("unexpected RPC")).unwrap();
        let last = rows(101);
        ahead.foreground("a", &Query::History(third.cursor), || Ok(frame(third, Some(last)))).unwrap();
        let mut state = ahead.state.lock().unwrap();
        assert_eq!(state.wanted(), Some(last));
        let w = state.window.as_mut().unwrap();
        assert_eq!(w.credit, 3 * CREDIT_PER_READ);
        assert_eq!(w.bytes, 0);
        assert!(state.select("a", Some(rows(95))).0);
        assert_eq!(state.window.as_ref().unwrap().credit, INITIAL_CREDIT);
    }

    #[test]
    fn caps_pause_until_consumption_and_failures_do_not_spin() {
        let mut state = Scheduler::default();
        let _ = state.select("a", Some(rows(MAX_PAGES + 1)));
        let w = state.window.as_mut().unwrap();
        // Exercise the independent hard queue limit after a long read.
        w.credit = MAX_PAGES;
        for n in (2..=MAX_PAGES + 1).rev() {
            assert_eq!(w.wanted(), Some(rows(n)));
            w.push(rows(n), BufferedPage::Wire(Box::new([])), Some(rows(n - 1)));
        }
        assert_eq!(w.wanted(), None);
        w.take("a", &Query::History(rows(MAX_PAGES + 1).cursor))
            .unwrap();
        assert_eq!(w.wanted(), Some(rows(1)));
        w.bytes = MAX_BYTES - MAX_FRAME + 1;
        assert_eq!(w.wanted(), None);
        w.bytes = 0;
        w.failed = true;
        assert_eq!(w.wanted(), None);
        assert!(!state.select("a", Some(rows(MAX_PAGES))).0);
        assert_eq!(state.wanted(), None);
    }
}
