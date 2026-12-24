//! A local-only projection: no HTML execution, remote images or link previews.
//! Keep the original message for copy and a separate, selectable display line.
pub(crate) use markdown::mdast::AlignKind;
use markdown::{ParseOptions, mdast::Node, to_mdast};
use std::{collections::VecDeque, fmt, ops::{Deref, Range}, sync::Arc};

#[derive(Clone, Default, Debug)]
pub struct Text {
    pub value: String,
    pub spans: Vec<(Range<usize>, Style)>,
}
#[derive(Copy, Clone, Default, Debug, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub strike: bool,
}
#[derive(Clone, Debug)]
pub struct Placement {
    pub prefix: String,
    pub quote: bool,
    pub depth: usize,
}
impl Placement {
    fn new(depth: usize, prefix: &str, quote: bool) -> Self {
        Self {
            prefix: prefix.into(),
            quote,
            depth,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Block {
    Paragraph {
        text: Text,
        prefix: String,
        heading: u8,
        quote: bool,
        depth: usize,
    },
    Code(String, String, Placement),
    Table(Vec<Vec<String>>, Vec<AlignKind>, Placement),
    Rule(Placement),
}
fn footnote_marker(id: &str) -> String {
    format!("[^{id}]")
}

fn table_cell(nodes: Vec<Node>) -> String {
    fn append(text: &mut String, mut node: Node) {
        let value = match node {
            Node::FootnoteReference(reference) => footnote_marker(&reference.identifier),
            Node::Text(part) => part.value,
            Node::InlineCode(code) => code.value,
            // mdast's generic text conversion treats images as void.
            // Render only their local fallback label, never the source.
            Node::Image(image) => image.alt,
            Node::ImageReference(image) => image.alt,
            _ => {
                if let Some(children) = node.children_mut() {
                    for child in children.drain(..) {
                        append(text, child);
                    }
                    return;
                }
                node.to_string()
            }
        };
        // Table cells flatten style; their first owned leaf can become the
        // output even when nested under formatting or a reference.
        if text.is_empty() {
            *text = value;
        } else {
            text.push_str(&value);
        }
    }

    let mut text = String::new();
    for node in nodes {
        append(&mut text, node);
    }
    text
}

impl Text {
    fn add(&mut self, s: &str, style: Style) {
        let at = self.value.len();
        self.value.push_str(s);
        self.paint_from(at, style);
    }

    fn add_owned(&mut self, value: String, style: Style) {
        if self.value.is_empty() && !value.is_empty() {
            self.value = value;
            self.paint_from(0, style);
        } else {
            self.add(&value, style);
        }
    }

    fn paint_from(&mut self, at: usize, style: Style) {
        let end = self.value.len();
        if at < end && style != Style::default() {
            // The parser may split a paragraph at escapes, hard breaks
            // or different Markdown delimiters without changing its style.
            if let Some((span, previous)) = self.spans.last_mut()
                && span.end == at
                && *previous == style
            {
                span.end = end;
            } else {
                self.spans.push((at..end, style));
            }
        }
    }
    fn append(&mut self, mut node: Node, mut style: Style) {
        match node {
            Node::Strong(_) => style.bold = true,
            Node::Emphasis(_) => style.italic = true,
            Node::Delete(_) => style.strike = true,
            Node::Text(text) => {
                self.add_owned(text.value, style);
                return;
            }
            Node::InlineCode(code) => {
                style.code = true;
                self.add_owned(code.value, style);
                return;
            }
            Node::Link(_) | Node::LinkReference(_) => style.link = true,
            Node::Image(img) => {
                self.add_owned(img.alt, style);
                return;
            }
            Node::ImageReference(img) => {
                self.add_owned(img.alt, style);
                return;
            }
            Node::FootnoteReference(reference) => {
                self.add_owned(footnote_marker(&reference.identifier), style);
                return;
            }
            Node::Break(_) => {
                self.add("\n", style);
                return;
            }
            _ => {}
        }
        if let Some(children) = node.children_mut() {
            for c in children.drain(..) {
                self.append(c, style)
            }
        } else {
            self.add(&node.to_string(), style)
        }
    }
}
// Headings and paragraphs do not change the inline style by themselves.
fn paragraph_text(children: Vec<Node>) -> Text {
    let mut text = Text::default();
    for child in children {
        text.append(child, Style::default());
    }
    text
}

fn collect_children(
    out: &mut Vec<Block>,
    children: Vec<Node>,
    depth: usize,
    prefix: &str,
    quote: bool,
) {
    let first = out.len();
    for child in children {
        let prefix = if out.len() == first { prefix } else { "" };
        collect(out, child, depth, prefix, quote);
    }
}

fn empty_list_item(out: &mut Vec<Block>, depth: usize, prefix: &str, quote: bool) {
    out.push(Block::Paragraph {
        text: Text::default(),
        prefix: prefix.into(),
        heading: 0,
        quote,
        depth,
    });
}

fn collect(out: &mut Vec<Block>, node: Node, depth: usize, prefix: &str, quote: bool) {
    match node {
        Node::List(l) => {
            // A child list owns its own markers; keep the enclosing item
            // visible when it has no preceding paragraph or other block.
            if !prefix.is_empty() {
                empty_list_item(out, depth, prefix, quote);
            }
            for (n, elem) in l.children.into_iter().enumerate() {
                let Node::ListItem(item) = elem else { continue };
                let first = out.len();
                let mark = match item.checked {
                    Some(true) => "☑".into(),
                    Some(false) => "☐".into(),
                    None if l.ordered => format!("{}.", l.start.unwrap_or(1) as usize + n),
                    None => "•".into(),
                };
                collect_children(out, item.children, depth + 1, &mark, quote);
                if out.len() == first {
                    empty_list_item(out, depth + 1, &mark, quote);
                }
            }
        }
        // A quotation inside a list still owns that item's marker.
        Node::Blockquote(b) => collect_children(out, b.children, depth, prefix, true),
        Node::FootnoteDefinition(definition) => {
            // The key is ordinary selectable text, so a long key can wrap
            // instead of widening a list marker column.
            let mut text = Text {
                value: footnote_marker(&definition.identifier),
                ..Text::default()
            };
            let mut children = definition.children.into_iter();
            let first_block = match children.next() {
                Some(paragraph @ Node::Paragraph(_)) => {
                    text.value.push(' ');
                    text.append(paragraph, Style::default());
                    None
                }
                other => other,
            };
            out.push(Block::Paragraph {
                text,
                prefix: prefix.into(),
                heading: 0,
                quote,
                depth,
            });
            for child in first_block.into_iter().chain(children) {
                collect(out, child, depth, "", quote);
            }
        }
        Node::Code(c) => out.push(Block::Code(
            c.lang.unwrap_or_default(),
            c.value,
            Placement::new(depth, prefix, quote),
        )),
        Node::Table(t) => {
            // The delimiter row defines the table width. Ignore excess
            // cells and leave missing cells implicit instead of padding
            // every short row with new strings and UI elements.
            let columns = t.align.len();
            out.push(Block::Table(
                t.children
                    .into_iter()
                    .filter_map(|row| match row {
                        Node::TableRow(row) => Some(row.children),
                        _ => None,
                    })
                    .map(|cells| cells.into_iter().take(columns).filter_map(|cell| match cell {
                        Node::TableCell(cell) => Some(table_cell(cell.children)),
                        _ => None,
                    }).collect())
                    .collect(),
                t.align,
                Placement::new(depth, prefix, quote),
            ));
        }
        Node::ThematicBreak(_) => out.push(Block::Rule(Placement::new(depth, prefix, quote))),
        _ => {
            let (text, heading) = match node {
                Node::Heading(heading) => (paragraph_text(heading.children), heading.depth),
                Node::Paragraph(paragraph) => (paragraph_text(paragraph.children), 0),
                node => {
                    let mut text = Text::default();
                    text.append(node, Style::default());
                    (text, 0)
                }
            };
            if !text.value.is_empty() {
                out.push(Block::Paragraph {
                    text,
                    prefix: prefix.into(),
                    heading,
                    quote,
                    depth,
                });
            }
        }
    }
}
pub(crate) enum AnswerProjection<'a> {
    Plain(&'a str),
    Blocks(Projection),
}

pub(crate) enum Projection {
    Transient(Vec<Block>),
    Retained(Arc<Vec<Block>>),
}

impl Deref for Projection {
    type Target = [Block];

    fn deref(&self) -> &[Block] {
        match self {
            Self::Transient(blocks) => blocks,
            Self::Retained(blocks) => blocks,
        }
    }
}

impl fmt::Debug for Projection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.deref(), f)
    }
}

