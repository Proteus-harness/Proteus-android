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

pub fn valid_page(cursor: HistoryCursor, page: &HistoryPage) -> bool {
    if !valid(cursor) || !valid_prefixes(&page.messages, page.older) {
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
    ignore_loading: bool,
}
impl Pager {
    pub fn scrolled(&mut self) {
        self.burst = 0;
    }
    pub fn automatic(&self, cursor: HistoryCursor) -> bool {
        self.loading.is_none() && self.failed != Some(cursor) && self.burst < AUTO_PAGE_BURST
    }
    pub fn stay_live(&mut self) {
        // Keep owning the existing RPC until it finishes, even if a new
        // scroll addresses the same cursor. Its old view cannot refill us.
        self.ignore_loading = self.loading.is_some();
        self.burst = AUTO_PAGE_BURST;
    }
    pub fn begin(&mut self, cursor: HistoryCursor) {
        self.ignore_loading = false;
        self.loading = Some(cursor);
        self.stale = false;
        self.failed = None;
        self.burst = self.burst.saturating_add(1);
    }
    /// Only a response for the outstanding cursor of this visit may affect
    /// the history control. A newer tail can supersede an in-flight read.
    pub fn finish(&mut self, cursor: HistoryCursor, current: Option<HistoryCursor>) -> bool {
        if self.loading != Some(cursor) {
            return false;
        }
        self.loading = None;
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
}
