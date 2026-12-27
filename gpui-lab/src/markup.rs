//! A local-only projection: no HTML execution, remote images or link previews.
//! Keep the original message for copy and a separate, selectable display line.
pub(crate) use markdown::mdast::AlignKind;
use markdown::{ParseOptions, mdast::Node, to_mdast};
use std::{collections::VecDeque, fmt, mem::size_of, ops::Range, sync::Arc};

#[derive(Clone, Default, Debug)]
pub struct Text<T = String> {
    pub value: T,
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
pub enum Block<T = String> {
    Paragraph {
        text: Text<T>,
        prefix: String,
        heading: u8,
        quote: bool,
        depth: usize,
    },
    Code(String, T, Placement),
    Table(Table<T>, Box<[AlignKind]>, Placement),
    Rule(Placement),
}
impl Block {
    fn into_renderable<T: From<String>>(self) -> Block<T> {
        match self {
            Self::Paragraph { text, prefix, heading, quote, depth } => Block::Paragraph {
                text: Text { value: text.value.into(), spans: text.spans },
                prefix, heading, quote, depth,
            },
            Self::Code(language, text, placement) => Block::Code(language, text.into(), placement),
            Self::Table(rows, align, placement) => Block::Table(
                Table {
                    cells: rows.cells.into_vec().into_iter().map(T::from).collect(),
                    row_ends: rows.row_ends,
                },
                align,
                placement,
            ),
            Self::Rule(placement) => Block::Rule(placement),
        }
    }
}

// Charge the backing array lengths below. A boxed slice roundtrip makes
// this exact without depending on Vec's in-place collection specialization.
fn exact_vec<T>(items: impl Iterator<Item = T>) -> Vec<T> {
    items.collect::<Vec<_>>().into_boxed_slice().into_vec()
}

// Pack the cells without allocating a Vec for every row. Equal adjacent
// offsets represent empty rows; short rows remain short, not padded.
#[derive(Clone)]
pub struct Table<T = String> {
    cells: Box<[T]>,
    row_ends: Box<[usize]>,
}

impl Table {
    fn new(children: Vec<Node>, columns: usize) -> Self {
        let count = children.iter().map(|row| match row {
            Node::TableRow(row) => row.children.len().min(columns),
            _ => 0,
        }).sum();
        let mut cells = Vec::with_capacity(count);
        let mut row_ends = Vec::with_capacity(children.len());
        Self::append_rows(children, columns, &mut cells, &mut row_ends);
        Self { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice() }
    }

    fn append_rows(
        children: impl IntoIterator<Item = Node>,
        columns: usize,
        cells: &mut Vec<String>,
        row_ends: &mut Vec<usize>,
    ) {
        for node in children {
            let Node::TableRow(row) = node else { continue };
            cells.extend(row.children.into_iter().take(columns).filter_map(|cell| match cell {
                Node::TableCell(cell) => Some(table_cell(cell.children)),
                _ => None,
            }));
            row_ends.push(cells.len());
        }
    }
}

impl<T> Table<T> {
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &[T]> {
        let mut start = 0;
        self.row_ends.iter().map(move |&end| {
            let row = &self.cells[start..end];
            start = end;
            row
        })
    }
}

impl<T: fmt::Debug> fmt::Debug for Table<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[cfg(test)]
impl<T> std::ops::Index<usize> for Table<T> {
    type Output = [T];

    fn index(&self, index: usize) -> &Self::Output {
        let start = index.checked_sub(1).map_or(0, |i| self.row_ends[i]);
        &self.cells[start..self.row_ends[index]]
    }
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

const BULLET: &str = "•";
const CHECKED: &str = "☑";
const UNCHECKED: &str = "☐";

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
                    Some(true) => CHECKED.into(),
                    Some(false) => UNCHECKED.into(),
                    None if l.ordered => format!("{}.", l.start.unwrap_or(1) as usize + n),
                    None => BULLET.into(),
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
                Table::new(t.children, columns),
                t.align.into_boxed_slice(),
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
pub(crate) enum AnswerProjection<'a, T> {
    Plain(&'a str),
    SharedPlain(Arc<str>),
    Blocks(Projection<T>),
}

pub(crate) enum Projection<T> {
    Transient(Vec<Block>),
    Retained(Arc<Vec<Block<T>>>),
}

#[cfg(test)]
impl<T: std::fmt::Debug> std::fmt::Debug for Projection<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transient(blocks) => blocks.fmt(f),
            Self::Retained(blocks) => blocks.fmt(f),
        }
    }
}

/// A byte-budgeted cache of the renderer's cloneable text. Source equality
/// matters: the same row ID may get a different history fragment.
#[derive(Default)]
pub(crate) struct Cache<T> {
    finished: VecDeque<Entry<T>>,
    live: Option<LiveProjection<T>>,
}

enum LiveProjection<T> {
    Plain(Arc<str>),
    Rich {
        source: Box<str>,
        blocks: Arc<Vec<Block<T>>>,
    },
}

impl<T> LiveProjection<T> {
    fn source(&self) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Rich { source, .. } => source,
        }
    }
}

struct Entry<T> {
    source: Box<str>,
    blocks: Arc<Vec<Block<T>>>,
    bytes: usize,
}

impl<T: From<String>> Cache<T> {
    const MAX_ENTRIES: usize = 8;
    const MAX_BYTES: usize = 256 * 1024;
    // A large answer must not use the whole cache by itself.
    const MAX_ENTRY_BYTES: usize = Self::MAX_BYTES / 2;
    const MIN_LIVE_SOURCE: usize = 256;
    const MAX_LIVE_SOURCE: usize = 8 * 1024;
    const MAX_LIVE_BYTES: usize = 32 * 1024;

    /// The reader discarded its paged archive. Do not retain cached
    /// Markdown unless the same source still exists in the live window.
    pub(crate) fn retain_live<'a>(&mut self, sources: impl Iterator<Item = &'a str> + Clone) {
        self.finished.retain(|entry| sources.clone().any(|live| live == entry.source.as_ref()));
        if self.finished.is_empty() {
            self.finished = VecDeque::new();
        }
    }

    pub(crate) fn answer<'a>(&mut self, source: &'a str, streaming: bool) -> AnswerProjection<'a, T> {
        // A closing Markdown marker can follow a long prose prefix. The
        // same classifier must reject such a final byte, so avoid walking
        // the prefix before using the original rich/cached path.
        let tail_markup = source.len() >= 4 * 1024
            && PLAIN_BYTES[usize::from(source.as_bytes()[source.len() - 1])] == MARKUP;
        if !tail_markup && plain_source(source) {
            // The renderer can build its shared text directly from the
            // message; do not allocate a temporary String and block vector.
            AnswerProjection::Plain(source)
        } else {
            AnswerProjection::Blocks(self.rich_blocks(source, streaming))
        }
    }

    pub(crate) fn retain_live_answer(&mut self, source: Option<&str>) {
        if self.live.as_ref().is_some_and(|entry| Some(entry.source()) != source) {
            self.live = None;
        }
    }

    /// Only the current live assistant may use this slot. A redraw of the
    /// same text can reuse its parse; new bytes always take the full GFM path.
    pub(crate) fn live_answer<'a>(&mut self, source: &'a str) -> AnswerProjection<'a, T> {
        if !(Self::MIN_LIVE_SOURCE..=Self::MAX_LIVE_SOURCE).contains(&source.len()) {
            self.live = None;
            return self.answer(source, true);
        }
        if let Some(entry) = &self.live {
            if entry.source() == source {
                return match entry {
                    LiveProjection::Plain(text) => AnswerProjection::SharedPlain(text.clone()),
                    LiveProjection::Rich { blocks, .. } => {
                        AnswerProjection::Blocks(Projection::Retained(blocks.clone()))
                    }
                };
            }
            // Retire the previous projection before parsing even when
            // a caller has not pruned the slot.
            self.live = None;
        }
        let projection = self.answer(source, true);
        let blocks = match projection {
            AnswerProjection::Plain(text) => {
                // The same backing checks exact source equality and feeds the
                // text element. No second retained copy just for matching.
                let text = Arc::<str>::from(text);
                self.live = Some(LiveProjection::Plain(text.clone()));
                return AnswerProjection::SharedPlain(text);
            }
            AnswerProjection::Blocks(Projection::Transient(blocks)) => blocks,
            other => return other,
        };
        let header = size_of::<LiveProjection<T>>() + size_of::<Vec<Block<T>>>() + 2 * size_of::<usize>();
        if header + source.len() + projection_bytes::<T>(&blocks) > Self::MAX_LIVE_BYTES {
            return AnswerProjection::Blocks(Projection::Transient(blocks));
        }
        let blocks = Arc::new(exact_vec(blocks.into_iter().map(Block::into_renderable::<T>)));
        self.live = Some(LiveProjection::Rich {
            source: source.into(),
            blocks: blocks.clone(),
        });
        AnswerProjection::Blocks(Projection::Retained(blocks))
    }

    #[cfg(test)]
    fn blocks(&mut self, source: &str, streaming: bool) -> Projection<T> {
        match self.answer(source, streaming) {
            AnswerProjection::Plain(text) => Projection::Transient(vec![literal_paragraph(text)]),
            AnswerProjection::SharedPlain(text) => Projection::Transient(vec![literal_paragraph(&text)]),
            AnswerProjection::Blocks(blocks) => blocks,
        }
    }

    fn rich_blocks(&mut self, source: &str, streaming: bool) -> Projection<T> {
        if streaming || source.len() >= Self::MAX_ENTRY_BYTES || source.is_empty() {
            return Projection::Transient(parse_blocks(source));
        }
        if let Some(index) = self.finished.iter().position(|entry| entry.source.as_ref() == source) {
            let hit = self.finished.remove(index).expect("located cache entry");
            let result = hit.blocks.clone();
            self.finished.push_back(hit);
            return Projection::Retained(result);
        }
        let parsed = parse_blocks(source);
        let header = size_of::<Vec<Block<T>>>() + 2 * size_of::<usize>();
        let bytes = projection_bytes::<T>(&parsed) + header + source.len();
        if bytes > Self::MAX_ENTRY_BYTES {
            return Projection::Transient(parsed);
        }

        // Budget backing capacities, not text lengths. Different sizes can
        // use the same total budget without re-parsing a 20–60 KiB answer
        // at every repaint. Hits don't rescan the allocation costs.
        if self.finished.capacity() == 0 {
            self.finished = VecDeque::with_capacity(Self::MAX_ENTRIES);
        }
        let budget = Self::MAX_BYTES - self.finished.capacity() * size_of::<Entry<T>>();
        let mut used = self.finished.iter().map(|entry| entry.bytes).sum::<usize>();
        while self.finished.len() == Self::MAX_ENTRIES || used + bytes > budget {
            used -= self.finished.pop_front().expect("occupied cache budget").bytes;
        }
        let blocks = Arc::new(exact_vec(parsed.into_iter().map(Block::into_renderable::<T>)));
        self.finished.push_back(Entry { source: source.into(), blocks: blocks.clone(), bytes });
        Projection::Retained(blocks)
    }
}

