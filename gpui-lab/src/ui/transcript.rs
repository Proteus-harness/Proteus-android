//! Virtualize at message/chain granularity, preserve the visible row by its
//! opaque ID across historical inserts and streaming tail replacements.
use super::{link::HistoryLoad, *};
use crate::{
    draft::words,
    history,
    markup::{self, Block},
    session::{ToolGroup, ToolStatus},
    transcript_actions::{ToolDisclosure, tool_header, user_copy},
    spacing,
    tool_preview::{self, ToolText},
};
use std::cell::OnceCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;
use wire::{Message, Role};
fn key(id: &str, block: usize) -> usize {
    let mut h = DefaultHasher::new();
    (id, block).hash(&mut h);
    h.finish() as usize
}
mod rich;
#[path = "activity.rs"]
mod activity;
pub(super) use activity::{Activity, title as activity_title};

fn replace_virtual_rows(
    thread: &Thread, items: &mut Vec<Row>, stable: usize, had_activity: bool, compact_tools: bool,
) -> usize {
    if stable == 0 {
        // Even a fully replaced window can reuse the list allocation.
        items.clear();
        thread.for_each_display_row_from(0, thread.thinking(), compact_tools, None, |row| items.push(row));
        compact_projection(items);
        return 0;
    }

    let activity = thread.thinking();
    let earlier = thread.has_earlier_row();
    let mut project_boundary = stable;
    let before_activity = if had_activity {
        // The status row is normally just before the live queue (or at
        // the end). Search backwards and never skip across it: its new
        // position can change when the refreshed tail changes.
        // Bound the probe; an unusually early status row keeps the fallback.
        let start = items.len().saturating_sub(128);
        items[start..]
            .iter()
            .rposition(|row| matches!(row, Row::Activity))
            .map_or(0, |index| start + index)
    } else if activity && thread.activity_may_precede(stable) {
        // Find the first queue anew, but a new activity row cannot move
        // ahead of the first possible queued item in the unchanged archive.
        // For a short prefix the full rebuild remains the cheaper path.
        let possible = thread.activity_not_before();
        if possible >= 512 {
            project_boundary = possible;
            items.len()
        } else {
            0
        }
    } else {
        items.len()
    };
    let (mut count, raw, preserved_tool_end) =
        if before_activity > 0 && matches!(items.first(), Some(Row::Earlier)) == earlier {
            // Reproject the boundary row: a fresh tail can extend a tool
            // group that previously ended at the archive boundary.
            let prefix = &items[..before_activity];
            let first = prefix.partition_point(|row| match row {
                Row::Earlier => true,
                Row::Message(index) => *index + 1 < project_boundary,
                Row::Tools(range, _) => range.end < project_boundary,
                Row::Activity => false,
            });
            // If the old Activity cuts off a fully stable prefix, none of
            // those earlier rows can acquire a queue marker. Revisit its
            // last content row just like any other boundary, not raw zero.
            let first = if had_activity && first == prefix.len()
                && (first >= 512 || prefix.last().is_some_and(|row| matches!(row, Row::Tools(range, _) if range.len() >= 512)))
            {
                first - 1
            } else {
                first
            };
            // Several independent summaries may gain their first call in
            // the new suffix. Revisit the whole contiguous candidate, not
            // just the last previously unfolded summary.
            let mut first = first;
            if compact_tools {
                while first > 0 && let Some(Row::Tools(range, _)) = prefix.get(first)
                    && range.len() == 1 && range.start > 0
                    && thread.rows[range.start - 1].continues_tool_run(&thread.rows[range.start])
                {
                    first -= 1;
                }
            }
            match prefix.get(first) {
                Some(Row::Message(raw)) if *raw > 0 => (first, *raw, None),
                Some(Row::Tools(range, _)) => (
                    if range.start == 0 { 0 } else { first },
                    range.start,
                    Some(range.end.min(project_boundary)).filter(|&end| end > range.start),
                ),
                _ => (0, 0, None),
            }
        } else {
            (0, 0, None)
        };
    let mut prefix = count;
    thread.for_each_display_row_from(raw, activity, compact_tools, preserved_tool_end, |row| {
        if let Some(old) = items.get_mut(count) {
            if prefix == count
                && *old == row
                && match &row {
                    Row::Earlier => true,
                    Row::Message(index) => *index < stable,
                    Row::Tools(range, _) => range.end <= stable,
                    Row::Activity => false,
                }
            {
                prefix += 1;
            } else {
                *old = row;
            }
        } else {
            items.push(row);
        }
        count += 1;
    });
    items.truncate(count);
    compact_projection(items);
    prefix
}

fn compact_projection(items: &mut Vec<Row>) {
    // A reset or an anchor rewind can retire most of a long projection.
    if items.capacity() > items.len().saturating_mul(2).max(256) {
        *items = std::mem::take(items).into_boxed_slice().into_vec();
    }
}

