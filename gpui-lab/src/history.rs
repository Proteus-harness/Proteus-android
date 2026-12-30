//! Pagination on the authenticated watch. A cursor either addresses rows or a
//! byte range in one visible message. They are never interchangeable.
use crate::wire::*;

pub fn same_view(a: HistoryCursor, b: HistoryCursor) -> bool {
    a.watch == b.watch && a.epoch == b.epoch
}

pub fn row_cursor(c: HistoryCursor) -> bool {
    valid(c) && c.text_end.is_none()
}

fn valid(c: HistoryCursor) -> bool {
    c.before != 0 && !c.watch.is_nil() && !c.epoch.is_nil()
}

/// Desktop splits a row only when it exhausted a fresh page. The prefix
/// addresses that row, not the next older one (hidden rows can intervene).
pub fn valid_prefixes(rows: &[Message], older: Option<HistoryCursor>) -> bool {
    valid_projection(rows, older, None)
}

fn valid_projection(rows: &[Message], older: Option<HistoryCursor>, end: Option<usize>) -> bool {
    if !valid_spans(rows, older.map_or(0, |c| c.before), end) {
        return false;
    }
    rows.iter().enumerate().all(|(i, m)| {
        m.prefix.is_none_or(|p| {
            i == 0
                && !matches!(m.role, Role::Tool)
                && !m.id.starts_with("queued-")
                && valid(p)
                && p.text_end.is_some_and(|n| n > 0)
                && older.is_none_or(|c| same_view(c, p) && p.before > c.before)
        })
    })
}

/// The raw range is defined by the authenticated cursor rather than by
/// rendered row counts: omissions can leave gaps but not overlaps.
pub(crate) fn valid_spans(rows: &[Message], start: usize, end: Option<usize>) -> bool {
    let mut after = start;
    for row in rows {
        if let Some(span) = &row.tool_span {
            if span.is_empty() || span.start < after || row.prefix.is_some()
                || !matches!(row.role, Role::Tool | Role::Reasoning)
            {
                return false;
            }
            after = span.end;
        }
    }
    end.is_none_or(|limit| after <= limit)
}

pub fn valid_page(cursor: HistoryCursor, page: &HistoryPage) -> bool {
    if !valid(cursor) || !valid_projection(&page.messages, page.older, Some(cursor.before)) {
        return false;
    }
    if let Some(end) = cursor.text_end {
        let [part] = page.messages.as_slice() else {
            return false;
        };
        let Some(left) = end.checked_sub(part.text.len()) else {
            return false;
        };
        return !part.text.is_empty()
            && !matches!(part.role, Role::Tool)
            && page.older.is_none()
            && part.tool_span.is_none()
            && part.tool_layout.is_none()
            && part.turn.is_none()
            && page.clipped == (left != 0)
            && part.prefix
                == (left != 0).then_some(HistoryCursor {
                    text_end: Some(left),
                    ..cursor
                });
    }
    page.older
        .is_none_or(|c| row_cursor(c) && same_view(c, cursor) && c.before < cursor.before)
        && page.messages.len() <= cursor.before - page.older.map_or(0, |c| c.before)
        && page
            .messages
            .first()
            .and_then(|m| m.prefix)
            .is_none_or(|p| same_view(cursor, p) && p.before <= cursor.before)
}

/// Wire IDs cannot contain control characters. Keep chunks as separate GPUI
/// rows so paging a long answer doesn't re-layout one ever-growing text view.
pub fn source(id: &str) -> &str {
    id.strip_prefix('\0')
        .and_then(|s| s.split_once(':'))
        .map_or(id, |(_, id)| id)
}

pub fn fragment_id(id: &str, end: usize) -> String {
    format!("\0{end}:{id}")
}

const AUTO_PAGE_BURST: u8 = 3;