fn projection_bytes<T>(blocks: &[Block]) -> usize {
    fn vector_bytes<T>(v: &Vec<T>) -> usize {
        v.capacity() * size_of::<T>()
    }
    fn shared_heap(text: &str) -> usize {
        // A conservative bound for GPUI's shared heap string, even when a
        // short string is actually inlined. Converted arrays use exact_vec.
        let align = size_of::<usize>();
        (text.len() + 2 * align).next_multiple_of(align)
    }
    blocks.len() * size_of::<Block<T>>()
        + blocks.iter().map(|block| match block {
            Block::Paragraph { text, prefix, .. } => {
                shared_heap(&text.value) + vector_bytes(&text.spans) + prefix.capacity()
            }
            Block::Code(language, code, place) => {
                language.capacity() + shared_heap(code) + place.prefix.capacity()
            }
            Block::Table(rows, align, place) => {
                place.prefix.capacity()
                    + std::mem::size_of_val(align.as_ref())
                    + std::mem::size_of_val(rows.row_ends.as_ref())
                    + rows.cells.len() * size_of::<T>()
                    + rows.cells.iter().map(|cell| shared_heap(cell)).sum::<usize>()
            }
            Block::Rule(place) => place.prefix.capacity(),
        }).sum::<usize>()
}

// Classify the byte once. Only an ASCII w or the lead byte of a
// potential BOM needs to look at adjacent bytes before taking the fast path.
const PROSE: u8 = 0;
const CONTEXTUAL: u8 = 2;
const MARKUP: u8 = 1;

const PLAIN_BYTES: [u8; 256] = {
    let mut classes = [MARKUP; 256];
    let mut i = 0;
    while i < classes.len() {
        classes[i] = match i as u8 {
            b'w' | b'W' | 0xef => CONTEXTUAL,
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
            | 128..=255 => PROSE,
            _ => MARKUP,
        };
        i += 1;
    }
    classes
};

/// Streaming chat frequently has a single line of ordinary prose so far.
/// Only skip the parser when no block/inline construct or GFM autolink
/// can start. Everything outside this deliberately narrow case is parsed.
#[inline(never)]
fn plain_source(source: &str) -> bool {
    source.as_bytes().first().is_some_and(|first| !first.is_ascii_digit())
        && literal_inline(source)
}

#[inline]
fn literal_inline(source: &str) -> bool {
    let bytes = source.as_bytes();
    // An unchanged trimmed length proves the trimmed subslice is the
    // entire source. Comparing the bytes again cannot add information.
    source.trim().len() == source.len()
        && if bytes.len() >= 4 * 1024 {
            long_literal_bytes(bytes)
        } else {
            bytes.iter().enumerate().all(|(at, &byte)| literal_byte(bytes, at, byte))
        }
}

#[inline]
fn literal_byte(bytes: &[u8], at: usize, byte: u8) -> bool {
    match PLAIN_BYTES[usize::from(byte)] {
        PROSE => true,
        // The period and BOM checks preserve the existing GFM guards,
        // including lookahead which crosses a batch boundary.
        CONTEXTUAL if byte == 0xef => !bytes[at..].starts_with(&[0xef, 0xbb, 0xbf]),
        CONTEXTUAL => bytes.get(at + 3) != Some(&b'.')
            || !bytes[at..at + 3].eq_ignore_ascii_case(b"www"),
        _ => false,
    }
}

#[inline(never)]
fn long_literal_bytes(bytes: &[u8]) -> bool {
    let (chunks, tail) = bytes.as_chunks::<8>();
    let class = |byte: u8| PLAIN_BYTES[usize::from(byte)];
    for (n, &[a, b, c, d, e, f, g, h]) in chunks.iter().enumerate() {
        let flags = class(a) | class(b) | class(c) | class(d)
            | class(e) | class(f) | class(g) | class(h);
        if flags & MARKUP != 0 {
            return false;
        }
        if flags & CONTEXTUAL != 0
            && !chunks[n].iter().enumerate().all(|(i, &byte)| literal_byte(bytes, n * 8 + i, byte))
        {
            return false;
        }
    }
    let offset = bytes.len() - tail.len();
    tail.iter().enumerate().all(|(i, &byte)| literal_byte(bytes, offset + i, byte))
}

#[cfg(test)]
#[test]
fn plain_gate_rejects_late_markup_and_accepts_letter_or_dot_runs() {
    let prefix = "Обычный текст 🦀. ".repeat(800);
    for tail in ["вот слово", "W", "WWW", "w..w", "...", "wi.w", "᠎"] {
        assert!(plain_source(&format!("{prefix}{tail}")), "{tail}");
    }
    for tail in ["wWw.", "**format**", "\u{feff}byte order mark", "\u{a0}", "contact@example.com", "\r\n"] {
        assert!(!plain_source(&format!("{prefix}{tail}")), "{tail}");
    }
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

// Exact subset of GFM: unindented, single-line prose paragraphs
// separated by one empty line. In particular, hard breaks, ordered lists,
// escaping, links and all other rich cases keep the complete parser.
fn plain_paragraphs(source: &str) -> Option<Vec<Block>> {
    if source.len() < 4 * 1024 || PLAIN_BYTES[source.as_bytes()[0] as usize] == MARKUP {
        return None;
    }
    let paragraphs = source.split("\n\n");
    let mut check = paragraphs.clone();
    let first = check.next()?;
    if first.len() == source.len() || !plain_source(first) || !check.all(plain_source) {
        return None;
    }
    Some(paragraphs.map(literal_paragraph).collect())
}

// A soft LF between unindented literal lines stays a LF in the existing
// paragraph display text. Keep the GFM parser for hard breaks, line-leading
// block syntax and any inline construct, including one late in the input.
fn wrapped_plain_paragraphs(source: &str) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len())
        || PLAIN_BYTES[source.as_bytes()[0] as usize] == MARKUP
    {
        return None;
    }
    let source = source.strip_suffix('\n').unwrap_or(source);
    let (_, last) = source.rsplit_once('\n')?;
    if !plain_source(last) {
        return None;
    }
    let paragraphs = source.split("\n\n");
    let mut wrapped = false;
    let mut count = 0;
    for paragraph in paragraphs.clone() {
        if let Some((first, rest)) = paragraph.split_once('\n') {
            if !plain_source(first) || !rest.split('\n').all(plain_source) {
                return None;
            }
            wrapped = true;
        } else if !plain_source(paragraph) {
            return None;
        }
        count += 1;
    }
    if !wrapped {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    out.extend(paragraphs.map(literal_paragraph));
    Some(out)
}

