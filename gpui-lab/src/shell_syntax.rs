//! Command subjects use the Desktop Bash grammar and query. The command is
//! display text, never executed, and output is deliberately not parsed as Bash.
use std::{cell::OnceCell, ops::Range, sync::LazyLock};
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

// Retain only the stable role. A palette switch repaints existing details
// without discarding their cached parse or rebuilding the static Bash query.
use crate::palette;

type WideSpan = (Range<usize>, u32);

// An admitted tool detail is at most 40,000 bytes. Keep its byte coordinates
// and syntax role inline, not a machine-sized range and string pointer.
// The wide path retains exact offsets for any larger standalone text.
struct CompactSpan {
    start: u16,
    end: u16,
    role: u32,
}

enum Spans {
    Compact(Vec<CompactSpan>),
    Wide(Vec<WideSpan>),
}

// The detail owns both slots. Match the rendered preview (which can normalize
// CRLF and clip a line) rather than applying offsets from the original command.
#[derive(Default)]
pub(crate) struct Cache([OnceCell<Spans>; 2]);

impl Cache {
    pub fn spans<'a>(&'a self, text: &str, preview: bool) -> impl Iterator<Item = WideSpan> + use<'a> {
        let (compact, wide): (&[CompactSpan], &[WideSpan]) =
            match self.0[usize::from(preview)].get_or_init(|| parse(text, preview)) {
                Spans::Compact(spans) => (spans, &[]),
                Spans::Wide(spans) => (&[], spans),
            };
        let theme = palette::theme();
        compact.iter().map(|span| {
            (usize::from(span.start)..usize::from(span.end), span.role)
        }).chain(wide.iter().cloned()).filter_map(move |(range, role)| {
            theme.syntax[role as usize].map(|color| (range, color))
        })
    }
}

#[derive(Clone, Copy)]
enum CaptureStyle {
    Ignore,
    Claim(Option<u32>),
}

struct ShellQuery {
    query: Query,
    styles: Vec<CaptureStyle>,
}

static QUERY: LazyLock<ShellQuery> = LazyLock::new(|| {
    let mut query = Query::new(
        &tree_sitter_bash::LANGUAGE.into(),
        tree_sitter_bash::HIGHLIGHT_QUERY,
    )
    .expect("pinned tree-sitter Bash highlights");
    let styles: Vec<_> = query
        .capture_names()
        .iter()
        .map(|&name| match name {
            "embedded" | "operator" => CaptureStyle::Ignore,
            _ => CaptureStyle::Claim(palette::syntax_id(name)),
        })
        .collect();

    for pattern in 0..query.pattern_count() {
        let ignored = styles
            .iter()
            .zip(query.capture_quantifiers(pattern))
            .all(|(style, quantifier)| {
                *quantifier == tree_sitter::CaptureQuantifier::Zero
                    || matches!(style, CaptureStyle::Ignore)
            });
        if ignored {
            // These matches never reached the visible/nonoverlapping span
            // builder. Leave mixed patterns and every other capture intact.
            query.disable_pattern(pattern);
        }
    }
    ShellQuery { query, styles }
});

fn parse(text: &str, preview: bool) -> Spans {
    // Use the traditional range coordinates for short commands and previews;
    // compact the arrays that account for the largest open details.
    if !preview && (1024..=usize::from(u16::MAX)).contains(&text.len()) {
        let mut spans = Vec::new();
        captures::<true>(text, |range, role| spans.push(CompactSpan {
            start: range.start as u16,
            end: range.end as u16,
            role,
        }));
        Spans::Compact(spans)
    } else {
        let mut spans = Vec::new();
        captures::<false>(text, |range, role| spans.push((range, role)));
        Spans::Wide(spans)
    }
}