#[cfg(test)]
#[test]
fn new_activity_keeps_measured_rows_before_an_archived_queue() {
    use crate::wire::{HistoryCursor, HistoryPage, Message, Role, State, ToolLayout};
    use uuid::Uuid;

    for compact in [false, true] {
        for queue in [0, 512, 530] {
            let cursor = |before| HistoryCursor {
                before, text_end: None,
                watch: Uuid::from_u128(1), epoch: Uuid::from_u128(2),
            };
            let row = |i| Message {
                id: if i == queue { format!("queued-{i}") } else { format!("row-{i}") },
                text: format!("content {i}"),
                role: if (510..540).contains(&i) { Role::Tool } else { Role::User },
                streaming: false, outside_context: false, tool_name: None, tool_status: None,
                prefix: None, timestamp_ms: None, child: None, turn: None,
                tool_span: None, tool_layout: (510..540).contains(&i).then(|| ToolLayout {
                    chain: Some("spanning".into()), parent: None, watch: None,
                    calls: None, lines: None, patch: None,
                }),
            };
            let mut thread = Thread::default();
            let mut next = State {
                chat: "chart".into(), messages: (701..741).map(row).collect(),
                older: Some(cursor(701)), ..State::default()
            };
            thread.replace_and_measure(next.clone(), true);
            for start in (1..701).step_by(100).rev() {
                assert!(thread.prepend(cursor(start + 100), HistoryPage {
                    messages: (start..start + 100).map(row).collect(),
                    older: Some(cursor(start)), clipped: false,
                }));
            }
            let mut old = Vec::new();
            thread.for_each_display_row_from(0, false, compact, None, |row| old.push(row));
            // Pretend a tool group's already rendered status is resident.
            for item in &old {
                if let Row::Tools(_, status) = item {
                    status.set(Default::default()).unwrap();
                }
            }
            next.run_id = Some("run".into());
            let stable = thread.replace_and_measure(next, true).stable_rows;
            let mut fresh = Vec::new();
            thread.for_each_display_row_from(0, true, compact, None, |row| fresh.push(row));
            let expected = fresh.iter().position(|r| matches!(r, Row::Activity)).unwrap();
            let mut updated = old;
            assert_eq!(replace_virtual_rows(&thread, &mut updated, stable, false, compact), expected);
            assert_eq!(updated, fresh);
            for (i, row) in updated.iter().enumerate() {
                if let Row::Tools(_, status) = row {
                    assert_eq!(status.get().is_some(), i < expected);
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn stable_rows_before_existing_activity_keep_their_group_measurements() {
    use crate::wire::{HistoryCursor, HistoryPage, Message, Role, State, ToolLayout};
    use uuid::Uuid;

    for compact in [false, true] {
        for change in ["unchanged", "earlier queue", "stopped"] {
            let cursor = |before| HistoryCursor {
                before, text_end: None,
                watch: Uuid::from_u128(1), epoch: Uuid::from_u128(2),
            };
            let row = |i| Message {
                id: if i == 786 { format!("queued-{i}") } else { format!("row-{i}") },
                text: format!("content {i}"),
                role: if (764..786).contains(&i) { Role::Tool } else { Role::User },
                streaming: false, outside_context: false, tool_name: None, tool_status: None,
                prefix: None, timestamp_ms: None, child: None, turn: None,
                tool_span: None, tool_layout: (764..786).contains(&i).then(|| ToolLayout {
                    chain: Some("before-queue".into()), parent: None, watch: None,
                    calls: None, lines: None, patch: None,
                }),
            };
            let mut thread = Thread::default();
            let mut next = State {
                chat: "archive".into(), messages: (701..801).map(row).collect(),
                older: Some(cursor(701)), run_id: Some("run".into()), ..State::default()
            };
            thread.replace_and_measure(next.clone(), true);
            for start in (1..701).step_by(100).rev() {
                assert!(thread.prepend(cursor(start + 100), HistoryPage {
                    messages: (start..start + 100).map(row).collect(),
                    older: Some(cursor(start)), clipped: false,
                }));
            }
            let mut old = Vec::new();
            thread.for_each_display_row_from(0, true, compact, None, |row| old.push(row));
            for item in &old {
                if let Row::Tools(_, status) = item {
                    status.set(Default::default()).unwrap();
                }
            }
            match change {
                "earlier queue" => next.messages[52].id = "queued-earlier".into(),
                "stopped" => next.run_id = None,
                _ => {}
            }
            let stable = thread.replace_and_measure(next, true).stable_rows;
            let mut fresh = Vec::new();
            thread.for_each_display_row_from(0, thread.thinking(), compact, None, |row| fresh.push(row));
            let expected = old.iter().zip(&fresh).take_while(|(a, b)| *a == *b && match a {
                Row::Earlier => true,
                Row::Message(raw) => *raw < stable,
                Row::Tools(range, _) => range.end <= stable,
                Row::Activity => false,
            }).count();
            assert!(expected > 512);
            let mut updated = old;
            assert_eq!(replace_virtual_rows(&thread, &mut updated, stable, true, compact), expected);
            assert_eq!(updated, fresh);
            for (i, row) in updated.iter().enumerate() {
                if let Row::Tools(_, status) = row {
                    assert_eq!(status.get().is_some(), i < expected);
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn stable_wide_tool_group_before_activity_keeps_its_projection() {
    use crate::wire::{HistoryCursor, HistoryPage, Message, Role, State, ToolLayout};
    use uuid::Uuid;

    let cursor = |before| HistoryCursor {
        before, text_end: None, watch: Uuid::from_u128(1), epoch: Uuid::from_u128(2),
    };
    const N: usize = 5000;
    let row = |i| Message {
        id: if i > N { format!("queued-{i}") } else { format!("row-{i}") },
        text: format!("content {i}"),
        role: if i <= N { Role::Tool } else { Role::User },
        streaming: false, outside_context: false, tool_name: None, tool_status: None,
        prefix: None, timestamp_ms: None, child: None, turn: None,
        tool_layout: (i <= N).then(|| ToolLayout {
            chain: Some("wide-chain".into()), parent: None, watch: None, calls: None, lines: None, patch: None,
        }),
    };
    let mut thread = Thread::default();
    let mut next = State {
        chat: "archive".into(), messages: (N + 1..N + 3).map(row).collect(),
        older: Some(cursor(N + 1)), run_id: Some("run".into()), ..State::default()
    };
    thread.replace_and_measure(next.clone(), true);
    for start in (1..N + 1).step_by(100).rev() {
        assert!(thread.prepend(cursor(start + 100), HistoryPage {
            messages: (start..start + 100).map(row).collect(), older: Some(cursor(start)), clipped: false,
        }));
    }
    let mut old = Vec::new();
    thread.for_each_display_row_from(0, true, true, None, |row| old.push(row));
    let activity = old.iter().position(|row| matches!(row, Row::Activity)).unwrap();
    assert!(matches!(&old[activity - 1], Row::Tools(range, _) if range.start == 0 && range.end == N));
    if let Row::Tools(_, status) = &old[activity - 1] {
        status.set(Default::default()).unwrap();
    }
    next.messages[1].text = "updated queued text".into();
    let stable = thread.replace_and_measure(next, true).stable_rows;
    assert!(stable > N);
    let mut fresh = Vec::new();
    thread.for_each_display_row_from(0, thread.thinking(), true, None, |row| fresh.push(row));
    assert_eq!(replace_virtual_rows(&thread, &mut old, stable, true, true), activity);
    assert_eq!(old, fresh);
    assert!(matches!(&old[activity - 1], Row::Tools(_, status) if status.get().is_some()));
}

#[cfg(test)]
mod tool_projection_seam_tests {
    use super::*;
    use crate::wire::{HistoryCursor, HistoryPage, State};
    use uuid::Uuid;

    fn cursor(before: usize) -> HistoryCursor {
        HistoryCursor { watch: Uuid::from_u128(1), epoch: Uuid::from_u128(2), before, text_end: None }
    }

    fn tools(first: usize, chain: &str) -> Vec<crate::wire::Message> {
        (first..first + 100).map(|n| serde_json::from_value(serde_json::json!({
            "id": format!("tool-{n}"),
            "role": "tool",
            "text": "tool output",
            "streaming": false,
            "tool_layout": { "chain": chain },
        })).unwrap()).collect()
    }

    fn state(first: usize, chain: &str) -> State {
        State {
            chat: "chat".into(), messages: tools(first, chain),
            older: Some(cursor(first)), ..State::default()
        }
    }

    #[test]
    fn ungrouped_tool_history_has_one_virtual_row_per_command() {
        let mut thread = Thread::default();
        thread.replace(state(50_001, "archive"));
        for start in (1..50_001).step_by(100).rev() {
            assert!(thread.prepend(cursor(start + 100), HistoryPage {
                messages: tools(start, "archive"), older: Some(cursor(start)), clipped: false,
            }));
        }
        let mut items = thread.display_rows();
        assert_eq!(items.len(), 2, "compact projection stays grouped");
        replace_virtual_rows(&thread, &mut items, 0, false, false);
        assert_eq!(items.len(), thread.rows.len() + 1, "ungrouped commands share a giant virtual row");
        assert!(items.iter().skip(1).enumerate().all(|(raw, row)| {
            matches!(row, Row::Tools(range, _) if *range == (raw..raw + 1))
        }));

        thread.replace(state(50_001, "different live chain"));
        let stable = thread.retained_history_rows();
        replace_virtual_rows(&thread, &mut items, stable, false, false);
        assert_eq!(items.len(), thread.rows.len() + 1);
        let mut fresh = Vec::new();
        replace_virtual_rows(&thread, &mut fresh, 0, false, false);
        assert_eq!(items, fresh, "incremental ungrouped projection drifted");
        replace_virtual_rows(&thread, &mut items, 0, false, true);
        assert_eq!(items, thread.display_rows(), "return to compact preserves tool order");
    }

    #[test]
    fn new_call_joins_stable_summary_rows_and_unfolds_them_when_it_leaves() {
        let mut thread = Thread::default();
        let mut state = state(1, "unused");
        state.messages.truncate(4);
        for (i, m) in state.messages.iter_mut().enumerate() {
            m.role = crate::wire::Role::Reasoning;
            m.tool_layout = None;
            m.tool_span = Some(i + 1..i + 2);
        }
        thread.replace(state.clone());
        let mut items = thread.display_rows();
        for role in [crate::wire::Role::Tool, crate::wire::Role::Reasoning] {
            state.messages[3].role = role;
            let change = thread.replace_and_measure(state.clone(), true);
            replace_virtual_rows(&thread, &mut items, change.stable_rows, false, true);
            assert_eq!(items, thread.display_rows());
        }
    }

    #[test]
    fn live_projection_rechecks_tool_chain_boundary_without_changing_rows() {
        let mut thread = Thread::default();
        thread.replace(state(301, "archive"));
        for start in [201, 101, 1] {
            assert!(thread.prepend(cursor(start + 100), HistoryPage {
                messages: tools(start, "archive"), older: Some(cursor(start)), clipped: false,
            }));
        }
        let mut items = thread.display_rows();
        let stable = thread.retained_history_rows();
        for chain in ["archive", "new chain", "archive"] {
            thread.replace(state(301, chain));
            replace_virtual_rows(&thread, &mut items, stable, false, true);
            assert_eq!(items, thread.display_rows());
        }
        let mut queued = state(301, "archive");
        queued.run_id = Some("run".into());
        queued.messages[0].id = "queued-msg".into();
        queued.messages[0].role = crate::wire::Role::User;
        queued.messages[0].tool_layout = None;
        thread.replace(queued);
        replace_virtual_rows(&thread, &mut items, stable, false, true);
        assert_eq!(items, thread.display_rows());
        assert!(items.iter().any(|r| matches!(r, Row::Activity)));
    }
}


#[cfg(test)]
#[test]
fn live_projection_reuses_small_buffer_and_releases_a_retired_archive() {
    fn state(rows: usize) -> crate::wire::State {
        crate::wire::State {
            messages: (0..rows).map(|n| serde_json::from_value(serde_json::json!({
                "id": format!("line-{n}"),
                "role": "assistant",
                "text": "line",
                "streaming": false,
            })).unwrap()).collect(),
            ..Default::default()
        }
    }
    let mut thread = Thread::default();
    thread.replace(state(32));
    let mut rows = thread.display_rows();
    let allocation = rows.as_ptr();
    for _ in 0..100 {
        thread.replace(state(32));
        assert_eq!(replace_virtual_rows(&thread, &mut rows, 0, false, true), 0);
        assert_eq!(rows, thread.display_rows());
        assert_eq!(rows.as_ptr(), allocation, "ordinary live snapshots should reuse the buffer");
    }

    thread.replace(state(5_000));
    replace_virtual_rows(&thread, &mut rows, 0, false, true);
    assert!(rows.capacity() >= 5_000);
    thread.replace(state(32));
    assert_eq!(replace_virtual_rows(&thread, &mut rows, 0, false, true), 0);
    assert_eq!(rows, thread.display_rows());
    assert!(rows.capacity() <= 256);
}

#[cfg(test)]
#[test]
fn changing_the_live_answer_only_invalidates_its_measurement() {
    let mut thread = Thread::default();
    let mut state = wire::State {
        chat: "chat".into(),
        run_id: Some("run".into()),
        messages: (0..100).map(|n| serde_json::from_value(serde_json::json!({
            "id": format!("message-{n}"),
            "role": "assistant",
            "text": "**ответ** 🛠\n".repeat(if n % 33 == 0 { 4000 } else { 1 }),
            "streaming": n == 99,
        })).unwrap()).collect(),
        ..Default::default()
    };
    thread.replace(state.clone());
    let mut items = thread.display_rows();
    assert_eq!(items.len(), 100);
    assert!(!thread.thinking());

    for token in ["а", "б", "!"] {
        state.messages[99].text.push_str(token);
        let change = thread.replace(state.clone());
        let start = replace_virtual_rows(&thread, &mut items, change.stable_rows, false, true);
        assert_eq!(items.len() - start, 1);
        assert_eq!(items, thread.display_rows());
    }

    // An activity row may insert before queued content; a stable raw
    // prefix is not necessarily a stable prefix of displayed slots.
    state.messages[99].streaming = false;
    state.messages[98].id = "queued-new".into();
    state.messages[98].role = Role::User;
    let change = thread.replace(state);
    let start = replace_virtual_rows(&thread, &mut items, change.stable_rows, false, true);
    assert_eq!(start, 98);
    assert_eq!(items, thread.display_rows());
    assert!(matches!(items[98], Row::Activity));
}


pub(super) struct SavedAnchor {
    index: usize,
    id: String,
    offset: Pixels,
    raw_hint: Option<usize>,
}
type Anchor = Option<SavedAnchor>;

// Neither the movable load-more control nor the transient Activity row
// is a stable reading anchor. Prefer the next content, or the preceding
// content when Activity is the final item.
fn reading_anchor_row(items: &[Row], at: usize) -> Option<usize> {
    let has_content = |row: &Row| !matches!(row, Row::Earlier | Row::Activity);
    if has_content(items.get(at)?) {
        return Some(at);
    }
    items[at + 1..].iter().position(has_content).map(|offset| at + 1 + offset)
        .or_else(|| items[..at].iter().rposition(has_content))
}

fn reading_anchor_hint(row: &Row, id: &str) -> Option<usize> {
    // The old fallback can match an earlier UI row with this special key.
    // A wire row literally named that way must keep the fallback semantics.
    if matches!(id, "@earlier" | "@activity") {
        None
    } else {
        row.first_raw()
    }
}

fn locate_reading_anchor(
    thread: &Thread,
    items: &[Row],
    anchor: &SavedAnchor,
    stable_prefix: usize,
) -> Option<usize> {
    // The verified virtual prefix still maps to the same messages. A
    // reprojected row can often be found by raw position even when its
    // group or virtual index changed. Confirm its opaque ID first.
    (anchor.index < stable_prefix).then_some(anchor.index)
        .or_else(|| {
            thread.find_projected_row(items, anchor.raw_hint?, &anchor.id)
                .filter(|&index| index >= stable_prefix)
        })
        .or_else(|| {
            thread.find_row(&items[stable_prefix..], &anchor.id)
                .map(|relative| stable_prefix + relative)
        })
}

#[cfg(test)]
mod reading_anchor_tests {
    use super::*;
    use crate::{session::Thread, wire::{HistoryCursor, HistoryPage, State}};
    use uuid::Uuid;

    #[test]
    fn activity_moving_into_an_older_page_does_not_take_the_reading_anchor_with_it() {
        let cursor = HistoryCursor {
            watch: Uuid::from_u128(1), epoch: Uuid::from_u128(2), before: 100, text_end: None,
        };
        let message = |id: &str| serde_json::from_value(serde_json::json!({
            "id": id, "role": "user", "text": id, "streaming": false,
        })).unwrap();
        let mut thread = Thread::default();
        thread.replace(State {
            chat: "chat".into(),
            messages: vec![message("live"), message("queued-live")],
            older: Some(cursor),
            run_id: Some("running".into()),
            ..Default::default()
        });
        let before = thread.display_rows();
        let activity = before.iter().position(|row| matches!(row, Row::Activity)).unwrap();
        let saved = before[reading_anchor_row(&before, activity).unwrap()].key(&thread).to_owned();

        assert!(thread.prepend(cursor, HistoryPage {
            messages: vec![message("before"), message("queued-archived")],
            older: None, clipped: false,
        }));
        let after = thread.display_rows();
        let restored = thread.find_row(&after, &saved).unwrap();
        let new_activity = after.iter().position(|row| matches!(row, Row::Activity)).unwrap();
        assert!(new_activity < restored);
        assert_eq!(after[restored].key(&thread), "queued-live");
    }

    #[test]
    fn regrouped_rows_use_raw_hint_but_moved_or_missing_ids_use_the_old_lookup() {
        let tool = |id: &str| serde_json::from_value(serde_json::json!({
            "id": id, "role": "tool", "text": "answer", "streaming": false,
            "tool_layout": {"chain":"same"}
        })).unwrap();
        let mut thread = Thread::default();
        thread.replace(State {
            messages: vec![tool("one"), tool("two"), tool("three")],
            ..Default::default()
        });
        let id = "two";
        let mut anchor = SavedAnchor {
            index: 1,
            id: id.into(),
            offset: px(19.),
            raw_hint: reading_anchor_hint(&Row::Tools(1..2, OnceCell::new()), id),
        };
        let items = thread.display_rows();
        assert_eq!(anchor.raw_hint, Some(1));
        assert_eq!(locate_reading_anchor(&thread, &items, &anchor, 0), Some(0));

        thread.rows.swap(1, 2);
        let mut items = Vec::new();
        thread.for_each_display_row_from(0, false, false, None, |row| items.push(row));
        assert_eq!(locate_reading_anchor(&thread, &items, &anchor, 0), Some(2));
        anchor.id = "missing".into();
        assert_eq!(locate_reading_anchor(&thread, &items, &anchor, 0), None);
        assert_eq!(anchor.offset, px(19.));
    }

    #[test]
    fn reserved_control_key_does_not_turn_into_a_new_hint() {
        let mut thread = Thread::default();
        thread.rows.push_back(serde_json::from_str(
            r#"{"id":"@earlier","role":"user","text":"visible","streaming":false}"#,
        ).unwrap());
        let item = Row::Message(0);
        let id = item.key(&thread);
        let anchor = SavedAnchor {
            index: 1,
            id: id.into(),
            offset: px(0.),
            raw_hint: reading_anchor_hint(&item, id),
        };
        assert_eq!(anchor.raw_hint, None);
        assert_eq!(locate_reading_anchor(&thread, &[Row::Earlier, item], &anchor, 0), Some(0));
    }

    #[test]
    fn anchor_skips_both_synthetic_rows_and_falls_back_from_trailing_activity() {
        assert_eq!(reading_anchor_row(&[Row::Earlier], 0), None);
        assert_eq!(reading_anchor_row(&[Row::Activity], 0), None);
        assert_eq!(reading_anchor_row(&[Row::Earlier, Row::Activity, Row::Message(0)], 0), Some(2));
        assert_eq!(reading_anchor_row(&[Row::Earlier, Row::Message(0), Row::Activity], 2), Some(1));
        assert_eq!(reading_anchor_row(&[Row::Message(0), Row::Activity, Row::Message(1)], 0), Some(0));
    }
}

impl Chat {
    // IDs only: never reuse a paging cursor or a virtual row from a retired watch.
    pub(super) fn remember_place(&mut self) {
        if self.active.as_deref() != Some(self.thread.tail.chat.as_str()) { return; }
        // While paging back to a saved place, the visible tail is temporary.
        // Keep the original target unless a gesture already cancelled it.
        let place = if let Some((anchor, _)) = self.returning.take() {
            Some(anchor)
        } else if !self.ready {
            return;
        } else if self.show_jump && !self.list.is_following_tail() {
            self.anchor()
        } else {
            None
        };
        crate::session_catalog::save_bookmark(&mut self.bookmarks, &self.thread.tail.chat, place);
    }

    // Reuse the existing validated page stream. New gestures win over automatic
    // restoration, and a second clipboard action supersedes the pending copy.
    pub(super) fn continue_read(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.pager.loading.is_some() { return; }
        let older = self.thread.previous().filter(|c| self.pager.failed != Some(*c)
            && self.ready && self.document.is_none() && self.link.is_some());
        if let Some((anchor, budget)) = self.returning.take() {
            if let Some(item_ix) = locate_reading_anchor(&self.thread, &self.items, &anchor, 0) {
                self.thread.begin_reading();
                self.list.pause_following_tail();
                self.list.scroll_to(ListOffset { item_ix, offset_in_item: anchor.offset });
            } else if budget > 0 && older.is_some() {
                self.returning = Some((anchor, budget - 1));
            }
        }
        if let Some((id, budget, since)) = self.copying.take() {
            if !w.is_window_active() || self.child.is_some() {
                self.receipts.clear_if(&["Загружаю начало ответа…"]);
                return;
            }
            if since.elapsed() >= Duration::from_secs(8) {
                self.show_action("Ответ не скопирован: загрузка заняла слишком много времени.", cx);
                return;
            }
            let Some(end) = self.thread.rows.iter().rposition(|r| r.id == id && r.turn.is_some()) else {
                self.show_action("Ответ не скопирован: история изменилась.", cx);
                return;
            };
            let (text, partial) = self.thread.answer_with_coverage(end);
            if partial && budget > 0 && older.is_some() {
                self.copying = Some((id, budget - 1, since));
            } else {
                self.receipts.clear_if(&["Загружаю начало ответа…"]);
                if text.is_empty() {
                    self.show_action("Текст ответа недоступен в показанной истории.", cx);
                } else {
                    self.copy(text, key(&id, usize::MAX), partial, cx);
                }
            }
        }
        if let Some(cursor) = older && (self.returning.is_some() || self.copying.is_some()) {
            self.load_earlier(cursor, HistoryLoad::Auto, w, cx);
        }
    }

    pub(super) fn reset_transcript(&mut self) {
        self.returning = None;
        self.copying = None;
        self.held_pan = None;
        self.tool_pages.clear();
        self.invalidate_scroll_preload();
        self.thread = Thread::default();
        self.providers = None;
        self.picker_supported = false;
        self.blocked = false;
        *self.model_search.get_mut() = Default::default();
        self.context_chart.clear();
        self.thinking = None;
        self.panel_layer = Layer::default();
        self.jump_layer = Layer::default();
        self.show_jump = false;
        self.glide = None;

        self.disclosures = Default::default();
        self.archived_tool_status.retain_prefix(0);
        // This visit is gone. Do not keep the long list's backing allocation
        // while another chat is opening or the phone has been forgotten.
        self.items = Vec::new();
        *self.markdown.get_mut() = Default::default();
        self.list.reset(0);
    }

    fn invalidate_scroll_preload(&self) {
        self.pan.take();
        self.scroll_revision.set(self.scroll_revision.get().wrapping_add(1));
    }

    // The input handler can outlive the painted rows. A history reply can
    // shift the whole list between two samples of the very same swipe.
    fn pan_transcript(&mut self, visit: u64, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.visit != visit || self.items.is_empty() || self.child.is_some() || self.panel.is_some() {
            return;
        }
        self.returning = None;
        // GPUI sends a zero-distance start when a contact catches a fling.
        // Stop its leftover frame budget even when the new finger stays still.
        if matches!(event.touch_phase, TouchPhase::Started | TouchPhase::Cancelled) {
            self.held_pan = None;
            self.pan.take();
        }
        let dy = event.delta.pixel_delta(px(20.)).y;
        if dy == px(0.) || event.touch_phase == TouchPhase::Cancelled {
            return;
        }
        self.held_pan = None;
        self.scroll_revision.set(self.scroll_revision.get().wrapping_add(1));
        self.glide = None;
        if dy > px(0.) {
            self.list.pause_following_tail();
        }
        if !self.list.is_following_tail() {
            self.thread.begin_reading();
        }
        self.pager.scrolled();
        let mut pan = self.pan.get();
        pan.push(dy.into());
        self.pan.set(pan);
        cx.notify();
    }

    fn preload(&mut self, fits: bool, older: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready || self.panel.is_some() || self.selected.is_some() {
            return;
        }
        let Some(cursor) = self.thread.previous().filter(|&c| {
            if fits { self.pager.can_fill(c) } else { self.pager.automatic(c) }
        }) else {
            return;
        };
        let at = self.list.logical_scroll_top();
        if crate::scroll::near_history(
            at.item_ix, at.offset_in_item.into(), self.list.viewport_bounds().size.height.into(), older,
        ) {
            self.load_earlier(cursor, HistoryLoad::Auto, w, cx);
        }
    }
    pub(super) fn scroll_to_live(&mut self, cx: &App) {
        self.returning = None;
        self.held_pan = None;
        self.pan.take();
        if motion::moves(cx) && !self.disclosures.active() {
            let viewport = self.list.viewport_bounds();
            // A measured last row alone is insufficient: there may be an
            // unmeasured gap between the viewport and an old tail layout.
            let start = self.list.logical_scroll_top().item_ix;
            let end = self.list.item_count();
            if end.saturating_sub(start) <= 64
                && let Some(last) = end.checked_sub(1)
                && let Some(bounds) = self.list.bounds_for_item(last)
                && let Some(glide) = Glide::new(
                    (bounds.bottom() - viewport.bottom()).into(),
                    viewport.size.height.into(),
                    self.scroll_revision.get(),
                    Instant::now(),
                )
                && (start..last).all(|i| self.list.bounds_for_item(i).is_some())
            {
                self.list.pause_following_tail();
                self.glide = Some(glide);
                return;
            }
        }
        self.return_to_live();
    }

    pub(super) fn advance_glide(&mut self, w: &Window, cx: &App) {
        let Some(mut glide) = self.glide.take() else { return };
        if self.panel.is_some() || self.selected.is_some() || self.disclosures.active() {
            return;
        }
        match glide.step(self.scroll_revision.get(), motion::moves(cx), Instant::now()) {
            Step::Scroll(delta) => {
                self.list.scroll_by(px(delta));
                self.glide = Some(glide);
                w.request_animation_frame();
            }
            // Only commit the jump and retire reading history after the last
            // frame, so a touch can interrupt without losing the anchor.
            Step::Finish => self.return_to_live(),
            Step::Cancel => {}
        }
    }

    pub(super) fn return_to_live(&mut self) {
        self.returning = None;
        self.held_pan = None;
        self.copying = None;
        self.glide = None;

        self.invalidate_scroll_preload();
        self.pager.stay_live();
        if self.thread.release_reading() {
            self.prefetch_history();
            // Old disclosure clocks can pause following again on the first
            // frame after this jump. Rebuild settled rows for the new view.
            self.disclosures = Default::default();
            let live = self.thread.rows.iter()
                .filter(|row| matches!(row.role, Role::Assistant))
                .map(|row| row.text.as_str());
            self.markdown.get_mut().retain_live(live);
            self.refresh_rows(None, false);
        }
        self.jump_latest();
    }

    pub(super) fn jump_latest(&self) {
        self.pan.take();
        if self.look.autoscroll {
            self.list.set_follow_mode(FollowMode::Tail);
        } else {
            self.list.set_follow_mode(FollowMode::Normal);
            self.list.scroll_to_end();
        }
    }
    fn visible_anchor(&self) -> Option<(ListOffset, &Row)> {
        let mut at = self.list.logical_scroll_top();
        let item_ix = reading_anchor_row(&self.items, at.item_ix)?;
        if item_ix != at.item_ix {
            // If a loading control is still visible, the first real row
            // starts *below* the top. Backfill the same strip after prepend.
            let offset_in_item = self.list.bounds_for_item(item_ix)
                .map_or(px(0.), |b| self.list.viewport_bounds().top() - b.top());
            at = ListOffset { item_ix, offset_in_item };
        }
        Some((at, self.items.get(item_ix)?))
    }

    pub(super) fn anchor(&self) -> Anchor {
        let (at, item) = self.visible_anchor()?;
        let id = item.key(&self.thread);
        Some(SavedAnchor {
            index: at.item_ix,
            id: id.to_owned(),
            offset: at.offset_in_item,
            raw_hint: reading_anchor_hint(item, id),
        })
    }

    pub(super) fn anchor_after_prepend(&self, added: usize) -> Anchor {
        let mut anchor = self.anchor()?;
        anchor.raw_hint = self.items.get(anchor.index)?.first_raw().and_then(|raw| raw.checked_add(added));
        Some(anchor)
    }

    pub(super) fn replace(
        &mut self,
        state: wire::State,
        reset: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = (!reset && !self.list.is_following_tail())
            .then(|| self.anchor())
            .flatten();
        self.context_chart
            .update(self.thread.tail.context.as_ref(), state.context.as_ref());
        self.sync_activity(&state, reset, cx);
        if reset {
            self.glide = None;
            self.jump_layer = Layer::default();
            self.show_jump = false;
            self.disclosures = Default::default();
        }
        let had_activity = self.thread.thinking();
        let change = self.thread.replace_and_measure(state, !reset);
        if !change.same_request {
            if self.panel == Some(Panel::Request) {
                self.dismiss(w, cx);
            }
            self.request_draft = Draft::default();
            self.question = 0;
        }
        self.markdown.get_mut().retain_live_answer(
            self.thread.live_answer().map(|row| row.text.as_str()),
        );
        let stable = if reset { 0 } else { change.stable_rows };
        self.archived_tool_status.retain_prefix(stable);
        self.refresh_rows_from(anchor, false, stable, had_activity);
        if reset {
            self.jump_latest();
        }
    }
    pub(super) fn remeasure_tool_detail(&mut self, row: &str, cx: &Context<Self>) {
        let Some(index) = self.disclosures.tool_detail_arrived(
            &self.thread, &self.items, row, motion::moves(cx), Instant::now(),
        ) else { return };
        self.list.pause_following_tail();
        let anchor = self.visible_anchor().map(|(at, _)| at);
        self.list.remeasure_items(index..index + 1);
        if let Some(at) = anchor {
            self.list.scroll_to(at);
        }
    }

    pub(super) fn refresh_empty_history_page(&mut self, manual: bool) {
        // An automatic read can finish after the reader has resumed tail
        // following. With no added content it must not break that mode.
        let keep_following = !manual && self.list.is_following_tail();
        // The validated page only advanced the older cursor. Keep the
        // measured heights except for rows whose position changes their style.
        if !matches!(self.items.first(), Some(Row::Earlier))
            || self.list.item_count() != self.items.len()
        {
            let anchor = if keep_following { None } else { self.anchor() };
            self.refresh_rows(anchor, !keep_following);
            return;
        }
        let anchor = self.visible_anchor().map(|(at, _)| at);
        let removed = !self.thread.has_earlier_row();
        if removed {
            self.items.remove(0);
            self.list.splice(0..1, 0);
            self.disclosures.remove_leading_row();
            if !self.items.is_empty() {
                // The old second row now gets the first row's larger padding.
                self.list.remeasure_items(0..1);
            }
        } else {
            self.list.remeasure_items(0..1);
        }
        if keep_following {
            return;
        }
        self.list.pause_following_tail();
        self.list.scroll_to(
            anchor
                .map(|mut at| {
                    at.item_ix -= usize::from(removed);
                    at
                })
                .unwrap_or(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                }),
        );
    }

    pub(super) fn reproject_tool_rows(&mut self) {
        let follows_tail = self.list.is_following_tail();
        let anchor = (!follows_tail).then(|| self.anchor()).flatten();
        self.disclosures = Default::default();
        self.refresh_rows(anchor, false);
        if follows_tail {
            self.jump_latest();
        }
    }

    pub(super) fn refresh_rows(&mut self, anchor: Anchor, prepend: bool) {
        self.archived_tool_status.retain_prefix(0);
        self.refresh_rows_from(anchor, prepend, 0, false);
    }

    pub(super) fn refresh_prepended_rows(&mut self, anchor: Anchor, added: usize) {
        self.archived_tool_status.shift_after_prepend(added, self.thread.retained_history_rows());
        let old_len = self.items.len();
        let old_control = usize::from(matches!(self.items.first(), Some(Row::Earlier)));
        if !self.thread.prepend_projected_rows(&mut self.items, added, self.look.compact_tools) {
            self.refresh_rows_from(anchor, true, 0, false);
            return;
        }
        if self.list.item_count() != old_len || self.disclosures.needs_remeasure() {
            self.finish_rows_refresh(anchor, true, 0);
            return;
        }

        // The projector proved that the complete old content suffix is
        // unchanged. Insert the new slots at the head, instead
        // of invalidating every archived item from the beginning again.
        let inserted = self.items.len() - (old_len - old_control);
        self.list.splice(0..old_control, inserted);
        let seam_end = if matches!(self.thread.rows[added - 1].role, Role::User) {
            // The first old content row now follows a user message. An
            // activity indicator can precede it but has no raw row itself.
            inserted + 1 + usize::from(matches!(self.items.get(inserted), Some(Row::Activity)))
        } else if old_control == 0 && inserted > 0 {
            // The previous first item loses its extra top padding.
            inserted + 1
        } else {
            inserted
        };
        if seam_end > inserted {
            self.list.remeasure_items(inserted..seam_end);
        }
        self.finish_reading_prepend(anchor, 0);
    }

    fn refresh_rows_from(
        &mut self,
        anchor: Anchor,
        prepend: bool,
        stable: usize,
        had_activity: bool,
    ) {
        let start = replace_virtual_rows(
            &self.thread, &mut self.items, stable, had_activity, self.look.compact_tools,
        );
        self.finish_rows_refresh(anchor, prepend, start);
    }

    fn finish_rows_refresh(&mut self, anchor: Anchor, prepend: bool, start: usize) {
        let size = self.items.len();
        let old = self.list.item_count();
        if old != size {
            let at = size.min(old);
            self.list.splice(at..old, size - at);
        }
        // Known tool positions in the unchanged prefix only invalidate
        // their own slots. Rebuilt rows still invalidate a whole suffix.
        let list = &self.list;
        let mut measure_at = self.disclosures.remeasure(start, |row| list.remeasure_items(row..row + 1));
        // Even a retained suffix boundary can gain or lose the reading gap.
        if old != size {
            measure_at = measure_at.min(old.min(size).saturating_sub(1));
        }
        if measure_at > 0 && matches!(self.items.first(), Some(Row::Earlier)) {
            // Its loading/retry label is independent of the message rows.
            self.list.remeasure_items(0..1);
        }
        if measure_at < size {
            self.list.remeasure_items(measure_at..size);
        }
        if prepend {
            self.finish_reading_prepend(anchor, start);
        } else {
            self.restore_anchor(anchor, start);
        }
    }

    fn finish_reading_prepend(&self, anchor: Anchor, stable_prefix: usize) {
        self.list.pause_following_tail();
        if !self.restore_anchor(anchor, stable_prefix) {
            self.list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(0.),
            });
        }
    }

    fn restore_anchor(&self, anchor: Anchor, stable_prefix: usize) -> bool {
        if let Some(anchor) = anchor
            && let Some(n) = locate_reading_anchor(&self.thread, &self.items, &anchor, stable_prefix)
        {
            self.list.scroll_to(ListOffset {
                item_ix: n,
                offset_in_item: anchor.offset,
            });
            true
        } else {
            false
        }
    }
    fn observe_jump(&mut self, visit: u64, below: bool, cx: &mut Context<Self>) {
        if self.visit == visit && self.show_jump != below {
            self.show_jump = below;
            cx.notify();
        }
    }

    pub(super) fn jump_from_rendered_visit(&mut self, visit: u64, cx: &mut Context<Self>) {
        if self.visit == visit {
            self.scroll_to_live(cx);
            cx.notify();
        }
    }

    pub(super) fn transcript(&self, jump_frame: Option<Frame<()>>, w: &Window, cx: &Context<Self>) -> AnyElement {
        let mut pan = self.pan.get();
        let step = pan.step();
        self.pan.set(pan);
        let transcript = list(
            self.list.clone(),
            cx.processor(|chat, i, w, cx| chat.render_row(i, w, cx)),
        )
        .with_frame_step(px(step))
        .flex_1()
        .min_h_0()
        .w_full();
        // Observe the actual last row after layout (also on IME resize and
        // disclosure frames). The scrollbar only knows measured row heights.
        let list = self.list.clone();
        let view = cx.weak_entity();
        let shown = self.show_jump;
        let visit = self.visit;
        // A real scroll can keep paging after passive archive fill stops.
        let revision = self.scroll_revision.get();
        let cursor = if step != 0. { self.thread.previous() } else { self.thread.prefetch_cursor() };
        let fill = cursor.filter(|&c| {
            self.ready && self.panel.is_none() && self.selected.is_none() && self.pager.can_fill(c)
        });
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .on_scroll(cx.listener(move |chat, event, _, cx| chat.pan_transcript(visit, event, cx)))
            .child(transcript)
            .child(fades::chat(self.list.clone()))
            .on_children_prepainted(move |_, w, cx| {
                let viewport = list.viewport_bounds();
                let below = viewport.size.height > px(0.)
                    && list.item_count().checked_sub(1).is_some_and(|last| {
                        list.bounds_for_item(last)
                            .is_none_or(|b| b.bottom() > viewport.bottom() + px(1.))
                    });
                // A page of 100 wire records may be only one folded chain.
                // Measure the actual viewport, not the number of rendered or
                // speculative rows. Recheck the watch after the layout pass.
                let top = list.logical_scroll_top();
                let at_head = top.item_ix == 0 && top.offset_in_item <= px(1.);
                let fits = !below && at_head;
                let stop = pan.more() && if step > 0. { at_head } else { !below };
                if pan.more() && !stop {
                    w.request_animation_frame();
                }
                let fill = fill.filter(|_| viewport.size.height > px(0.)
                    && crate::scroll::near_history(top.item_ix, top.offset_in_item.into(),
                        viewport.size.height.into(), step > 0.));
                if below != shown || fill.is_some() || stop {
                    let view = view.clone();
                    w.defer(cx, move |w, cx| {
                        let _ = view.update(cx, |chat, cx| {
                            if chat.visit != visit { return; }
                            chat.observe_jump(visit, below, cx);
                            if chat.scroll_revision.get() != revision { return; }
                            if fill.is_some() && chat.thread.previous() == fill {
                                chat.preload(fits, step > 0., w, cx);
                            }
                            if stop {
                                let rest = chat.pan.take();
                                if step > 0. && let Some(cursor) = chat.pager.loading
                                    && chat.thread.previous() == Some(cursor) {
                                    chat.held_pan = Some(crate::scroll::HeldPan::new(cursor, revision, rest));
                                }
                            }
                        });
                    });
                }
            })
            .when_some(jump_frame, |body, frame| {
                let jump = button("jump-latest", "К последним сообщениям")
                    .child(
                        row()
                            .size(px(32.))
                            .rounded_full()
                            .bg(rgb(theme().field))
                            .justify_center()
                            .child(motion::jump_icon(self, frame)),
                    )
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        chat.jump_from_rendered_visit(visit, cx);
                    }));
                body.child(
                    row()
                        .absolute()
                        .bottom(px(4.))
                        .w_full()
                        .justify_center()
                        .child(motion::surface(jump, frame, 5., cx)),
                )
            })
            .when(self.panel.is_none(), |d| {
                d.children(self.receipt(cx).map(|note| {
                    shared::chat_toast(w).child(note.w_full().p_0())
                }))
            })
            .into_any_element()
    }
    fn render_row(&self, i: usize, w: &Window, cx: &Context<Self>) -> AnyElement {
        let item = &self.items[i];
        let raw = item.first_raw();
        let after_user = raw.and_then(|n| n.checked_sub(1))
            .is_some_and(|n| matches!(self.thread.rows[n].role, Role::User));
        let spacing = match item {
            Row::Tools(..) => spacing::TOOL_SPACING,
            Row::Message(n) => match self.thread.rows[*n].role {
                Role::Assistant => spacing::ANSWER_SPACING,
                Role::User => spacing::USER_SPACING,
                _ => spacing::NOTE_SPACING,
            },
            _ => spacing::NOTE_SPACING,
        }.after_user(after_user);
        let tail_gap = if i + 1 == self.items.len() { spacing::INPUT_GAP } else { 0. };
        let mut body = shared::chat_column(col(), w)
            .text_size(px(self.chat_size()))
            .line_height(px(self.chat_size() * 1.5))
            .pt(px(spacing.top_px(i == 0 && !self.thread.has_earlier_row())))
            .pb(px(spacing.bottom_px() + tail_gap));
        let end =
            match item {
                Row::Earlier => {
                    let mut top = col().items_center();
                    if let Some(cursor) = self.thread.previous() {
                        let loading = self.pager.history_button_loading(cursor);
                        let label = if loading {
                            "Загрузка…"
                        } else if self.pager.failed == Some(cursor) {
                            if self.pager.stale {
                                "История изменилась · Обновить"
                            } else {
                                "Повторить загрузку"
                            }
                        } else if cursor.text_end.is_some() {
                            "Загрузить начало сообщения"
                        } else {
                            "Загрузить предыдущие сообщения"
                        };
                        top = top.child(
                            action("older", label)
                                .bg(rgb(theme().surface))
                                .rounded(self.corners() * 0.5)
                                .text_size(px(14.))
                                .when(!loading, |d| {
                                    d.on_click(cx.listener(move |chat, _, w, cx| {
                                        chat.load_earlier(cursor, HistoryLoad::Tap, w, cx);
                                    }))
                                }),
                        );
                    }
                    if self.thread.clipped {
                        top = top.child(small().child("Часть истории доступна только на ПК"));
                    }
                    return body.child(top).into_any_element();
                }
                Row::Activity => {
                    return body.child(self.activity_footer(i, cx)).into_any_element();
                }
                Row::Tools(range, status) => {
                    body = body.child(self.tools(i, range.clone(), status, cx));
                    range.end - 1
                }
                Row::Message(n) => {
                    let m = &self.thread.rows[*n];
                    let k = key(&m.id, 0);
                    body =
                        match m.role {
                            Role::User => {
                                let queue = crate::session::queued_text(m);
                                let mut user = col().items_end().gap_0p5();
                                let text: SharedString = match queue {
                                    Some((_, text)) => match queued_preview(text) {
                                        std::borrow::Cow::Borrowed(preview) => preview.into(),
                                        std::borrow::Cow::Owned(preview) => preview.into(),
                                    },
                                    None => m.text.as_str().into(),
                                };
                                if !text.is_empty() {
                                    user = user.child(shared::user_surface(
                                        ("bubble", k).into(), rgb(theme().field).into(), rgb(theme().ink).into(), self.corners(),
                                    ).child(self.selectable(k, text, vec![], cx)));
                                }
                                if let Some((label, _)) = queue {
                                    user = user.child(self.queue_footer(*n, k, label, cx));
                                } else if history::source(&m.id) == m.id {
                                    // Prefix pages are separate virtual rows, not separate prompts.
                                    user = user.children(self.user_footer(*n, m, k, cx));
                                }
                                body.child(user)
                            }
                            _ => {
                                let text = if matches!(m.role, Role::Assistant) {
                                    self.answer(m, cx)
                                } else if matches!(m.role, Role::System) {
                                    let text = SharedString::from(m.text.as_str());
                                    let visit = self.visit;
                                    surfaces::feedback::system_note(rgb(theme().dim).into())
                                        .line_height(px(18.))
                                        .child(div().id(("system-note", k)).role(gpui::Role::Button)
                                            .aria_label("Скопировать системное сообщение")
                                            .child(self.selectable(k, text.clone(), vec![], cx))
                                            .on_click(cx.listener(move |chat, _, _, cx| {
                                                if chat.visit == visit && chat.selected.is_none() && chat.panel.is_none() {
                                                    cx.stop_propagation();
                                                    chat.copy(text.to_string(), k, false, cx);
                                                    chat.show_action(crate::primitives::feedback::COPIED, cx);
                                                }
                                            })))
                                } else {
                                    small().child(self.selectable(k, m.text.as_str(), vec![], cx))
                                };
                                body.child(text.when(m.outside_context, |text| {
                                    text.relative().opacity(shared::OUTSIDE_CONTEXT_OPACITY)
                                        .child(div().absolute().top_1().right(px(-13.)).child(icon("archive", 12., theme().quiet)))
                                }))
                            }
                        };
                    *n
                }
            };
        let message = &self.thread.rows[end];
        if let Some(t) = &message.turn {
            let caption = self.look.caption(message.timestamp_ms, t);
            let id = message.id.clone();
            let k = key(&id, usize::MAX);
            let visit = self.visit;
            let copyable = match item {
                Row::Tools(range, _) => self.thread.tools_footer_has_answer(range),
                _ => self.thread.has_answer(end),
            };
            if copyable || !caption.is_empty() {
                body = body.child(
                    self.turn_line()
                        .mt_1()
                        .when(copyable, |d| d.child(
                            self.turn_copy_button(("copy", k), "Скопировать текст ответа")
                                .child(if self.copied.is_some_and(|(id, _)| id == k) {
                                    icon("check", 16., theme().success)
                                } else {
                                    icon("copy", 16., theme().dim)
                                })
                                .on_click(cx.listener(move |chat, _, w, cx| {
                                    chat.copy_visible_answer(visit, end, &id, w, cx);
                                })),
                        ))
                        .child(small().text_xs().px_1().min_w_0().truncate().child(if self.copied == Some((k, true)) {
                            "Скопирована часть ответа".to_owned()
                        } else {
                            caption
                        })),
                );
            }
        }
        body.into_any_element()
    }
    fn turn_line(&self) -> Div {
        shared::turn_line().when(self.look.large_rows, |d| d.h(px(self.look.rows().picker)))
    }

    // A 20px icon cell with a wider clipboard hit target. Do not collapse
    // neighbouring queue actions or the controls inside code blocks.
    fn turn_copy_button(&self, id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
        self.copy_button(id, label).when(!self.look.large_rows, |d| d.mx(px(-11.)))
    }

    // Keep the clipboard hitbox wide without forcing the whole footer
    // to the height of a toolbar button.
    fn copy_button(&self, id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
        button(id, label).min_h(px(self.look.rows().picker))
            .rounded(self.control_radius())
    }

    fn queue_footer(&self, index: usize, k: usize, label: &'static str, cx: &Context<Self>) -> Div {
        use crate::wire::QueueOp;
        let mut footer = row().justify_end().child(small().line_height(px(20.)).child(label));
        let Some((id, control, text)) = self.thread.queue_entry(index) else { return footer; };
        let visit = self.visit;
        let enabled = !self.pending && !self.picking && self.ready && self.link.is_some();
        let action = |key: &'static str, name: &'static str, glyph: &'static str, op: QueueOp, available: bool| {
            self.copy_button((key, k), name).min_w(px(self.look.rows().picker))
                .child(icon(glyph, 15., theme().dim))
                .when(!enabled || !available, |b| b.opacity(0.42))
                .when(enabled && available, |b| b.on_click(cx.listener(move |chat, _, w, cx| {
                    cx.stop_propagation();
                    if chat.visit == visit && chat.panel.is_none() {
                        chat.query(Query::Do(Action::Queue(id, op)), w, cx);
                    }
                })))
        };
        if control.retained {
            footer = footer.child(action("resend-queue", "Отправить черновик", "arrow-up",
                QueueOp::Resend, self.thread.tail.run_id.is_none()));
        }
        let edit = if control.editable { "Вернуть в поле для редактирования" }
            else { "Редактирование доступно на компьютере" };
        let discard = if control.retained { "Удалить черновик" } else { "Убрать из очереди" };
        footer.child(action("edit-queue", edit, "pencil", QueueOp::Edit { bytes: text.len() }, control.editable))
            .child(action("discard-queue", discard, "x", QueueOp::Discard, true))
    }

    fn user_footer(&self, index: usize, m: &Message, k: usize, cx: &Context<Self>) -> Option<Div> {
        let copyable = !m.text.trim_start().is_empty();
        let caption = if self.copied == Some((k, true)) {
            "Скопирована часть сообщения".to_owned()
        } else {
            self.look.local_time(m.timestamp_ms).unwrap_or_default()
        };
        if !copyable && caption.is_empty() {
            return None;
        }
        let visit = self.visit;
        Some(self.turn_line().w_full().min_w_0().justify_end()
            .when(copyable, |footer| {
                let id = m.id.clone();
                footer.child(
                    self.turn_copy_button(("copy-user", k), "Копировать сообщение")
                        .child(if self.copied.is_some_and(|(id, _)| id == k) {
                            icon("check", 16., theme().success)
                        } else {
                            icon("copy", 16., theme().dim)
                        })
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            if chat.visit == visit && chat.panel.is_none()
                                && let Some((text, partial)) = user_copy(&chat.thread, index, &id)
                            {
                                chat.copy(text, k, partial, cx);
                            }
                        })),
                )
            })
            .when(!caption.is_empty(), |footer| {
                footer.child(small().text_xs().px_1().min_w_0().truncate().child(caption))
            }))
    }

    fn toggle_tool(
        &mut self,
        target: ToolDisclosure<'_>,
        visit: u64,
        index: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.visit != visit || self.panel.is_some() {
            return false;
        }
        // History can prepend or merge groups between paint and dispatch.
        // Remeasure the current matching row, never its old neighbor.
        let matches = |row: &Row| target.matches(row, &self.thread);
        let index = if self.items.get(index).is_some_and(&matches) {
            index
        } else if let Some(current) = self.items.iter().position(matches) {
            current
        } else {
            return false;
        };
        let id = target.key();
        let open = target.toggle(&mut self.thread, &self.items[index], self.look.compact_tools);
        self.list.pause_following_tail();
        if !open { self.tool_pages.remove(id); }
        let play = motion::moves(cx);
        // The chevron follows open immediately, independently of body height.
        let deferred = matches!(target, ToolDisclosure::Row(_))
            && self.disclosures.defer_tool(&self.thread, id, play && self.ready);
        if play && !deferred {
            // One tool/block ID belongs to one virtual row. A chain key
            // can appear in multiple groups, so keep its suffix fallback.
            let exact = !matches!(target, ToolDisclosure::Group { .. });
            self.disclosures.toggle_at(id, open, Instant::now(), index, exact);
        }
        // Reflow only this virtual row. Preserve the reader's absolute offset
        // instead of shifting the whole list proportionally with its height.
        if index < self.list.item_count() {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
        open
    }
    // One caption for calls, children, summaries and collapsed chains.
    // render_row owns the outside edges; only expanded siblings need a gap.
    fn tool_line(&self, id: impl Into<ElementId>, title: SharedString) -> Stateful<Div> {
        row().id(id).aria_label(title).w_full().min_w_0().flex_none()
            .min_h(px(self.look.rows().disclosure))
            .gap_2().text_sm().line_height(px(crate::control_metrics::CAPTION_LINE))
            .text_color(rgb(theme().dim)).active(|d| d.text_color(rgb(theme().ink)))
    }

    fn summary_row(&self, index: usize, m: &Message, grouped: bool, cx: &Context<Self>) -> Div {
        let k = key(&m.id, 0);
        let active = m.streaming && self.thread.busy() && self.ready;
        let glyph = if active {
            motion::spinner(12., theme().quiet).into_any_element()
        } else {
            icon("brain", 12., theme().quiet).into_any_element()
        };
        let wrap = col().w_full().min_w_0().text_color(rgb(theme().dim))
            .when(grouped, |d| d.pl_4())
            .when(m.outside_context, |d| d.opacity(shared::OUTSIDE_CONTEXT_OPACITY));
        if let Some(label) = crate::transcript_actions::summary(&m.text, m.streaming) {
            return wrap.child(row().items_start().min_w_0().gap_2()
                .text_sm().line_height(px(crate::control_metrics::CAPTION_LINE))
                .child(row().flex_none().h_5().child(glyph))
                .child(self.selectable(k, label, vec![], cx).min_w_0().flex_1())
                .when(m.outside_context, |d| d.child(icon("archive", 13., theme().quiet))));
        }
        let open = self.thread.open.contains(&m.id);
        let progress = self.disclosures.progress(&m.id, open, Instant::now());
        let visit = self.visit;
        let id = m.id.clone();
        let label = SharedString::new_static("Рассуждения");
        let header = self.tool_line(("reasoning", k), label.clone())
            .child(glyph).child(label)
            .when(m.outside_context, |d| d.child(icon("archive", 13., theme().quiet)))
            .child(motion::chevron(("summary-chevron", k), open, 14., cx))
            .on_click(cx.listener(move |chat, _, _, cx| {
                chat.toggle_tool(ToolDisclosure::Row(&id), visit, index, cx);
            }));
        wrap.child(header).when(open || progress.is_some(), |d| {
            d.child(motion::reveal(("summary-details", k), progress, self.answer(m, cx).pl_3().pt_1()))
        })
    }

    fn tools(
        &self, index: usize, r: Range<usize>, status: &OnceCell<ToolGroup>, cx: &Context<Self>,
    ) -> Div {
        let visit = self.visit;
        let now = Instant::now();
        let rows = self.thread.rows.range(r.clone());
        let mut activity = self.tool_activity(index, cx);
        let compact = if let Some(chain) = tool_header(&self.thread, &r) {
            let id = format!("chain:{chain}");
            let member = self.thread.rows[r.start].id.clone();
            let open = self.thread.open.contains(&id);
            let group = key(&id, 0);
            let progress = self.disclosures.progress(&id, open, now);
            let status = *status.get_or_init(|| self.archived_tool_status.status(&self.thread, r.clone()));
            let members = status.members(r.len());
            let (glyph, color) = status_icon(status.status, self.ready || self.demo);
            let header = self.tool_line(("chain", group), SharedString::new_static("Вызовы инструментов"))
                .child(status_glyph(glyph, color))
                .children(activity.header.take())
                .child(div().min_w_0().truncate().child(shared::tool_count(members.calls(), members.summaries)))
                .when(!open && status.has_excluded(), |header| {
                    header.child(icon("archive", 13., theme().quiet))
                        .when(status.all_excluded(), |h| h.opacity(shared::OUTSIDE_CONTEXT_OPACITY))
                })
                .children(activity.clock.take())
                .child(motion::chevron("group-chevron", open, 14., cx))
                .on_click(cx.listener(move |chat, _, _, cx| {
                    chat.toggle_tool(
                        ToolDisclosure::Group { key: &id, member: &member },
                        visit,
                        index,
                        cx,
                    );
                }));
            let chain = col().child(header);
            if !open && progress.is_none() {
                return chain;
            }
            Some((chain, group, progress))
        } else {
            None
        };
        let mut contents = col().w_full().min_w_0().when(compact.is_some(), |d| {
            let edges = spacing::TOOL_SPACING;
            let top = edges.top_px(false);
            d.pt(px(top)).gap(px(top + edges.bottom_px()))
        });
        for (raw, m) in r.clone().zip(rows) {
            let Some(depth) = crate::transcript_actions::tool_depth(&self.thread, raw, r.start) else { continue };
            if matches!(m.role, Role::Reasoning) {
                contents = contents.child(self.summary_row(index, m, compact.is_some(), cx));
                continue;
            }
            let (glyph, color) = status_icon(ToolStatus::for_message(m), self.ready || self.demo);
            let layout = m.tool_layout.as_ref();
            if let Some(handle) = m.child.clone() {
                let label = SharedString::from(handle.title.as_str());
                // Same status / caption / chevron order as a Desktop child.
                let entry = self.tool_line(("child", key(&m.id, 0)), label.clone())
                    .when(compact.is_some(), |d| d.pl_4())
                    .child(status_glyph(glyph, color))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(label))
                    .when(m.outside_context, |d| d.child(icon("archive", 13., theme().quiet)).opacity(shared::OUTSIDE_CONTEXT_OPACITY))
                    .child(icon("chevron-right", 14., theme().dim))
                    .on_click(cx.listener(move |chat, _, w, cx| {
                        if chat.visit == visit { chat.show_child(handle.clone(), w, cx); }
                    }));
                contents = contents.child(entry);
                continue;
            }
            let watch = layout.and_then(|l| l.watch).filter(|watch| !watch.is_nil());
            let k = key(&m.id, 0);
            let inline = crate::session::inline_tool_body(m);
            let expandable = inline || watch.is_some();
            let expanded = expandable && self.thread.open.contains(&m.id);
            let pending = expanded && watch.is_some() && self.thread.tool_detail_pending(&m.id);
            // One immutable label feeds both text and accessibility.
            let code_mode = m.tool_name.as_deref() == Some("code_mode");
            let name = SharedString::from(if code_mode { "Code Mode" } else { crate::session::tool_label(m) });
            let grouped = compact.is_some();
            let mut tool = col().min_w_0()
                .when(grouped, |d| d.pl_4())
                .ml(px(depth as f32 * 12.));
            let heading = self.tool_line(("tool", k), name.clone())
                .child(status_glyph(glyph, color))
                .child(activity.name(&m.id, name))
                .when_some(layout.and_then(|l| l.calls).filter(|&n| code_mode && n > 0), |r, n| {
                    r.child(small().text_xs().child(format!("Вызовов: {n}")))
                })
                .when(self.ready && self.document.is_none() && self.thread.busy()
                    && ToolStatus::for_message(m) == ToolStatus::Running
                    && matches!(m.tool_name.as_deref(), Some("exec_command" | "shell" | "write_stdin")),
                    |d| d.child(activity::CommandTimer))
                .when_some(layout.and_then(|l| l.patch), |d, (a, b)| {
                    d.child(small().text_color(rgb(theme().success)).child(format!("+{a}")))
                        .child(small().text_color(rgb(theme().danger)).child(format!("−{b}")))
                })
                .when(m.outside_context, |d| d.child(icon("archive", 13., theme().quiet)))
                // A plain status row has no action or owned callback ID.
                .when_some(expandable.then(|| m.id.clone()), |d, id| {
                    d.child(motion::chevron("tool-chevron", expanded, 13., cx))
                        // Static and in-line: no extra height or frame loop while queued.
                        .when(pending, |d| d.child(icon("loader-circle", 11., theme().quiet)))
                        .on_click(cx.listener(move |chat, _, w, cx| {
                            if chat.toggle_tool(ToolDisclosure::Row(&id), visit, index, cx)
                                && let Some(watch) = watch
                            {
                                chat.request_tool_detail(watch, &id, w, cx);
                            }
                        }))
                });
            tool = tool.child(heading);
            let progress = self.disclosures.progress(&m.id, expanded, now);
            let mounted = expanded || progress.is_some();
            let detail = if mounted { self.thread.tool_detail_body(&m.id) } else { None };
            if mounted && (inline || detail.is_some()) {
                let mut details = shared::tool_details().pt_1();
                let shell = matches!(m.tool_name.as_deref(), Some("exec_command" | "shell"));
                if let Some(detail) = detail {
                    if code_mode && !detail.output.is_empty() {
                        details = details.child(small().child("Вывод"))
                            .child(self.tool_block(index, m, false, &detail.output, None, cx));
                    }
                    if !detail.subject.is_empty() {
                        if code_mode { details = details.child(small().child("JavaScript")); }
                        details = details.child(self.tool_block(index, m, true, &detail.subject, shell.then_some(&detail.syntax), cx));
                    }
                    if !code_mode && !detail.output.is_empty() {
                        details = details.child(self.tool_block(index, m, false, &detail.output, None, cx));
                    }
                    if detail.truncated {
                        details = details.child(small().child("Вывод сокращён"));
                    }
                } else if self.demo && shell && let Some((cmd, output)) = m.text.split_once("\n\n") {
                    // Only the built-in example stores a command and its output inline.
                    details = details.child(self.tool_block(index, m, true, &ToolText::new(cmd), Some(&Default::default()), cx))
                        .child(self.tool_block(index, m, false, &ToolText::new(output), None, cx));
                } else {
                    details = details.child(self.tool_block(index, m, false, &ToolText::new(m.text.as_str()), None, cx));
                }
                tool = tool.child(motion::reveal(("details", k), progress, details));
            }
            contents = contents.child(tool.when(m.outside_context, |t| t.opacity(shared::OUTSIDE_CONTEXT_OPACITY)));
        }
        if let Some((chain, group, progress)) = compact {
            chain.child(motion::reveal(("reveal-chain", group), progress, contents))
        } else {
            contents
        }
    }
    /// Subject and output belong to different disclosures. Only the active
    /// branch needs layout except while Desktop's preview reveal is moving.
    fn tool_block(
        &self,
        index: usize,
        message: &Message,
        subject: bool,
        source: &ToolText,
        syntax: Option<&crate::shell_syntax::Cache>,
        cx: &Context<Self>,
    ) -> Div {
        let k = key(&message.id, usize::from(!subject));
        let surface = col().w_full().min_w_0().rounded(self.corners()).bg(rgb(theme().surface))
            .when(!subject && matches!(message.tool_status.as_deref(), Some("failed" | "denied")), |d| {
                d.border_1().border_color(Hsla::from(rgb(theme().danger)).opacity(0.5))
            });
        let member = message.id.clone();
        let id = format!("{}:{member}", if subject { "subject" } else { "output" });
        let open = self.thread.open.contains(&id);
        let clipboard = source.original();
        let (slice, number, more) = if open {
            tool_preview::page(&clipboard, self.tool_pages.get(&id).copied().unwrap_or(0))
        } else { ("", 0, false) };
        let paged = number > 0 || more;
        let patch = subject && message.tool_layout.as_ref().is_some_and(|l| l.patch.is_some());
        let command = |text: SharedString, preview: bool| {
            // Cached Bash spans belong to one exact preview/full pair, not arbitrary pages.
            let local = crate::shell_syntax::Cache::default();
            let syntax = syntax.map(|cache| if paged && !preview { &local } else { cache });
            let styles = syntax.map(|parser| parser.spans(&text, preview))
                .into_iter().flatten().map(|(range, color)| {
                    (range, HighlightStyle {
                        color: Some(rgb(color).into()),
                        ..Default::default()
                    })
                });
            let mut spans = styles.collect::<Vec<_>>();
            if patch {
                let mut offset = 0;
                for line in text.split_inclusive('\n') {
                    let color = match line.as_bytes().first() {
                        Some(b'+') => Some(theme().success),
                        Some(b'-') => Some(theme().danger),
                        Some(b'@' | b'*') => Some(theme().link),
                        _ => None,
                    };
                    if let Some(color) = color {
                        spans.push((offset..offset+line.len(), HighlightStyle {
                            color: Some(rgb(color).into()), ..Default::default()
                        }));
                    }
                    offset += line.len();
                }
            }
            self.selectable(k, text, spans, cx)
                .text_size(px(13.))
                .line_height(px(19.))
                .when_some(self.mono.clone(), |d, f| d.font_family(f))
        };
        if !source.needs_preview() {
            return surface.px_3().py_2().child(command(source.original().into(), false));
        };
        let progress = self.disclosures.progress(&id, open, Instant::now());
        let label: SharedString = if open {
            "Свернуть".into()
        } else {
            source.label().clone().into()
        };
        let visit = self.visit;
        let block = |text: Arc<str>, preview| {
            col().w_full().min_w_0().px_3().pt_2().pb_1().child(command(text.into(), preview))
        };
        let content = motion::preview(
            id.clone().into(),
            open,
            progress,
            || {
                block(source.preview().clone(), true)
                    .relative()
                    .max_h(px(tool_preview::PREVIEW_ROWS as f32 * 19. + 12.))
                    .overflow_hidden()
                    .child(fades::bottom(rgb(theme().surface).into(), rems(3.5)).max_h(relative(1.)))
            },
            || block(if paged { Arc::from(tool_preview::expanded(slice).as_ref()) } else { source.expanded() }, false),
        );
        let navigation = |footer| paged.then(|| {
            let jump = |title: &'static str, next: usize| {
                let id = id.clone();
                let member = member.clone();
                row().id((title, if footer { k.wrapping_add(1) } else { k })).px_2().min_h(px(self.look.rows().picker))
                    .role(gpui::Role::Button).aria_label(title).text_sm().child(title)
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        let target = ToolDisclosure::Block { key: &id, member: &member };
                        if chat.visit == visit && chat.thread.open.contains(&id)
                            && chat.items.get(index).is_some_and(|r| target.matches(r, &chat.thread)) {
                            chat.tool_pages.insert(id.clone(), next);
                            chat.list.pause_following_tail();
                            chat.list.remeasure_items(index..index + 1);
                            chat.list.scroll_to_reveal_item(index);
                            cx.notify();
                        }
                    }))
            };
            row().px_1().w_full().justify_between().flex_wrap()
                .when(number > 0, |r| r.child(jump("Назад", number - 1)))
                .child(small().child(format!("Часть {}", number + 1)))
                .when(more, |r| r.child(jump("Далее", number + 1)))
        });
        surface
            .children(navigation(false))
            .child(content)
            .children(navigation(true))
            .child(
                row()
                    .px_3()
                    .pb_1()
                    .child(
                        row()
                            .id(("more", k))
                            .aria_label(label.clone())
                            .min_h(px(self.look.rows().picker))
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .text_color(rgb(theme().quiet))
                            .text_size(px(13.))
                            .child(motion::chevron("more-chevron", open, 13., cx))
                            .child(div().min_w_0().child(label))
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                chat.toggle_tool(
                                    ToolDisclosure::Block {
                                        key: &id,
                                        member: &member,
                                    },
                                    visit,
                                    index,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        self.copy_button(("copy-block", k), "Скопировать весь полученный блок")
                            .child(if self.copied.is_some_and(|(id, _)| id == k) {
                                icon("check", 16., theme().success)
                            } else {
                                icon("copy", 15., theme().dim)
                            })
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                if chat.visit == visit {
                                    chat.copy(clipboard.as_ref().to_owned(), k, false, cx);
                                }
                            })),
                    ),
            )
    }
    fn copy_visible_answer(
        &mut self,
        visit: u64,
        index: usize,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.visit != visit {
            return;
        }
        let is_footer = |row: &Message| row.id == id && row.turn.is_some();
        let rows = &self.thread.rows;
        let Some(end) = rows
            .get(index)
            .filter(|row| is_footer(row))
            .map(|_| index)
            .or_else(|| rows.iter().rposition(is_footer))
        else {
            return;
        };

        const LOAD: &str = "Текст ответа ещё не загружен. Откройте предыдущие сообщения.";
        const UNAVAILABLE: &str = "Текст ответа недоступен в показанной истории.";
        const EMPTY: &str = "В этом ходе нет текста ответа.";

        let (text, partial) = self.thread.answer_with_coverage(end);
        if partial && self.thread.previous().is_some() && self.document.is_none()
            && self.ready && self.link.is_some() {
            self.show_action("Загружаю начало ответа…", cx);
            self.copying = Some((id.to_owned(), 12, Instant::now()));
            self.continue_read(w, cx);
        } else if text.is_empty() {
            self.show_action(if !partial {
                EMPTY
            } else if self.thread.previous().is_some() {
                LOAD
            } else {
                UNAVAILABLE
            }, cx);
        } else {
            self.receipts.clear_if(&[LOAD, UNAVAILABLE, EMPTY]);
            self.copy(text, key(id, usize::MAX), partial, cx);
        }
    }

    fn answer_shell(&self, prefix: &str, quote: u8, depth: usize) -> Div {
        let size = self.chat_size();
        let task = matches!(prefix, markup::CHECKED | markup::UNCHECKED);
        div().flex().flex_row().min_w_0()
            .when(quote > 0, |d| d.text_color(rgb(theme().quiet))
                .children((0..quote.min(6)).map(|_| div().flex_none().w(px(size * 0.72))
                    .border_l_2().border_color(rgb(theme().dim)))))
            .when(depth > 0, |d| {
                d.when(prefix == markup::CHECKED, |d| d.text_color(rgb(theme().dim)))
                    .child(col().flex_none().child(row().flex_none().min_w(px(size * 1.35)).pr(px(4.))
                        .ml(px(size * depth.saturating_sub(1).min(5) as f32))
                        .min_h(px(size * 1.5)).text_color(rgb(theme().quiet))
                        .when(task, |d| d.child(row().justify_center().size(px(size * 0.92))
                            .border_1().rounded(px(3.)).border_color(rgb(theme().dim))
                            .when(prefix == markup::CHECKED, |d| d.bg(rgb(theme().primary))
                                .border_color(rgb(theme().primary))
                                .child(icon("check", size * 0.75, theme().on_primary)))))
                        .when(!task, |d| d.child(SharedString::from(prefix)))))
            })
    }

    fn answer(&self, m: &Message, cx: &Context<Self>) -> Div {
        let projection = {
            let mut markdown = self.markdown.borrow_mut();
            if self.thread.live_answer().is_some_and(|row| std::ptr::eq(row, m)) {
                markdown.live_answer(&m.text)
            } else {
                markdown.answer(&m.text, m.streaming)
            }
        };
        let plain = |text: SharedString| col().min_w_0().child(
            self.answer_shell("", 0, 0).child(
                self.selectable(key(&m.id, 0), text, vec![], cx).min_w_0().flex_1(),
            ),
        );
        match projection {
            markup::AnswerProjection::Plain(text) => plain(text.into()),
            markup::AnswerProjection::SharedPlain(text) => plain(text.into()),
            markup::AnswerProjection::Blocks(markup::Projection::Transient(blocks)) => {
                self.rich_answer::<String>(m, blocks, cx)
            }
            markup::AnswerProjection::Blocks(markup::Projection::Retained(blocks)) => {
                self.rich_answer::<SharedString>(m, blocks.iter(), cx)
            }
        }
    }

    // Move transient blocks through the renderer one by one, but only
    // borrow the shared, already-renderable blocks of retained answers.
    fn rich_answer<T>(
        &self,
        m: &Message,
        blocks: impl IntoIterator<Item = impl std::borrow::Borrow<Block<T>>>,
        cx: &Context<Self>,
    ) -> Div
    where
        for<'a> SharedString: From<&'a T>,
    {
        let size = self.chat_size();
        let mut previous = (0, false);
        blocks.into_iter().enumerate().fold(col().min_w_0(), |body, (i, block)| {
            let block = block.borrow();
            let k = key(&m.id, i);
            let (depth, quote, prefix, content) = match block {
                Block::Paragraph { text, prefix, heading, quote, depth } => {
                    let font = markup::code::heading_size(size, *heading);
                    let paragraph = self.paragraph(k, SharedString::from(&text.value), &text.spans, cx)
                        .when(*heading > 0, |d| d.font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(font)).line_height(px(font * 1.35)))
                        .when(*heading == 6, |d| d.text_color(rgb(theme().dim)));
                    (*depth, *quote, prefix, paragraph)
                }
                Block::Code(language, text, place) => (place.depth, place.quote, &place.prefix,
                    self.code(m, k, language, SharedString::from(text), place, cx)),
                Block::Table(rows, align, place) => (place.depth, place.quote, &place.prefix,
                    self.answer_table(k, rows, align, cx)),
                Block::Rule(place) => (place.depth, place.quote, &place.prefix,
                    div().h(px(1.)).bg(rgb(theme().edge))),
            };
            let rule = matches!(block, Block::Rule(_));
            let gap = if i == 0 { 0. } else if rule || previous.1 {
                if depth > 0 || quote > 0 { 0.85 } else { 1.35 }
            } else if depth > 0 && previous.0 > 0 { 0.375 }
            else if matches!(block, Block::Paragraph { heading: 1..=6, .. }) { 1.1 }
            else { 0.875 };
            previous = (depth, rule);
            let content = if depth != 0 || quote != 0 {
                self.answer_shell(prefix, quote, depth).child(content.min_w_0().flex_1())
            } else { content };
            body.child(content.mt(px(size * gap)))
        })
    }

    fn code(
        &self, m: &Message, k: usize, language: &str, rendered: SharedString,
        place: &markup::Placement, cx: &Context<Self>,
    ) -> Div {
        let top = place.depth == 0 && place.quote == 0;
        let named = top && !language.is_empty();
        let plain = markup::code::plain(language);
        let size = self.chat_size() * 0.9;
        let visit = self.visit;
        let mut card = shared::card(self.corners()).min_w_0().bg(rgb(theme().surface));
        if named {
            let clipboard = rendered.clone();
            let suffix = place.copy_suffix(&m.text);
            card = card.child(shared::code_header()
                .child(small().text_xs().flex_1().truncate().child(language.to_owned()))
                .child(self.copy_button(("copy-block", k), "Скопировать блок")
                    .child(if self.copied.is_some_and(|(id, _)| id == k) {
                        icon("check", 16., theme().success)
                    } else { icon("copy", 15., theme().dim) })
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        if chat.visit == visit {
                            let mut text = clipboard.as_str().to_owned();
                            text.push_str(suffix);
                            chat.copy(text, k, false, cx);
                        }
                    }))));
        } else { card = card.pt(px(6.)); }
        let mut body = shared::code_body().text_size(px(size)).line_height(px(size * 1.5))
            .when_some(self.mono.clone(), |d, f| d.font_family(f));
        if plain {
            let short = markup::code::preview(&rendered, false);
            let expandable = short.len() < rendered.len();
            let open = expandable && self.markdown.borrow().expanded.contains(&k);
            let visible = if open { markup::code::preview(&rendered, true) } else { short };
            let clipped = visible.len() < rendered.len();
            let value = if clipped { SharedString::from(visible) } else { rendered };
            body = body.child(self.selectable(k, value, [], cx));
            if expandable {
                let id = m.id.clone();
                let label = if !open { "Показать больше" } else if clipped { "Показана часть · Свернуть" } else { "Свернуть" };
                body = body.child(button(("code-expand", k), label).text_color(rgb(theme().link))
                    .child(label).on_click(cx.listener(move |chat, _, _, cx| {
                        if chat.visit != visit || chat.panel.is_some() { return; }
                        let Some(index) = chat.thread.find_row(&chat.items, &id) else { return };
                        let expanded = &mut chat.markdown.get_mut().expanded;
                        expanded.retain(|item| *item != k);
                        if !open {
                            if expanded.len() >= 128 { expanded.pop_front(); }
                            expanded.push_back(k);
                        }
                        chat.list.pause_following_tail();
                        chat.list.remeasure_items(index..index + 1);
                        cx.notify();
                    })));
            }
        } else {
            let styles = rich::syntax(self, language, &rendered);
            let count = memchr::memchr_iter(b'\n', rendered.as_bytes()).count() + 1;
            let mut numbers = String::new();
            use std::fmt::Write as _;
            for line in 1..=count.min(10_000) {
                if line > 1 { numbers.push('\n'); }
                let _ = write!(numbers, "{line}");
            }
            body = body.child(row().items_start().min_w_0()
                .child(div().flex_none().text_right().text_color(rgb(theme().dim)).pr_2().child(numbers))
                .child(row().id(("code-lines", k)).flex_1().min_w_0().relative().overflow_x_scroll()
                    .child(self.horizontal_owner())
                    .child(self.selectable(k, rendered, styles, cx).flex_none().whitespace_nowrap())));
        }
        card.child(body)
    }
    fn set_text_selection(
        &mut self,
        visit: u64,
        target: usize,
        text: &SharedString,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.visit != visit || self.panel.is_some() {
            return false;
        }
        // Long press expands to word boundaries. Several touch samples can
        // describe the same selection and must not invalidate the whole chat.
        if !self.selected.as_ref().is_some_and(|s| {
            s.target == target
                && s.range == range
                && (std::ptr::eq::<str>(s.text.as_ref(), text.as_ref()) || s.text == *text)
        }) {
            self.root.focus(w, cx);
            self.selected = Some(Selection {
                target,
                range,
                text: text.clone(),
            });
            cx.notify();
        }
        true
    }

    fn selectable(
        &self,
        target: usize,
        text: impl Into<SharedString>,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
        cx: &Context<Self>,
    ) -> Div {
        let text = text.into();
        let range = self
            .selected
            .as_ref()
            .filter(|s| s.target == target && s.text == text)
            .map(|s| s.range.clone());
        let styled = StyledText::new(text.clone());
        let styled = match range.filter(|r| !r.is_empty()) {
            Some(range) => styled.with_highlights(selection_highlights(highlights, range)),
            None => styled.with_highlights(highlights),
        };
        let layout = styled.layout().clone();
        let chat = cx.weak_entity();
        let visit = self.visit;
        div()
            .relative()
            .child(styled)
            .when(self.panel.is_none(), |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let clip = window.content_mask().bounds;
                            window.on_mouse_event(move |e: &LongPressEvent, phase, win, cx| {
                                if !phase.bubble()
                                    || !matches!(e.phase, TouchPhase::Started | TouchPhase::Moved)
                                    || !bounds.contains(&e.start_position)
                                    || !clip.contains(&e.start_position)
                                {
                                    return;
                                }
                                let index = |p| layout.index_for_position(p).unwrap_or_else(|i| i);
                                let range =
                                    words(&text, index(e.start_position), index(e.position));
                                if chat
                                    .update(cx, |this, cx| {
                                        this.set_text_selection(visit, target, &text, range, win, cx)
                                    })
                                    .unwrap_or(false)
                                {
                                    win.prevent_default();
                                    cx.stop_propagation();
                                }
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}
/// Size the visible queue preview before copying. Only CRs in a visible
/// CRLF need removal; all other previews can borrow the original text.
fn queued_preview(text: &str) -> std::borrow::Cow<'_, str> {
    const LINES: usize = 8;
    const BYTES: usize = 1024;
    let bytes = text.as_bytes();
    // There can be at most one discarded CR per displayed line. A final
    // separator at the byte limit does not survive trim_end in either form.
    let inspect = &bytes[..bytes.len().min(BYTES + LINES)];
    let mut removed = [0u16; LINES];
    let mut count = 0;
    let mut end = text.len();
    for (line, lf) in memchr::memchr_iter(b'\n', inspect).enumerate() {
        let cr = lf != 0 && bytes[lf - 1] == b'\r';
        if lf - count - usize::from(cr) > BYTES {
            break;
        }
        if cr {
            removed[count] = (lf - 1) as u16;
            count += 1;
        }
        if line + 1 == LINES {
            end = lf;
            break;
        }
    }
    let prefix = text[..text.floor_char_boundary(end.min(BYTES + count))].trim_end();
    let removed = &removed[..count];
    let count = removed.partition_point(|&at| usize::from(at) < prefix.len());
    if count == 0 {
        return std::borrow::Cow::Borrowed(prefix);
    }
    let mut output = String::with_capacity(prefix.len() - count);
    let mut start = 0;
    for &at in &removed[..count] {
        let at = usize::from(at);
        output.push_str(&prefix[start..at]);
        start = at + 1;
    }
    output.push_str(&prefix[start..]);
    std::borrow::Cow::Owned(output)
}

fn status_glyph(glyph: &'static str, color: u32) -> AnyElement {
    if glyph == "loader-circle" {
        motion::spinner(12., color).into_any_element()
    } else {
        icon(glyph, 12., color).into_any_element()
    }
}
/// Merge the selection background with the sorted, disjoint Markdown runs.
/// Dropping their font weights/styles while dragging can change hit testing.
/// Consume the style projection directly, instead of holding a second vector
/// of every formatted run while building the selection overlay.
fn selection_highlights(
    spans: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    selected: Range<usize>,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut spans = spans.into_iter().peekable();
    let mark = |style| HighlightStyle {
        background_color: Some(rgb(theme().selection).into()),
        ..style
    };
    if spans.peek().is_none() {
        return vec![(selected, mark(HighlightStyle::default()))];
    }
    let (minimum, maximum) = spans.size_hint();
    // Markdown reports an exact count. Bound speculative allocation
    // for lazy highlight iterators whose length is not known up front.
    let slots = maximum.unwrap_or(minimum).min(minimum.saturating_add(32));
    let mut result = Vec::with_capacity(slots.saturating_add(3));
    let mut covered = selected.start;
    for (span, style) in spans {
        if span.end <= selected.start {
            result.push((span, style));
            continue;
        }
        let gap_end = span.start.min(selected.end);
        if covered < gap_end {
            result.push((covered..gap_end, mark(HighlightStyle::default())));
            covered = gap_end;
        }
        if span.start >= selected.end {
            result.push((span, style));
            continue;
        }
        let start = span.start.max(selected.start);
        let end = span.end.min(selected.end);
        if span.start < start {
            result.push((span.start..start, style));
        }
        result.push((start..end, mark(style)));
        covered = end;
        if end < span.end {
            result.push((end..span.end, style));
        }
    }
    if covered < selected.end {
        result.push((covered..selected.end, mark(HighlightStyle::default())));
    }
    result
}

fn status_icon(status: ToolStatus, online: bool) -> (&'static str, u32) {
    match status {
        ToolStatus::Running | ToolStatus::WaitingApproval if !online => ("circle-stop", theme().dim),
        ToolStatus::Failed => ("circle-x", theme().danger),
        ToolStatus::Interrupted => ("circle-stop", theme().dim),
        ToolStatus::WaitingApproval => ("circle-alert", theme().warning),
        ToolStatus::Running => ("loader-circle", theme().dim),
        ToolStatus::Done => ("check", theme().success),
    }
}

#[cfg(test)]
mod selection_highlight_tests {
    use super::*;

    #[test]
    fn dragging_over_styled_text_preserves_shape_and_links() {
        let plain = HighlightStyle::default();
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..plain
        };
        let link = HighlightStyle {
            color: Some(rgb(theme().link).into()),
            ..plain
        };
        let code = HighlightStyle {
            background_color: Some(rgb(theme().edge).into()),
            ..plain
        };
        let selected = |style| HighlightStyle {
            background_color: Some(rgb(theme().selection).into()),
            ..style
        };
        // Byte ranges over "абcd🦀efgh", splitting both styled and plain text.
        let runs = selection_highlights(
            vec![(0..4, bold), (5..10, link), (11..14, code)],
            2..12,
        );
        assert_eq!(
            runs,
            [
                (0..2, bold),
                (2..4, selected(bold)),
                (4..5, selected(plain)),
                (5..10, selected(link)),
                (10..11, selected(plain)),
                (11..12, selected(code)),
                (12..14, code),
            ]
        );
    }

    #[test]
    fn queued_preview_preserves_the_byte_and_line_cut_after_crlf_normalization() {
        use std::borrow::Cow;
        for sep in ["\n", "\r\n", "\r", ""] {
            for lines in [1, 7, 8, 9] {
                for first in ["x".repeat(1022), "界".repeat(341), "🪶".repeat(253)] {
                    let text = format!("{first}{sep}{}", format!("я{sep}").repeat(lines));
                    assert_eq!(queued_preview(&text), crate::tool_preview::format::peek_block(&text, 8, 1024));
                }
            }
        }
        assert!(matches!(queued_preview("one\r\n"), Cow::Borrowed("one")));
        assert!(matches!(queued_preview("one\r\ntwo"), Cow::Owned(s) if s == "one\ntwo"));
        assert!(matches!(queued_preview("one\rtwo"), Cow::Borrowed("one\rtwo")));
    }

    #[test]
    fn plain_text_still_uses_one_background_run() {
        assert_eq!(
            selection_highlights([], 2..5),
            vec![(
                2..5,
                HighlightStyle {
                    background_color: Some(rgb(theme().selection).into()),
                    ..Default::default()
                }
            )],
        );
    }

    #[test]
    fn selected_gaps_stay_in_order_when_the_style_iterator_filters_captures() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let runs = selection_highlights(
            [(0..2, true), (2..4, false), (4..6, true), (8..10, true)]
                .into_iter()
                .filter_map(|(range, known)| known.then_some((range, bold))),
            1..9,
        );
        let selected = |style| HighlightStyle {
            background_color: Some(rgb(theme().selection).into()),
            ..style
        };
        assert_eq!(runs, [
            (0..1, bold), (1..2, selected(bold)),
            (2..4, selected(HighlightStyle::default())),
            (4..6, selected(bold)),
            (6..8, selected(HighlightStyle::default())),
            (8..9, selected(bold)), (9..10, bold),
        ]);
    }

    #[test]
    fn selection_after_the_styles_retains_the_original_runs() {
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let marked = HighlightStyle {
            background_color: Some(rgb(theme().selection).into()),
            ..Default::default()
        };
        assert_eq!(selection_highlights([(2..4, bold)], 5..7), [
            (2..4, bold), (5..7, marked),
        ]);
    }
}
