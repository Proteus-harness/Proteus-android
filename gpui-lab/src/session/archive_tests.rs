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

fn row(n: usize) -> Message {
    Message {
        id: format!("row-{n}"), role: Role::Assistant, text: format!("answer {n}"),
        streaming: false, outside_context: false, prefix: None, child: None,
        timestamp_ms: None, tool_name: None, tool_status: None, tool_span: None, tool_layout: None, turn: None,
    }
}

fn live(start: usize) -> State {
    State {
        chat: "a".into(), older: Some(cursor(start)),
        messages: (start..start + 100).map(row).collect(),
        ..Default::default()
    }
}

fn page(start: usize, end: usize) -> HistoryPage {
    HistoryPage {
        messages: (start..end).map(row).collect(), older: Some(cursor(start)), clipped: false,
    }
}

fn check_charge(thread: &Thread) {
    let expected: usize = thread.rows.range(..thread.retained_history_rows())
        .map(Message::heap_bytes).sum();
    assert_eq!(thread.archived_heap_bytes, expected);
}

#[test]
fn row_budget_stops_only_speculation_until_return_to_live() {
    let mut thread = Thread::default();
    let start = PREFETCH_ARCHIVE_ROWS + 201;
    thread.replace(live(start));
    let mut end = start;
    while end > 201 {
        assert_eq!(thread.prefetch_cursor(), Some(cursor(end)));
        let first = (end - 100).max(201);
        assert!(thread.prepend(cursor(end), page(first, end)));
        end = first;
    }
    assert_eq!(thread.retained_history_rows(), PREFETCH_ARCHIVE_ROWS);
    assert_eq!(thread.prefetch_cursor(), None);
    assert_eq!(thread.previous(), Some(cursor(201)));

    // Foreground reads can still extend the very same contiguous archive.
    assert!(thread.prepend(cursor(201), page(101, 201)));
    thread.replace(live(start));
    assert_eq!(thread.previous(), Some(cursor(101)));
    assert_eq!(thread.prefetch_cursor(), None);
    assert_eq!(thread.retained_history_rows(), PREFETCH_ARCHIVE_ROWS + 100);
    assert_eq!(thread.rows.len(), PREFETCH_ARCHIVE_ROWS + 200);
    for (n, message) in (101..).zip(&thread.rows) {
        assert_eq!(message.id, format!("row-{n}"));
    }
    // Hidden rows may advance the cursor but must not reset the budget.
    assert!(thread.prepend(cursor(101), page(100, 100)));
    assert_eq!(thread.previous(), Some(cursor(100)));
    assert_eq!(thread.prefetch_cursor(), None);
    check_charge(&thread);

    assert!(thread.release_reading());
    check_charge(&thread);
    assert_eq!(thread.prefetch_cursor(), Some(cursor(start)));
}

#[test]
fn a_live_slide_can_stop_and_resume_speculation_at_the_same_cursor() {
    let mut thread = Thread::default();
    let mut snapshot = live(201);
    snapshot.messages[0].text = String::with_capacity(PREFETCH_ARCHIVE_BYTES);
    thread.replace(snapshot);
    assert!(thread.prepend(cursor(201), page(101, 201)));
    assert_eq!(thread.prefetch_cursor(), Some(cursor(101)));

    thread.replace(live(202));
    assert_eq!(thread.retained_history_rows(), 101);
    assert_eq!(thread.previous(), Some(cursor(101)));
    assert_eq!(thread.prefetch_cursor(), None);
    thread.replace(live(202));
    check_charge(&thread);

    // A small rewind retires just the wide row; a deep one leaves a short prefix.
    for start in [201, 105] {
        thread.replace(live(start));
        assert_eq!(thread.retained_history_rows(), start - 101);
        assert_eq!(thread.prefetch_cursor(), Some(cursor(101)));
        check_charge(&thread);
    }
}

#[test]
fn only_committed_fragments_are_charged_and_a_new_view_starts_clean() {
    let mut thread = Thread::default();
    let mut snapshot = live(101);
    let prefix = HistoryCursor { text_end: Some(2), ..cursor(102) };
    snapshot.messages[0].prefix = Some(prefix);
    thread.replace(snapshot);
    let fragment = |n| {
        let mut part = row(n);
        part.text = String::with_capacity(PREFETCH_ARCHIVE_BYTES);
        part.text.push('я');
        HistoryPage { messages: vec![part], older: None, clipped: false }
    };
    assert!(!thread.prepend(prefix, fragment(100)));
    check_charge(&thread);
    assert_eq!(thread.prefetch_cursor(), Some(prefix));
    assert!(thread.prepend(prefix, fragment(101)));
    check_charge(&thread);
    assert_eq!(thread.prefetch_cursor(), None);
    assert_eq!(thread.previous(), Some(cursor(101)));

    let mut fresh = live(101);
    fresh.older.as_mut().unwrap().epoch = Uuid::from_u128(3);
    let expected = fresh.older;
    thread.replace(fresh);
    check_charge(&thread);
    assert_eq!(thread.prefetch_cursor(), expected);
}