/// A small cache for frequently repainted finished rows. Streaming text
/// and large documents keep the transient path. Source equality matters:
/// the same row ID may get a different history fragment.
#[derive(Default)]
pub(crate) struct Cache(VecDeque<(String, Arc<Vec<Block>>)>);

impl Cache {
    const MAX_ENTRIES: usize = 8;
    const MAX_SOURCE_BYTES: usize = 16 * 1024;
    const MAX_ENTRY_BYTES: usize = 32 * 1024;

    /// The reader discarded its paged archive. Do not retain cached
    /// Markdown unless the same source still exists in the live window.
    pub(crate) fn retain_live<'a>(&mut self, sources: impl Iterator<Item = &'a str> + Clone) {
        self.0.retain(|(source, _)| sources.clone().any(|live| live == source));
        if self.0.is_empty() {
            self.0 = VecDeque::new();
        }
    }

    pub(crate) fn answer<'a>(&mut self, source: &'a str, streaming: bool) -> AnswerProjection<'a> {
        if plain_source(source) {
            // The renderer can build its shared text directly from the
            // message; do not allocate a temporary String and block vector.
            AnswerProjection::Plain(source)
        } else {
            AnswerProjection::Blocks(self.rich_blocks(source, streaming))
        }
    }

    #[cfg(test)]
    fn blocks(&mut self, source: &str, streaming: bool) -> Projection {
        match self.answer(source, streaming) {
            AnswerProjection::Plain(text) => Projection::Transient(vec![literal_paragraph(text)]),
            AnswerProjection::Blocks(blocks) => blocks,
        }
    }

    fn rich_blocks(&mut self, source: &str, streaming: bool) -> Projection {
        if streaming || source.len() > Self::MAX_SOURCE_BYTES || source.is_empty() {
            return Projection::Transient(parse_blocks(source));
        }
        if let Some(index) = self.0.iter().position(|(text, _)| text == source) {
            let hit = self.0.remove(index).expect("located cache entry");
            let result = hit.1.clone();
            self.0.push_back(hit);
            return Projection::Retained(result);
        }
        let parsed = parse_blocks(source);
        // Dense formatting can have many more bytes of runs and cells than
        // source. Budget the projection plus the shared allocation header.
        let header = std::mem::size_of::<Vec<Block>>() + 2 * std::mem::size_of::<usize>();
        if source.len() + projection_bytes(&parsed) + header > Self::MAX_ENTRY_BYTES {
            return Projection::Transient(parsed);
        }
        let parsed = Arc::new(parsed);
        if self.0.len() == Self::MAX_ENTRIES {
            self.0.pop_front();
        }
        self.0.push_back((source.to_owned(), parsed.clone()));
        Projection::Retained(parsed)
    }
}

