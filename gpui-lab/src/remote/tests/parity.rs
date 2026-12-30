//! Exercise the phone's transcript model using only frames from Desktop.
use super::*;
use crate::session::{ArchivedToolStatus, Row, Thread, ToolStatus, queued_text};
use crate::transcript_actions::tool_header;
use std::time::{Duration, Instant};

pub(super) fn history(client: &Arc<Link>, id: &str, idle: State) -> Thread {
    let mut thread = Thread::default();
    thread.replace(idle);
    client.prefetch(id, thread.previous(), thread.older);
    let deadline = Instant::now() + Duration::from_secs(12);
    for (start, status) in [
        (200, ToolStatus::Done),
        (100, ToolStatus::Interrupted),
        (0, ToolStatus::Failed),
    ] {
        // Idle prefetch has credit for two pages. Consuming the first one
        // authorizes the third; don't race the worker by checking immediately.
        let expected = if start == 0 { 1 } else { 2 };
        while client.prefetched_pages() != expected {
            assert!(Instant::now() < deadline, "waiting for history at step:{start}");
            std::thread::sleep(Duration::from_millis(30));
        }
        let cursor = thread.previous().expect("missing Desktop history cursor");
        assert_eq!(cursor.before, start + 100);
        let Reply::History { page, .. } = client.query(id, &Query::History(cursor)).unwrap() else {
            panic!("expected history at step:{start}");
        };
        assert_eq!(page.messages.len(), 100);
        assert!(!page.clipped);
        let key = format!("section:{start}");
        for (i, row) in page.messages.iter().enumerate() {
            assert_eq!(row.id, format!("step:{}", start + i));
            assert!(matches!(row.role, Role::Tool));
            assert_eq!(row.tool_layout.as_ref().unwrap().chain.as_ref(), Some(&key));
            assert_eq!(row.tool_span, Some(start + i..start + i + 1));
            assert_eq!(row.turn.is_some(), start + i == 299);
        }
        assert!(thread.prepend(cursor, page));
        assert_eq!(thread.previous().map(|c| c.before), (start > 0).then_some(start));
        check_projection(&thread, 300 - start, status);
    }
    assert_eq!(client.prefetched_pages(), 0);
    assert!(thread.rows[200].outside_context && !thread.rows[201].outside_context);
    thread
}

fn check_projection(thread: &Thread, count: usize, status: ToolStatus) {
    assert_eq!(thread.retained_history_rows(), count);
    let display = thread.display_rows();
    let rows = if count < 300 {
        display.strip_prefix(&[Row::Earlier]).expect("missing history control")
    } else {
        display.as_slice()
    };
    let [Row::Tools(calls, _), Row::Tools(next, _), ..] = rows else {
        panic!("expected the archived group and a separate live call: {display:?}");
    };
    assert_eq!(calls, &(0..count));
    assert_eq!(next, &(count..count + 1));
    for (i, row) in thread.rows.range(calls.clone()).enumerate() {
        assert_eq!(row.id, format!("step:{}", 300 - count + i));
    }
    assert_eq!(tool_header(thread, calls), Some("section:200"));
    assert_eq!(tool_header(thread, next), None);
    let group = ArchivedToolStatus::default().status(thread, calls.clone());
    assert_eq!(group.members(calls.len()).calls(), count);
    assert_eq!(group.status, status);
    assert!(group.has_excluded() && !group.all_excluded());
    let footer = thread.rows[calls.end - 1].turn.as_ref().unwrap();
    assert_eq!((footer.model.as_str(), footer.output_tokens), ("Atlas", Some(321)));
    assert_eq!(thread.rows[next.start].id, "row-5");
}

pub(super) fn queue(thread: &mut Thread, state: State, retained: bool) {
    thread.replace(state);
    check_projection(thread, 300, ToolStatus::Failed);
    let index = thread.rows.len() - 1;
    let answer = &thread.rows[index - 1];
    assert!(matches!(answer.role, Role::Assistant));
    assert_eq!(answer.streaming, !retained);
    assert_eq!(answer.outside_context, retained);
    assert_eq!(answer.turn.is_some(), retained);
    let (id, control, text) = thread.queue_entry(index).expect("live queue entry");
    assert_eq!(id, Uuid::from_u128(3));
    assert!(control.editable);
    assert_eq!(control.retained, retained);
    assert_eq!(text, "Далее");
    let label = if retained { "Черновик" } else { "В очереди" };
    assert_eq!(queued_text(&thread.rows[index]), Some((label, text)));
    assert_eq!(thread.queue_command(id, QueueOp::Resend), retained.then_some(text));
    let model = if retained { "Orion" } else { "Atlas" };
    assert_eq!(thread.last_turn().unwrap().model, model);
}