/// Bound automatic filling for tiny pages (e.g. 100 hidden reasoning entries).
/// Scrolling or tapping allows another burst. An error needs an explicit retry.
#[derive(Default)]
pub struct Pager {
    pub loading: Option<HistoryCursor>,
    pub failed: Option<HistoryCursor>,
    pub stale: bool,
    burst: u8,
    wait_for_scroll: bool,
    burst_view: Option<HistoryCursor>,
    ignore_loading: bool,
    queued_manual: Option<HistoryCursor>,
    manual_loading: bool,
}
impl Pager {
    pub fn scrolled(&mut self) {
        self.wait_for_scroll = false;
        self.burst = 0;
    }
    pub fn automatic(&self, cursor: HistoryCursor) -> bool {
        !self.wait_for_scroll && self.can_fill(cursor)
    }
    // After a jump, don't immediately read the archive again in overdraw.
    // An entirely visible page is different: there is no way to scroll it.
    // It gets one ordinary bounded burst, never a new budget per layout.
    pub(crate) fn can_fill(&self, cursor: HistoryCursor) -> bool {
        self.loading.is_none()
            && self.failed != Some(cursor)
            && (self.burst < AUTO_PAGE_BURST || self.replaced_view(cursor))
    }

    fn replaced_view(&self, cursor: HistoryCursor) -> bool {
        self.burst_view
            .is_some_and(|previous| !same_view(previous, cursor))
    }
    pub(crate) fn note_manual_read(&mut self, cursor: HistoryCursor) {
        if self.loading == Some(cursor) {
            self.manual_loading = true;
        }
    }

    pub(crate) fn should_follow_send(
        &self,
        submitted_scroll: u64,
        current_scroll: u64,
        follows_tail: bool,
        selecting: bool,
    ) -> bool {
        !selecting && !self.manual_loading && self.queued_manual.is_none()
            && (submitted_scroll == current_scroll || follows_tail)
    }

    /// A canceled or superseded page still owns the single RPC slot.
    /// Remember only the latest explicit tap for the displayed cursor.
    pub(crate) fn queue_manual_after_retired(&mut self, cursor: HistoryCursor) -> bool {
        if self.loading.is_some_and(|loading| self.ignore_loading || loading != cursor)
            && self.queued_manual != Some(cursor)
        {
            // The old cursor may reappear before the reply. It still must
            // not supersede the reading intent the user just expressed.
            self.ignore_loading = true;
            self.queued_manual = Some(cursor);
            true
        } else {
            false
        }
    }

    pub(crate) fn take_manual_after_retired(
        &mut self, current: Option<HistoryCursor>,
    ) -> Option<HistoryCursor> {
        if self.loading.is_some() {
            return None;
        }
        self.queued_manual.take().filter(|&cursor| current == Some(cursor))
    }

    pub(crate) fn history_button_loading(&self, cursor: HistoryCursor) -> bool {
        self.queued_manual == Some(cursor)
            || (!self.ignore_loading && self.loading == Some(cursor))
    }

    pub fn stay_live(&mut self) {
        self.queued_manual = None;
        self.manual_loading = false;
        // Keep owning the existing RPC until it finishes, even if a new
        // scroll addresses the same cursor. Its old view cannot refill us.
        self.ignore_loading = self.loading.is_some();
        self.wait_for_scroll = true;
        self.burst = 0;
        self.burst_view = None;
    }
    pub fn begin(&mut self, cursor: HistoryCursor) {
        self.queued_manual = None;
        self.ignore_loading = false;
        self.manual_loading = false;
        self.loading = Some(cursor);
        self.wait_for_scroll = false;
        self.stale = false;
        self.failed = None;
        if self.replaced_view(cursor) {
            self.burst = 0;
        }
        self.burst_view = Some(cursor);
        self.burst = self.burst.saturating_add(1);
    }
    pub(crate) fn is_manual_read(&self, cursor: HistoryCursor) -> bool {
        self.manual_loading && self.loading == Some(cursor)
    }