fn projection_bytes(blocks: &[Block]) -> usize {
    std::mem::size_of_val(blocks)
        + blocks
            .iter()
            .map(|block| match block {
                Block::Paragraph { text, prefix, .. } => {
                    text.value.len() + std::mem::size_of_val(text.spans.as_slice()) + prefix.len()
                }
                Block::Code(language, code, place) => {
                    language.len() + code.len() + place.prefix.len()
                }
                Block::Table(rows, align, place) => {
                    place.prefix.len()
                        + std::mem::size_of_val(align.as_slice())
                        + std::mem::size_of_val(rows.as_slice())
                        + rows
                            .iter()
                            .map(|cells| {
                                std::mem::size_of_val(cells.as_slice())
                                    + cells.iter().map(String::len).sum::<usize>()
                            })
                            .sum::<usize>()
                }
                Block::Rule(place) => place.prefix.len(),
            })
            .sum::<usize>()
}

/// Streaming chat frequently has a single line of ordinary prose so far.
/// Only skip the parser when no block/inline construct or GFM autolink
/// can start. Everything outside this deliberately narrow case is parsed.
fn plain_source(source: &str) -> bool {
    let bytes = source.as_bytes();
    let Some(&first) = bytes.first() else { return false };
    !first.is_ascii_digit()
        && source.trim() == source
        && bytes.iter().enumerate().all(|(at, &byte)| match byte {
            b'w' | b'W' => !bytes[at..]
                .get(..4)
                .is_some_and(|w| w.eq_ignore_ascii_case(b"www.")),
            0xef => !bytes[at..].starts_with(&[0xef, 0xbb, 0xbf]), // UTF-8 BOM
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b' '
            | b'.'
            | b','
            | b'!'
            | b'?'
            | b'\''
            | b'"'
            | b';'
            | b'%'
            | 128..=255 => true,
            _ => false,
        })
}

