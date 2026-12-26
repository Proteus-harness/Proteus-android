//! A look-ahead window for the current watch, not a second transcript. Store
//! exact bounded frames, so eviction on navigation doesn't walk message trees.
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
const MAX_PAGES: usize = 64;
const MAX_BYTES: usize = 4 * MAX_FRAME;

// A text prefix temporarily takes precedence over the row cursor. The last
// fragment has no `older` of its own; resume the saved row cursor then.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Step {
    cursor: HistoryCursor,
    rows: Option<HistoryCursor>,
}

impl Step {
    fn after(self, page: &HistoryPage) -> Option<Self> {
        let rows = if self.cursor.text_end.is_some() {
            self.rows
        } else {
            page.older
        };
        let cursor = page.messages.first().and_then(|m| m.prefix).or(rows)?;
        Some(Self { cursor, rows })
    }
}

struct Window {
    chat: String,
    pages: VecDeque<(Step, Box<[u8]>)>,
    bytes: usize,
    next: Option<Step>,
    failed: bool,
}

impl Window {
    fn head(&self) -> Option<Step> {
        self.pages.front().map(|(step, _)| *step).or(self.next)
    }

    fn wanted(&self) -> Option<Step> {
        // Reserve room for even a maximum-size response before starting it.
        if self.failed || self.pages.len() >= MAX_PAGES || self.bytes > MAX_BYTES - MAX_FRAME {
            return None;
        }
        self.next
    }

    fn push(&mut self, step: Step, bytes: Box<[u8]>, next: Option<Step>) {
        self.bytes += bytes.len();
        self.pages.push_back((step, bytes));
        self.next = next;
    }

    fn matching(&self, chat: &str, query: &Query) -> Option<Step> {
        let head = self.head()?;
        (self.chat == chat && matches!(query, Query::History(c) if *c == head.cursor))
            .then_some(head)
    }

    fn take(&mut self, chat: &str, query: &Query) -> Option<Box<[u8]>> {
        self.matching(chat, query)?;
        let (_, bytes) = self.pages.pop_front()?;
        self.bytes -= bytes.len();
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

    fn select(&mut self, chat: &str, head: Option<Step>) -> bool {
        if self
            .window
            .as_ref()
            .is_some_and(|w| w.chat == chat && w.head() == head)
        {
            return false;
        }
        self.interrupt();
        self.window = head.map(|_| Window {
            chat: chat.to_owned(),
            pages: VecDeque::new(),
            bytes: 0,
            next: head,
            failed: false,
        });
        self.window.is_some()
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
        let result = match &hit {
            Some(bytes) => query.decode(chat, bytes),
            None => fetch().and_then(|bytes| query.decode(chat, &bytes)),
        };
        let mut state = self.state.lock().unwrap();
        state.interactive -= 1;
        if hit.is_none()
            && let Some(window) = &mut state.window
            && let Some(step) = window.matching(chat, query)
        {
            // A scroll caught up to the worker. Continue behind that read;
            // don't download the same page again, or retry a failed read.
            if let Ok(Reply::History { page, .. }) = &result {
                window.next = step.after(page);
                window.failed = false;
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
        self.ahead.state.lock().unwrap().select("", None);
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
        if !self.ahead.state.lock().unwrap().select(chat, head) {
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
        let (chat, step, stream) = {
            let mut state = self.ahead.state.lock().unwrap();
            let Some(step) = state.wanted() else {
                return false;
            };
            let Ok(stream) = self.client.stream() else {
                return false;
            };
            let stream = Arc::new(stream);
            state.in_flight = Some(stream.clone());
            (state.window.as_ref().unwrap().chat.clone(), step, stream)
        };
        let fetch = || -> Result<_> {
            let query = Query::History(step.cursor);
            let request = query.encode(&chat)?;
            let bytes = rpc(&stream, &request.header, request.payload)?;
            let Reply::History { page, .. } = query.decode(&chat, &bytes)? else {
                return Err(Failure::Protocol);
            };
            Ok((bytes.into_boxed_slice(), step.after(&page)))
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
            assert!(state.select("a", Some(first)));
            let w = state.window.as_mut().unwrap();
            w.push(
                first,
                frame(first, Some(next)).into_boxed_slice(),
                Some(next),
            );
            assert!(!state.select("a", Some(first)));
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
        ahead.state.lock().unwrap().select("a", Some(first));
        ahead
            .foreground("a", &Query::History(first.cursor), || {
                let mut state = ahead.state.lock().unwrap();
                assert_eq!(state.wanted(), None);
                state.select("", None);
                assert!(state.window.is_none());
                state.select("a", Some(replacement));
                Ok(frame(first, None))
            })
            .unwrap();
        assert_eq!(ahead.state.lock().unwrap().wanted(), Some(replacement));
    }

    #[test]
    fn caps_pause_until_consumption_and_failures_do_not_spin() {
        let mut state = Scheduler::default();
        state.select("a", Some(rows(MAX_PAGES + 1)));
        let w = state.window.as_mut().unwrap();
        for n in (2..=MAX_PAGES + 1).rev() {
            assert_eq!(w.wanted(), Some(rows(n)));
            w.push(rows(n), Box::new([]), Some(rows(n - 1)));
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
        assert!(!state.select("a", Some(rows(MAX_PAGES))));
        assert_eq!(state.wanted(), None);
    }
}