#[inline(never)]
fn ordinary_wrapped_prose(source: &str) -> Option<Vec<Block>> {
    if !(512..8 * 1024).contains(&source.len())
        || PLAIN_BYTES[source.as_bytes()[0] as usize] == MARKUP
    {
        return None;
    }
    let body = source.strip_suffix('\n').unwrap_or(source);
    if body.len() == source.len() && !body.contains('\n') {
        return None;
    }
    // New Markdown usually arrives at the end of a reply. Prove the lines
    // from there first and leave any rich content to the full parser.
    let mut count = 1;
    let mut blank = true;
    for line in body.rsplit('\n') {
        if line.is_empty() {
            // Keep the small live projection bounded even with many
            // short paragraphs. Empty/consecutive lines keep the parser.
            if blank || count == 4 {
                return None;
            }
            count += 1;
            blank = true;
        } else if plain_source(line) {
            blank = false;
        } else {
            return None;
        }
    }
    if blank {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    out.extend(body.split("\n\n").map(literal_paragraph));
    Some(out)
}

// A short, complete bold lead must not force the Markdown parser to
// materialize an otherwise literal long answer. Keep this limited to one
// verified lead and the same plain lines/paragraph separators used above.
#[inline(never)]
fn bold_lead_plain(source: &str) -> Option<Vec<Block>> {
    const LEAD_BYTES: usize = 96;
    let rest = source.strip_prefix("**")?;
    let end = rest[..rest.floor_char_boundary(LEAD_BYTES.min(rest.len()))].find("**")?;
    let label = &rest[..end];
    if label.is_empty()
        || label.bytes().any(|byte| {
            byte.is_ascii_control() || matches!(byte, b'*' | b'\\' | b'[' | b']' | b'<' | b'>')
        })
    {
        return None;
    }
    let (separator, body) = match rest[end + 2..].as_bytes() {
        [b'\n', b'\n', ..] => (None, &rest[end + 4..]),
        [b'\n', ..] => (Some('\n'), &rest[end + 3..]),
        [b' ', ..] => (Some(' '), &rest[end + 3..]),
        _ => return None,
    };
    let body = body.strip_suffix('\n').unwrap_or(body);
    let paragraphs = body.split("\n\n");
    let mut count = 0;
    for paragraph in paragraphs.clone() {
        if !paragraph.split('\n').all(plain_source) {
            return None;
        }
        count += 1;
    }

    // The closed delimiter is followed by whitespace, just as at the end
    // of this bounded parse. The validated literal body cannot reopen it
    // or contribute reference definitions or block syntax.
    let Node::Root(mut doc) = to_mdast(&source[..end + 4], &ParseOptions::gfm()).ok()? else {
        return None;
    };
    if doc.children.len() != 1 {
        return None;
    }
    let Node::Paragraph(paragraph) = doc.children.pop()? else { return None };
    if !matches!(paragraph.children.as_slice(), [Node::Strong(_)]) {
        return None;
    }
    let mut text = paragraph_text(paragraph.children);
    let mut paragraphs = paragraphs;
    if let Some(separator) = separator {
        let first = paragraphs.next()?;
        text.value.reserve_exact(1 + first.len());
        text.value.push(separator);
        text.value.push_str(first);
    }
    let mut out = Vec::with_capacity(count + usize::from(separator.is_none()));
    out.push(Block::Paragraph {
        text,
        prefix: String::new(),
        heading: 0,
        quote: false,
        depth: 0,
    });
    out.extend(paragraphs.map(literal_paragraph));
    Some(out)
}

// A contiguous, explicitly marked quote with only literal lines has
// the same paragraphs and soft breaks as top-level literal prose.
// Leave lazy continuation, nesting, rich blocks and ambiguous breaks
// to the complete parser; do not allocate until all lines are known.
#[inline(never)]
fn literal_quoted_paragraphs(source: &str) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    // A late link, nested quote or unquoted continuation often ends an
    // otherwise literal block. Reject it before scanning all older lines.
    let tail = source.len().saturating_sub(1024);
    if let Some(lf) = memchr::memchr(b'\n', &source.as_bytes()[tail..]) {
        let mut lines = source[tail + lf + 1..].split('\n');
        let literal = |line: &str| line.strip_prefix("> ").is_some_and(plain_source);
        if !lines.next_back().is_some_and(literal)
            || !lines.all(|line| matches!(line, ">" | "> ") || literal(line))
        {
            return None;
        }
    }
    let lines = source.strip_prefix('>')?.split("\n>");
    let blank = |line: &str| matches!(line, "" | " ");
    let mut count = 0;
    let mut between = true;
    for line in lines.clone() {
        if blank(line) {
            if between {
                return None;
            }
            between = true;
        } else if line.strip_prefix(' ').is_some_and(plain_source) {
            if between {
                count += 1;
                between = false;
            }
        } else {
            return None;
        }
    }
    if between {
        return None;
    }

    let mut blocks = Vec::with_capacity(count);
    let mut lines = lines;
    for _ in 0..count {
        let group = lines.clone();
        // Strip one ASCII space per line, then restore one LF between
        // lines: the exact joined size is one less than the raw sum.
        let bytes = lines.by_ref()
            .take_while(|line| !blank(line))
            .map(str::len)
            .sum::<usize>() - 1;
        let mut value = String::with_capacity(bytes);
        for (i, line) in group.take_while(|line| !blank(line)).enumerate() {
            if i != 0 {
                value.push('\n');
            }
            value.push_str(&line[1..]);
        }
        blocks.push(Block::Paragraph {
            text: Text { value, ..Text::default() },
            prefix: String::new(),
            heading: 0,
            quote: true,
            depth: 0,
        });
    }
    Some(blocks)
}

// These are independent top-level paragraphs. An alphabetical first
// character rules out block prefixes, and there is no following line in a
// paragraph for a heading/table delimiter. Brackets, angle syntax and
// escapes (including document-wide references) stay on the complete parser.
fn batchable_paragraph(p: &str) -> bool {
    p.len() <= 8 * 1024
        && p.chars().next().is_some_and(char::is_alphabetic)
        && p.trim_end() == p
        && !p.bytes().any(|b| b.is_ascii_control() || matches!(b, b'[' | b']' | b'<' | b'>' | b'\\'))
}

fn batched_rich_paragraphs(source: &str) -> Option<Vec<Block>> {
    const BATCH_BYTES: usize = 16 * 1024;
    if !(40 * 1024..=96 * 1024).contains(&source.len()) {
        return None;
    }
    // Verify the entire input before producing any blocks. Each batch ends
    // at a blank line; emphasis, inline code and autolinks are then local
    // to one paragraph even though the parser is still the full GFM parser.
    let mut rest = source.strip_suffix('\n').unwrap_or(source);
    // Reject a trailing code fence, definition or other block before
    // scanning a long prefix that would immediately go through GFM again.
    if let Some((_, last)) = rest.rsplit_once("\n\n")
        && !batchable_paragraph(last)
    {
        return None;
    }
    if !rest.split("\n\n").all(batchable_paragraph) {
        return None;
    }

    let mut out = Vec::new();
    let options = ParseOptions::gfm();
    while !rest.is_empty() {
        let part = if rest.len() > BATCH_BYTES {
            let cut = rest[..rest.floor_char_boundary(BATCH_BYTES)].rfind("\n\n")?;
            let (part, suffix) = rest.split_at(cut);
            rest = &suffix[2..];
            part
        } else {
            std::mem::take(&mut rest)
        };
        let Node::Root(doc) = to_mdast(part, &options).ok()? else {
            return None;
        };
        if !doc.children.iter().all(|node| matches!(node, Node::Paragraph(_))) {
            return None;
        }
        collect_children(&mut out, doc.children, 0, "", false);
    }
    Some(out)
}

// Only a verified rectangular row may be split this way. The normal
// parser still handles escaped separators and any nonliteral cell content.
fn literal_table_cells(row: &str) -> impl Iterator<Item = &str> {
    row[1..row.len() - 1].split('|').map(|cell| cell.trim_matches(' '))
}

// After the ordinary rectangular and literal checks, handle only a few
// rich body rows separately. Leave dense inline markup on the existing
// bounded batch path, without allocating any staging for this plan.
#[cold]
#[inline(never)]
fn sparse_rich_table(prefix: &str, body: &str, rows: usize, columns: usize) -> Option<Block> {
    let mut rich_rows = [usize::MAX; 4];
    let mut rich_count = 0;
    let mut literal_bytes = 0;
    for (index, line) in body.split_terminator('\n').enumerate() {
        if literal_table_cells(line).all(literal_inline) {
            literal_bytes += line.len();
        } else {
            *rich_rows.get_mut(rich_count)? = index;
            rich_count += 1;
        }
    }

    // Four wide formatted rows may be the entire table. Only reparse
    // the header for each rich row when that skips more literal input.
    if literal_bytes <= rich_count * prefix.len() {
        return None;
    }

    let options = ParseOptions::gfm();
    let parse = |source: &str, expected: usize| {
        let Node::Root(mut root) = to_mdast(source, &options).ok()? else { return None; };
        if root.children.len() != 1 {
            return None;
        }
        let Node::Table(table) = root.children.pop()? else { return None; };
        if table.align.len() != columns || table.children.len() != expected
            || table.children.iter().any(|node| !matches!(node, Node::TableRow(row) if row.children.len() == columns))
        {
            return None;
        }
        Some(table)
    };

    let header = parse(prefix, 1)?;
    let mut cells = Vec::with_capacity(rows * columns);
    let mut row_ends = Vec::with_capacity(rows);
    Table::append_rows(header.children, columns, &mut cells, &mut row_ends);
    let mut rich = &rich_rows[..rich_count];
    let mut scratch = String::new();
    for (index, line) in body.split_inclusive('\n').enumerate() {
        if rich.first() == Some(&index) {
            scratch.clear();
            scratch.push_str(prefix);
            scratch.push_str(line);
            let table = parse(&scratch, 2)?;
            // Drop the synthetic header; keep the actual row interpreted by
            // the same grammar and alignment as the original table.
            Table::append_rows(table.children.into_iter().skip(1), columns, &mut cells, &mut row_ends);
            rich = &rich[1..];
        } else {
            let line = line.strip_suffix('\n').unwrap_or(line);
            cells.extend(literal_table_cells(line).map(str::to_owned));
            row_ends.push(cells.len());
        }
    }
    debug_assert_eq!(row_ends.len(), rows);
    debug_assert_eq!(cells.len(), rows * columns);
    Some(Block::Table(
        Table { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice() },
        header.align.into_boxed_slice(), Placement::new(0, "", false),
    ))
}

// A standalone, rectangular GFM table has independent body rows. Parse
// bounded batches with the same header and alignment; only the packed output
// survives a batch. A mixed document, ragged rows or escapes need the full
// parser so neither block boundaries nor document references can change.
fn batched_table(source: &str) -> Option<Block> {
    const BATCH_BYTES: usize = 16 * 1024;
    const ROW_BYTES: usize = 8 * 1024;
    if !source.starts_with('|') || !(32 * 1024..=96 * 1024).contains(&source.len()) {
        return None;
    }
    let (header, rest) = source.split_once('\n')?;
    let (delimiter, body) = rest.split_once('\n')?;
    let prefix = &source[..source.len() - body.len()];
    let cells_of = |line: &str| {
        let line = line.strip_prefix('|')?.strip_suffix('|')?;
        if line.len() > ROW_BYTES {
            return None;
        }
        let mut cols = 1;
        for b in line.bytes() {
            if b == b'\\' || b.is_ascii_control() {
                return None;
            }
            cols += usize::from(b == b'|');
        }
        Some(cols)
    };
    if prefix.len() > 1024 || body.is_empty() {
        return None;
    }
    let columns = cells_of(header)?;
    let alignment = delimiter.strip_prefix('|')?.strip_suffix('|')?.split('|');
    let last = body.strip_suffix('\n').unwrap_or(body).rsplit('\n').next()?;
    if !(2..=32).contains(&columns) || cells_of(delimiter) != Some(columns)
        || !alignment.into_iter().all(|cell| {
            let cell = cell.trim_matches(' ');
            let cell = cell.strip_prefix(':').unwrap_or(cell);
            let cell = cell.strip_suffix(':').unwrap_or(cell);
            !cell.is_empty() && cell.bytes().all(|b| b == b'-')
        })
        || cells_of(last) != Some(columns)
    {
        return None;
    }
    let mut rows = 1;
    let mut literal = literal_table_cells(last).all(literal_inline);
    for row in body.split_terminator('\n') {
        if cells_of(row) != Some(columns) {
            return None;
        }
        literal = literal && literal_table_cells(row).all(literal_inline);
        rows += 1;
    }
    if !literal
        && let Some(table) = sparse_rich_table(prefix, body, rows, columns)
    {
        return Some(table);
    }
    let mut cells = Vec::with_capacity(rows * columns);
    let mut row_ends = Vec::with_capacity(rows);
    let mut align = None;
    let mut scratch = String::new();
    let options = ParseOptions::gfm();
    let mut flush = |start: usize, end: usize, row_count: usize| -> Option<()> {
        let part = if start == 0 {
            &source[..prefix.len() + end]
        } else {
            scratch.clear();
            scratch.push_str(prefix);
            scratch.push_str(&body[start..end]);
            &scratch
        };
        let Node::Root(mut root) = to_mdast(part, &options).ok()? else { return None };
        if root.children.len() != 1 {
            return None;
        }
        let Node::Table(table) = root.children.pop()? else { return None };
        if table.align.len() != columns || table.children.len() != row_count + 1
            || table.children.iter().any(|r| !matches!(r, Node::TableRow(r) if r.children.len() == columns))
        {
            return None;
        }
        let mut items = table.children.into_iter();
        if start == 0 {
            align = Some(table.align.into_boxed_slice());
        } else {
            items.next(); // The synthetic header was already projected.
        }
        Table::append_rows(items, columns, &mut cells, &mut row_ends);
        Some(())
    };
    if literal {
        // The exact GFM header/alignment is kept, including formatted header
        // cells. A data cell with no inline grammar needs only its text.
        flush(0, 0, 0)?;
        for line in body.split_terminator('\n') {
            cells.extend(literal_table_cells(line).map(str::to_owned));
            row_ends.push(cells.len());
        }
    } else {
        let (mut start, mut end, mut count) = (0, 0, 0);
        for line in body.split_inclusive('\n') {
            if end - start + line.len() > BATCH_BYTES {
                flush(start, end, count)?;
                start = end;
                count = 0;
            }
            end += line.len();
            count += 1;
        }
        flush(start, end, count)?;
    }
    debug_assert_eq!(row_ends.len(), rows);
    debug_assert_eq!(cells.len(), rows * columns);
    Some(Block::Table(
        Table { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice() },
        align?, Placement::new(0, "", false),
    ))
}