#[cfg(test)]
fn plain_paragraph(source: &str) -> Option<Block> {
    plain_source(source).then(|| literal_paragraph(source))
}

fn literal_paragraph(source: &str) -> Block {
    Block::Paragraph {
        text: Text {
            value: source.to_owned(),
            ..Default::default()
        },
        prefix: String::new(),
        heading: 0,
        depth: 0,
        quote: false,
    }
}

#[cfg(test)]
fn blocks(source: &str) -> Vec<Block> {
    plain_paragraph(source).map_or_else(|| parse_blocks(source), |plain| vec![plain])
}

fn parse_blocks(source: &str) -> Vec<Block> {
    let mut out = vec![];
    if let Ok(Node::Root(doc)) = to_mdast(source, &ParseOptions::gfm()) {
        for c in doc.children {
            collect(&mut out, c, 0, "", false);
        }
    }
    if out.is_empty() && !source.is_empty() {
        out.push(literal_paragraph(source));
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bold_hard_wrapped_paragraph_uses_one_contiguous_paint_run() {
        let source = format!("**{}**", vec!["Стабильный ответ"; 400].join("  \n"));
        let expected = vec!["Стабильный ответ"; 400].join("\n");
        let parsed = blocks(&source);
        let [Block::Paragraph { text, .. }] = parsed.as_slice() else {
            panic!()
        };
        assert_eq!(text.value, expected);
        assert_eq!(text.spans.len(), 1);
        assert_eq!(
            text.spans[0],
            (
                0..expected.len(),
                Style {
                    bold: true,
                    ..Style::default()
                }
            )
        );
        let mut cache = Cache::default();
        let cached = cache.blocks(&source, false);
        assert_eq!(format!("{cached:?}"), format!("{parsed:?}"));
        assert_eq!(
            cache.0.len(),
            1,
            "compact rich paragraph should fit the existing cache budget"
        );
    }

    #[test]
    fn adjacent_different_styles_and_plain_gaps_keep_separate_ranges() {
        let parsed = blocks("**é**__я__`cmd` plain ***末***");
        let [Block::Paragraph { text, .. }] = parsed.as_slice() else {
            panic!()
        };
        assert_eq!(text.value, "éяcmd plain 末");
        let end = text.value.len();
        assert_eq!(
            text.spans,
            [
                (
                    0..4,
                    Style {
                        bold: true,
                        ..Style::default()
                    }
                ),
                (
                    4..7,
                    Style {
                        code: true,
                        ..Style::default()
                    }
                ),
                (
                    end - 3..end,
                    Style {
                        bold: true,
                        italic: true,
                        ..Style::default()
                    }
                ),
            ]
        );
    }

    #[test]
    fn plain_streaming_prose_matches_the_full_gfm_parser() {
        let mut cache = Cache::default();
        for source in [
            "A plain sentence of ordinary prose.",
            "Привет, мир! 🦀",
            "这是一个测试。",
            "An apostrophe isn't formatting.",
            "План готов на 90%.",
            "A\u{200d}B",
        ] {
            assert!(plain_paragraph(source).is_some(), "{source}");
            assert_eq!(
                format!("{:?}", cache.blocks(source, true)),
                format!("{:?}", parse_blocks(source)),
                "{source}"
            );
        }
        assert!(cache.0.is_empty());
        for source in [
            "1. ordered",
            "www.example.com",
            "Visit WWW.example.com",
            "https://example.com",
            "person@example.com",
            "**bold**",
            "~~~",
            "hello\nworld",
            " leading",
            "trailing ",
            "A&copy;",
            "A\0B",
            "# title",
            "x\tX",
            "[link](https://example.com)",
            "\u{feff}BOM",
        ] {
            assert!(plain_paragraph(source).is_none(), "{source}");
            assert_eq!(
                format!("{:?}", cache.blocks(source, true)),
                format!("{:?}", parse_blocks(source)),
                "{source}"
            );
        }
    }

    #[test]
    fn returning_to_live_drops_archived_projections_and_keeps_live_cache_hits() {
        let mut cache = Cache::default();
        let live = [format!("**{}**", "живой ".repeat(1000)), "*second live*".to_owned()];
        let first = cache.blocks(&live[0], false);
        let second = cache.blocks(&live[1], false);
        for n in 0..6 {
            cache.blocks(&format!("**{n} {}**", "архив ".repeat(1000)), false);
        }
        let bytes = |cache: &Cache| cache.0.iter()
            .map(|(source, projection)| source.len() + projection_bytes(projection)).sum::<usize>();
        let before = bytes(&cache);
        assert_eq!(cache.0.len(), 8);

        cache.retain_live(live.iter().map(String::as_str));
        let after = bytes(&cache);
        eprintln!("Markdown cache-owned bytes: {before} → {after}");
        assert_eq!(cache.0.len(), 2, "paged Markdown remained after returning to live");
        assert!(after < before / 4);
        assert_eq!(cache.blocks(&live[0], false).as_ptr(), first.as_ptr());
        assert_eq!(cache.blocks(&live[1], false).as_ptr(), second.as_ptr());

        cache.retain_live(std::iter::empty());
        assert_eq!(cache.0.len(), 0);
        assert_eq!(cache.0.capacity(), 0);
    }


    #[test]
    fn plain_assistant_projection_borrows_large_source_instead_of_building_blocks() {
        let source = "План почти готов. Ёж 🦀! ".repeat(2000);
        let source = source.trim_end();
        let mut cache = Cache::default();
        for streaming in [true, false] {
            match cache.answer(source, streaming) {
                AnswerProjection::Plain(text) => {
                    eprintln!("plain assistant source borrowed: {} bytes", text.len());
                    assert_eq!(text, source);
                    assert_eq!(text.as_ptr(), source.as_ptr());
                }
                AnswerProjection::Blocks(_) => panic!("plain assistant projection still allocates blocks"),
            }
        }
        assert!(cache.0.is_empty());
        for source in ["**bold**", "www.example.com", "a\nb", "", "\u{feff}BOM"] {
            assert!(matches!(cache.answer(source, true), AnswerProjection::Blocks(_)));
        }
    }

    #[test]
    fn repaint_cache_shares_projected_rows_and_text_without_copying() {
        let mut cache = Cache::default();
        let source = format!("**{}**\n\n| a | b |\n|---|---|\n| мор | код |", "длинный 🦀 ".repeat(256));
        let first = cache.blocks(&source, false);
        let second = cache.blocks(&source, false);
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
        assert_eq!(first.as_ptr(), second.as_ptr(), "projected block array was copied");
        let Block::Paragraph { text: a, .. } = &first[0] else { panic!() };
        let Block::Paragraph { text: b, .. } = &second[0] else { panic!() };
        assert_eq!(a.value.as_ptr(), b.value.as_ptr());
        let Block::Table(a, ..) = &first[1] else { panic!() };
        let Block::Table(b, ..) = &second[1] else { panic!() };
        assert_eq!(a[1][1].as_ptr(), b[1][1].as_ptr());
        let streaming = cache.blocks(&source, true);
        assert_ne!(streaming.as_ptr(), first.as_ptr());
        for n in 0..Cache::MAX_ENTRIES {
            cache.blocks(&format!("*other {n}*"), false);
        }
        assert!(cache.0.iter().all(|(text, _)| text != &source));
        assert_eq!(first.as_ptr(), second.as_ptr());
    }

    #[test]
    fn repaint_cache_reuses_finished_projection_without_retaining_streams() {
        let mut cache = Cache::default();
        let source = "**Стабильный** ответ `Rust` 🦀";
        assert_eq!(
            format!("{:?}", cache.blocks(source, false)),
            format!("{:?}", blocks(source))
        );
        for n in 1..Cache::MAX_ENTRIES {
            cache.blocks(&format!("*other {n}*"), false);
        }
        let stored = cache.0.front().unwrap().0.as_ptr();
        assert_eq!(
            format!("{:?}", cache.blocks(source, false)),
            format!("{:?}", blocks(source))
        );
        // A hit reuses and promotes the existing source rather than parsing
        // into a new entry. Changing the source produces a distinct result.
        assert_eq!(cache.0.back().unwrap().0.as_ptr(), stored);
        assert_ne!(
            format!("{:?}", cache.blocks("*new fragment*", false)),
            format!("{:?}", cache.blocks(source, false))
        );
        for n in 0..Cache::MAX_ENTRIES * 2 {
            cache.blocks(&format!("streaming {n}"), true);
        }
        assert!(matches!(
            cache.blocks(&"x".repeat(Cache::MAX_SOURCE_BYTES + 1), false),
            Projection::Transient(_)
        ));
        assert!(matches!(cache.blocks(source, true), Projection::Transient(_)));
        assert!(matches!(cache.blocks(source, false), Projection::Retained(_)));
        let dense = "x\n\n".repeat(1500);
        assert!(dense.len() < Cache::MAX_SOURCE_BYTES);
        assert!(projection_bytes(&cache.blocks(&dense, false)) > Cache::MAX_ENTRY_BYTES);
        assert!(cache.0.iter().all(|(source, _)| source != &dense));
        assert_eq!(cache.0.len(), Cache::MAX_ENTRIES);
        assert!(
            cache
                .0
                .iter()
                .all(|(source, _)| !source.starts_with("streaming")
                    && source.len() <= Cache::MAX_SOURCE_BYTES)
        );
    }

    #[test]
    fn footnote_references_and_definitions_keep_the_same_label() {
        let layout = blocks("Ответ **[^NOTE]**.\n\n[^note]: Первое *замечание*.\n\n    Второе замечание.");
        let [
            Block::Paragraph { text, .. },
            Block::Paragraph { text: first, .. },
            Block::Paragraph { text: second, .. },
        ] = layout.as_slice() else {
            panic!("expected prose and two distinct footnote paragraphs: {layout:?}");
        };
        assert_eq!(text.value, "Ответ [^note].");
        let [(range, style)] = text.spans.as_slice() else {
            panic!("expected a styled reference");
        };
        assert_eq!(&text.value[range.clone()], "[^note]");
        assert!(style.bold && !style.link);
        assert_eq!(first.value, "[^note] Первое замечание.");
        let [(range, style)] = first.spans.as_slice() else {
            panic!("expected styled text in the note");
        };
        assert_eq!(&first.value[range.clone()], "замечание");
        assert!(style.italic);
        assert_eq!(second.value, "Второе замечание.");
    }

    #[test]
    fn footnote_does_not_disappear_inside_a_table_cell() {
        let layout = blocks("| Note |\n| --- |\n| Пояснение *[^src]* |\n\n[^src]: Источник.");
        let [Block::Table(rows, _, _), Block::Paragraph { text, .. }] = layout.as_slice() else {
            panic!("expected one table and one footnote");
        };
        assert_eq!(rows[1], ["Пояснение [^src]"]);
        assert_eq!(text.value, "[^src] Источник.");
    }

    #[test]
    fn code_block_takes_the_parser_owned_code_and_language() {
        let Node::Root(mut ast) = to_mdast("```text\nαβγ\n```", &ParseOptions::gfm()).unwrap()
        else {
            panic!("expected a markdown document");
        };
        let node = ast.children.pop().unwrap();
        let Node::Code(original) = &node else {
            panic!("expected a code block");
        };
        let body = original.value.as_ptr();
        let language = original.lang.as_ref().unwrap().as_ptr();
        let mut out = Vec::new();
        collect(&mut out, node, 0, "", false);
        let [Block::Code(lang, value, _)] = out.as_slice() else {
            panic!("expected a projected code block");
        };
        assert_eq!((lang.as_str(), value.as_str()), ("text", "αβγ"));
        assert_eq!(value.as_ptr(), body);
        assert_eq!(lang.as_ptr(), language);
    }

    #[test]
    fn reference_image_keeps_its_alt_text_and_surrounding_style() {
        let layout = blocks(
            "До **![схема][image]** и ![план](unused.png).\n\n[image]: unused-ref.png",
        );
        let [Block::Paragraph { text, .. }] = layout.as_slice() else {
            panic!("expected one paragraph");
        };
        assert_eq!(text.value, "До схема и план.");
        let [(range, style)] = text.spans.as_slice() else {
            panic!("expected bold alt text");
        };
        assert_eq!(&text.value[range.clone()], "схема");
        assert!(style.bold && !style.link);
    }

    #[test]
    fn table_keeps_alt_text_for_inline_and_reference_images() {
        let layout = blocks(
            "| Inline | Reference |\n| --- | --- |\n| ![план](unused.png) | **![схема][image]** |\n\n[image]: unused-ref.png",
        );
        let [Block::Table(rows, _, _)] = layout.as_slice() else {
            panic!("expected one table");
        };
        assert_eq!(rows[1], ["план", "схема"]);
    }

    #[test]
    fn empty_ordered_items_do_not_disappear() {
        let layout = blocks("1.\n2.\n3. third");
        let markers: Vec<_> = layout.iter().filter_map(|block| match block {
            Block::Paragraph { prefix, depth, .. } => Some((prefix.as_str(), *depth)),
            _ => None,
        }).collect();
        assert_eq!(markers, [("1.", 1), ("2.", 1), ("3.", 1)]);
    }

    #[test]
    fn list_containing_only_a_nested_list_keeps_both_markers() {
        let layout = blocks("-\n  - child");
        let markers: Vec<_> = layout.iter().filter_map(|block| match block {
            Block::Paragraph { prefix, depth, .. } => Some((prefix.as_str(), *depth)),
            _ => None,
        }).collect();
        assert_eq!(markers, [("•", 1), ("•", 2)]);
    }

    #[test]
    fn image_alt_text_survives_both_reference_styles_in_paragraphs_and_tables() {
        let layout = blocks(concat!(
            "**Direct ![first image](./one.png) and ![second image][ref]**\n\n",
            "| Images |\n",
            "| ------ |\n",
            "| ![inline table image](./two.png) / ![reference table image][ref] |\n\n",
            "[ref]: ./not-loaded.png\n",
        ));
        let [Block::Paragraph { text, .. }, Block::Table(rows, _, _)] = layout.as_slice() else {
            panic!("expected one paragraph and one table");
        };
        assert_eq!(
            (text.value.as_str(), rows[1][0].as_str()),
            (
                "Direct first image and second image",
                "inline table image / reference table image",
            )
        );
        assert_eq!(text.spans.len(), 1);
        assert_eq!(text.spans[0].0, 0..text.value.len());
        assert!(text.spans[0].1.bold);
    }

    #[test]
    fn ragged_tables_match_header_width_and_keep_alignment() {
        let source = "| left | center | right |\n| :--- | :---: | ---: |\n| one |\n| a | b | c | not shown |";
        let projected = blocks(source);
        let [Block::Table(rows, align, _)] = projected.as_slice() else {
            panic!("expected a table");
        };
        assert_eq!(align, &[AlignKind::Left, AlignKind::Center, AlignKind::Right]);
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), [3, 1, 3]);
        assert_eq!(rows[1], ["one"]);
        assert_eq!(rows[2], ["a", "b", "c"]);
    }

    #[test]
    fn single_literal_table_cells_move_parser_buffers() {
        let body = "abc".repeat(10_000);
        let source = format!("| plain | code |\n| --- | --- |\n| {body} | `{body}` |");
        let Node::Root(mut root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let table = root.children.pop().unwrap();
        let cells = table.children().unwrap()[1].children().unwrap();
        let [Node::Text(plain)] = cells[0].children().unwrap().as_slice() else { panic!() };
        let [Node::InlineCode(code)] = cells[1].children().unwrap().as_slice() else { panic!() };
        let ptrs = [plain.value.as_ptr(), code.value.as_ptr()];
        let mut out = Vec::new();
        collect(&mut out, table, 0, "", false);
        let [Block::Table(rows, _, _)] = out.as_slice() else { panic!() };
        assert_eq!(rows[1], [body.clone(), body]);
        assert_eq!([rows[1][0].as_ptr(), rows[1][1].as_ptr()], ptrs);
    }

    #[test]
    fn table_projection_reuses_nested_text_without_changing_mixed_cells() {
        let label = "ритм 🦀 ".repeat(4096);
        let label = label.trim_end();
        let source = format!(
            "| styled | mixed |\n| --- | --- |\n| **[{label}](#local)** | **alpha** `β` ![γ](#local) |"
        );
        let Node::Root(mut root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else {
            panic!("expected markdown root");
        };
        let table = root.children.pop().unwrap();
        let cells = table.children().unwrap()[1].children().unwrap();
        let [Node::Strong(strong)] = cells[0].children().unwrap().as_slice() else {
            panic!("expected strong text");
        };
        let [Node::Link(link)] = strong.children.as_slice() else {
            panic!("expected link inside strong text");
        };
        let [Node::Text(leaf)] = link.children.as_slice() else {
            panic!("expected a single text leaf");
        };
        let ptr = leaf.value.as_ptr();
        let mut out = Vec::new();
        collect(&mut out, table, 0, "", false);
        let [Block::Table(rows, _, _)] = out.as_slice() else { panic!("expected table") };
        assert_eq!(rows[1], [label, "alpha β γ"]);
        assert_eq!(rows[1][0].as_ptr(), ptr, "copied nested table text");
    }

    #[test]
    fn a_large_formatted_leaf_moves_its_parser_buffer_without_losing_style() {
        let body = "пример 🦀 ".repeat(4_096);
        let source = format!("**{}**", body.trim_end());
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else {
            panic!("expected a parsed document");
        };
        let [paragraph] = root.children.as_slice() else { panic!("expected a paragraph") };
        let [strong] = paragraph.children().unwrap().as_slice() else { panic!("expected bold") };
        let [Node::Text(leaf)] = strong.children().unwrap().as_slice() else {
            panic!("expected one text leaf");
        };
        let ptr = leaf.value.as_ptr();
        let mut projected = Vec::new();
        for node in root.children {
            collect(&mut projected, node, 0, "", false);
        }
        let [Block::Paragraph { text, .. }] = projected.as_slice() else { panic!() };
        assert_eq!(text.value, body.trim_end());
        assert_eq!(text.spans, [(0..text.value.len(), Style { bold: true, ..Style::default() })]);
        assert_eq!(text.value.as_ptr(), ptr, "projection copied the styled leaf");
    }

    #[test]
    fn parser_moves_single_literal_paragraph_and_heading_text() {
        let body = "abc\n".repeat(10_000);
        let source = format!("# Heading\n\n{body}");
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut layout = Vec::new();
        for node in root.children {
            let [Node::Text(leaf)] = node.children().unwrap().as_slice() else { panic!() };
            let ptr = leaf.value.as_ptr();
            let len = leaf.value.len();
            collect(&mut layout, node, 0, "", false);
            let Block::Paragraph { text, .. } = layout.last().unwrap() else { panic!() };
            assert_eq!(text.value.len(), len);
            assert!(text.spans.is_empty());
            assert_eq!(text.value.as_ptr(), ptr);
        }
    }

    #[test]
    fn desktop_sample_and_rich_text() {
        let state: crate::wire::State = serde_json::from_str(include_str!("preview.json")).unwrap();
        let answer = state
            .messages
            .iter()
            .find(|m| matches!(m.role, crate::wire::Role::Assistant))
            .expect("the example ends with a rich-text answer");
        let layout = blocks(&answer.text);
        assert_eq!(layout.len(), 4);
        assert!(matches!(&layout[1],Block::Paragraph{prefix,..} if prefix=="•"));
        let layout = blocks(
            "**Привет** `λ`\n\n- [x] OK\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```sh\nls -l\n```",
        );
        let Block::Paragraph { text, .. } = &layout[0] else {
            panic!()
        };
        assert_eq!(&text.value[text.spans[0].0.clone()], "Привет");
        assert!(text.spans[1].1.code);
        assert!(matches!(&layout[2],Block::Table(rows, _, _) if rows[1][1]=="2"));
        assert!(matches!(&layout[3],Block::Code(lang,src,_) if lang=="sh" && src=="ls -l"));
    }
}