fn captures<const COMPACT: bool>(text: &str, mut emit: impl FnMut(Range<usize>, u32)) {
    let mut parser = Parser::new();
    if parser
        .set_language(&tree_sitter_bash::LANGUAGE.into())
        .is_err()
    {
        return;
    }
    let Some(tree) = parser.parse(text, None) else {
        return;
    };
    // The tree is independently owned. Retire parser stacks before
    // building the longer display range vectors.
    let _keep_parser = if COMPACT {
        drop(parser);
        None
    } else {
        Some(parser)
    };

    let mut cursor = QueryCursor::new();
    let mut captures = cursor.captures(&QUERY.query, tree.root_node(), text.as_bytes());
    let mut previous_end = 0;
    while let Some((matched, i)) = captures.next() {
        let capture = matched.captures[*i];
        let CaptureStyle::Claim(role) = QUERY.styles[capture.index as usize] else {
            continue;
        };
        let range = capture.node.byte_range();
        // StyledText requires disjoint UTF-8 byte ranges. Keep enclosing
        // strings intact and let command substitutions show their children.
        if range.is_empty()
            || previous_end > range.start
            || text.get(range.clone()).is_none()
        {
            continue;
        }
        previous_end = range.end;
        if let Some(role) = role {
            emit(range, role);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_queries_produce_ordered_utf8_spans_without_reparsing_on_paint() {
        let text = "if test -n \"$PATH\"; then echo 'привет'; fi # test";
        let cache = Cache::default();
        let spans = cache.spans(text, false).collect::<Vec<_>>();
        let cached = cache.0[0].get().unwrap();
        assert_eq!(spans, cache.spans("", false).collect::<Vec<_>>());
        assert!(std::ptr::eq(cached, cache.0[0].get().unwrap()));
        assert!(spans.windows(2).all(|w| w[0].0.end <= w[1].0.start));
        let runs: Vec<_> = spans
            .iter()
            .map(|(r, color)| (&text[r.clone()], *color))
            .collect();
        for (token, kind) in [
            ("if", "keyword"),
            ("test", "function"),
            ("-n", "constant"),
            ("\"$PATH\"", "string"),
            ("'привет'", "string"),
            ("# test", "comment"),
        ] {
            if let Some(color) = palette::syntax_id(kind).and_then(|id| palette::theme().syntax[id as usize]) {
                assert!(runs.contains(&(token, color)), "{runs:?}");
            }
        }
    }
    #[test]
    fn open_command_recolors_without_reparsing_on_theme_change() {
        let cache = Cache::default();
        let original = palette::theme();
        let before = cache.spans("echo 'text' # comment", false).collect::<Vec<_>>();
        palette::select("Proteus Light");
        let after = cache.spans("", false).collect::<Vec<_>>();
        palette::select(original.name);
        assert_ne!(before, after);
        assert_eq!(cache.spans("", false).collect::<Vec<_>>(), before);
    }

    #[test]
    fn compact_and_wide_captures_project_the_same_visible_styles() {
        let text = "echo 'привет' # 🦀\n".repeat(100);
        let cache = Cache::default();
        let compact = cache.spans(&text, false).collect::<Vec<_>>();
        assert!(!compact.is_empty());
        assert!(matches!(cache.0[0].get(), Some(Spans::Compact(_))));
        assert_eq!(compact, cache.spans(&text, true).collect::<Vec<_>>());
        assert!(matches!(cache.0[1].get(), Some(Spans::Wide(_))));

        let long = " ".repeat(65_536) + &text;
        let wide = Cache::default();
        let spans = wide.spans(&long, false).collect::<Vec<_>>();
        assert!(matches!(wide.0[0].get(), Some(Spans::Wide(_))));
        assert_eq!(spans.len(), compact.len());
        for ((range, color), (other, other_color)) in compact.into_iter().zip(spans) {
            assert_eq!(color, other_color);
            assert_eq!(other, range.start + 65_536..range.end + 65_536);
        }
    }

    #[test]
    fn preview_offsets_are_separate_from_full_commands() {
        let command = "echo 'строка'\r\n".repeat(19);
        assert!(crate::tool_preview::needs_preview(&command));
        let preview = crate::tool_preview::peek(&command);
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