const FENCE_CONTEXT: usize = 4 * 1024;
const FENCE_COUNT: usize = 4;

#[derive(Clone, Copy)]
struct LiteralFence {
    opening: usize,
    start: usize,
    end: usize,
    after: usize,
}

fn scan_fence(source: &str, from: usize) -> Option<LiteralFence> {
    let head = &source[from..source.floor_char_boundary((from + FENCE_CONTEXT).min(source.len()))];
    // The body candidate must start at column zero. Search only a short
    // context before the opener, not every line of an unrelated answer.
    let opening = if head.starts_with("```") || head.starts_with("~~~") {
        0
    } else {
        [head.find("\n```"), head.find("\n~~~")].into_iter().flatten().min()? + 1
    };
    let (fence, _) = head[opening..].split_once('\n')?;
    let opening = from + opening;
    let start = opening + fence.len() + 1;
    let marker = fence.as_bytes()[0];
    let marks = fence.bytes().take_while(|&byte| byte == marker).count();
    let mut end = start;
    for line in source[start..].split_inclusive('\n') {
        // Fence admission rejects CR and NUL through the closing line,
        // not in later prose. Check the same bytes in bulk on long lines.
        let invalid = if line.len() >= 48 {
            memchr::memchr2(0, b'\r', line.as_bytes()).is_some()
        } else {
            line.bytes().any(|b| matches!(b, 0 | b'\r'))
        };
        if invalid {
            return None;
        }
        let trimmed = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - trimmed.len();
        if trimmed.as_bytes().first() == Some(&marker) {
            let run = trimmed.bytes().take_while(|&b| b == marker).count();
            if run >= marks && trimmed[run..].trim_matches([' ', '\t', '\n']).is_empty() {
                // Do not approximate tab expansion when deciding whether a
                // line is a closing fence. Let the regular parser handle it.
                if line.as_bytes()[..indent].contains(&b'\t') {
                    return None;
                }
                if indent <= 3 {
                    return Some(LiteralFence { opening, start, end, after: end + line.len() });
                }
            }
        }
        end += line.len();
    }
    Some(LiteralFence { opening, start, end, after: end })
}

// Keep GFM in charge of the whole surrounding document. Only after it
// confirms every proposed body is a top-level Code node, restore its bytes.
fn parse_fence_outline(source: &str, fences: &[LiteralFence]) -> Option<Node> {
    let removed: usize = fences.iter().map(|f| f.end - f.start).sum();
    let mut outline = String::with_capacity(source.len() - removed + 2 * fences.len());
    let mut kept = 0;
    let mut offsets = [0; FENCE_COUNT];
    for (fence, offset) in fences.iter().zip(&mut offsets) {
        *offset = outline.len() + (fence.opening - kept);
        outline.push_str(&source[kept..fence.start]);
        let body = &source[fence.start..fence.end];
        outline.push_str(if body.ends_with('\n') { "x\n" } else { "x" });
        kept = fence.end;
    }
    outline.push_str(&source[kept..]);
    let Node::Root(mut root) = to_mdast(&outline, &ParseOptions::gfm()).ok()? else { return None };
    let mut indices = [0; FENCE_COUNT];
    for (index, offset) in indices[..fences.len()].iter_mut().zip(offsets) {
        *index = root.children.iter().position(|node| matches!(node,
            Node::Code(code) if code.value == "x"
              && code.position.as_ref().is_some_and(|pos| pos.start.offset == offset)))?;
    }
    drop(outline);
    for (fence, index) in fences.iter().zip(indices) {
        let Node::Code(code) = &mut root.children[index] else { return None };
        let body = &source[fence.start..fence.end];
        // The pinned compiler removes exactly the framing LF, not trailing
        // spaces, line indentation, extra blank lines or any Unicode bytes.
        code.value = body.strip_suffix('\n').unwrap_or(body).to_owned();
    }
    Some(Node::Root(root))
}

#[inline(never)]
fn compact_fence_sections(source: &str, first: LiteralFence) -> Option<Node> {
    // Angle markup can absorb a would-be root fence into a larger HTML
    // block. Leave it and non-LF context to the ordinary full parse.
    let context = |text: &str| !text.bytes().any(|b| matches!(b, 0 | b'\r' | b'<'));
    if !context(&source[..first.start]) {
        return None;
    }
    let mut fences = [first; FENCE_COUNT];
    let (mut count, mut removed) = (1, first.end - first.start);
    while source.len() - fences[count - 1].end > FENCE_CONTEXT {
        let previous = fences[count - 1];
        let slot = fences.get_mut(count)?;
        let next = scan_fence(source, previous.after)?;
        if next.end - next.start < 8 * 1024
            || next.start - previous.end > FENCE_CONTEXT
            || !context(&source[previous.end..next.start])
        {
            return None;
        }
        removed += next.end - next.start;
        *slot = next;
        count += 1;
    }
    if source.len() - removed > 2 * FENCE_CONTEXT || !context(&source[fences[count - 1].end..]) {
        return None;
    }
    parse_fence_outline(source, &fences[..count])
}

// A top-level fenced body is literal. Leave small or ordinary rich answers
// alone and preserve the existing single-fence path and surrounding syntax.
fn compact_large_fence(source: &str) -> Option<Node> {
    const MIN_BODY: usize = 16 * 1024;
    if !(MIN_BODY..=96 * 1024).contains(&source.len()) {
        return None;
    }
    let first = scan_fence(source, 0)?;
    if first.end - first.start < MIN_BODY {
        return None;
    }
    if source.len() - first.end <= FENCE_CONTEXT {
        parse_fence_outline(source, std::slice::from_ref(&first))
    } else {
        compact_fence_sections(source, first)
    }
}

// An entire list of simple, unindented lines needs no whole-document AST.
// Keep the same markers and paragraph depth as the GFM projection. Blank
// lines, wrapping, mixed markers and richer item text use the full parser.
fn plain_list(source: &str) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len())
        || !matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
    {
        return None;
    }
    let marker = &source[..2];
    fn item<'a>(line: &'a str, marker: &str) -> Option<(&'a str, &'static str)> {
        let text = line.strip_prefix(marker)?;
        Some(match text.as_bytes() {
            [b'[', b' ', b']', b' ', ..] => (&text[4..], UNCHECKED),
            [b'[', b'x' | b'X', b']', b' ', ..] => (&text[4..], CHECKED),
            _ => (text, BULLET),
        })
    }
    let source = source.strip_suffix('\n').unwrap_or(source);
    let mut lines = source.split('\n');
    let eligible = |line| item(line, marker).is_some_and(|(text, _)| plain_source(text));
    // Mixed prose after a checklist is common. Reject its last line first
    // rather than scanning the entire list and then parsing it again.
    if !eligible(lines.next_back()?) {
        return None;
    }
    let mut count = 1;
    for line in lines {
        if !eligible(line) {
            return None;
        }
        count += 1;
    }
    let mut out = Vec::with_capacity(count);
    for line in source.split('\n') {
        let (text, prefix) = item(line, marker).expect("checked list item");
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix: prefix.into(),
            heading: 0,
            quote: false,
            depth: 1,
        });
    }
    Some(out)
}

