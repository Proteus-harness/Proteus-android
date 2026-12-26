//! Command subjects use the Desktop Bash grammar and query. The command is
//! display text, never executed, and output is deliberately not parsed as Bash.
use std::{cell::OnceCell, ops::Range, sync::LazyLock};
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

pub(crate) type Span = (Range<usize>, &'static str);

// The detail owns both slots. Match the rendered preview (which can normalize
// CRLF and clip a line) rather than applying offsets from the original command.
#[derive(Default)]
pub(crate) struct Cache([OnceCell<Vec<Span>>; 2]);

impl Cache {
    pub fn spans(&self, text: &str, preview: bool) -> &[Span] {
        self.0[usize::from(preview)].get_or_init(|| parse(text))
    }
}

fn parse(text: &str) -> Vec<Span> {
    static QUERY: LazyLock<Query> = LazyLock::new(|| {
        Query::new(
            &tree_sitter_bash::LANGUAGE.into(),
            tree_sitter_bash::HIGHLIGHT_QUERY,
        )
        .expect("pinned tree-sitter Bash highlights")
    });
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .is_err()
    {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(&QUERY, tree.root_node(), text.as_bytes());
    let mut spans: Vec<Span> = Vec::new();
    while let Some((matched, i)) = captures.next() {
        let capture = matched.captures[*i];
        let range = capture.node.byte_range();
        let name = QUERY.capture_names()[capture.index as usize];
        // StyledText requires disjoint UTF-8 byte ranges. Keep enclosing
        // strings intact and let command substitutions show their children.
        if matches!(name, "embedded" | "operator")
            || range.is_empty()
            || spans.last().is_some_and(|(prev, _)| prev.end > range.start)
            || text.get(range.clone()).is_none()
        {
            continue;
        }
        spans.push((range, name));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_queries_produce_ordered_utf8_spans_without_reparsing_on_paint() {
        let text = "if test -n \"$PATH\"; then echo 'привет'; fi # test";
        let cache = Cache::default();
        let spans = cache.spans(text, false);
        assert!(std::ptr::eq(spans, cache.spans(text, false)));
        assert!(spans.windows(2).all(|w| w[0].0.end <= w[1].0.start));
        let runs: Vec<_> = spans
            .iter()
            .map(|(r, name)| (&text[r.clone()], *name))
            .collect();
        for pair in [
            ("if", "keyword"),
            ("test", "function"),
            ("-n", "constant"),
            ("\"$PATH\"", "string"),
            ("'привет'", "string"),
            ("# test", "comment"),
        ] {
            assert!(runs.contains(&pair), "{runs:?}");
        }
    }
    #[test]
    fn preview_offsets_are_separate_from_full_commands() {
        let command = "echo 'строка'\r\n".repeat(19);
        let preview = crate::tool_preview::preview(&command).unwrap().text;
        let cache = Cache::default();
        assert_eq!(
            cache.spans(&preview, true).last().unwrap().0.end,
            preview.len()
        );
        assert_eq!(
            cache.spans(&command, false).last().unwrap().0.end,
            command.len() - 2
        );
    }
}