    /// Only a response for the outstanding cursor of this visit may affect
    /// the history control. A newer tail can supersede an in-flight read.
    pub fn finish(&mut self, cursor: HistoryCursor, current: Option<HistoryCursor>) -> bool {
        if self.loading != Some(cursor) {
            return false;
        }
        self.loading = None;
        self.manual_loading = false;
        !std::mem::take(&mut self.ignore_loading) && current == Some(cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn cursor(before: usize) -> HistoryCursor {
        HistoryCursor {
            watch: Uuid::from_u128(1),
            epoch: Uuid::from_u128(2),
            before,
            text_end: None,
        }
    }

    #[test]
    fn send_acknowledgement_does_not_override_selection_or_an_earlier_page_tap() {
        let c = cursor(101);
        let mut pager = Pager::default();
        assert!(!pager.should_follow_send(7, 7, true, true));
        assert!(pager.should_follow_send(7, 7, true, false));

        // An automatic read alone does not change the default send jump.
        pager.begin(c);
        assert!(pager.should_follow_send(7, 7, true, false));
        pager.note_manual_read(c);
        assert!(!pager.should_follow_send(7, 7, true, false));
        assert!(!pager.finish(cursor(201), Some(c)));
        assert!(!pager.should_follow_send(7, 7, true, false));
        assert!(pager.finish(c, Some(c)));
        // Dispatch increments scroll revision and pauses following so the
        // late acknowledgement cannot undo history already shown.
        assert!(!pager.should_follow_send(7, 8, false, false));
        assert!(pager.should_follow_send(7, 8, true, false));

        pager.begin(c);
        pager.note_manual_read(c);
        pager.stay_live();
        assert!(!pager.finish(c, Some(c)));
        assert!(pager.should_follow_send(7, 8, true, false));
    }

    #[test]
    fn tap_after_live_jump_waits_for_retired_page_then_loads_once() {
        let old = cursor(201);
        let next = cursor(101);
        let mut pager = Pager::default();
        pager.begin(old);
        assert!(pager.history_button_loading(old));
        assert!(!pager.queue_manual_after_retired(old));
        pager.stay_live();
        assert!(!pager.history_button_loading(next), "a retired read still disables the new tap");
        assert!(pager.queue_manual_after_retired(next));
        assert!(pager.history_button_loading(next));
        assert!(!pager.queue_manual_after_retired(next));
        assert!(!pager.should_follow_send(7, 7, true, false));
        assert_eq!(pager.take_manual_after_retired(Some(next)), None);
        assert!(!pager.finish(next, Some(next)), "wrong completion must not free the slot");
        assert_eq!(pager.take_manual_after_retired(Some(next)), None);
        assert!(!pager.finish(old, Some(next)));
        assert_eq!(pager.take_manual_after_retired(Some(next)), Some(next));
        assert_eq!(pager.take_manual_after_retired(Some(next)), None);
        pager.begin(next);
        assert!(pager.finish(next, Some(next)));
    }

    #[test]
    fn a_queued_history_tap_is_retired_by_a_new_jump_or_a_changed_cursor() {
        for jump_again in [false, true] {
            let mut pager = Pager::default();
            let old = cursor(201);
            let next = cursor(101);
            pager.begin(old);
            pager.stay_live();
            assert!(pager.queue_manual_after_retired(next));
            if jump_again {
                pager.stay_live();
            }
            let current = Some(if jump_again { next } else { cursor(99) });
            assert!(!pager.finish(old, current));
            assert_eq!(pager.take_manual_after_retired(current), None);
            assert!(!pager.history_button_loading(next));
        }
    }

    #[test]
    fn hidden_pages_must_advance_in_the_same_watch_and_epoch() {
        let c = cursor(101);
        let mut page = HistoryPage {
            messages: vec![],
            older: Some(cursor(1)),
            clipped: false,
        };
        assert!(valid_page(c, &page));
        for next in [
            c,
            cursor(0),
            cursor(102),
            HistoryCursor {
                epoch: Uuid::from_u128(3),
                ..cursor(1)
            },
            HistoryCursor {
                watch: Uuid::from_u128(4),
                ..cursor(1)
            },
            HistoryCursor {
                text_end: Some(5),
                ..cursor(1)
            },
        ] {
            page.older = Some(next);
            assert!(!valid_page(c, &page));
        }
    }

    #[test]
    fn one_read_at_a_time_bounded_filling_and_no_automatic_retry_after_failure() {
        let mut p = Pager::default();
        for before in (2..=4).rev() {
            let c = cursor(before);
            assert!(p.automatic(c));
            p.begin(c);
            assert!(!p.automatic(c));
            assert!(!p.finish(cursor(123), Some(c)));
            assert_eq!(p.loading, Some(c));
            assert!(p.finish(c, Some(c)));
        }
        let c = cursor(1);
        assert!(!p.automatic(c));
        p.scrolled();
        assert!(p.automatic(c));
        p.begin(c);
        assert!(p.finish(c, Some(c)));
        p.failed = Some(c);
        p.stale = true;
        p.scrolled();
        assert!(!p.automatic(c));
        let next = cursor(2);
        assert!(p.automatic(next));
        p.begin(next);
        assert!(!p.stale && p.failed.is_none());
        assert!(!p.finish(next, Some(cursor(3))));
        assert!(p.loading.is_none());
    }

    #[test]
    fn a_replaced_history_view_gets_its_own_burst_without_leaving_live_mode() {
        let mut pager = Pager::default();
        for before in (2..=4).rev() {
            let cursor = cursor(before);
            assert!(pager.automatic(cursor));
            pager.begin(cursor);
            assert!(pager.finish(cursor, Some(cursor)));
        }
        assert!(!pager.automatic(cursor(1)));
        let new_view = HistoryCursor {
            epoch: Uuid::from_u128(3),
            ..cursor(4)
        };
        assert!(pager.automatic(new_view));
        pager.begin(new_view);
        assert!(!pager.automatic(cursor(4)));
        assert!(pager.finish(new_view, Some(new_view)));
        assert!(pager.automatic(HistoryCursor { before: 3, ..new_view }));
        pager.stay_live();
        let newer_view = HistoryCursor {
            epoch: Uuid::from_u128(4),
            ..new_view
        };
        assert!(!pager.automatic(newer_view));
        pager.scrolled();
        assert!(pager.automatic(newer_view));
    }

    #[test]
    fn collapsed_tail_after_send_fills_once_without_a_gesture() {
        let mut pager = Pager::default();
        let mut at = cursor(500);
        pager.begin(at);
        pager.stay_live();
        assert!(!pager.can_fill(at), "retired request still owns the slot");
        assert!(!pager.finish(at, Some(at)));
        assert!(!pager.automatic(at), "overdraw alone must not undo a jump");
        for _ in 0..AUTO_PAGE_BURST {
            assert!(pager.can_fill(at));
            pager.begin(at);
            assert!(pager.finish(at, Some(at)));
            at.before -= 100;
        }
        assert!(!pager.can_fill(at));
        pager.scrolled();
        assert!(pager.automatic(at));
        pager.failed = Some(at);
        pager.stay_live();
        assert!(!pager.can_fill(at));
    }

    #[test]
    fn returning_to_live_fences_the_pending_page_without_retrying_a_failure() {
        let mut pager = Pager::default();
        let c = cursor(50);
        pager.begin(c);
        pager.stay_live();
        assert_eq!(pager.loading, Some(c));
        assert!(!pager.finish(c, Some(c)));
        assert!(!pager.automatic(c));
        pager.scrolled();
        assert!(pager.automatic(c));
        pager.begin(c);
        assert!(pager.finish(c, Some(c)));

        pager.failed = Some(c);
        pager.stay_live();
        pager.scrolled();
        assert!(!pager.automatic(c));
    }

    #[test]
    fn sliding_tail_allows_one_explicit_tap_for_the_current_cursor() {
        let (old, next, newer) = (cursor(101), cursor(102), cursor(103));
        let mut pager = Pager::default();
        pager.begin(old);
        assert!(pager.history_button_loading(old));
        assert!(!pager.history_button_loading(next));
        assert!(!pager.automatic(next), "the old operation still owns the only slot");
        assert!(pager.queue_manual_after_retired(next));
        assert!(pager.history_button_loading(next));
        assert!(!pager.queue_manual_after_retired(next));
        assert!(!pager.history_button_loading(newer));
        assert!(pager.queue_manual_after_retired(newer));
        assert!(pager.history_button_loading(newer));
        assert!(!pager.history_button_loading(next));
        assert_eq!(pager.take_manual_after_retired(Some(newer)), None);
        assert!(!pager.finish(old, Some(newer)));
        assert_eq!(pager.take_manual_after_retired(Some(newer)), Some(newer));
        assert_eq!(pager.take_manual_after_retired(Some(newer)), None);
        pager.begin(newer);
        assert!(pager.finish(newer, Some(newer)));
    }

    #[test]
    fn returning_to_an_old_cursor_does_not_revive_its_retired_reply() {
        let (old, next) = (cursor(101), cursor(102));
        let mut pager = Pager::default();
        pager.begin(old);
        assert!(pager.queue_manual_after_retired(next));
        assert!(!pager.finish(old, Some(old)));
        assert_eq!(pager.take_manual_after_retired(Some(old)), None);
        assert!(!pager.history_button_loading(old));
    }
}