fn member(n: usize, role: Role) -> Message {
    let mut m = row(n);
    m.id = format!("opaque/{n}");
    m.role = role;
    m.tool_span = Some(n..n + 1);
    m
}

#[test]
fn explicit_span_joins_across_summary_only_pages_without_inventing_a_call() {
    use crate::transcript_actions::tool_header;
    let mut thread = Thread::default();
    let summaries = |start| (start..start + 2).map(|i| member(i, Role::Reasoning)).collect();
    let state = State {
        chat: "explicit".into(), older: Some(cursor(4)), messages: summaries(4), ..Default::default()
    };
    thread.replace(state.clone());
    let mut items = thread.display_rows();
    assert!(thread.prepend(cursor(4), HistoryPage {
        messages: summaries(2), older: Some(cursor(2)), clipped: false,
    }));
    assert!(!thread.prepend_projected_rows(&mut items, 2, true));
    assert_eq!(thread.display_rows(), [Row::Earlier, Row::tools(0..1), Row::tools(1..2),
        Row::tools(2..3), Row::tools(3..4)]);
    let mut first = member(1, Role::Tool);
    first.tool_layout = Some(ToolLayout { watch: Some(cursor(2).watch), ..Default::default() });
    assert!(thread.prepend(cursor(2), HistoryPage {
        messages: vec![first], older: Some(cursor(1)), clipped: false,
    }));
    assert_eq!(thread.display_rows(), [Row::Earlier, Row::tools(0..5)]);
    assert_eq!(tool_header(&thread, &(0..5)), Some("opaque/5"));
    assert_eq!(thread.rows[0].tool_layout.as_ref().unwrap().watch, None);
    assert!(thread.rows.range(1..).all(|r| r.tool_layout.is_none()));
    thread.open.insert("chain:opaque/5".into());
    assert!(thread.prepend(cursor(1), HistoryPage {
        messages: vec![member(0, Role::Tool)], older: None, clipped: false,
    }));
    thread.replace(state.clone());
    assert_eq!(thread.display_rows(), [Row::tools(0..6)]);
    let owner = tool_header(&thread, &(0..6)).unwrap();
    assert!(thread.open.contains(&format!("chain:{owner}")));
    let mut renewed = state;
    renewed.older.as_mut().unwrap().epoch = Uuid::from_u128(3);
    thread.replace(renewed);
    assert_eq!(thread.retained_history_rows(), 0);
    assert_eq!(thread.display_rows(), [Row::Earlier, Row::tools(0..1), Row::tools(1..2)]);
}

#[test]
fn explicit_span_never_falls_back_to_ids_across_gaps_or_a_mixed_version() {
    for variant in 0..5 {
        let mut t = Thread::default();
        let mut before = member(1, Role::Tool);
        let mut after = member(2, Role::Tool);
        before.id = "saved-1".into();
        after.id = "saved-2".into();
        for item in [&mut before, &mut after] {
            item.tool_layout = Some(ToolLayout { chain: Some("saved-1".into()), ..Default::default() });
        }
        match variant {
            0 => before.tool_span = None,
            1 => after.tool_span = None,
            2 => before.tool_span = Some(0..1),
            3 => after.tool_span = Some(3..4),
            _ => before.turn = Some(serde_json::from_str("{}").unwrap()),
        }
        t.replace(State { chat: "a".into(), older: Some(cursor(2)), messages: vec![after], ..Default::default() });
        assert!(t.prepend(cursor(2), HistoryPage { messages: vec![before], older: None, clipped: false }));
        assert_eq!(t.display_rows(), [Row::tools(0..1), Row::tools(1..2)], "{variant}");
    }
}

#[test]
fn invalid_page_coordinates_cannot_modify_the_archive_or_cursor() {
    let mut t = Thread::default();
    t.replace(State { chat: "a".into(), messages: vec![member(4, Role::Tool)],
        older: Some(cursor(4)), ..Default::default() });
    for span in [0..1, 2..2, 1..3, 3..5] {
        let mut second = member(3, Role::Reasoning);
        second.tool_span = Some(span);
        assert!(!t.prepend(cursor(4), HistoryPage { messages: vec![member(2, Role::Tool), second],
            older: Some(cursor(2)), clipped: false }));
        assert_eq!(t.previous(), Some(cursor(4)));
        assert_eq!(t.rows.len(), 1);
    }
}