// A flat list with one line per item has no inline state between items.
// Keep the full GFM parser in each batch for formatting and task markers,
// and leave nesting, references, continuation lines, etc. to one full parse.
fn batched_flat_list(source: &str) -> Option<Vec<Block>> {
    const BATCH_BYTES: usize = 8 * 1024;
    const ITEM_BYTES: usize = BATCH_BYTES / 2;
    if !(16 * 1024..=96 * 1024).contains(&source.len()) {
        return None;
    }
    fn marker(line: &str) -> Option<(u8, &str)> {
        let bytes = line.as_bytes();
        if let [mark @ (b'-' | b'+' | b'*'), b' ', ..] = bytes {
            return Some((*mark, &line[2..]));
        }
        if !bytes.first()?.is_ascii_digit() {
            return None;
        }
        let digits = bytes.iter().take(10).take_while(|b| b.is_ascii_digit()).count();
        if digits > 9 {
            return None;
        }
        match bytes.get(digits..)? {
            [mark @ (b'.' | b')'), b' ', ..] => Some((*mark, &line[digits + 2..])),
            _ => None,
        }
    }
    let mut rest = source.strip_suffix('\n').unwrap_or(source);
    let (mark, _) = marker(rest)?;
    let ordered = matches!(mark, b'.' | b')');
    let eligible = |line: &str| {
        if line.len() > ITEM_BYTES {
            return false;
        }
        let Some((same, text)) = marker(line) else { return false };
        if same != mark {
            return false;
        }
        let text = match text.as_bytes() {
            [b'[', b' ' | b'x' | b'X', b']', b' ', ..] => &text[4..],
            _ => text,
        };
        let leading = text.strip_prefix("**").or_else(|| text.strip_prefix("__")).unwrap_or(text);
        // An alphabetic start (possibly bold) excludes child block syntax.
        // Brackets outside a task marker could depend on document definitions.
        leading.chars().next().is_some_and(char::is_alphabetic)
            && text.trim_end() == text
            && !text.bytes().any(|b| b.is_ascii_control() || matches!(b, b'[' | b']' | b'<' | b'>' | b'\\'))
    };
    let mut lines = rest.split('\n');
    if !eligible(lines.next_back()?) {
        return None;
    }
    let mut count = 1;
    for line in lines {
        if !eligible(line) {
            return None;
        }
        count += 1;
    }
    let options = ParseOptions::gfm();
    let mut first_ordinal = None;
    let mut out = Vec::with_capacity(count);
    while !rest.is_empty() {
        let part = if rest.len() > BATCH_BYTES {
            let cut = rest[..rest.floor_char_boundary(BATCH_BYTES)].rfind('\n')?;
            let (part, suffix) = rest.split_at(cut);
            rest = &suffix[1..];
            part
        } else {
            std::mem::take(&mut rest)
        };
        let Node::Root(mut root) = to_mdast(part, &options).ok()? else { return None };
        if root.children.len() != 1 {
            return None;
        }
        let Node::List(mut list) = root.children.pop()? else { return None };
        if list.ordered != ordered
            || list.spread
            || list.children.len() != part.lines().count()
            || !list.children.iter().all(|node| matches!(node, Node::ListItem(item)
                if !item.spread && matches!(item.children.as_slice(), [Node::Paragraph(_)])))
        {
            return None;
        }
        if ordered {
            // The renderer numbers from the first item, ignoring all other
            // typed ordinals. Continue that sequence across batch boundaries.
            let first = *first_ordinal.get_or_insert(list.start?);
            list.start = Some(first.checked_add(u32::try_from(out.len()).ok()?)?);
        }
        collect(&mut out, Node::List(list), 0, "", false);
    }
    (out.len() == count).then_some(out)
}

// A complete, unindented ATX heading occupies one physical line. Bound
// its standalone parse; a verified literal body cannot add definitions
// or any other document-wide syntax that changes the heading's meaning.
fn small_atx_heading(part: &str) -> Option<(u8, &str)> {
    if part.len() > 160 || memchr::memchr3(b'\r', b'\n', 0, part.as_bytes()).is_some() {
        return None;
    }
    let text = part.trim_start_matches('#');
    let heading = part.len() - text.len();
    if !(1..=6).contains(&heading) {
        return None;
    }
    Some((heading as u8, text.strip_prefix(' ')?))
}

#[inline(never)]
fn literal_heading_sections(source: &str) -> Option<Vec<Block>> {
    const MAX_HEADINGS: usize = 16;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let parts = source.split("\n\n");
    small_atx_heading(parts.clone().next()?)?;

    // For a late link, code fence or hard break, don't scan all the
    // already-verified-looking prose before taking the complete parser.
    let tail = &source.as_bytes()[source.len().saturating_sub(1024)..];
    if let Some(lf) = memchr::memchr(b'\n', tail) {
        let offset = source.len() - tail.len() + lf + 1;
        if !source[offset..].split('\n').all(|line| {
            line.is_empty() || plain_source(line) || small_atx_heading(line).is_some()
        }) {
            return None;
        }
    } else if !long_literal_bytes(tail) {
        return None;
    }

    let mut headings = 0;
    let mut count = 0;
    let mut rich = 0_u16;
    let mut rich_bytes = 0;
    for part in parts.clone() {
        if part.starts_with('#') {
            let (_, title) = small_atx_heading(part)?;
            if headings == MAX_HEADINGS {
                return None;
            }
            if title.is_empty() || !literal_inline(title) {
                rich |= 1 << headings;
                rich_bytes += part.len() + 2;
            }
            headings += 1;
        } else if !part.split('\n').all(plain_source) {
            return None;
        }
        count += 1;
    }
    if headings == count {
        return None;
    }

    // At most 16 bounded headings need GFM. Parse them together so a
    // document with many rich headings still initializes the parser once.
    // Literal prose and the other headings cannot contribute references.
    let mut parsed = if rich == 0 {
        Vec::new().into_iter()
    } else {
        let mut outline = String::with_capacity(rich_bytes);
        for (i, heading) in parts.clone().filter(|part| part.starts_with('#')).enumerate() {
            if rich & (1 << i) != 0 {
                outline.push_str(heading);
                outline.push_str("\n\n");
            }
        }
        let Node::Root(doc) = to_mdast(&outline, &ParseOptions::gfm()).ok()? else {
            return None;
        };
        if doc.children.len() != rich.count_ones() as usize
            || !doc.children.iter().all(|node| matches!(node, Node::Heading(_)))
        {
            return None;
        }
        doc.children.into_iter()
    };

    let mut out = Vec::with_capacity(count);
    let mut i = 0;
    for part in parts {
        if let Some((heading, title)) = small_atx_heading(part) {
            if rich & (1 << i) == 0 {
                out.push(Block::Paragraph {
                    text: Text { value: title.to_owned(), ..Text::default() },
                    prefix: String::new(), heading, quote: false, depth: 0,
                });
            } else {
                collect(&mut out, parsed.next()?, 0, "", false);
            }
            i += 1;
        } else {
            out.push(literal_paragraph(part));
        }
    }
    if out.len() < count {
        // A syntactically valid heading can render no text (for example
        // an image with empty alt text). Do not retain its unused slot.
        out.shrink_to_fit();
    }
    Some(out)
}

// With an explicit marker followed by exactly one space, a child bullet
// starts two spaces deeper. Do not infer continuations, lazy paragraphs,
// uneven indentation, alternate markers or rich inline syntax.
#[inline(never)]
fn literal_nested_list(source: &str) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len())
        || !matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
    {
        return None;
    }
    let marker = &source[..2];
    // Only try a bounded outline when a child begins near the top.
    // Existing flat lists and unrelated rich documents keep their paths.
    let head = &source.as_bytes()[..source.len().min(1024)];
    let child = [b' ', b' ', marker.as_bytes()[0], b' '];
    if !memchr::memchr_iter(b'\n', head).take(8)
        .any(|end| head[end + 1..].starts_with(&child))
    {
        return None;
    }

    fn row<'a>(line: &'a str, marker: &str) -> Option<(usize, &'a str, &'static str)> {
        let indent = match line.as_bytes() {
            [b' ', b' ', b' ', b' ', b' ', b' ', ..] => 6,
            [b' ', b' ', b' ', b' ', ..] => 4,
            [b' ', b' ', ..] => 2,
            _ => 0,
        };
        let text = line[indent..].strip_prefix(marker)?;
        let (text, prefix) = match text.as_bytes() {
            [b'[', b' ', b']', b' ', ..] => (&text[4..], UNCHECKED),
            [b'[', b'x' | b'X', b']', b' ', ..] => (&text[4..], CHECKED),
            _ => (text, BULLET),
        };
        Some((indent / 2, text, prefix))
    }

    let body = source.strip_suffix('\n').unwrap_or(source);
    let mut lines = body.split('\n');
    let (last, tail, _) = row(lines.next_back()?, marker)?;
    if !plain_source(tail) {
        return None;
    }
    let mut count = 0;
    let mut depth = 0;
    let mut nested = last != 0;
    for line in lines {
        let (next, text, _) = row(line, marker)?;
        if next > depth + usize::from(count != 0) || !plain_source(text) {
            return None;
        }
        nested |= next != 0;
        count += 1;
        depth = next;
    }
    if !nested || count == 0 || last > depth + 1 {
        return None;
    }

    let mut out = Vec::with_capacity(count + 1);
    for line in body.split('\n') {
        let (depth, text, prefix) = row(line, marker).expect("checked nested list item");
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix: prefix.into(),
            heading: 0,
            quote: false,
            depth: depth + 1,
        });
    }
    Some(out)
}

fn parse_blocks(source: &str) -> Vec<Block> {
    if source.starts_with("> ")
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(paragraphs) = literal_quoted_paragraphs(source)
    {
        return paragraphs;
    }
    if source.starts_with('#')
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(sections) = literal_heading_sections(source)
    {
        return sections;
    }
    if matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(items) = literal_nested_list(source)
    {
        return items;
    }
    parse_regular_blocks(source)
}

