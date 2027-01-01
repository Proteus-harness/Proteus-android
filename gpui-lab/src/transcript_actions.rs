//! Resolve transcript actions against the current rows, not stale render indices.
use crate::{
    history,
    session::{Row, Thread, tool_chain},
    tool_members::show_chain_header,
    wire::Role,
};
use std::ops::Range;

// Heading-only summaries use the exact same heuristic and streaming
// delimiter handling as Desktop. Richer summaries get a disclosure.
include!("../../branding/summary_text.rs");

pub(crate) fn summary(text: &str, streaming: bool) -> Option<String> {
    summary_text(text, streaming)
}

#[test]
fn public_heading_deltas_stay_inline_but_long_markdown_is_disclosed() {
    assert_eq!(summary("**Сверяю ветку*", true).as_deref(), Some("Сверяю ветку"));
    assert!(summary("**Проверка**\n\n- Получен ответ", false).is_none());
}

// Projection already resolved the chain (including legacy child links).
// Don't rescan a clipped range for its original call on every paint or tap.
pub(crate) fn tool_header<'a>(thread: &'a Thread, range: &Range<usize>) -> Option<&'a str> {
    show_chain_header(range.len()).then(|| {
        // A prepend can supply an earlier call, even before a summary-only
        // page. Keep the existing page's disclosure ID without rewriting
        // any of its messages or granting a detail handle to a child.
        let first = &thread.rows[range.start];
        tool_chain(if first.tool_span.is_some() { &thread.rows[range.end - 1] } else { first })
    })
}

#[derive(Clone, Copy)]
pub(crate) enum ToolDisclosure<'a> {
    Group { key: &'a str, member: &'a str },
    Block { key: &'a str, member: &'a str },
    Row(&'a str),
}

impl<'a> ToolDisclosure<'a> {
    pub(crate) fn key(self) -> &'a str {
        match self {
            Self::Group { key, .. } | Self::Block { key, .. } | Self::Row(key) => key,
        }
    }

    pub(crate) fn matches(self, row: &Row, thread: &Thread) -> bool {
        let Row::Tools(range, _) = row else {
            return false;
        };
        let member = match self {
            Self::Group { key, member } => {
                if tool_header(thread, range)
                    .is_none_or(|chain| key.strip_prefix("chain:") != Some(chain))
                {
                    return false;
                }
                member
            }
            Self::Block { member, .. } => member,
            Self::Row(id) => id,
        };
        range.clone().any(|i| thread.rows[i].id == member)
    }

    pub(crate) fn toggle(self, thread: &mut Thread, row: &Row, compact: bool) -> bool {
        let id = self.key();
        let open = !thread.open.remove(id);
        if open {
            thread.open.insert(id.to_owned());
        }
        // A live first call can acquire a sibling while its detail is open.
        // Keep the future chain visible without opening any other members.
        if compact
            && matches!(self, Self::Row(_))
            && let Row::Tools(range, _) = row
            && range.len() == 1
        {
            let group = format!("chain:{}", tool_chain(&thread.rows[range.start]));
            if open {
                thread.open.insert(group);
            } else {
                thread.open.remove(&group);
            }
        }
        open
    }
}

// Resolve on tap: a history prepend can move the original row and supply
// more of its prefix. Never copy a synthetic queue label or a neighbour.
pub(crate) fn user_copy(thread: &Thread, index: usize, id: &str) -> Option<(String, bool)> {
    let rows = &thread.rows;
    let end = if rows.get(index).is_some_and(|m| m.id == id) {
        index
    } else {
        rows.iter().rposition(|m| m.id == id)?
    };
    let m = &rows[end];
    if !matches!(m.role, Role::User)
        || history::source(id) != id
        || crate::session::queued_text(m).is_some()
        || m.text.trim_start().is_empty()
    {
        return None;
    }
    let mut start = end;
    while start > 0 && history::source(&rows[start - 1].id) == id {
        start -= 1;
    }
    let text = rows
        .range(start..=end)
        .map(|part| part.text.as_str())
        .collect();
    Some((text, rows[start].prefix.is_some()))
}