// Keep the established projections and the full parser on the same path
// for all other documents.
#[inline(never)]
fn parse_regular_blocks(source: &str) -> Vec<Block> {
    if let Some(paragraphs) = plain_paragraphs(source) {
        return paragraphs;
    }
    if let Some(items) = plain_list(source) {
        return items;
    }
    if let Some(items) = batched_flat_list(source) {
        return items;
    }
    if let Some(paragraphs) = wrapped_plain_paragraphs(source) {
        return paragraphs;
    }
    if source.len() < 8 * 1024
        && let Some(paragraphs) = ordinary_wrapped_prose(source)
    {
        return paragraphs;
    }
    if (8 * 1024..=96 * 1024).contains(&source.len())
        && source.starts_with("**")
        && let Some(paragraphs) = bold_lead_plain(source)
    {
        return paragraphs;
    }
    if let Some(paragraphs) = batched_rich_paragraphs(source) {
        return paragraphs;
    }
    let mut out = vec![];
    if let Some(table) = batched_table(source) {
        out.push(table);
        return out;
    }
    let doc = compact_large_fence(source).or_else(|| to_mdast(source, &ParseOptions::gfm()).ok());
    if let Some(Node::Root(doc)) = doc {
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
    fn wide_nested_bullets_preserve_order_depth_and_task_markers() {
        let source = "- Outline begins with its own visible paragraph.\n  - [x] Первый пункт готов.\n    - Deepest checked item remains a separate row.\n  - [ ] Review the remaining result.\n".repeat(110);
        let direct = literal_nested_list(&source).expect("literal outline");
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else {
            panic!("expected a document");
        };
        let mut full = Vec::new();
        collect_children(&mut full, doc.children, 0, "", false);
        assert_eq!(format!("{direct:?}"), format!("{full:?}"));
        assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{full:?}"));
        assert!(literal_nested_list(&format!("{source}  - [link]")).is_none());
        assert!(literal_nested_list(&source.replacen("\n  -", "\n   -", 1)).is_none());
    }
    #[test]
    fn wide_heading_sections_keep_exact_styles_and_plain_soft_breaks() {
        let intro = "Keep each displayed byte. Keep every literal line. 🧪\n".repeat(255);
        let text = format!(
            "# Summary ##\n\n{intro}\n## **Проверка** with [a label](https://example.test)\n\nEnd of the section."
        );
        assert!(literal_heading_sections(&text).is_some());
        let mut expected = vec![];
        let Node::Root(doc) = to_mdast(&text, &ParseOptions::gfm()).unwrap() else { panic!() };
        collect_children(&mut expected, doc.children, 0, "", false);
        assert_eq!(format!("{:?}", parse_blocks(&text)), format!("{expected:?}"));
        for suffix in ["\n[ref]: https://example.test", "\n### Nested with no blank line", "  \nhard break"] {
            assert!(literal_heading_sections(&format!("{text}{suffix}")).is_none());
        }
    }

    #[test]
    fn empty_heading_display_does_not_retain_extra_slots() {
        let text = format!(
            "{}{}",
            "# ![](https://example.test)\n\n".repeat(16),
            "Literal notes. ".repeat(1024).trim_end()
        );
        let sections = literal_heading_sections(&text).unwrap();
        assert_eq!(sections.len(), 1);
        assert_eq!(sections.capacity(), 1);
        let mut expected = vec![];
        let Node::Root(doc) = to_mdast(&text, &ParseOptions::gfm()).unwrap() else { panic!() };
        collect_children(&mut expected, doc.children, 0, "", false);
        assert_eq!(format!("{sections:?}"), format!("{expected:?}"));
    }

    #[test]
    fn explicit_literal_quote_preserves_its_soft_lines_and_paragraphs() {
        for (empty, end) in [(">", ""), ("> ", "\n")] {
            let doc = format!("> Первый абзац. 🧪\n> Сохраняем перенос.\n{empty}\n> Second paragraph.{end}");
            let Node::Root(root) = to_mdast(&doc, &ParseOptions::gfm()).unwrap()
                else { panic!("expected a Markdown document") };
            let mut full = Vec::new();
            collect_children(&mut full, root.children, 0, "", false);
            let fast = literal_quoted_paragraphs(&doc).expect("explicit literal quote");
            assert_eq!(format!("{fast:?}"), format!("{full:?}"));
        }
        for doc in ["> > nested", "> first\nlazy line", "> link [name](path)", "> first  \n> second",
                    "> first\r\n> second", "> first\n>\n>\n> next", "> first\n>", ">  indented"] {
            assert!(literal_quoted_paragraphs(doc).is_none(), "{doc:?}");
        }
    }

    #[test]
    fn a_short_bold_lead_preserves_style_and_plain_paragraph_boundaries() {
        let body = "Размер памяти измерен.\nThe repeated check was complete.\n\nРезультат сохранен 🧪.\nAnother plain paragraph.\n\n".repeat(115)
            + "Проверка завершена.";
        for head in ["**Results:**", "**В сухом остатке:**", "**Run \x60cargo\x60:**", "**Ready!**"] {
            for separator in [" ", "\n", "\n\n"] {
                let source = format!("{head}{separator}{body}\n");
                let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap()
                    else { panic!("expected a Markdown document") };
                let mut full = Vec::new();
                collect_children(&mut full, root.children, 0, "", false);
                let fast = bold_lead_plain(&source).expect("verified lead and literal body");
                assert_eq!(format!("{fast:?}"), format!("{full:?}"));
            }
        }
        for suffix in ["", "[link](https://example.test)", "\r\ncontinued", "\n  indented", "\n\n- a list", "\n---", "\tcode"] {
            let source = if suffix.is_empty() {
                format!("**Report:**  {body}")
            } else {
                format!("**Report:** {body}{suffix}")
            };
            assert!(bold_lead_plain(&source).is_none(), "{suffix:?}");
        }
    }

    #[test]
    fn separate_large_fences_keep_code_bytes_and_rich_interstitial_blocks() {
        let a = "fn body<T>() {}   \n\tстрока 🦀\n".repeat(650);
        let b = "parameter = value\n  \t\n".repeat(700);
        let source = format!("Before **output**.\n\n```rust meta\n{a}\n```\n\nIn _between_.\n\n~~~~toml\n{b}~~~~\n\n[Done](https://example.test).");
        let Node::Root(expected) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let Node::Root(actual) = compact_large_fence(&source).expect("verified top-level fences") else { panic!() };
        let mut left = Vec::new();
        let mut right = Vec::new();
        collect_children(&mut left, expected.children, 0, "", false);
        collect_children(&mut right, actual.children, 0, "", false);
        assert_eq!(format!("{left:?}"), format!("{right:?}"));
    }

    #[test]
    fn four_wide_rich_rows_use_the_batched_parser_instead_of_repeating_the_header() {
        let prefix = format!("| **{}** | Label |\n| :--- | ---: |\n", "H".repeat(950));
        let body = format!("| **x** | {} |\n", "A".repeat(8000)).repeat(4);
        assert!(sparse_rich_table(&prefix, &body, 5, 2).is_none());
        let source = prefix + &body;
        let table = batched_table(&source).expect("bounded batches");
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", false);
        assert_eq!(format!("{table:?}"), format!("{:?}", expected[0]));
    }

    #[test]
    fn sparse_rich_table_rows_match_full_gfm_at_first_interior_and_last_positions() {
        let plain = "| Data stayed unchanged | Normal | 18 minutes |\n";
        let rich = [
            "| **Checked** row | Extra *emphasis* | 18 minutes |\n",
            "| One &amp; two | [Example](https://example.test) | \x60literal\x60 |\n",
            "| ~~Old~~ text | ![local alt](https://example.test) | <https://example.test> |\n",
            "| 未変更 | Результаты 🗒️ | [missing][reference] |\n",
            "| A _marker | **Across? | Parsed on each row |\n",
        ];
        let header = "| **Result** | Stage | Elapsed |\n| :--- | ---: | :---: |\n";
        for count in [0, 1, 4, 5] {
            for end_line in [true, false] {
                let mut source = header.to_owned();
                for row in 0..900 {
                    let rich_at = [0, 1, 387, 721, 899].iter().position(|&position| row == position);
                    source.push_str(rich_at.filter(|&i| i < count).map_or(plain, |i| rich[i]));
                }
                if !end_line {
                    source.pop();
                }
                let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap()
                    else { panic!("expected GFM root") };
                let mut expected = Vec::new();
                collect_children(&mut expected, doc.children, 0, "", false);
                let actual = batched_table(&source).expect("verified standalone table");
                let [expected] = expected.as_slice() else { panic!("expected standalone table") };
                assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
            }
        }
    }

    #[test]
    fn fence_line_scan_keeps_control_byte_rejection_at_the_exact_line() {
        for bytes in [47, 48, 49, 96] {
            let line = "x".repeat(bytes - 1);
            for flag in ['\r', '\0'] {
                for offset in [0, 15, 30, bytes - 1] {
                    let prefix = "\x60\x60\x60text\n";
                    let bad_body = format!("{prefix}{}{flag}{}\n\x60\x60\x60\n", &line[..offset], &line[offset..]);
                    assert!(scan_fence(&bad_body, 0).is_none());
                    let bad_close = format!("{prefix}{line}\n\x60\x60\x60{flag}\n");
                    assert!(scan_fence(&bad_close, 0).is_none());
                    let after_close = format!("{prefix}{line}\n\x60\x60\x60\ntrailing {flag}");
                    let fence = scan_fence(&after_close, 0).expect("the trailing text is outside this fence");
                    assert_eq!(&after_close[fence.start..fence.end], line.clone() + "\n");
                    assert_eq!(&after_close[fence.after..], format!("trailing {flag}"));
                }
            }
        }
    }

    #[test]
    fn a_fence_like_line_in_an_html_section_does_not_replace_its_payload() {
        let body = "Example row.\n".repeat(2_100);
        let source = format!("```text\n{body}```\n\n<pre>\n~~~~text\n{body}~~~~\n</pre>\n");
        assert!(compact_large_fence(&source).is_none());
    }

    #[test]
    fn batched_flat_lists_keep_order_and_task_marks_across_batches() {
        let mut source = "37. **Первый** проход.\n".to_owned();
        source.push_str(&"1. **Проверка** `cargo test` с тем же выводом.\n9. [X] Verify the _next_ result.\n42. [ ] Wait for the same old log.\n".repeat(200));
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", false);
        let actual = batched_flat_list(&source).expect("one verified list");
        assert!(actual.len() > 600);
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
    }

    #[test]
    fn batched_flat_list_leaves_nonlocal_syntax_to_single_document() {
        let plain = "+ **Result** based on the recorded run.\n".repeat(500);
        for line in [
            "  + Nested step.", "Continuation", "+ [a][ref]", "+ > Quote",
            "+ `code`\r", "+ **Item**  ", "+ <inline>", "+  indented",
            "+ ```", "+ ---", "+ 1. Ordered child.", "* Another list.",
        ] {
            assert!(batched_flat_list(&format!("{plain}{line}\n+ Last row.")).is_none());
        }
        assert!(batched_flat_list("+ **Short** example.").is_none());
    }

    #[test]
    fn short_wrapped_prose_keeps_blank_lines_and_rejects_rich_suffixes() {
        let line = "This plain answer leaves soft line breaks as line breaks.";
        let para = [line; 6].join("\n");
        let source = format!("{para}\n\n{para}\n");
        let blocks = ordinary_wrapped_prose(&source).unwrap();
        assert_eq!(
            format!("{blocks:?}"),
            format!("{:?}", [literal_paragraph(&para), literal_paragraph(&para)]),
        );
        let one_line = format!("{}\n", "ordinary output. ".repeat(44).trim_end());
        let blocks = ordinary_wrapped_prose(&one_line).unwrap();
        assert_eq!(format!("{blocks:?}"), format!("{:?}", [literal_paragraph(one_line.trim_end())]));

        for suffix in ["\n**formatted**", "\n[link](https://example.test)", "  \nfollow", "\r\nfollow"] {
            assert!(ordinary_wrapped_prose(&(source.clone() + suffix)).is_none());
        }
        let many = [line; 12].join("\n\n");
        assert!(ordinary_wrapped_prose(&many).is_none());
    }

    #[test]
    fn unindented_wrapped_plain_text_retains_all_soft_breaks() {
        let source = "Последние расчёты прошли успешно. 🐢\nLine wrap stays in the paragraph.\n普通のテキスト。\n\nNext paragraph.\nKeep another soft break.\n\n".repeat(100)
            + "Последняя строка.\nSame paragraph.";
        for candidate in [source.clone(), source + "\n"] {
            let Node::Root(doc) = to_mdast(&candidate, &ParseOptions::gfm()).unwrap() else { panic!() };
            let mut expected = Vec::new();
            collect_children(&mut expected, doc.children, 0, "", false);
            let actual = wrapped_plain_paragraphs(&candidate).expect("verified soft breaks");
            assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
        }
    }

    #[test]
    fn wrapped_shortcut_leaves_hard_breaks_block_starts_and_inline_syntax_to_gfm() {
        let plain = "Literal prose with a soft line break.\n".repeat(250);
        for line in [
            "Keep two spaces  \nThe next line.", "Ordinary\n1. Ordered item.",
            "A heading\n----", "Whitespace\tinside.", "  Indented text.", "Hard break\\\nAfter.",
            "One line\r\nCRLF", "References [one].", "www.example.test", "&amp; escaped.",
            "Line\n\n\nToo many blank lines.", "Middle \u{feff} BOM.",
        ] {
            let input = format!("{plain}{line}\nFinal plain line.");
            assert!(wrapped_plain_paragraphs(&input).is_none(), "{line:?}");
        }
        assert!(wrapped_plain_paragraphs("Short line.\nSecond line.").is_none());
    }

    #[test]
    fn literal_table_cells_match_gfm_for_numbers_spaces_and_a_rich_header() {
        let source = "| **Build** | Median | Result |\n| :--- | ---: | :---: |\n".to_string()
            + &"| 145.25 | проверка стиля 🦀 |   |\n| counted.  | 42 | Снова текст. |\n".repeat(500);
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", false);
        let block = batched_table(&source).expect("validated table");
        assert_eq!(format!("{:?}", [block]), format!("{expected:?}"));
    }

    #[test]
    fn long_plain_list_keeps_gfm_bullets_and_task_markers() {
        let body = "+ Проверить журнал работы программы.\n+ [X] Save the intermediate result.\n+ [ ] 整理测试结果。 🌱\n".repeat(128);
        let Node::Root(doc) = to_mdast(&body, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", false);
        let items = plain_list(&body).expect("literal list");
        assert_eq!(format!("{items:?}"), format!("{expected:?}"));
        assert!(items.capacity() <= expected.capacity());
        for trail in ["\n+ **formatted**\n", "\n  continuation\n", "\n- another marker\n", "\n[ref]: /page\n"] {
            assert!(plain_list(&(body.clone() + trail)).is_none(), "{trail:?}");
        }
    }

    #[test]
    fn long_fenced_code_uses_the_same_bytes_inside_surrounding_gfm() {
        let body = "\tlet value = format!(\"{}\", \"🌱\");  \n\n".repeat(870);
        let source = format!("Intro with [label][ref].\n\n```rust\n{body}  ``` \t\n\n[ref]: https://example.test\n\n**next.**");
        assert!(compact_large_fence(&source).is_some());
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut full = Vec::new();
        collect_children(&mut full, root.children, 0, "", false);
        let compact = parse_blocks(&source);
        assert_eq!(format!("{compact:?}"), format!("{full:?}"));
        assert_eq!(projection_bytes::<Arc<str>>(&compact), projection_bytes::<Arc<str>>(&full));
    }

    #[test]
    fn long_standalone_table_batches_keep_cells_alignment_and_retained_size() {
        let source = "| Name | Current | Notes |\n| :--- | ---: | :---: |\n".to_owned()
            + &"| **пример** 🦀 | `0.8 GiB` | [doc](https://example.test) &vert; <br> |\n".repeat(700);
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut full = Vec::new();
        collect_children(&mut full, root.children, 0, "", false);
        let partitioned = parse_blocks(&source);
        assert!(batched_table(&source).is_some());
        assert_eq!(format!("{partitioned:?}"), format!("{full:?}"));
        assert_eq!(
            projection_bytes::<Arc<str>>(&partitioned),
            projection_bytes::<Arc<str>>(&full),
        );
        for tail in [
            "\nA following paragraph", "| only one cell |", "| a \\| b | c | d |",
            "| a | b | c |\r\n", "| a | b | c |\n\n",
        ] {
            assert!(batched_table(&format!("{source}{tail}")).is_none(), "{tail:?}");
        }
    }

    type Cache = super::Cache<Arc<str>>;

    fn retained(projection: Projection<Arc<str>>) -> Arc<Vec<Block<Arc<str>>>> {
        let Projection::Retained(blocks) = projection else { panic!("expected retained Markdown") };
        blocks
    }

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
            cache.finished.len(),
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
        assert!(cache.finished.is_empty());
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
        let first = retained(cache.blocks(&live[0], false));
        let second = retained(cache.blocks(&live[1], false));
        for n in 0..6 {
            cache.blocks(&format!("**{n} {}**", "архив ".repeat(1000)), false);
        }
        let bytes = |cache: &Cache| cache.finished.iter().map(|entry| entry.bytes).sum::<usize>();
        let before = bytes(&cache);
        assert_eq!(cache.finished.len(), 8);

        cache.retain_live(live.iter().map(String::as_str));
        let after = bytes(&cache);
        eprintln!("Markdown cache-owned bytes: {before} → {after}");
        assert_eq!(cache.finished.len(), 2, "paged Markdown remained after returning to live");
        assert!(after < before / 4);
        assert_eq!(retained(cache.blocks(&live[0], false)).as_ptr(), first.as_ptr());
        assert_eq!(retained(cache.blocks(&live[1], false)).as_ptr(), second.as_ptr());

        cache.retain_live(std::iter::empty());
        assert_eq!(cache.finished.len(), 0);
        assert_eq!(cache.finished.capacity(), 0);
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
                _ => panic!("ordinary plain answer did not borrow its source"),
            }
        }
        assert!(cache.finished.is_empty());
        for source in ["**bold**", "www.example.com", "a\nb", "", "\u{feff}BOM"] {
            assert!(matches!(cache.answer(source, true), AnswerProjection::Blocks(_)));
        }
    }

    #[test]
    fn repaint_cache_shares_projected_rows_and_text_without_copying() {
        let mut cache = Cache::default();
        let source = format!("**{}**\n\n| a | b |\n|---|---|\n| мор | код |", "длинный 🦀 ".repeat(256));
        let first = retained(cache.blocks(&source, false));
        let second = retained(cache.blocks(&source, false));
        assert_eq!(format!("{first:?}"), format!("{second:?}"));
        assert_eq!(first.as_ptr(), second.as_ptr(), "projected block array was copied");
        let Block::Paragraph { text: a, .. } = &first[0] else { panic!() };
        let Block::Paragraph { text: b, .. } = &second[0] else { panic!() };
        assert_eq!(a.value.as_ptr(), b.value.as_ptr());
        let Block::Table(a, ..) = &first[1] else { panic!() };
        let Block::Table(b, ..) = &second[1] else { panic!() };
        assert_eq!(a[1][1].as_ptr(), b[1][1].as_ptr());
        let Projection::Transient(streaming) = cache.blocks(&source, true) else { panic!() };
        assert_eq!(format!("{streaming:?}"), format!("{first:?}"));
        for n in 0..Cache::MAX_ENTRIES {
            cache.blocks(&format!("*other {n}*"), false);
        }
        assert!(cache.finished.iter().all(|entry| entry.source.as_ref() != source));
        assert_eq!(first.as_ptr(), second.as_ptr());
    }

    #[test]
    fn long_answers_with_a_marked_tail_keep_exact_rich_blocks() {
        let prefix = "The same UTF-8 answer appears on another redraw. Пример. ".repeat(160);
        for suffix in ["**strong**", " *word*", " [label](https://example.invalid)", " plain end", " 普通文字"] {
            let text = format!("{prefix}{suffix}");
            let mut cache = Cache::default();
            if plain_source(&text) {
                assert!(matches!(cache.answer(&text, false), AnswerProjection::Plain(slice) if slice == text));
                continue;
            }
            let expected = format!("{:?}", parse_blocks(&text));
            let AnswerProjection::Blocks(Projection::Transient(actual)) = cache.answer(&text, true) else {
                panic!("streaming markup must still use the original parser");
            };
            assert_eq!(format!("{actual:?}"), expected);
            let AnswerProjection::Blocks(Projection::Retained(first)) = cache.answer(&text, false) else {
                panic!("settled rich reply should fit the cache");
            };
            let AnswerProjection::Blocks(Projection::Retained(redraw)) = cache.answer(&text, false) else {
                panic!("settled rich redraw should still hit");
            };
            assert!(Arc::ptr_eq(&first, &redraw));
        }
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
        let stored = cache.finished.front().unwrap().source.as_ptr();
        assert_eq!(
            format!("{:?}", cache.blocks(source, false)),
            format!("{:?}", blocks(source))
        );
        // A hit reuses and promotes the existing source rather than parsing
        // into a new entry. Changing the source produces a distinct result.
        assert_eq!(cache.finished.back().unwrap().source.as_ptr(), stored);
        assert_ne!(
            format!("{:?}", cache.blocks("*new fragment*", false)),
            format!("{:?}", cache.blocks(source, false))
        );
        for n in 0..Cache::MAX_ENTRIES * 2 {
            cache.blocks(&format!("streaming {n}"), true);
        }
        assert!(matches!(
            cache.blocks(&"x".repeat(Cache::MAX_ENTRY_BYTES + 1), false),
            Projection::Transient(_)
        ));
        assert!(matches!(cache.blocks(source, true), Projection::Transient(_)));
        assert!(matches!(cache.blocks(source, false), Projection::Retained(_)));
        let dense = "x\n\n".repeat(1500);
        assert!(dense.len() < Cache::MAX_ENTRY_BYTES);
        let Projection::Transient(blocks) = cache.blocks(&dense, false) else { panic!() };
        assert!(projection_bytes::<Arc<str>>(&blocks) > Cache::MAX_ENTRY_BYTES);
        assert!(cache.finished.iter().all(|entry| entry.source.as_ref() != dense));
        assert_eq!(cache.finished.len(), Cache::MAX_ENTRIES);
        assert!(
            cache
                .finished
                .iter()
                .all(|entry| !entry.source.starts_with("streaming")
                    && entry.bytes <= Cache::MAX_ENTRY_BYTES)
        );
    }

    #[test]
    fn medium_finished_answers_share_a_bounded_cache_budget() {
        let mut cache = Cache::default();
        let answer = |id| format!("```text\n{id} {}\n```", "данные\n".repeat(3600));
        let a = answer(1);
        let b = answer(2);
        let c = answer(3);
        assert!(a.len() > 16 * 1024);

        let first = retained(cache.blocks(&a, false));
        assert!(matches!(cache.blocks(&a, true), Projection::Transient(_)));
        assert_eq!(format!("{first:?}"), format!("{:?}", blocks(&a)));
        cache.blocks(&b, false);
        assert_eq!(first.as_ptr(), retained(cache.blocks(&a, false)).as_ptr());

        // Byte pressure evicts the least recently used answer before the
        // eighth entry, without throwing away the answer we just revisited.
        cache.blocks(&c, false);
        assert!(cache.finished.iter().all(|entry| entry.source.as_ref() != b));
        assert_eq!(first.as_ptr(), retained(cache.blocks(&a, false)).as_ptr());
        assert_eq!(cache.finished.len(), 2);
        let bytes = cache.finished.iter().map(|entry| entry.bytes).sum::<usize>()
            + cache.finished.capacity() * size_of::<Entry<Arc<str>>>();
        assert!(bytes <= Cache::MAX_BYTES);

        cache.retain_live(std::iter::empty());
        assert!(cache.finished.is_empty());
        assert_eq!(cache.finished.capacity(), 0);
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
        assert_eq!(align.as_ref(), [AlignKind::Left, AlignKind::Center, AlignKind::Right]);
        assert_eq!(rows.iter().map(<[String]>::len).collect::<Vec<_>>(), [3, 1, 3]);
        assert_eq!(rows[1], ["one"]);
        assert_eq!(rows[2], ["a", "b", "c"]);
    }

    #[test]
    fn packed_tables_keep_empty_rows_and_discard_excess_cells() {
        let source = "| left | right |\n| :--- | ---: |\n| a | b | ignored |\n| only |";
        let Node::Root(mut root) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let Node::Table(mut table) = root.children.pop().unwrap() else { panic!() };
        let mut empty = table.children[0].clone();
        empty.children_mut().unwrap().clear();
        table.children.insert(1, empty.clone());
        table.children.push(empty);

        let mut result = Vec::new();
        collect(&mut result, Node::Table(table), 0, "", false);
        let [Block::Table(rows, align, _)] = result.as_slice() else { panic!() };
        assert_eq!(align.as_ref(), [AlignKind::Left, AlignKind::Right]);
        assert_eq!(rows.iter().map(<[String]>::len).collect::<Vec<_>>(), [2, 0, 2, 1, 0]);
        assert_eq!(rows.row_ends.as_ref(), [2, 2, 4, 5, 5]);
        assert_eq!(rows.cells.as_ref(), ["left", "right", "a", "b", "only"]);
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

#[cfg(test)]
mod live_projection_tests {
    use super::*;
    type Cache = super::Cache<Arc<str>>;

    fn assert_exact(cache: &mut Cache, source: &str) {
        let old = Cache::default().answer(source, true);
        let recent = cache.live_answer(source);
        match (old, recent) {
            (AnswerProjection::Plain(a), AnswerProjection::Plain(b)) => assert_eq!(a, b),
            (AnswerProjection::Plain(a), AnswerProjection::SharedPlain(b)) => assert_eq!(a, b.as_ref()),
            (AnswerProjection::Blocks(a), AnswerProjection::Blocks(b)) => {
                assert_eq!(format!("{a:?}"), format!("{b:?}"));
            }
            _ => panic!("projection kind changed"),
        }
    }

    #[test]
    fn exact_live_source_reuses_the_parse_until_changed_or_settled() {
        let mut cache = Cache::default();
        let prefix = "Посмотри [ссылку][key] и **числа**.\n\n".repeat(15);
        let AnswerProjection::Blocks(Projection::Retained(first)) = cache.live_answer(&prefix)
        else { panic!() };
        let weak = Arc::downgrade(&first);
        cache.retain_live_answer(Some(&prefix));
        let AnswerProjection::Blocks(Projection::Retained(second)) = cache.live_answer(&prefix)
        else { panic!() };
        assert!(Arc::ptr_eq(&first, &second));
        drop((first, second));
        let complete = format!("{prefix}\n[key]: https://example.test\n");
        cache.retain_live_answer(Some(&complete));
        assert!(weak.upgrade().is_none());
        assert_exact(&mut cache, &complete);
        assert!(cache.live.is_some());
        cache.retain_live_answer(None);
        assert!(cache.live.is_none());
        assert!(cache.finished.is_empty(), "streaming must not evict finished answers");
    }

    #[test]
    fn large_dense_and_short_live_projections_use_the_old_transient_path() {
        let mut cache = Cache::default();
        for text in [
            "Привет мир".into(),
            "**small**".into(),
            "**oversize** ".repeat(900),
            "*a* **b** ".repeat(700),
        ] {
            assert_exact(&mut cache, &text);
            assert!(cache.live.is_none(), "short/oversize/dense projection entered the slot");
        }
    }

    #[test]
    fn replacing_same_length_source_can_change_gfm_styles_and_history_text() {
        let mut cache = Cache::default();
        let body = "Видимый текст.\n\n".repeat(45);
        let first = format!("**старое**\n\n{body}");
        let second = format!("__другое__\n\n{body}");
        assert_eq!(first.len(), second.len());
        assert_exact(&mut cache, &first);
        assert_exact(&mut cache, &second);
        assert_eq!(cache.live.as_ref().unwrap().source(), second);
    }
}

#[cfg(test)]
mod live_prose_tests {
    use super::*;
    type Cache = super::Cache<Arc<str>>;

    #[test]
    fn live_prose_shares_one_backing_until_source_or_visit_changes() {
        let mut cache = Cache::default();
        let first_source = "Обычный текст 🦀. ".repeat(87) + "Всё.";
        let second_source = "Другому текст 🐈. ".repeat(87) + "Всё.";
        assert_eq!(first_source.len(), second_source.len());
        let AnswerProjection::SharedPlain(first) = cache.live_answer(&first_source) else { panic!() };
        assert_eq!(first.as_ref(), first_source);
        let prior = Arc::downgrade(&first);
        cache.retain_live_answer(Some(&first_source));
        let AnswerProjection::SharedPlain(redraw) = cache.live_answer(&first_source.clone()) else { panic!() };
        assert!(Arc::ptr_eq(&first, &redraw));
        drop((first, redraw));
        // A changed source retires the cached copy even when its byte length
        // is identical, including when there will be no subsequent repaint.
        cache.retain_live_answer(Some(&second_source));
        assert!(prior.upgrade().is_none());
        let AnswerProjection::SharedPlain(second) = cache.live_answer(&second_source) else { panic!() };
        assert_eq!(second.as_ref(), second_source);
        let prior = Arc::downgrade(&second);
        drop(second);
        // A markup byte appended to the prose must take the usual parser.
        assert!(matches!(cache.live_answer(&(second_source + " **bold**")), AnswerProjection::Blocks(_)));
        assert!(prior.upgrade().is_none());
        let AnswerProjection::SharedPlain(last) = cache.live_answer(&first_source) else { panic!() };
        let closed = Arc::downgrade(&last);
        drop(last);
        cache.retain_live_answer(None);
        assert!(closed.upgrade().is_none());
        assert!(cache.finished.is_empty());
    }

    #[test]
    fn short_oversized_settled_and_historical_prose_still_borrow_source() {
        let mut cache = Cache::default();
        for size in [1, 255, 256, 257, 8191, 8192, 8193, 65_536] {
            let source = "x".repeat(size);
            let gets_shared = (256..=8192).contains(&size);
            match cache.live_answer(&source) {
                AnswerProjection::SharedPlain(text) => {
                    assert!(gets_shared);
                    assert_eq!(source, text.as_ref());
                }
                AnswerProjection::Plain(text) => {
                    assert!(!gets_shared);
                    assert_eq!(source.as_ptr(), text.as_ptr());
                }
                AnswerProjection::Blocks(_) => panic!(),
            }
            for streaming in [true, false] {
                let AnswerProjection::Plain(borrowed) = cache.answer(&source, streaming) else { panic!() };
                assert_eq!(borrowed.as_ptr(), source.as_ptr());
            }
        }
    }
}

#[cfg(test)]
#[test]
fn long_literal_batches_preserve_scalar_lookahead_at_every_seam() {
    for len in [4089, 4095, 4096, 4108, 8200] {
        for shift in 0..8 {
            for text in ["wWw.", "Wwwx", "\u{feff}", "\u{ef41}", "я💡", " ", "\n", "**", "qq"] {
                let source = format!("{}{text}{}", "q".repeat(len + shift), "z".repeat(13 - shift));
                let bytes = source.as_bytes();
                let exact = source.trim() == source && bytes.iter().enumerate()
                    .all(|(at, &byte)| literal_byte(bytes, at, byte));
                assert_eq!(literal_inline(&source), exact, "{len} {shift} {text:?}");
            }
        }
    }
}