#[cfg(test)]
#[test]
fn user_copy_follows_a_prepend_without_copying_queue_or_fragment_labels() {
    use crate::wire::{HistoryCursor, HistoryPage, State};
    use uuid::Uuid;
    let user = |id: &str, text: &str| -> crate::wire::Message {
        serde_json::from_value(serde_json::json!({
            "id": id, "role": "user", "text": text, "streaming": false,
        }))
        .unwrap()
    };
    let start = "В очереди · 🦀\n";
    let cursor = HistoryCursor {
        watch: Uuid::from_u128(1),
        epoch: Uuid::from_u128(2),
        before: 1,
        text_end: Some(start.len()),
    };
    let mut end = user("prompt", " конец ");
    end.prefix = Some(cursor);
    let mut thread = Thread::default();
    thread.replace(State {
        chat: "chat".into(),
        messages: vec![end, user("queued-1", "В очереди · позже")],
        ..State::default()
    });
    assert_eq!(
        user_copy(&thread, 0, "prompt"),
        Some((" конец ".into(), true))
    );
    assert!(thread.prepend(
        cursor,
        HistoryPage {
            messages: vec![user("prompt", start)],
            older: None,
            clipped: false,
        }
    ));
    assert_eq!(
        user_copy(&thread, 0, "prompt"),
        Some((format!("{start} конец "), false))
    );
    assert_eq!(user_copy(&thread, 0, &thread.rows[0].id), None);
    assert_eq!(user_copy(&thread, 1, "queued-1"), None);
    assert_eq!(user_copy(&thread, 1, "retired"), None);
}

#[cfg(test)]
#[test]
fn inspecting_a_single_tool_keeps_its_growing_chain_open() {
    let mut thread = Thread::default();
    let call_row = |n: usize| -> crate::wire::Message {
        serde_json::from_value(serde_json::json!({
            "id": format!("tool-{n}"), "role": "tool", "text": "tool output",
            "streaming": false, "tool_layout": {"chain": "tool-1"},
        }))
        .unwrap()
    };
    let mut first = call_row(1);
    first.tool_layout.as_mut().unwrap().chain = None;
    thread.rows.push_back(first);
    let one = thread.display_rows();
    let [Row::Tools(range, _)] = one.as_slice() else {
        panic!("expected one tool")
    };
    assert_eq!(tool_header(&thread, range), None);
    let call = ToolDisclosure::Row("tool-1");
    let header = ToolDisclosure::Group {
        key: "chain:tool-1",
        member: "tool-1",
    };
    assert!(!header.matches(&one[0], &thread));
    assert!(call.toggle(&mut thread, &one[0], true));
    assert!(!call.toggle(&mut thread, &one[0], true));
    assert!(thread.open.is_empty());
    assert!(call.toggle(&mut thread, &one[0], true));

    thread.rows[0].tool_layout.as_mut().unwrap().chain = Some("tool-1".into());
    thread.rows.push_back(call_row(2));
    let two = thread.display_rows();
    assert_eq!(two.len(), 1);
    assert!(header.matches(&two[0], &thread));
    assert!(thread.open.contains(header.key()));
    assert!(thread.open.contains(call.key()));
    assert!(!thread.open.contains("tool-2"));
}

/// The host supplies opaque row IDs, never raw call IDs. Walk only backwards
/// within this turn. A clipped or retired parent cannot hide its children.
pub(crate) fn tool_depth(thread: &Thread, index: usize, group_start: usize) -> Option<usize> {
    let floor = index.saturating_sub(512);
    let mut current = index;
    let mut depth = 0;
    while depth < 4 {
        let Some(id) = thread.rows[current].tool_layout.as_ref().and_then(|l| l.parent.as_deref()) else { break };
        depth += 1;
        let Some(parent) = (floor..current).rev()
            .take_while(|&i| !matches!(thread.rows[i].role, Role::User))
            .find(|&i| thread.rows[i].id == id) else { break };
        let row = &thread.rows[parent];
        // Never strand an item in a separate virtual slot or behind a label
        // which has no disclosure (e.g. an archived call without a watch).
        if parent >= group_start && row.tool_name.as_deref() == Some("code_mode")
            && (row.tool_layout.as_ref().is_some_and(|l| l.watch.is_some_and(|id| !id.is_nil()))
                || crate::session::inline_tool_body(row)) && !thread.open.contains(id) {
            return None;
        }
        current = parent;
    }
    Some(depth)
}
