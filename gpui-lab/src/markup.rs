//! A local-only projection: no HTML execution, remote images or link previews.
//! Keep the original message for copy and a separate, selectable display line.
#[path = "ui/transcript/code.rs"]
pub(crate) mod code;

pub(crate) use markdown::mdast::AlignKind;
use markdown::{ParseOptions, mdast::Node, to_mdast};
use std::{collections::VecDeque, fmt, mem::size_of, ops::Range, sync::Arc};

// Only invoked on a real click. Reject ambiguous authorities before handing
// the canonical URL to Android, whose URI parser has different tolerances.
pub fn web_url(raw: &str) -> Option<url::Url> {
    if raw.len() > 8192 || raw.contains('\\') || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || authority.is_empty() || authority.contains('@') { return None; }
    let url = url::Url::parse(raw).ok()?;
    (url.has_host() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

#[derive(Clone, Default, Debug)]
pub struct Text<T = String> {
    pub value: T,
    pub spans: Vec<(Range<usize>, Style)>,
}
pub type Span = (Range<usize>, Style);
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub link: bool,
    pub target: Option<Arc<str>>,
    pub(crate) reference: bool,
    pub strike: bool,
}
#[derive(Clone, Debug)]
pub struct Placement {
    pub prefix: String,
    pub quote: u8,
    pub depth: usize,
    source: Option<Range<usize>>,
}
impl Placement {
    pub fn copy_suffix(&self, message: &str) -> &'static str {
        self.source.clone().and_then(|range| message.get(range)).map_or("", code::closing_eol)
    }

    fn new(depth: usize, prefix: &str, quote: u8) -> Self {
        Self {
            prefix: prefix.into(),
            quote,
            depth,
            source: None,
        }
    }
}
#[derive(Clone, Debug)]
pub enum Block<T = String> {
    Paragraph {
        text: Text<T>,
        prefix: String,
        heading: u8,
        quote: u8,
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
                    styles: rows.styles,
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
    // No per-cell allocation or span header for ordinary literal tables.
    styles: Box<[(usize, Box<[Span]>)]>,
}

impl Table {
    fn new(children: Vec<Node>, columns: usize) -> Self {
        let count = children.iter().map(|row| match row {
            Node::TableRow(row) => row.children.len().min(columns),
            _ => 0,
        }).sum();
        let mut cells = Vec::with_capacity(count);
        let mut row_ends = Vec::with_capacity(children.len());
        let mut styles = Vec::new();
        Self::append_rows(children, columns, &mut cells, &mut row_ends, &mut styles);
        Self { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice(), styles: styles.into_boxed_slice() }
    }

    fn append_rows(
        children: impl IntoIterator<Item = Node>,
        columns: usize,
        cells: &mut Vec<String>,
        row_ends: &mut Vec<usize>,
        styles: &mut Vec<(usize, Box<[Span]>)>,
    ) {
        for node in children {
            let Node::TableRow(row) = node else { continue };
            for cell in row.children.into_iter().take(columns) {
                let Node::TableCell(cell) = cell else { continue };
                let Text { value, spans } = paragraph_text(cell.children);
                if !spans.is_empty() {
                    styles.push((cells.len(), spans.into_boxed_slice()));
                }
                cells.push(value);
            }
            row_ends.push(cells.len());
        }
    }
}

impl<T> Table<T> {
    pub fn spans(&self, row: usize, column: usize) -> &[Span] {
        let index = row.checked_sub(1).map_or(0, |r| self.row_ends[r]) + column;
        self.styles.binary_search_by_key(&index, |(cell, _)| *cell)
            .map_or(&[], |i| self.styles[i].1.as_ref())
    }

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
        f.debug_tuple("Table").field(&self.cells).field(&self.row_ends).field(&self.styles).finish()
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

// Adopt the parser's literal HTML value without increasing a previously
// empty output's retained capacity. Existing text uses the same append.
fn html_display_value(value: String, empty: bool) -> String {
    if empty && value.capacity() != value.len() {
        value.into_boxed_str().into_string()
    } else {
        value
    }
}

impl Style {
    fn link(url: &str) -> Self {
        Self { link: true, target: Some(url.into()), ..Self::default() }
    }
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
            Node::Html(html) if html.value.len() >= 16 * 1024 => {
                // Share table-cell ownership and exact-capacity policy.
                self.add_owned(html_display_value(html.value, self.value.is_empty()), style);
                return;
            }
            Node::InlineCode(code) => {
                style.code = true;
                self.add_owned(code.value, style);
                return;
            }
            Node::Link(ref link) => {
                style.link = true;
                style.target = Some(link.url.as_str().into());
            }
            Node::LinkReference(ref link) => {
                style.link = true;
                style.reference = true;
                style.target = Some(link.identifier.as_str().into());
            }
            Node::Image(img) => {
                // Make the alt text an explicit action, never an automatic
                // download. An enclosing Markdown link takes precedence.
                if !style.link && web_url(&img.url).is_some() {
                    style.link = true;
                    style.target = Some(img.url.as_str().into());
                }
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
                self.append(c, style.clone())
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
    quote: u8,
) {
    // GFM definitions are document-scoped and the first definition wins.
    // Share destinations, including when one reference has many styled runs.
    fn definitions(nodes: &[Node], urls: &mut std::collections::HashMap<String, Arc<str>>) {
        for node in nodes {
            match node {
                Node::Definition(def) => {
                    urls.entry(def.identifier.clone()).or_insert_with(|| def.url.as_str().into());
                }
                Node::List(_) | Node::ListItem(_) | Node::Blockquote(_) | Node::FootnoteDefinition(_) => {
                    if let Some(children) = node.children() { definitions(children, urls); }
                }
                _ => {}
            }
        }
    }
    let root = depth == 0 && quote == 0;
    let mut urls = std::collections::HashMap::new();
    if root { definitions(&children, &mut urls); }
    let first = out.len();
    for child in children {
        let prefix = if out.len() == first { prefix } else { "" };
        collect(out, child, depth, prefix, quote);
    }
    if !urls.is_empty() {
        let resolve = |spans: &mut [Span]| {
            for (_, style) in spans {
                if style.reference {
                    style.target = style.target.as_deref().and_then(|key| urls.get(key)).cloned();
                    style.reference = false;
                }
            }
        };
        for block in &mut out[first..] {
            match block {
                Block::Paragraph { text, .. } => resolve(&mut text.spans),
                Block::Table(table, ..) => {
                    for (_, spans) in &mut table.styles { resolve(spans); }
                }
                _ => {}
            }
        }
    }
}

const BULLET: &str = "•";
pub const CHECKED: &str = "☑";
pub const UNCHECKED: &str = "☐";

fn empty_list_item(out: &mut Vec<Block>, depth: usize, prefix: &str, quote: u8) {
    out.push(Block::Paragraph {
        text: Text::default(),
        prefix: prefix.into(),
        heading: 0,
        quote,
        depth,
    });
}

fn collect(out: &mut Vec<Block>, node: Node, depth: usize, prefix: &str, quote: u8) {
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
        Node::Blockquote(b) => collect_children(out, b.children, depth, prefix, quote.saturating_add(1)),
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
            Placement {
                source: c.position.map(|p| p.start.offset..p.end.offset),
                ..Placement::new(depth, prefix, quote)
            },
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
        Node::Html(html)
            if html.value.len() >= 16 * 1024 && html.value.capacity() == html.value.len() =>
        {
            // GFM already supplies this block's literal display text.
            // Move its exact-fit backing; the generic leaf path clones it
            // and copies it a second time while creating the paragraph.
            out.push(Block::Paragraph {
                text: Text { value: html.value, ..Text::default() },
                prefix: prefix.into(),
                heading: 0,
                quote,
                depth,
            });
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
#[cfg(test)]
#[test]
fn large_html_block_reuses_only_an_exact_fit_literal() {
    let raw = "<!-- 🧪 обычный текст -->".repeat(850);
    for slack in [0, 4096] {
        let mut value = String::with_capacity(raw.len() + slack);
        value.push_str(&raw);
        let backing = value.as_ptr();
        let mut blocks = Vec::new();
        collect(&mut blocks, Node::Html(markdown::mdast::Html { value, position: None }),
            2, "2.", 1);
        let [Block::Paragraph { text, prefix, heading: 0, depth: 2, quote: 1 }] =
            blocks.as_slice() else { panic!("not a literal paragraph") };
        assert_eq!(prefix, "2.");
        assert_eq!(text.value, raw);
        assert_eq!(text.value.capacity(), raw.len());
        assert!(text.spans.is_empty());
        if slack == 0 {
            assert_eq!(text.value.as_ptr(), backing);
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
    pub expanded: VecDeque<usize>,
    // Avoid rerunning the Bash grammar on every selection or animation frame.
    #[cfg(target_os = "android")]
    pub shells: VecDeque<(T, crate::shell_syntax::Cache)>,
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
        #[cfg(target_os = "android")]
        self.shells.clear();
        self.finished.retain(|entry| sources.clone().any(|live| live == entry.source.as_ref()));
        if self.finished.is_empty() {
            self.finished = VecDeque::new();
        }
    }

    pub(crate) fn answer<'a>(&mut self, source: &'a str, streaming: bool) -> AnswerProjection<'a, T> {
        // A retained exact rich projection has already rejected plain prose.
        // For a wide settled answer, avoid reclassifying all bytes before
        // consulting the same cache. Streaming and small text are unchanged.
        let checked = !streaming && (16 * 1024..Self::MAX_ENTRY_BYTES).contains(&source.len());
        if checked && let Some(blocks) = self.finished_hit(source) {
            return AnswerProjection::Blocks(Projection::Retained(blocks));
        }
        // A closing Markdown marker can follow a long prose prefix. The
        // same classifier must reject any definite markup byte. Probe a
        // short suffix of wide answers too, without changing the rich path.
        let tail_markup = source.len() >= 4 * 1024 && {
            let bytes = source.as_bytes();
            PLAIN_BYTES[usize::from(bytes[bytes.len() - 1])] == MARKUP
                || (bytes.len() >= 16 * 1024
                    && bytes[bytes.len() - 16..bytes.len() - 1]
                        .iter()
                        .any(|&byte| PLAIN_BYTES[usize::from(byte)] == MARKUP))
        };
        if !tail_markup && plain_source(source) {
            // The renderer can build its shared text directly from the
            // message; do not allocate a temporary String and block vector.
            AnswerProjection::Plain(source)
        } else {
            AnswerProjection::Blocks(self.rich_blocks(source, streaming, !checked))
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
        if retained_projection_bytes::<T>(&blocks, header + source.len(), Self::MAX_LIVE_BYTES).is_none() {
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

    #[inline(always)]
    fn finished_hit(&mut self, source: &str) -> Option<Arc<Vec<Block<T>>>> {
        let index = self.finished.iter().position(|entry| entry.source.as_ref() == source)?;
        let hit = self.finished.remove(index).expect("located cache entry");
        let result = hit.blocks.clone();
        self.finished.push_back(hit);
        Some(result)
    }

    fn rich_blocks(&mut self, source: &str, streaming: bool, lookup: bool) -> Projection<T> {
        if streaming || source.len() >= Self::MAX_ENTRY_BYTES || source.is_empty() {
            if (96 * 1024 + 1..=384 * 1024).contains(&source.len())
                && let Some(paragraphs) = wide_wrapped_prose(source)
            {
                return Projection::Transient(paragraphs);
            }
            return Projection::Transient(parse_blocks(source));
        }
        if lookup && let Some(blocks) = self.finished_hit(source) {
            return Projection::Retained(blocks);
        }
        let parsed = parse_blocks(source);
        let header = size_of::<Vec<Block<T>>>() + 2 * size_of::<usize>();
        let Some(bytes) = retained_projection_bytes::<T>(&parsed, header + source.len(), Self::MAX_ENTRY_BYTES) else {
            return Projection::Transient(parsed);
        };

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

const SHARED_TEXT_HEADER: usize = 2 * size_of::<usize>();

fn retained_projection_bytes<T>(blocks: &[Block], fixed: usize, limit: usize) -> Option<usize> {
    // Even empty cells are charged for their slots and shared text header.
    // Reject an already-too-wide standalone table without visiting each cell.
    // Leave small source previews on the existing estimator.
    if fixed >= 4 * 1024
        && let [Block::Table(rows, ..)] = blocks
        && rows.cells.len() > limit.saturating_sub(fixed) / (size_of::<T>() + SHARED_TEXT_HEADER)
    {
        return None;
    }
    let bytes = fixed + projection_bytes::<T>(blocks);
    (bytes <= limit).then_some(bytes)
}

#[cfg(test)]
#[test]
fn table_budget_rejects_only_proven_oversize_projections() {
    for count in [0, 1, 4, 23, 768, 1024, 8192] {
        let cells = (0..count)
            .map(|i| if i % 3 == 0 { String::new() } else { "Résumé 🐙".to_owned() })
            .collect();
        let table = Block::Table(
            Table { cells, row_ends: vec![0, count].into_boxed_slice(), styles: Box::default() },
            vec![AlignKind::None; count.min(8)].into_boxed_slice(),
            Placement::new(0, "", 0),
        );
        let blocks = [table];
        for fixed in [1037, 4095, 4096, 10370] {
            let exact = fixed + projection_bytes::<Arc<str>>(&blocks);
            for limit in [0, 32 * 1024, 128 * 1024, exact - 1, exact, exact + 1] {
                assert_eq!(
                    retained_projection_bytes::<Arc<str>>(&blocks, fixed, limit),
                    (exact <= limit).then_some(exact)
                );
            }
        }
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
        (text.len() + SHARED_TEXT_HEADER).next_multiple_of(align)
    }
    fn target_bytes(spans: &[Span]) -> usize {
        spans.iter().map(|(_, style)| style.target.as_deref().map_or(0, shared_heap)).sum()
    }
    blocks.len() * size_of::<Block<T>>()
        + blocks.iter().map(|block| match block {
            Block::Paragraph { text, prefix, .. } => {
                shared_heap(&text.value) + vector_bytes(&text.spans) + target_bytes(&text.spans) + prefix.capacity()
            }
            Block::Code(language, code, place) => {
                language.capacity() + shared_heap(code) + place.prefix.capacity()
            }
            Block::Table(rows, align, place) => {
                place.prefix.capacity()
                    + std::mem::size_of_val(align.as_ref())
                    + std::mem::size_of_val(rows.row_ends.as_ref())
                    + std::mem::size_of_val(rows.styles.as_ref())
                    + rows.styles.iter().map(|(_, spans)| {
                        std::mem::size_of_val(spans.as_ref()) + target_bytes(spans)
                    }).sum::<usize>()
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
    for (n, chunk) in chunks.iter().enumerate() {
        let &[a, b, c, d, e, f, g, h] = chunk;
        let flags = class(a) | class(b) | class(c) | class(d)
            | class(e) | class(f) | class(g) | class(h);
        if flags & MARKUP != 0 {
            return false;
        }
        if flags & CONTEXTUAL != 0 {
            // Do not walk the seven other bytes again just because one
            // letter might begin www. or an EF byte might be a BOM.
            let word = u64::from_le_bytes(*chunk);
            let lower = word | u64::from_le_bytes([0x20; 8]);
            let mut candidates = possibly_zero_bytes(lower ^ u64::from_le_bytes([b'w'; 8]))
                | possibly_zero_bytes(word ^ u64::from_le_bytes([0xef; 8]));
            while candidates != 0 {
                let i = candidates.trailing_zeros() as usize / 8;
                if !literal_byte(bytes, n * 8 + i, chunk[i]) {
                    return false;
                }
                candidates &= candidates - 1;
            }
        }
    }
    let offset = bytes.len() - tail.len();
    tail.iter().enumerate().all(|(i, &byte)| literal_byte(bytes, offset + i, byte))
}

// A zero byte sets its high bit. Borrow may also set a neighboring byte,
// so this is only a candidate mask; the exact literal_byte check stays.
#[inline]
fn possibly_zero_bytes(word: u64) -> u64 {
    word.wrapping_sub(u64::from_le_bytes([1; 8])) & !word & u64::from_le_bytes([0x80; 8])
}

#[cfg(test)]
#[test]
fn batched_context_candidates_never_skip_the_scalar_lookahead() {
    let scalar = |bytes: &[u8]| {
        bytes.iter().enumerate().all(|(i, &byte)| literal_byte(bytes, i, byte))
    };
    for at in 0..40 {
        for byte in 0..=u8::MAX {
            let mut bytes = *b"Example words, proof still works each time today.";
            bytes[at] = byte;
            assert_eq!(long_literal_bytes(&bytes), scalar(&bytes), "{at} {byte}");
        }
        for token in [
            b"www.".as_slice(), b"wWw.", b"WWW.", b"www!", b"vvw.", b"wwww.",
            b"\xef\xbb\xbf", b"\xef\xbb\xbe", b"\xee\xef\xbb\xbf", b"wvv[",
        ] {
            let mut bytes = *b"Alternative words, visible values remain stable.";
            bytes[at..at + token.len()].copy_from_slice(token);
            assert_eq!(long_literal_bytes(&bytes), scalar(&bytes), "{at} {token:?}");
            for end in at + 1..=at + token.len() {
                assert_eq!(long_literal_bytes(&bytes[..end]), scalar(&bytes[..end]));
            }
        }
    }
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
        quote: 0,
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


// The pinned GFM Text node preserves soft CRLF exactly. As with the LF
// projection, certify every literal line, then copy only the final paragraphs.
#[cold]
#[inline(never)]
fn crlf_literal_paragraphs(source: &str) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len()) ||
        PLAIN_BYTES[usize::from(source.as_bytes()[0])] == MARKUP
    {
        return None;
    }
    let first = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(4096)])?;
    if first == 0 || source.as_bytes()[first - 1] != b'\r' {
        return None;
    }
    let source = source.strip_suffix("\r\n").unwrap_or(source);
    let paragraphs = source.split("\r\n\r\n");
    let mut count = 0;
    for paragraph in paragraphs.clone() {
        if !paragraph.split("\r\n").all(plain_source) {
            return None;
        }
        count += 1;
    }
    let mut out = Vec::with_capacity(count);
    out.extend(paragraphs.map(literal_paragraph));
    Some(out)
}

#[cfg(test)]
#[test]
fn soft_crlf_literal_paragraphs_preserve_parser_text_bytes() {
    let line = "Review the current результаты and preserve the next measured outcome.";
    for separator in ["\r\n", "\r\n\r\n"] {
        let text = std::iter::repeat_n(line, 500).collect::<Vec<_>>().join(separator);
        for suffix in ["", "\r\n"] {
            let source = format!("{text}{suffix}");
            let direct = crlf_literal_paragraphs(&source).unwrap();
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
            let mut expected = Vec::new();
            for child in doc.children { collect(&mut expected, child, 0, "", 0); }
            assert_eq!(format!("{direct:?}"), format!("{expected:?}"));
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
        }
        for invalid in [
            text.replacen("\r\n", "\n", 1),
            text.replacen("\r\n", "\r", 1),
            text.replacen("\r\n", "  \r\n", 1),
            format!("{text}\r\n**Rich**."),
            format!("{text}\r\n\r\n\r\nTrailing."),
        ] { assert!(crlf_literal_paragraphs(&invalid).is_none()); }
    }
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
    let (before, last) = source.rsplit_once('\n')?;
    if !plain_source(last) {
        return None;
    }
    // The tail probe already proved this wide line. Validate just the
    // preceding portion in the original order, retaining the exact soft
    // break or paragraph boundary for output from the full source.
    let (check, mut wrapped, mut count) = if last.len() >= 8 * 1024 {
        before.strip_suffix('\n').map_or((before, true, 0), |head| (head, false, 1))
    } else {
        (source, false, 0)
    };
    for paragraph in check.split("\n\n") {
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
    out.extend(source.split("\n\n").map(literal_paragraph));
    Some(out)
}

#[cfg(test)]
#[test]
fn a_proven_wide_final_line_keeps_the_original_paragraph_boundaries() {
    let tail = "Вся информация доступна. 🧪 ".repeat(731) + "Готово";
    for (head, count) in [
        ("First literal line\n", 1),
        ("First line\nSecond line\n\n", 2),
        ("Paragraph\n\nMix\nMore\n", 2),
        ("Paragraph\n\nMix\nMore\n\n", 3),
    ] {
        for suffix in ["", "\n"] {
            let source = format!("{head}{tail}{suffix}");
            let expected = source.strip_suffix('\n').unwrap_or(&source).split("\n\n");
            let rendered = wrapped_plain_paragraphs(&source).unwrap();
            assert_eq!(rendered.len(), count);
            for (point, raw) in rendered.iter().zip(expected) {
                assert!(matches!(point, Block::Paragraph { text, prefix, heading: 0,
                    quote: 0, depth: 0 } if text.value == raw && text.spans.is_empty()
                    && prefix.is_empty()));
            }
        }
    }
    for source in [
        format!("First literal line\n\n{tail}"),
        format!("First literal line\n\n\n{tail}"),
        format!("First **rich** line\n{tail}"),
        format!("Head hard break  \n{tail}"),
        format!("First literal line\r\n{tail}"),
        format!("\n{tail}"),
        format!("First literal line\n{tail}\n\n"),
    ] {
        assert!(wrapped_plain_paragraphs(&source).is_none());
    }
}

// For a much wider reply, prove each literal line from the end first.
// Head and tail probes avoid taking a second pass through unrelated large
// markup. Paragraph boundaries use the same unindented soft-LF subset as
// wrapped_plain_paragraphs; no new inline or GFM grammar is recognized.
#[cold]
#[inline(never)]
fn wide_wrapped_prose(source: &str) -> Option<Vec<Block>> {
    const PROBE: usize = 4 * 1024;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let bytes = source.as_bytes();
    // A soft LF near the tail is the existing fast path. A bounded
    // head witness also admits a mixed report; all lines still need
    // the same complete reverse proof.
    let tail = bytes.len() - PROBE;
    if !memchr::memrchr_iter(b'\n', &bytes[tail..]).take(16).any(|offset| {
        let at = tail + offset;
        bytes[at - 1] != b'\n' && bytes.get(at + 1).is_some_and(|&byte| byte != b'\n')
    }) && !wide_head_soft_break(bytes, PROBE) {
        return None;
    }

    let first = memchr::memchr(b'\n', &bytes[..PROBE])?;
    if !plain_source(&source[..first]) {
        return None;
    }

    let mut paragraphs = 1;
    let mut inside = false;
    for line in source.rsplit('\n') {
        if line.is_empty() {
            if !inside {
                return None;
            }
            paragraphs += 1;
            inside = false;
        } else if plain_source(line) {
            inside = true;
        } else {
            return None;
        }
    }
    if !inside {
        return None;
    }

    let mut out = Vec::with_capacity(paragraphs);
    out.extend(source.split("\n\n").map(literal_paragraph));
    Some(out)
}

#[cold]
#[inline(never)]
fn wide_head_soft_break(bytes: &[u8], probe: usize) -> bool {
    memchr::memchr_iter(b'\n', &bytes[..probe]).take(16).any(|at| {
        at > 0 && bytes[at - 1] != b'\n' && bytes.get(at + 1).is_some_and(|&byte| byte != b'\n')
    })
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
        quote: 0,
        depth: 0,
    });
    out.extend(paragraphs.map(literal_paragraph));
    Some(out)
}

#[inline(never)]
fn bold_paragraphs(source: &str) -> Option<Vec<Block>> {
    bold_lead_plain(source).or_else(|| literal_bold_sections(source))
}

// Repeated section labels have no document-wide Markdown state when
// each closed bold label and the text after it are independently literal.
fn bold_section_parts(paragraph: &str) -> Option<(&str, &str)> {
    let (label, tail) = paragraph.strip_prefix("**")?.split_once("**")?;
    let body = if tail.is_empty() { "" } else { tail.strip_prefix(' ')? };
    if !plain_source(label.strip_suffix(':').unwrap_or(label))
        || (!tail.is_empty() && !plain_source(body))
    {
        return None;
    }
    Some((label, body))
}

#[cold]
#[inline(never)]
fn literal_bold_sections(source: &str) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    let (head, last) = source.rsplit_once("\n\n")?;
    // Don't revisit the long body for the ordinary single-label case
    // or if the assistant appended richer Markdown to the last section.
    bold_section_parts(last)?;
    let mut count = 1;
    for paragraph in head.split("\n\n") {
        bold_section_parts(paragraph)?;
        count += 1;
    }
    let mut out = Vec::with_capacity(count);
    for paragraph in source.split("\n\n") {
        // Those same delimiters were validated before allocating.
        let (label, tail) = paragraph[2..].split_once("**").expect("checked bold section");
        let mut text = Text {
            value: String::with_capacity(label.len() + tail.len()),
            ..Text::default()
        };
        text.add(label, Style { bold: true, ..Style::default() });
        text.value.push_str(tail);
        out.push(Block::Paragraph {
            text, prefix: String::new(), heading: 0, quote: 0, depth: 0,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn closed_bold_section_labels_preserve_literal_paragraph_spans() {
    let source = "**Проверка:** Готовы все проверки. 🧪\n\n**Next label**\n\n**資料:** 次の内容です。\n";
    let result = literal_bold_sections(source).expect("separate proved labels");
    let Node::Root(doc) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let mut reference = Vec::new();
    collect_children(&mut reference, doc.children, 0, "", 0);
    assert_eq!(format!("{result:?}"), format!("{reference:?}"));
    for input in [
        "**Label**\nClose text.", "**Label**\n\nPlain paragraph",
        "**Label**\n\n**Next** with [Ref]",
        "**A _nested_ label**\n\n**Second**",
        "**Label**\n\n**Next**   Trailing spaces. ",
        "**Label**\n\n**Next**Not separated",
        "**Label**\n\n**Next** www.example.com",
        "**Label**\n\n**Next**\r\n",
        "**Label**\n\n**Next**\n\n",
    ] {
        assert!(literal_bold_sections(input).is_none(), "{input:?}");
    }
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
    // The verifier already visits every line. Record exact joined sizes
    // for the first few paragraphs instead of resplitting each twice.
    // One LF suffices: a line without an explicit marker still rejects.
    let lines = source.split('\n');
    let blank = |line: &str| matches!(line, ">" | "> ");
    let mut sizes = [0; 8];
    let mut count = 0;
    let mut bytes = 0;
    let mut between = true;
    for line in lines.clone() {
        if blank(line) {
            if between {
                return None;
            }
            if let Some(size) = sizes.get_mut(count - 1) {
                *size = bytes - 1; // no LF after the last line
            }
            bytes = 0;
            between = true;
        } else if line.strip_prefix("> ").is_some_and(plain_source) {
            if between {
                count += 1;
                between = false;
            }
            bytes += line.len() - 1; // strip "> ", restore one LF
        } else {
            return None;
        }
    }
    if between {
        return None;
    }
    if let Some(size) = sizes.get_mut(count - 1) {
        *size = bytes - 1;
    }

    let mut blocks = Vec::with_capacity(count);
    let mut lines = lines;
    for index in 0..count {
        let bytes = sizes.get(index).copied().unwrap_or_else(|| {
            lines.clone().take_while(|line| !blank(line))
                .map(|line| line.len() - 1).sum::<usize>() - 1
        });
        let mut value = String::with_capacity(bytes);
        for (i, line) in lines.by_ref().take_while(|line| !blank(line)).enumerate() {
            if i != 0 {
                value.push('\n');
            }
            value.push_str(&line[2..]);
        }
        blocks.push(Block::Paragraph {
            text: Text { value, ..Text::default() },
            prefix: String::new(),
            heading: 0,
            quote: 1,
            depth: 0,
        });
    }
    Some(blocks)
}

#[cfg(test)]
#[test]
fn explicit_quote_keeps_paragraph_boundaries_beyond_the_inline_size_plan() {
    let paragraphs = (1..=11).map(|i| format!("Quote number {i}\nПродолжение.")).collect::<Vec<_>>();
    let input = paragraphs.iter().map(|p| format!("> {}", p.replace('\n', "\n> ")))
        .collect::<Vec<_>>().join("\n> \n");
    let blocks = literal_quoted_paragraphs(&input).unwrap();
    assert_eq!(blocks.len(), paragraphs.len());
    for (block, expected) in blocks.into_iter().zip(paragraphs) {
        let Block::Paragraph { text, prefix, heading: 0, quote: 1, depth: 0 } = block
            else { panic!("not a literal quoted paragraph") };
        assert_eq!(text.value, expected);
        assert_eq!(text.value.capacity(), expected.len());
        assert!(prefix.is_empty() && text.spans.is_empty());
    }
    for invalid in [
        "> first\nnot an explicit continuation\n> last",
        "> first\n> \n> \n> last",
        "> first\n> last\r\n",
        "> first\n>> nested\n> last",
    ] {
        assert!(literal_quoted_paragraphs(invalid).is_none(), "{invalid:?}");
    }
}

const fn literal_http_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'.' | b'/' | b'-' | b'_' | b'~' | b'%' | b'?' | b'=' | b'#' | b'+')
}

const LITERAL_HTTP_REJECT: [u8; 256] = {
    let mut map = [0; 256];
    let mut i = 0;
    while i < map.len() {
        map[i] = !literal_http_byte(i as u8) as u8;
        i += 1;
    }
    map
};

#[inline]
fn literal_http_target(target: &str) -> bool {
    let bytes = target.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && if bytes.len() >= 256 {
            // Preserve the quick rejection for a mostly unrelated URL.
            bytes[..16].iter().all(|&byte| LITERAL_HTTP_REJECT[usize::from(byte)] == 0)
                && wide_literal_http_bytes(&bytes[16..])
        } else {
            bytes.iter().all(|&byte| LITERAL_HTTP_REJECT[usize::from(byte)] == 0)
        }
}

#[cold]
#[inline(never)]
fn wide_literal_http_bytes(bytes: &[u8]) -> bool {
    // The same exact byte set, with one rejection test per eight bytes.
    // This covers opaque long paths/parameters without changing grammar.
    let (chunks, tail) = bytes.as_chunks::<8>();
    let reject = |byte: u8| LITERAL_HTTP_REJECT[usize::from(byte)];
    for &[a, b, c, d, e, f, g, h] in chunks {
        if reject(a) | reject(b) | reject(c) | reject(d)
            | reject(e) | reject(f) | reject(g) | reject(h) != 0
        {
            return false;
        }
    }
    tail.iter().all(|&byte| LITERAL_HTTP_REJECT[usize::from(byte)] == 0)
}

#[cfg(test)]
#[test]
fn long_literal_http_targets_keep_exact_byte_admission() {
    for bad in 0..=u8::MAX {
        for index in [0, 15, 16, 23, 24, 255, 256, 262] {
            let mut bytes = vec![b'a'; 263];
            bytes[index] = bad;
            let old = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
                && bytes.iter().copied().all(|byte| byte.is_ascii_alphanumeric()
                    || matches!(byte, b'.' | b'/' | b'-' | b'_' | b'~' | b'%' | b'?' | b'=' | b'#' | b'+'));
            let seen = bytes[0].is_ascii_alphanumeric()
                && bytes[..16].iter().copied().all(literal_http_byte)
                && wide_literal_http_bytes(&bytes[16..]);
            assert_eq!(old, seen, "byte {bad}, index {index}");
        }
    }
}

// Explicit HTTP autolinks already contain their visible link text. One
// per LF-separated paragraph with proven literal surrounding text needs
// no Markdown tree; retain the same destination as the ordinary path.
fn explicit_link_parts(paragraph: &str) -> Option<(&str, &str, &str)> {
    let (before, link) = paragraph.split_once('<')?;
    let (url, after) = link.split_once('>')?;
    Some((before, url, after))
}

fn proved_explicit_link(paragraph: &str) -> bool {
    let Some((before, url, after)) = explicit_link_parts(paragraph) else { return false };
    let Some(target) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    literal_http_target(target)
        && (before.is_empty() || before.strip_suffix(' ').is_some_and(plain_source))
        && (after.is_empty() || after.strip_prefix(' ').is_some_and(plain_source))
}

#[cold]
#[inline(never)]
fn explicit_link_paragraphs(source: &str) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    // Reject a rich trailing paragraph without scanning earlier links.
    let (head, last) = source.rsplit_once("\n\n").map_or((None, source), |(head, last)| (Some(head), last));
    if !proved_explicit_link(last) {
        return None;
    }
    let mut count = 1;
    if let Some(head) = head {
        for paragraph in head.split("\n\n") {
            if !proved_explicit_link(paragraph) {
                return None;
            }
            count += 1;
        }
    }
    let mut out = Vec::with_capacity(count);
    for paragraph in source.split("\n\n") {
        let (before, url, after) = explicit_link_parts(paragraph).expect("checked explicit link");
        let mut text = Text {
            value: String::with_capacity(before.len() + url.len() + after.len()),
            ..Text::default()
        };
        text.value.push_str(before);
        text.add(url, Style::link(url));
        text.value.push_str(after);
        out.push(Block::Paragraph {
            text,
            prefix: String::new(),
            heading: 0,
            quote: 0,
            depth: 0,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn explicit_link_paragraphs_keep_visible_url_bytes_and_match_span_offsets() {
    let src = "<https://docs.example/a_b?q=1#part> Проверка.\n\nSee <http://test.example/a%20b> Notes.";
    let result = explicit_link_paragraphs(src).unwrap();
    let Node::Root(doc) = to_mdast(src, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let mut reference = Vec::new();
    for child in doc.children { collect(&mut reference, child, 0, "", 0); }
    assert_eq!(format!("{result:?}"), format!("{reference:?}"));
    for changed in [
        "<https://docs.example/a&b> Notes.",
        "<https://docs.example> **Notes**.",
        "> <https://docs.example>",
        "<https://docs.example>\n<https://next.example>",
        "<https://docs.example>\n\n[Named](/destination)",
        "<https://docs.example>\r\n",
    ] {
        assert!(explicit_link_paragraphs(changed).is_none(), "{changed:?}");
    }
}

// Inline Markdown links have a distinct display label. This route
// only handles plain labels and plain text around each link.
fn named_link_parts(paragraph: &str) -> Option<(&str, &str, &str, &str)> {
    let (before, link) = paragraph.split_once('[')?;
    let (label, target) = link.split_once("](")?;
    let (url, after) = target.split_once(')')?;
    Some((before, label, url, after))
}

#[cold]
#[inline(never)]
fn named_http_link_paragraphs(source: &str) -> Option<Vec<Block>> {
    let proven = |paragraph| {
        let Some((before, label, url, after)) = named_link_parts(paragraph) else { return false };
        let Some(target) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
            return false;
        };
        plain_source(label)
            && literal_http_target(target)
            && (before.is_empty() || before.strip_suffix(' ').is_some_and(plain_source))
            && (after.is_empty() || after.strip_prefix(' ').is_some_and(plain_source))
    };
    let source = source.strip_suffix('\n').unwrap_or(source);
    let (head, last) = source.rsplit_once("\n\n").map_or((None, source), |(head, last)| (Some(head), last));
    if !proven(last) {
        return None;
    }
    let mut count = 1;
    if let Some(head) = head {
        for paragraph in head.split("\n\n") {
            if !proven(paragraph) {
                return None;
            }
            count += 1;
        }
    }
    let mut out = Vec::with_capacity(count);
    for paragraph in source.split("\n\n") {
        let (before, label, url, after) = named_link_parts(paragraph).expect("checked named link");
        let mut text = Text {
            value: String::with_capacity(before.len() + label.len() + after.len()),
            ..Text::default()
        };
        text.value.push_str(before);
        text.add(label, Style::link(url));
        text.value.push_str(after);
        out.push(Block::Paragraph {
            text, prefix: String::new(), heading: 0, quote: 0, depth: 0,
        });
    }
    Some(out)
}

fn proved_literal_http_link(before: &str, label: Option<&str>, url: &str, after: &str) -> bool {
    let Some(target) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else {
        return false;
    };
    label.is_none_or(plain_source)
        && literal_http_target(target)
        && (before.is_empty() || before.strip_suffix(' ').is_some_and(plain_source))
        && (after.is_empty() || after.strip_prefix(' ').is_some_and(plain_source))
}

// Explicit URLs and named links share the same literal surrounding-text
// and destination proof. Keep the visible label rather than the URL for
// named links, and admit only independently checked whole paragraphs.
fn mixed_http_parts(p: &str) -> Option<(bool, &str, &str, &str, &str)> {
    match p.as_bytes()[memchr::memchr2(b'<', b'[', p.as_bytes())?] {
        b'<' => {
            let (before, url, after) = explicit_link_parts(p)?;
            Some((false, before, url, url, after))
        }
        b'[' => {
            let (before, label, url, after) = named_link_parts(p)?;
            Some((true, before, label, url, after))
        }
        _ => None,
    }
}

fn proved_mixed_http_parts(p: &str) -> Option<bool> {
    let (named, before, label, url, after) = mixed_http_parts(p)?;
    proved_literal_http_link(before, named.then_some(label), url, after).then_some(named)
}

#[cold]
#[inline(never)]
fn mixed_literal_http_paragraphs(source: &str) -> Option<Vec<Block>> {
    const EDGE: usize = 1024;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let head = &source[..source.floor_char_boundary(source.len().min(EDGE + 2))];
    let first = head.split_once("\n\n")?.0;
    let tail = source.ceil_char_boundary(source.len().saturating_sub(EDGE + 2));
    let last = source[tail..].rsplit_once("\n\n")?.1;
    if first.len() > EDGE || last.len() > EDGE
        || proved_mixed_http_parts(first)? == proved_mixed_http_parts(last)?
    {
        return None;
    }
    let mut count = 0;
    for p in source.split("\n\n") {
        proved_mixed_http_parts(p)?;
        count += 1;
    }
    let mut out = Vec::with_capacity(count);
    for p in source.split("\n\n") {
        let (_, before, label, url, after) = mixed_http_parts(p).expect("checked mixed link");
        let mut text = Text {
            value: String::with_capacity(before.len() + label.len() + after.len()),
            ..Text::default()
        };
        text.value.push_str(before);
        text.add(label, Style::link(url));
        text.value.push_str(after);
        out.push(Block::Paragraph { text, prefix: String::new(), heading: 0, quote: 0, depth: 0 });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn literal_named_links_keep_display_text_instead_of_the_destination() {
    let source = "[Проверка сборки](https://docs.example/a?mode=1#ok) Примечание.\n\nSee [Setup notes](http://docs.example/first_page) for details.";
    let result = named_http_link_paragraphs(source).unwrap();
    let Node::Root(doc) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let mut reference = Vec::new();
    for child in doc.children { collect(&mut reference, child, 0, "", 0); }
    assert_eq!(format!("{result:?}"), format!("{reference:?}"));
    for changed in [
        "[Format **inside**](https://docs.example/a)",
        "[File][reference]",
        "[Broken](https://docs.example/a \"Title\")",
        "[Link](https://docs.example/a&b)",
        "[A link](https://docs.example/a) with [another link](https://docs.example/b)",
        "[Raw](/local/relative/path)",
        "[Nested [label]](https://docs.example/a)",
        "![Image](https://docs.example/a)",
        "[Link](https://docs.example/a)\r\n",
    ] {
        assert!(named_http_link_paragraphs(changed).is_none(), "{changed:?}");
    }
}

#[inline(never)]
fn literal_http_link_paragraphs(source: &str) -> Option<Vec<Block>> {
    named_http_link_paragraphs(source).or_else(|| referenced_http_link_paragraphs(source))
}

// Android shows the label and retains the destination for taps. Only
// resolve this simple subset when the document's definition block proves
// every label in source order; all other Markdown still uses GFM.
fn reference_link_parts(paragraph: &str) -> Option<(&str, &str, &str, &str)> {
    let (before, link) = paragraph.split_once('[')?;
    let (label, reference) = link.split_once("][")?;
    let (key, after) = reference.split_once(']')?;
    Some((before, label, key, after))
}

fn reference_definition(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix('[')?.split_once("]: ")
}

#[cold]
#[inline(never)]
fn referenced_http_link_paragraphs(source: &str) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    // Do not scan a long non-reference tail just to reject it.
    let bound = source.len().saturating_sub(512);
    let last = bound + memchr::memrchr(b'\n', &source.as_bytes()[bound..])? + 1;
    reference_definition(&source[last..])?;
    let (paragraphs, definitions) = source.rsplit_once("\n\n")?;
    let definition_lines = definitions;
    let mut definitions = definition_lines.split('\n');
    let mut count = 0;
    for paragraph in paragraphs.split("\n\n") {
        let (before, label, key, after) = reference_link_parts(paragraph)?;
        let (defined, url) = reference_definition(definitions.next()?)?;
        let target = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
        if key != defined
            || !(1..=64).contains(&key.len())
            || !key.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
            || !target.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            || !target.bytes().all(|byte| byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'/' | b'-' | b'_' | b'~' | b'%' | b'?' | b'=' | b'#' | b'+'))
            || !plain_source(label)
            || !(before.is_empty() || before.strip_suffix(' ').is_some_and(plain_source))
            || !(after.is_empty() || after.strip_prefix(' ').is_some_and(plain_source))
        {
            return None;
        }
        count += 1;
    }
    if definitions.next().is_some() {
        return None;
    }

    let mut out = Vec::with_capacity(count);
    let mut targets = std::collections::HashMap::new();
    for line in definition_lines.split('\n') {
        let (key, url) = reference_definition(line)?;
        targets.entry(key).or_insert(url);
    }
    for paragraph in paragraphs.split("\n\n") {
        let (before, label, key, after) = reference_link_parts(paragraph).expect("checked reference link");
        let url = targets[key];
        let mut text = Text {
            value: String::with_capacity(before.len() + label.len() + after.len()),
            ..Text::default()
        };
        text.value.push_str(before);
        text.add(label, Style::link(url));
        text.value.push_str(after);
        out.push(Block::Paragraph {
            text, prefix: String::new(), heading: 0, quote: 0, depth: 0,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn reference_links_keep_only_styled_labels_and_skip_proven_definitions() {
    let source = "[Первый][a-1] Подробности.\n\nSee [Second][b_2] next.\n\n[a-1]: https://docs.example/check.md\n[b_2]: http://docs.example/next#part\n";
    let result = referenced_http_link_paragraphs(source).expect("proven labels");
    let Node::Root(doc) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let mut reference = Vec::new();
    collect_children(&mut reference, doc.children, 0, "", 0);
    assert_eq!(format!("{result:?}"), format!("{reference:?}"));
    for changed in [
        source.replace("[b_2]:", "[different]:"),
        source.replace("[b_2]:", "[B_2]:"),
        source.replace("http://docs.example/next#part", "http://docs.example/a_(b)"),
        source.replace("Second][", "**Second**]["),
        source.replace("next.\n\n[a-1]", "next.\n\n[orphan]: https://docs.example/extra\n[a-1]"),
        source.replace('\n', "\r\n"),
    ] {
        assert!(referenced_http_link_paragraphs(&changed).is_none(), "{changed:?}");
    }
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
        collect_children(&mut out, doc.children, 0, "", 0);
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
    let mut styles = Vec::new();
    let mut row_ends = Vec::with_capacity(rows);
    Table::append_rows(header.children, columns, &mut cells, &mut row_ends, &mut styles);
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
            Table::append_rows(table.children.into_iter().skip(1), columns, &mut cells, &mut row_ends, &mut styles);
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
        Table { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice(), styles: styles.into_boxed_slice() },
        header.align.into_boxed_slice(), Placement::new(0, "", 0),
    ))
}

// The row shape check only needs the non-escaped separators and the
// presence of an ASCII control. Keep the same proof in word-sized lanes.
#[cold]
#[inline(never)]
fn wide_table_columns(bytes: &[u8]) -> Option<usize> {
    const HIGH: u64 = u64::from_ne_bytes([0x80; 8]);
    const LOW: u64 = u64::from_ne_bytes([0x7f; 8]);
    const SLASH: u64 = u64::from_ne_bytes([b'\\'; 8]);
    const PIPE: u64 = u64::from_ne_bytes([b'|'; 8]);
    const SUM: u64 = u64::from_ne_bytes([1; 8]);
    let (chunks, tail) = bytes.as_chunks::<64>();
    let mut cols = 1;
    for chunk in chunks {
        let (words, _) = chunk.as_chunks::<8>();
        let mut lanes = 0;
        for word in words {
            let w = u64::from_ne_bytes(*word);
            // A byte below 0x20 has no bit to shift into its high bit.
            if (w | (w << 1) | (w << 2)) & HIGH != HIGH
                || possibly_zero_bytes(w ^ LOW) != 0
                || possibly_zero_bytes(w ^ SLASH) != 0
            {
                return None;
            }
            // Count exactly: unlike the presence test, a neighboring
            // lane cannot borrow and be mistaken for another pipe.
            let x = w ^ PIPE;
            let exact = !(x | ((x & LOW).wrapping_add(LOW))) & HIGH;
            lanes += exact >> 7;
        }
        cols += (lanes.wrapping_mul(SUM) >> 56) as usize;
    }
    for &b in tail {
        if b == b'\\' || b.is_ascii_control() {
            return None;
        }
        cols += usize::from(b == b'|');
    }
    Some(cols)
}

#[cfg(test)]
#[test]
fn batched_table_columns_preserve_every_delimiter_and_ascii_rejection() {
    let mut bytes = [b'x'; 257];
    for i in (3..bytes.len()).step_by(7) {
        bytes[i] = b'|';
    }
    for byte in 0..=u8::MAX {
        for at in [0, 1, 7, 8, 30, 62, 63, 64, 65, 127, 128, 129, 191, 192, 255, 256] {
            let prior = std::mem::replace(&mut bytes[at], byte);
            let expected = if bytes.iter().any(|&b| b == b'\\' || b.is_ascii_control()) {
                None
            } else {
                Some(1 + bytes.iter().filter(|&&b| b == b'|').count())
            };
            assert_eq!(wide_table_columns(&bytes), expected, "{at}: {byte:#04x}");
            bytes[at] = prior;
        }
    }
}

// A standalone, rectangular GFM table has independent body rows. Parse
// bounded batches with the same header and alignment; only the packed output
// survives a batch. A mixed document, ragged rows or escapes need the full
// parser so neither block boundaries nor document references can change.
fn batched_table(source: &str) -> Option<Block> {
    const BATCH_BYTES: usize = 16 * 1024;
    const ROW_BYTES: usize = 8 * 1024;
    const MAX_RICH_BYTES: usize = 96 * 1024;
    const MAX_LITERAL_BYTES: usize = 256 * 1024;
    if !source.starts_with('|') || !(32 * 1024..=MAX_LITERAL_BYTES).contains(&source.len()) {
        return None;
    }
    let literal_only = source.len() > MAX_RICH_BYTES;
    let (header, rest) = source.split_once('\n')?;
    let (delimiter, body) = rest.split_once('\n')?;
    let prefix = &source[..source.len() - body.len()];
    let cells_of = |line: &str| {
        let line = line.strip_prefix('|')?.strip_suffix('|')?;
        if line.len() > ROW_BYTES {
            return None;
        }
        if line.len() >= 128 {
            return wide_table_columns(line.as_bytes());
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
    if literal_only && !literal {
        return None;
    }
    for row in body.split_terminator('\n') {
        if cells_of(row) != Some(columns) {
            return None;
        }
        if literal && !literal_table_cells(row).all(literal_inline) {
            // Above the rich limit, only the already-proven literal cell
            // projection can avoid building a full Markdown syntax tree.
            if literal_only {
                return None;
            }
            literal = false;
        }
        rows += 1;
    }
    if !literal
        && let Some(table) = sparse_rich_table(prefix, body, rows, columns)
    {
        return Some(table);
    }
    let mut cells = Vec::with_capacity(rows * columns);
    let mut styles = Vec::new();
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
        Table::append_rows(items, columns, &mut cells, &mut row_ends, &mut styles);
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
        Table { cells: cells.into_boxed_slice(), row_ends: row_ends.into_boxed_slice(), styles: styles.into_boxed_slice() },
        align?, Placement::new(0, "", 0),
    ))
}

// A single independently parsed introduction cannot change the grammar
// of the proved standalone table after its blank separator.
#[cold]
#[inline(never)]
fn introduced_table(source: &str) -> Option<Vec<Block>> {
    const MAX_INTRO: usize = 1024;
    let head = &source[..source.floor_char_boundary(source.len().min(MAX_INTRO + 2))];
    let split = head.find("\n\n")?;
    if split > MAX_INTRO {
        return None;
    }
    let (intro, table) = (&source[..split], &source[split + 2..]);
    if !table.starts_with('|') || !batchable_paragraph(intro) {
        return None;
    }
    let Node::Root(doc) = to_mdast(intro, &ParseOptions::gfm()).ok()? else { return None; };
    if !matches!(doc.children.as_slice(), [Node::Paragraph(_)]) {
        return None;
    }
    let Some(table_block) = batched_table(table) else {
        return introduced_table_conclusion(doc.children, table);
    };
    let mut out = Vec::with_capacity(2);
    collect_children(&mut out, doc.children, 0, "", 0);
    out.push(table_block);
    Some(out)
}

#[cold]
#[inline(never)]
fn introduced_table_conclusion(intro: Vec<Node>, table: &str) -> Option<Vec<Block>> {
    let trailing = table_with_conclusion(table)?;
    let mut out = Vec::with_capacity(1 + trailing.len());
    collect_children(&mut out, intro, 0, "", 0);
    out.extend(trailing);
    Some(out)
}

// A single short paragraph after a blank separator cannot alter the
// grammar of the independently proved table before it.
#[cold]
#[inline(never)]
fn table_with_conclusion(source: &str) -> Option<Vec<Block>> {
    const MAX_CONCLUSION: usize = 1024;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let tail = source.ceil_char_boundary(source.len().saturating_sub(MAX_CONCLUSION + 2));
    let split = tail + source[tail..].rfind("\n\n")?;
    let (table, conclusion) = (&source[..split], &source[split + 2..]);
    if conclusion.len() > MAX_CONCLUSION || !batchable_paragraph(conclusion) {
        return None;
    }
    let Node::Root(doc) = to_mdast(conclusion, &ParseOptions::gfm()).ok()? else { return None; };
    if !matches!(doc.children.as_slice(), [Node::Paragraph(_)]) {
        return None;
    }
    let table = batched_table(table)?;
    let mut out = Vec::with_capacity(2);
    out.push(table);
    collect_children(&mut out, doc.children, 0, "", 0);
    Some(out)
}

#[cold]
#[inline(never)]
fn introduced_quote(source: &str) -> Option<Vec<Block>> {
    if !(8 * 1024 + 4..=96 * 1024).contains(&source.len())
        || PLAIN_BYTES[usize::from(source.as_bytes()[0])] == MARKUP
    {
        return None;
    }
    let first_lf = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(160)])?;
    if source.as_bytes().get(first_lf + 1) != Some(&b'\n') {
        return None;
    }
    let tail = &source[first_lf + 2..];
    if tail.len() < 8 * 1024 || !tail.starts_with("> ") {
        return None;
    }
    let intro = &source[..first_lf];
    if !plain_source(intro) && !intro.strip_suffix(':').is_some_and(plain_source) {
        return None;
    }
    let mut blocks = literal_quoted_paragraphs(tail)?;
    blocks.insert(0, literal_paragraph(intro));
    Some(blocks)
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

// A prefix without markers, CR or NUL cannot contain a closing fence
// or require the full parser. Keep the complete line of its first marker.
#[inline(never)]
fn sparse_fence_start(body: &[u8], marker: u8) -> Option<usize> {
    // Avoid scanning a huge logical line twice. These bounded probes only
    // choose the search route; the same line scanner verifies every close.
    if memchr::memchr(b'\n', &body[body.len() / 2..body.len() / 2 + 256]).is_none() {
        return Some(0);
    }
    match memchr::memchr3(marker, 0, b'\r', body) {
        None => Some(body.len()),
        Some(at) if body[at] != marker => None,
        Some(at) if at >= 4096 => {
            let from = at - 256;
            Some(memchr::memrchr(b'\n', &body[from..at]).map_or(0, |lf| from + lf + 1))
        }
        Some(_) => Some(0),
    }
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
    let body = &source.as_bytes()[start..];
    let skipped = if body.len() >= 16 * 1024 && memchr::memchr(b'\n', &body[..256]).is_some() {
        sparse_fence_start(body, marker)?
    } else {
        0
    };
    let mut fence = scan_fence_body(&body[skipped..], opening, start + skipped, marker, marks)?;
    fence.start = start;
    Some(fence)
}

// Keep the ordinary line scanner shared by both routes without adding an
// offset to each iteration or changing the delimiter checks.
#[inline(never)]
fn scan_fence_body(
    body: &[u8],
    opening: usize,
    start: usize,
    marker: u8,
    marks: usize,
) -> Option<LiteralFence> {
    let mut end = 0;
    // Each line needs the first LF or invalid control, not two full scans.
    // Keep the EOF segment but do not inspect any bytes after a closure.
    let boundaries = memchr::memchr3_iter(b'\n', 0, b'\r', body).chain(std::iter::once(body.len()));
    for boundary in boundaries {
        let after = match body.get(boundary) {
            Some(b'\n') => boundary + 1,
            Some(_) => return None,
            None if end < boundary => boundary,
            None => break,
        };
        // Fence indentation and closing delimiter whitespace are ASCII.
        let bytes = &body[end..after];
        let indent = bytes.iter().take_while(|&&b| matches!(b, b' ' | b'\t')).count();
        if bytes.get(indent) == Some(&marker) {
            let delimiter = &bytes[indent..];
            let run = delimiter.iter().take_while(|&&b| b == marker).count();
            if run >= marks
                && delimiter[run..].iter().all(|&b| matches!(b, b' ' | b'\t' | b'\n'))
            {
                // Do not approximate tab expansion when deciding whether a
                // line is a closing fence. Let the regular parser handle it.
                if bytes[..indent].contains(&b'\t') {
                    return None;
                }
                if indent <= 3 {
                    return Some(LiteralFence {
                        opening, start, end: start + end, after: start + after,
                    });
                }
            }
        }
        end = after;
    }
    let end = start + end;
    Some(LiteralFence { opening, start, end, after: end })
}

#[cfg(test)]
#[test]
fn fence_byte_delimiter_leaves_unicode_and_extra_indentation_in_the_body() {
    let body = "    ~~~~ \n  字 ~~~~~\n~~~\u{a0} \n";
    let input = format!("~~~lang\n{body}   ~~~~ \t\n\rnot part of the code");
    let fence = scan_fence(&input, 0).unwrap();
    assert_eq!(&input[fence.start..fence.end], body);
    assert_eq!(&input[fence.end..fence.after], "   ~~~~ \t\n");
    assert!(scan_fence("~~~lang\nordinary code\n    \t~~~\n", 0).is_none());
}

#[cfg(test)]
#[test]
fn sparse_large_fence_preserves_exact_boundaries_and_fallbacks() {
    let body = "  let x = 1;\n".repeat(8192);
    let input = format!("prelude\n~~~~ rust\n{body}   ~~~~~ \t\n\r");
    let fence = scan_fence(&input, 0).unwrap();
    assert_eq!(&input[fence.start..fence.end], body);
    assert_eq!(&input[fence.end..fence.after], "   ~~~~~ \t\n");

    let open = format!("~~~~\n{body}");
    let fence = scan_fence(&open, 0).unwrap();
    assert_eq!(fence.end, open.len());
    assert_eq!(fence.after, open.len());

    let with_literal = format!("~~~~\n{body}~~~~ not a close\n    ~~~~~\n~~~~\n");
    let fence = scan_fence(&with_literal, 0).unwrap();
    assert_eq!(&with_literal[fence.end..fence.after], "~~~~\n");
    assert!(scan_fence(&format!("~~~~\n{body}\t~~~~\n"), 0).is_none());
    assert!(scan_fence(&format!("~~~~\n{body}\0~~~~\n"), 0).is_none());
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
    // Retain the parser's end semantics, even at EOF. Also shift small code
    // blocks in the surrounding context back to original message offsets.
    let mut delta = 0;
    let mut next = 0;
    for (index, node) in root.children.iter_mut().enumerate() {
        let Node::Code(code) = node else { continue };
        let pos = code.position.as_mut()?;
        pos.start.offset += delta;
        if next < fences.len() && indices[next] == index {
            let fence = &fences[next];
            let body = &source[fence.start..fence.end];
            delta += body.len().checked_sub(if body.ends_with('\n') { 2 } else { 1 })?;
            // The compiler removes exactly one framing LF.
            code.value = body.strip_suffix('\n').unwrap_or(body).to_owned();
            next += 1;
        }
        pos.end.offset += delta;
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
    const MAX_MULTIPLE: usize = 96 * 1024;
    if !(MIN_BODY..=MAX_MULTIPLE).contains(&source.len()) {
        return if (MAX_MULTIPLE + 1..=256 * 1024).contains(&source.len()) {
            compact_wide_single_fence(source)
        } else if (256 * 1024 + 1..=1024 * 1024).contains(&source.len()) {
            compact_large_root_fences(source)
        } else {
            None
        };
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

// The existing GFM outline is still bounded when one fenced body
// occupies almost all of a larger answer. Do not extend the multi-fence
// path or speculate when surrounding HTML can consume the fence.
#[cold]
#[inline(never)]
fn compact_wide_single_fence(source: &str) -> Option<Node> {
    let fence = scan_fence(source, 0)?;
    if source.len() - fence.end > FENCE_CONTEXT {
        // The original single-fence probe already found the first body.
        // Brief root separators can use the exact bounded outline path
        // without tokenizing a very large second code body.
        return if fence.end - fence.start >= 16 * 1024 && completed_root_shape(source) {
            compact_fence_sections(source, fence)
        } else {
            None
        };
    }
    let context_ok = |part: &str| memchr::memchr3(0, b'\r', b'<', part.as_bytes()).is_none();
    if !context_ok(&source[..fence.start]) || !context_ok(&source[fence.end..]) {
        return None;
    }
    parse_fence_outline(source, std::slice::from_ref(&fence))
}

// A bounded edge probe only chooses whether to try the outline. The
// body scanner and GFM still verify every proposed code block, including
// fence lengths, indentation, stopped bodies and surrounding markup.
fn completed_root_shape(source: &str) -> bool {
    if !source.starts_with("```") && !source.starts_with("~~~") {
        return false;
    }
    let text = source.strip_suffix('\n').unwrap_or(source);
    let tail = text.ceil_char_boundary(text.len().saturating_sub(128));
    let Some((_, last)) = text[tail..].rsplit_once('\n') else {
        return false;
    };
    let delimiter = last.trim_matches([' ', '\t']).as_bytes();
    delimiter.len() >= 3
        && matches!(delimiter.first(), Some(b'`' | b'~'))
        && delimiter.iter().all(|&b| b == delimiter[0])
}

#[cold]
#[inline(never)]
fn compact_large_root_fences(source: &str) -> Option<Node> {
    let closed = completed_root_shape(source);
    if !closed && !source.starts_with("```") && !source.starts_with("~~~") {
        return None;
    }
    let first = scan_fence(source, 0)?;
    if first.end - first.start < 16 * 1024 {
        return None;
    }
    if first.after == first.end {
        // An unfinished root fence is literal through EOF. Keep the same
        // narrow outline proof and reject any earlier possible close or
        // ambiguous opening. Only its previously bounded source window grows.
        if first.opening != 0
            || first.end != source.len()
            || memchr::memchr3(0, b'\r', b'<', source[..first.start].as_bytes()).is_some()
        {
            return None;
        }
        return parse_fence_outline(source, std::slice::from_ref(&first));
    }
    if !closed {
        return None;
    }
    // This is the same bounded outline/verification, not a larger grammar
    // approximation. It only saves tokens for the proven literal bodies.
    compact_fence_sections(source, first)
}

// A Windows fence still owns literal code bytes. Keep this path separate
// from the existing LF scanner: only an isolated, closed root block with
// CRLF throughout can replace the body with a bounded GFM outline.
#[cold]
#[inline(never)]
fn compact_crlf_standalone_fence(source: &str) -> Option<Node> {
    let bytes = source.as_bytes();
    let marker = *bytes.first()?;
    if !source.starts_with("```") && !source.starts_with("~~~") {
        return None;
    }
    let header = memchr::memchr3(b'\r', b'\n', 0, &bytes[..source.len().min(FENCE_CONTEXT)])?;
    let start = header + 2;
    if bytes.get(header..start) != Some(b"\r\n") {
        return None;
    }
    let marks = bytes[..header].iter().take_while(|&&byte| byte == marker).count();
    let closes = |line: &[u8]| {
        // A tab in the leading margin reaches at least column four, so
        // only up to three ASCII spaces can precede a closing fence.
        let indent = line.iter().take(4).take_while(|&&byte| byte == b' ').count();
        if indent == 4 || line.get(indent) != Some(&marker) {
            return false;
        }
        let run = line[indent..].iter().take_while(|&&byte| byte == marker).count();
        run >= marks && line[indent + run..].iter().all(|&byte| matches!(byte, b' ' | b'\t'))
    };
    // Reject an unclosed or followed-by-prose block without scanning its
    // body. Both the opening and final delimiter searches stay bounded.
    let last = source.strip_suffix("\r\n").unwrap_or(source).as_bytes();
    let tail = last.len().saturating_sub(FENCE_CONTEXT);
    let end = tail + memchr::memrchr(b'\n', &last[tail..])? + 1;
    if end.saturating_sub(start) < 16 * 1024 || !closes(&last[end..]) {
        return None;
    }
    let mut lines = &bytes[start..end];
    while !lines.is_empty() {
        let at = memchr::memchr3(b'\r', b'\n', 0, lines)?;
        if lines.get(at..at + 2) != Some(b"\r\n") || closes(&lines[..at]) {
            return None;
        }
        lines = &lines[at + 2..];
    }

    let mut outline = String::with_capacity(start + source.len() - end + 3);
    outline.push_str(&source[..start]);
    outline.push_str("x\r\n");
    outline.push_str(&source[end..]);
    let Node::Root(mut root) = to_mdast(&outline, &ParseOptions::gfm()).ok()? else { return None };
    let [Node::Code(code)] = root.children.as_mut_slice() else { return None };
    if code.value != "x" || !code.position.as_ref().is_some_and(|pos| pos.start.offset == 0) {
        return None;
    }
    // Keep all stored line endings. As in the pinned GFM compiler, trim
    // just the final framing EOL, without normalizing internal CRLF.
    code.position.as_mut()?.end.offset += end - start - 3;
    code.value = source[start..end].strip_suffix("\r\n")?.to_owned();
    Some(Node::Root(root))
}

#[cfg(test)]
#[test]
fn isolated_windows_fence_preserves_code_and_rejects_nonlocal_context() {
    let body = "    ```  \r\n\tlet x = \"текст 🦀\";\r\n\r\n".repeat(600);
    let source = format!("```rust meta\r\n{body}   ``` \t\r\n");
    let Node::Root(projected) = compact_crlf_standalone_fence(&source).unwrap() else { unreachable!() };
    let [Node::Code(code)] = projected.children.as_slice() else { unreachable!() };
    let Node::Root(parsed) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let [Node::Code(reference)] = parsed.children.as_slice() else { unreachable!() };
    assert_eq!(code.lang, reference.lang);
    assert_eq!(code.meta, reference.meta);
    assert_eq!(code.value, reference.value);
    assert_eq!(code.value, body.strip_suffix("\r\n").unwrap());
    for invalid in [
        source.clone() + "\r\nAfter.",
        source.replacen("    ```  ", " ```", 1),
        source.replacen("x = ", "x\r = ", 1),
        source.replacen("x = ", "x\0 = ", 1),
        source.replacen("  \r\n", "  \n", 1),
    ] {
        assert!(compact_crlf_standalone_fence(&invalid).is_none());
    }
}

#[cold]
#[inline(never)]
fn windows_code_blocks(source: &str) -> Option<Vec<Block>> {
    let Node::Root(doc) = compact_crlf_standalone_fence(source)? else { return None };
    let mut blocks = Vec::with_capacity(1);
    for child in doc.children {
        collect(&mut blocks, child, 0, "", 0);
    }
    Some(blocks)
}

// An entire list of simple, unindented lines needs no whole-document AST.
// Keep the same markers and paragraph depth as the GFM projection.
// Mixed separators, wrapping, markers and richer text use the full parser.
fn plain_list(source: &str) -> Option<Vec<Block>> {
    literal_list_rows(source, None).or_else(|| {
        if matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..]) {
            literal_loose_list(source, None)
        } else {
            None
        }
    })
}

#[inline(always)]
fn literal_list_rows(source: &str, intro: Option<&str>) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len())
        || !matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
    {
        return None;
    }
    let marker = &source[..2];
    let source = source.strip_suffix('\n').unwrap_or(source);
    let mut lines = source.split('\n');
    let eligible = |line| literal_bullet_item(line, marker).is_some_and(|(text, _)| plain_source(text));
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
    let mut out = Vec::with_capacity(count + usize::from(intro.is_some()));
    if let Some(intro) = intro {
        out.push(literal_paragraph(intro));
    }
    for line in source.split('\n') {
        let (text, prefix) = literal_bullet_item(line, marker).expect("checked list item");
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix: prefix.into(),
            heading: 0,
            quote: 0,
            depth: 1,
        });
    }
    Some(out)
}

#[inline(always)]
fn literal_bullet_item<'a>(line: &'a str, marker: &str) -> Option<(&'a str, &'static str)> {
    let text = line.strip_prefix(marker)?;
    Some(match text.as_bytes() {
        [b'[', b' ', b']', b' ', ..] => (&text[4..], UNCHECKED),
        [b'[', b'x' | b'X', b']', b' ', ..] => (&text[4..], CHECKED),
        _ => (text, BULLET),
    })
}

#[cold]
#[inline(never)]
fn literal_loose_list(source: &str, intro: Option<&str>) -> Option<Vec<Block>> {
    if !(8 * 1024..=96 * 1024).contains(&source.len())
        || !matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
    {
        return None;
    }
    let source = source.strip_suffix('\n').unwrap_or(source);
    let first = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(1024)])?;
    if source.as_bytes().get(first + 1) != Some(&b'\n') {
        return None;
    }
    let marker = &source[..2];
    let (head, last) = source.rsplit_once("\n\n")?;
    let eligible = |line| literal_bullet_item(line, marker).is_some_and(|(text, _)| plain_source(text));
    if !eligible(last) {
        return None;
    }
    let mut count = 1;
    for line in head.split("\n\n") {
        if !eligible(line) {
            return None;
        }
        count += 1;
    }
    let mut out = Vec::with_capacity(count + usize::from(intro.is_some()));
    if let Some(intro) = intro {
        out.push(literal_paragraph(intro));
    }
    for line in source.split("\n\n") {
        let (text, prefix) = literal_bullet_item(line, marker).expect("checked loose list item");
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix: prefix.into(),
            heading: 0,
            quote: 0,
            depth: 1,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn loose_literal_bullets_keep_paragraph_depth_and_task_prefixes() {
    for marker in ['-', '+', '*'] {
        let items = (0..400).map(|i| format!("{marker} {} Result checked and stored for the next этап.", if i % 2 == 0 {"[x]"} else {"[ ]"})).collect::<Vec<_>>().join("\n\n");
        for source in [items.clone(), format!("{items}\n"), format!("Review the tasks:\n\n{items}")] {
            let got = parse_blocks(&source);
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
            let mut expected = Vec::new();
            for child in doc.children { collect(&mut expected, child, 0, "", 0); }
            assert_eq!(format!("{got:?}"), format!("{expected:?}"));
        }
        assert!(plain_list(&items).is_some());
        assert!(plain_list(&items.replacen("\n\n", "\n", 1)).is_none());
        assert!(plain_list(&items.replacen("\n\n", "\n\n\n", 1)).is_none());
        assert!(plain_list(&format!("{items}\n  Nested.")).is_none());
    }
}

#[inline(never)]
fn introduced_plain_list(source: &str) -> Option<Vec<Block>> {
    let (intro, tail) = literal_list_intro(source)?;
    if tail.as_bytes()[0].is_ascii_digit() {
        return introduced_ordered_tail(intro, tail);
    }
    literal_list_rows(tail, Some(intro))
        .or_else(|| literal_loose_list(tail, Some(intro)))
        .or_else(|| literal_nested_list_rows(tail, Some(intro)))
}

#[cold]
#[inline(never)]
fn introduced_ordered_tail(intro: &str, tail: &str) -> Option<Vec<Block>> {
    if tail.len() < 16 * 1024 {
        return None;
    }
    literal_ordered_list_rows(tail, Some(intro))
}

// A short literal introduction is a separate paragraph. A blank line
// then starts the same unindented literal list we already project.
#[inline(never)]
fn literal_list_intro(source: &str) -> Option<(&str, &str)> {
    if PLAIN_BYTES[usize::from(*source.as_bytes().first()?)] == MARKUP {
        return None;
    }
    let first_lf = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(160)])?;
    if source.as_bytes().get(first_lf + 1) != Some(&b'\n') {
        return None;
    }
    let tail = &source[first_lf + 2..];
    if !matches!(tail.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
        && !tail.as_bytes().first().is_some_and(u8::is_ascii_digit)
    {
        return None;
    }
    let intro = &source[..first_lf];
    // A terminal colon before an empty line is ordinary text; don't
    // admit other colon syntax or any rich inline content in the lead.
    if !plain_source(intro) && !intro.strip_suffix(':').is_some_and(plain_source) {
        return None;
    }
    Some((intro, tail))
}

// The list's existing grammar remains authoritative. Parse only one
// short, separate formatted introductory paragraph before reusing it.
#[cold]
#[inline(never)]
fn introduced_rich_list(source: &str) -> Option<Vec<Block>> {
    let first_lf = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(160)])?;
    if source.as_bytes().get(first_lf + 1) != Some(&b'\n') {
        return None;
    }
    let intro = &source[..first_lf];
    let tail = &source[first_lf + 2..];
    if !matches!(tail.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
        && !tail.as_bytes().first().is_some_and(u8::is_ascii_digit)
    {
        return None;
    }
    if !(intro.starts_with("**") || intro.chars().next().is_some_and(char::is_alphabetic))
        || !intro.contains(['*', '_', '`'])
        || intro.trim_end() != intro
        || intro.bytes().any(|b| b.is_ascii_control() || matches!(b, b'[' | b']' | b'<' | b'>' | b'\\'))
        || plain_source(intro) || intro.strip_suffix(':').is_some_and(plain_source)
    {
        return None;
    }
    let Node::Root(mut doc) = to_mdast(intro, &ParseOptions::gfm()).ok()? else { return None; };
    if doc.children.len() != 1 {
        return None;
    }
    let Node::Paragraph(paragraph) = doc.children.pop()? else { return None; };
    let text = paragraph_text(paragraph.children);
    if text.value.is_empty() {
        return None;
    }
    let lead = Block::Paragraph { text, prefix: String::new(), heading: 0, quote: 0, depth: 0 };
    // Reuse the list's pre-sized leading slot. The temporary literal
    // is bounded by the short introduction; no list items move.
    let mut blocks = if tail.as_bytes()[0].is_ascii_digit() {
        introduced_ordered_tail(intro, tail)?
    } else {
        literal_list_rows(tail, Some(intro))
            .or_else(|| literal_loose_list(tail, Some(intro)))
            .or_else(|| literal_nested_list_rows(tail, Some(intro)))?
    };
    blocks[0] = lead;
    Some(blocks)
}

// A single short final paragraph, separated by a physical blank line,
// cannot change the grammar of the independently proved literal list.
#[cold]
#[inline(never)]
fn literal_list_with_conclusion(source: &str) -> Option<Vec<Block>> {
    const MAX_CONCLUSION: usize = 1024;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let tail = source.ceil_char_boundary(source.len().saturating_sub(MAX_CONCLUSION + 2));
    let split = tail + source[tail..].rfind("\n\n")?;
    let (list, conclusion) = (&source[..split], &source[split + 2..]);
    if conclusion.len() > MAX_CONCLUSION || !batchable_paragraph(conclusion) {
        return None;
    }
    let Node::Root(doc) = to_mdast(conclusion, &ParseOptions::gfm()).ok()? else { return None; };
    if !matches!(doc.children.as_slice(), [Node::Paragraph(_)]) {
        return None;
    }
    let mut blocks = if list.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        literal_ordered_list(list)?
    } else {
        plain_list(list).or_else(|| literal_nested_list(list))?
    };
    blocks.reserve_exact(1);
    collect_children(&mut blocks, doc.children, 0, "", 0);
    Some(blocks)
}

#[cfg(test)]
#[test]
fn a_literal_intro_does_not_change_verified_checklist_depth_or_text() {
    let list = "- [x] First item.\n- [ ] Second item.\n".repeat(500);
    let source = format!("Review the checklist:\n\n{list}");
    let blocks = introduced_plain_list(&source).unwrap();
    assert_eq!(blocks.len(), 1001);
    let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
    let mut reference = Vec::new();
    for c in doc.children { collect(&mut reference, c, 0, "", 0); }
    assert_eq!(format!("{blocks:?}"), format!("{reference:?}"));
    for invalid in [
        format!("A [rich](/link) intro.\n\n{list}"),
        format!("A plain intro.\n{list}"),
        format!("A plain intro.\n\n{list}- literal then **rich**."),
    ] {
        assert!(introduced_plain_list(&invalid).is_none());
    }
}


#[cfg(test)]
#[test]
fn ordered_literal_items_after_intro_keep_gfm_numbering_and_tasks() {
    for marker in ['.', ')'] {
        let items = format!("17{marker} Begin.\n2{marker} [x] Проверено.\n42{marker} Continue with the result.\n3{marker} [ ] Pending.\n").repeat(450);
        let source = format!("Steps to reproduce:\n\n{items}");
        let got = introduced_plain_list(&source).unwrap();
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
        let mut expected = Vec::new();
        for child in doc.children { collect(&mut expected, child, 0, "", 0); }
        assert_eq!(format!("{got:?}"), format!("{expected:?}"));
        assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
        for bad in [
            format!("Rich **intro**.\n\n{items}"),
            format!("Steps:\n{items}"),
            format!("Steps:\n\n{items}1000000000{marker} Invalid."),
            format!("Steps:\n\n{items}1{marker} **Rich**."),
            format!("Steps:\n\n{items}  1{marker} Indented."),
            format!("Steps:\n\n{items}1{} Mixed.", if marker == '.' { ')' } else { '.' }),
        ] {
            assert!(introduced_plain_list(&bad).is_none(), "{marker}");
        }
    }
}

// Literal ordered items don't need the Markdown batches used for rich
// list items. Check the entire shape before allocating the projected rows.
#[inline(never)]
fn literal_ordered_list(source: &str) -> Option<Vec<Block>> {
    literal_ordered_list_rows(source, None)
}

#[inline(never)]
fn literal_ordered_list_rows(source: &str, intro: Option<&str>) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    let mut lines = source.split('\n');
    let last = lines.next_back()?;
    literal_ordered_items(source, lines, source.split('\n'), last, intro)
        .or_else(|| literal_loose_ordered_rows(source, intro))
}

#[cold]
#[inline(never)]
fn literal_loose_ordered_rows(source: &str, intro: Option<&str>) -> Option<Vec<Block>> {
    if source.len() < 16 * 1024 {
        return None;
    }
    let first = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(1024)])?;
    if source.as_bytes().get(first + 1) != Some(&b'\n') {
        return None;
    }
    let (head, last) = source.rsplit_once("\n\n")?;
    literal_ordered_items(source, head.split("\n\n"), source.split("\n\n"), last, intro)
}

#[inline(always)]
fn literal_ordered_items<'a>(
    source: &'a str,
    lines: impl Iterator<Item = &'a str>,
    all: impl Iterator<Item = &'a str>,
    last: &'a str,
    intro: Option<&str>,
) -> Option<Vec<Block>> {
    fn item(line: &str) -> Option<(&str, u8, &str, Option<&'static str>)> {
        let bytes = line.as_bytes();
        let digits = bytes.iter().take(10).take_while(|b| b.is_ascii_digit()).count();
        if !(1..=9).contains(&digits) {
            return None;
        }
        let [mark @ (b'.' | b')'), b' ', ..] = bytes.get(digits..)? else { return None };
        let text = &line[digits + 2..];
        let (text, task) = match text.as_bytes() {
            [b'[', b'x' | b'X', b']', b' ', ..] => (&text[4..], Some(CHECKED)),
            [b'[', b' ', b']', b' ', ..] => (&text[4..], Some(UNCHECKED)),
            _ => (text, None),
        };
        Some((&line[..digits], *mark, text, task))
    }

    let (ordinal, marker, _, _) = item(source)?;
    let first = ordinal.parse::<usize>().ok()?;
    let eligible = |line| {
        item(line).is_some_and(|(_, mark, text, _)| {
            mark == marker && text.chars().next().is_some_and(char::is_alphabetic) && plain_source(text)
        })
    };
    if !eligible(last) {
        return None;
    }
    let mut count = 1;
    for line in lines {
        if !eligible(line) {
            return None;
        }
        count += 1;
    }
    let mut out = Vec::with_capacity(count + usize::from(intro.is_some()));
    if let Some(intro) = intro {
        out.push(literal_paragraph(intro));
    }
    for (offset, line) in all.enumerate() {
        let (_, _, text, task) = item(line).expect("checked ordered item");
        let prefix = if let Some(task) = task {
            task.into()
        } else {
            // The first marker has at most nine digits. Later typed
            // ordinals don't affect rendering, including around tasks.
            use std::fmt::Write as _;
            let number = first + offset;
            // Keep the previously exact retained capacity, without
            // allocating and copying another formatted String.
            let mut prefix = String::with_capacity(number.checked_ilog10().unwrap_or(0) as usize + 2);
            write!(&mut prefix, "{number}.").expect("writing into a string");
            prefix
        };
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix,
            heading: 0,
            quote: 0,
            depth: 1,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn loose_ordered_lists_keep_start_delimiters_and_task_prefixes() {
    for marker in ['.', ')'] {
        let items = (0..500).map(|i| format!("{}{marker} {} Review the current результат.", if i == 0 {17} else {i % 11}, match i%3 {0=>"[x]",1=>"[ ]",_=>""})).map(|line|line.replace("  Review"," Review")).collect::<Vec<_>>().join("\n\n");
        for source in [items.clone(), format!("{items}\n"), format!("Steps to reproduce:\n\n{items}")] {
            let got = parse_blocks(&source);
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
            let mut expected = Vec::new();
            for child in doc.children { collect(&mut expected, child, 0, "", 0); }
            assert_eq!(format!("{got:?}"), format!("{expected:?}"));
        }
        assert!(literal_ordered_list(&items).is_some());
        for bad in [
            items.replacen("\n\n", "\n", 1),
            items.replacen("\n\n", "\n\n\n", 1),
            items.replacen("\n\n", "\r\n\r\n", 1),
            format!("{items}\n\n1{marker} **Rich**."),
            format!("{items}\n\n  1{marker} Indented."),
        ] { assert!(literal_ordered_list(&bad).is_none()); }
    }
}

#[cfg(test)]
#[test]
fn literal_ordered_lists_preserve_first_ordinal_and_task_positions() {
    for source in [
        "0017) First item.\n2) [x] Checked.\n70) Almost done.\n8) [ ] Pending.\n1) Finish.",
        "999999999. Первое задание.\n1. [X] Готово.\n3. Проверка.\n",
        "0. First item.\n900. Second item.\n7. Third item.",
    ] {
        let result = literal_ordered_list(source).unwrap();
        assert!(result.iter().all(|block| matches!(block, Block::Paragraph { prefix, .. } if prefix.capacity() == prefix.len())));
        let Node::Root(doc) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
        let mut reference = Vec::new();
        for c in doc.children { collect(&mut reference, c, 0, "", 0); }
        assert_eq!(format!("{result:?}"), format!("{reference:?}"));
    }
    for source in [
        "1000000000. Invalid.", "1. Plain.\n2) Mixed.", "1. Plain.\n2. Bold **text**.",
        "1. Plain.\n2. [x] A link [elsewhere].", "1. Plain.\n2.  Unverified indent.",
        "1. Plain.\n2. [ ] A nested item:\n   - nested.", "1. Plain.\r\n2. Other.",
    ] {
        assert!(literal_ordered_list(source).is_none(), "{source:?}");
    }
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
        collect(&mut out, Node::List(list), 0, "", 0);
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
    let source = source.strip_suffix('\n').unwrap_or(source);
    literal_heading_parts(source, source.split("\n\n"))
}

#[cold]
#[inline(never)]
fn literal_heading_immediate(source: &str) -> Option<Vec<Block>> {
    let source = source.strip_suffix('\n').unwrap_or(source);
    let lf = memchr::memchr(b'\n', &source.as_bytes()[..source.len().min(161)])?;
    if source.as_bytes().get(lf + 1) == Some(&b'\n') {
        return None;
    }
    small_atx_heading(&source[..lf])?;
    literal_heading_parts(
        source, std::iter::once(&source[..lf]).chain(source[lf + 1..].split("\n\n")),
    )
}

#[inline(always)]
fn literal_heading_parts<'a>(
    source: &'a str,
    parts: impl Iterator<Item = &'a str> + Clone,
) -> Option<Vec<Block>> {
    const MAX_HEADINGS: usize = 16;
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
                    prefix: String::new(), heading, quote: 0, depth: 0,
                });
            } else {
                collect(&mut out, parsed.next()?, 0, "", 0);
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


#[cfg(test)]
#[test]
fn initial_atx_heading_can_precede_literal_body_without_blank_line() {
    let body = "The measured result remains available for review.\nПроверить текущую запись.".repeat(340);
    // Retain genuinely separated unindented lines.
    let body = body.replace("запись.The", "запись.\nThe");
    for heading in ["# Results", "## **Verified results**", "###### Итог ###"] {
        for suffix in ["", "\n", "\n\n### More notes\n\nAll results preserved."] {
            let source = format!("{heading}\n{body}{suffix}");
            let direct = literal_heading_immediate(&source).unwrap();
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
            let mut expected = Vec::new();
            for child in doc.children { collect(&mut expected, child, 0, "", 0); }
            assert_eq!(format!("{direct:?}"), format!("{expected:?}"));
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
        }
    }
    for invalid in [
        format!("## Results\n**Rich** paragraph.\n{body}"),
        format!("## Results\n{body}\n\n> Nested note."),
        format!("## Results\n{body}  \nHard break."),
        format!("## Results\n{body}\n\n[ref]: /path"),
        format!("####### Invalid heading\n{body}"),
    ] { assert!(literal_heading_immediate(&invalid).is_none()); }
}
// With an explicit marker followed by exactly one space, a child bullet
// starts two spaces deeper. Do not infer continuations, lazy paragraphs,
// uneven indentation, alternate markers or rich inline syntax.
#[inline(never)]
fn literal_nested_list(source: &str) -> Option<Vec<Block>> {
    literal_nested_list_rows(source, None)
}

#[inline(never)]
fn literal_nested_list_rows(source: &str, intro: Option<&str>) -> Option<Vec<Block>> {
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

    let mut out = Vec::with_capacity(count + 1 + usize::from(intro.is_some()));
    if let Some(intro) = intro {
        out.push(literal_paragraph(intro));
    }
    for line in body.split('\n') {
        let (depth, text, prefix) = row(line, marker).expect("checked nested list item");
        out.push(Block::Paragraph {
            text: Text { value: text.to_owned(), ..Text::default() },
            prefix: prefix.into(),
            heading: 0,
            quote: 0,
            depth: depth + 1,
        });
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn nested_literal_lists_after_intro_preserve_exact_depth_and_tasks() {
    for marker in ['-', '+', '*'] {
        let list = format!("{marker} Root item for the implementation plan.\n  {marker} [x] Первый checked task.\n    {marker} Leaf result reviewed.\n  {marker} [ ] Pending check.\n").repeat(380);
        for intro in ["Review the implementation plan:", "План проверки:", "An ordinary summary."] {
            let source = format!("{intro}\n\n{list}");
            let actual = introduced_plain_list(&source).unwrap();
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
            let mut expected = Vec::new();
            for child in doc.children { collect(&mut expected, child, 0, "", 0); }
            assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
        }
        for invalid in [
            format!("Rich **intro**.\n\n{list}"),
            format!("Review:\n{list}"),
            format!("Review:\n\n{list}    {marker} **Rich**."),
            format!("Review:\n\n{list}      {marker} Jump."),
            format!("Review:\n\n{list}    - Different."),
        ] { if marker != '-' || !invalid.ends_with("Different.") {assert!(introduced_plain_list(&invalid).is_none());} }
    }
}

// A closed, bounded strong tail cannot make the literal paragraphs before
// its whitespace separator participate in inline or block syntax.
#[inline(never)]
fn bold_tail_plain(source: &str) -> Option<Vec<Block>> {
    const TAIL_BYTES: usize = 96;
    let source = source.strip_suffix('\n').unwrap_or(source);
    let rest = source.strip_suffix("**")?;
    let base = rest.ceil_char_boundary(rest.len().saturating_sub(TAIL_BYTES + 2));
    let open = base + rest[base..].rfind("**")?;
    let label = &rest[open + 2..];
    if label.is_empty() || label.bytes().any(|byte| {
        byte.is_ascii_control() || matches!(byte, b'*' | b'\\' | b'[' | b']' | b'<' | b'>')
    }) {
        return None;
    }
    let head = &rest[..open];
    let (body, separator) = if let Some(body) = head.strip_suffix("\n\n") {
        (body, None)
    } else if let Some(body) = head.strip_suffix('\n') {
        (body, Some('\n'))
    } else if let Some(body) = head.strip_suffix(' ') {
        (body, Some(' '))
    } else {
        return None;
    };
    let paragraphs = body.split("\n\n");
    let mut count = 0;
    for paragraph in paragraphs.clone() {
        if !paragraph.split('\n').all(plain_source) {
            return None;
        }
        count += 1;
    }
    let Node::Root(mut doc) = to_mdast(&source[open..], &ParseOptions::gfm()).ok()? else {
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
    let mut out = Vec::with_capacity(count + usize::from(separator.is_none()));
    if let Some(separator) = separator {
        let (head, last) = body.rsplit_once("\n\n").map_or((None, body), |(head, last)| (Some(head), last));
        if let Some(head) = head {
            out.extend(head.split("\n\n").map(literal_paragraph));
        }
        let offset = last.len() + 1;
        let mut value = String::with_capacity(offset + text.value.len());
        value.push_str(last);
        value.push(separator);
        value.push_str(&text.value);
        text.value = value;
        for (span, _) in &mut text.spans {
            span.start += offset;
            span.end += offset;
        }
    } else {
        out.extend(paragraphs.map(literal_paragraph));
    }
    out.push(Block::Paragraph {
        text, prefix: String::new(), heading: 0, quote: 0, depth: 0,
    });
    Some(out)
}

#[cfg(test)]
#[test]
fn bounded_bold_tail_matches_full_gfm_across_literal_boundaries() {
    let line = "Literal output. Проверка результата. 🧠";
    for body in [
        format!("{}done.", "Ordinary result. ".repeat(513)),
        std::iter::repeat_n(line, 256).collect::<Vec<_>>().join("\n"),
        std::iter::repeat_n(line, 256).collect::<Vec<_>>().join("\n\n"),
    ] {
        for separator in [" ", "\n", "\n\n"] {
            for label in ["Result", "Результат 🦀", "a `code` result", "a &amp; result", "a _styled_ result"] {
                for end in ["", "\n"] {
                    let source = format!("{body}{separator}**{label}**{end}");
                    let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { unreachable!() };
                    let mut expected = Vec::new();
                    collect_children(&mut expected, doc.children, 0, "", 0);
                    let direct = bold_tail_plain(&source).unwrap();
                    assert_eq!(format!("{direct:?}"), format!("{expected:?}"), "{separator:?} {label} {end:?}");
                }
            }
        }
    }
    for source in [
        "Text **rich** before **tail**",
        "Text with [reference][id] before **tail**",
        "Text ** tail**",
        "Text  **tail**",
        "Text\r\n**tail**",
        "Text\n\n\n**tail**",
        "Text **multiple** **tails**",
        "Text***tail**",
        "Text**tail**",
    ] {
        assert!(bold_tail_plain(source).is_none(), "{source:?}");
    }
}

fn parse_blocks(source: &str) -> Vec<Block> {
    if (8 * 1024..=256 * 1024).contains(&source.len())
        && (source.ends_with("**") || source.ends_with("**\n"))
        && PLAIN_BYTES[usize::from(source.as_bytes()[0])] != MARKUP
        && let Some(paragraphs) = bold_tail_plain(source)
    {
        return paragraphs;
    }

    if source.starts_with("> ")
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(paragraphs) = literal_quoted_paragraphs(source)
    {
        return paragraphs;
    }
    if source.starts_with('#')
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(sections) = literal_heading_sections(source)
            .or_else(|| literal_heading_immediate(source))
    {
        return sections;
    }
    if matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(items) = literal_nested_list(source)
    {
        return items;
    }
    if matches!(source.as_bytes(), [b'<', b'h', ..])
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(paragraphs) = explicit_link_paragraphs(source)
    {
        return paragraphs;
    }
    if matches!(source.as_bytes().first(), Some(b'`' | b'~'))
        && (16 * 1024..=256 * 1024).contains(&source.len())
        && let Some(blocks) = windows_code_blocks(source)
    {
        return blocks;
    }
    parse_regular_blocks(source)
}

// Keep the established projections and the full parser on the same path
// for all other documents.
#[inline(never)]
fn parse_regular_blocks(source: &str) -> Vec<Block> {
    if source.starts_with('[')
        && (8 * 1024..=96 * 1024).contains(&source.len())
        && let Some(paragraphs) = literal_http_link_paragraphs(source)
    {
        return paragraphs;
    }
    if let Some(paragraphs) = plain_paragraphs(source) {
        return paragraphs;
    }
    if let Some(items) = plain_list(source) {
        return items;
    }
    if (16 * 1024..=96 * 1024).contains(&source.len())
        && source.as_bytes()[0].is_ascii_digit()
        && let Some(items) = literal_ordered_list(source)
    {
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
        && let Some(paragraphs) = bold_paragraphs(source)
    {
        return paragraphs;
    }
    if (8 * 1024 + 4..=96 * 1024).contains(&source.len())
        && let Some(items) = introduced_plain_list(source)
    {
        return items;
    }
    if let Some(paragraphs) = batched_rich_paragraphs(source) {
        return paragraphs;
    }
    if let Some(paragraphs) = crlf_literal_paragraphs(source) {
        return paragraphs;
    }
    let mut out = vec![];
    if let Some(table) = batched_table(source) {
        out.push(table);
        return out;
    }
    if source.starts_with('|')
        && (32 * 1024..=256 * 1024 + 1027).contains(&source.len())
        && let Some(blocks) = table_with_conclusion(source)
    {
        return blocks;
    }
    if source.len() >= 32 * 1024
        && PLAIN_BYTES[usize::from(source.as_bytes()[0])] != MARKUP
        && let Some(blocks) = introduced_table(source)
    {
        return blocks;
    }
    if let Some(blocks) = introduced_quote(source) {
        return blocks;
    }
    if (8 * 1024..=96 * 1024).contains(&source.len())
        && (source.starts_with('[') || matches!(source.as_bytes(), [b'<', b'h', ..]))
        && let Some(paragraphs) = mixed_literal_http_paragraphs(source)
    {
        return paragraphs;
    }
    if (8 * 1024 + 4..=96 * 1024).contains(&source.len())
        && let Some(items) = introduced_rich_list(source)
    {
        return items;
    }
    if (8 * 1024..=96 * 1024 + 1027).contains(&source.len())
        && (matches!(source.as_bytes(), [b'-' | b'+' | b'*', b' ', ..])
            || source.as_bytes()[0].is_ascii_digit())
        && let Some(items) = literal_list_with_conclusion(source)
    {
        return items;
    }
    let doc = compact_large_fence(source).or_else(|| to_mdast(source, &ParseOptions::gfm()).ok());
    if let Some(Node::Root(doc)) = doc {
        collect_children(&mut out, doc.children, 0, "", 0);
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
        collect_children(&mut full, doc.children, 0, "", 0);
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
        collect_children(&mut expected, doc.children, 0, "", 0);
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
        collect_children(&mut expected, doc.children, 0, "", 0);
        assert_eq!(format!("{sections:?}"), format!("{expected:?}"));
    }

    #[test]
    fn explicit_literal_quote_preserves_its_soft_lines_and_paragraphs() {
        for (empty, end) in [(">", ""), ("> ", "\n")] {
            let doc = format!("> Первый абзац. 🧪\n> Сохраняем перенос.\n{empty}\n> Second paragraph.{end}");
            let Node::Root(root) = to_mdast(&doc, &ParseOptions::gfm()).unwrap()
                else { panic!("expected a Markdown document") };
            let mut full = Vec::new();
            collect_children(&mut full, root.children, 0, "", 0);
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
                collect_children(&mut full, root.children, 0, "", 0);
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
    fn wide_single_fence_keeps_code_and_small_surrounding_markup() {
        let body = "    sample('текст 🧪')  \n".repeat(4500);
        let source = format!("**Пример**\n\n~~~~text info\n{body}~~~~\n\nПосле.");
        assert!(source.len() > 96 * 1024);
        assert!(compact_large_fence(&source).is_some());
        let blocks = parse_blocks(&source);
        assert!(matches!(&blocks[1], Block::Code(language, value, _)
            if language == "text" && value == body.strip_suffix('\n').unwrap()));
        assert_eq!(blocks.len(), 3);
        let long_tail = format!("{source}\n{}", "an ordinary trailing line.\n".repeat(200));
        assert!(compact_large_fence(&long_tail).is_none());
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
        collect_children(&mut left, expected.children, 0, "", 0);
        collect_children(&mut right, actual.children, 0, "", 0);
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
        collect_children(&mut expected, doc.children, 0, "", 0);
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
                collect_children(&mut expected, doc.children, 0, "", 0);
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
        collect_children(&mut expected, doc.children, 0, "", 0);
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
            collect_children(&mut expected, doc.children, 0, "", 0);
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
        collect_children(&mut expected, doc.children, 0, "", 0);
        let block = batched_table(&source).expect("validated table");
        assert_eq!(format!("{:?}", [block]), format!("{expected:?}"));
    }

    #[test]
    fn long_plain_list_keeps_gfm_bullets_and_task_markers() {
        let body = "+ Проверить журнал работы программы.\n+ [X] Save the intermediate result.\n+ [ ] 整理测试结果。 🌱\n".repeat(128);
        let Node::Root(doc) = to_mdast(&body, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", 0);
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
        collect_children(&mut full, root.children, 0, "", 0);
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
        collect_children(&mut full, root.children, 0, "", 0);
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
    fn wide_markup_before_a_literal_end_keeps_exact_parsing_and_cache_behavior() {
        let prefix = "The left lane is open and the right gate is still closed. ".repeat(420);
        for tail in ["`code` follows.", "**bold** yes.", " тень да.", " www.example.org yes.", " plain suffix."] {
            let source = format!("{prefix}{tail}");
            let mut cache = Cache::default();
            if plain_source(&source) {
                assert!(matches!(cache.answer(&source, false), AnswerProjection::Plain(s) if s == source));
                assert!(cache.finished.is_empty());
                continue;
            }
            let expected = format!("{:?}", parse_blocks(&source));
            let first = retained(cache.blocks(&source, false));
            assert_eq!(format!("{first:?}"), expected);
            assert_eq!(format!("{:?}", cache.blocks(&source, true)), expected);
            assert!(Arc::ptr_eq(&first, &retained(cache.blocks(&source, false))));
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
        collect(&mut out, node, 0, "", 0);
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
        collect(&mut result, Node::Table(table), 0, "", 0);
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
        collect(&mut out, table, 0, "", 0);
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
        collect(&mut out, table, 0, "", 0);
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
            collect(&mut projected, node, 0, "", 0);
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
            collect(&mut layout, node, 0, "", 0);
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
#[test]
fn retained_wide_rich_source_reuses_exact_projection_without_changing_lru() {
    let mut cache = Cache::<Arc<str>>::default();
    let prose = "x".repeat(24 * 1024);
    let first = format!("{prose} **bold** {prose}");
    let second = format!("{prose} __else__ {prose}");
    let AnswerProjection::Blocks(Projection::Retained(a)) = cache.answer(&first, false) else { panic!() };
    let AnswerProjection::Blocks(Projection::Retained(b)) = cache.answer(&second, false) else { panic!() };
    assert_eq!(cache.finished.back().unwrap().source.as_ref(), second);
    let AnswerProjection::Blocks(Projection::Retained(redraw)) = cache.answer(&first.clone(), false) else { panic!() };
    assert!(Arc::ptr_eq(&a, &redraw));
    assert_eq!(cache.finished.back().unwrap().source.as_ref(), first);
    let same_len_plain = "x".repeat(first.len());
    assert!(matches!(cache.answer(&same_len_plain, false), AnswerProjection::Plain(_)));
    assert_eq!(cache.finished.back().unwrap().source.as_ref(), first);
    assert!(matches!(cache.answer(&first, true), AnswerProjection::Blocks(Projection::Transient(_))));
    assert_eq!(cache.finished.back().unwrap().source.as_ref(), first);
    assert_eq!(cache.finished.front().unwrap().source.as_ref(), second);
    assert!(!Arc::ptr_eq(&a, &b));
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

#[cfg(test)]
#[test]
fn completed_wide_root_fences_preserve_the_full_gfm_projection() {
    fn full(source: &str) -> Vec<Block> {
        let Node::Root(root) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut out = Vec::new();
        collect_children(&mut out, root.children, 0, "", 0);
        out
    }
    let first = "  let field = process(root, payload); // Заметка 🧪\n    ``` not a closure\n".repeat(3100);
    let second = "  const file = scan(options, value);\n \\ visible literal line\n".repeat(2900);
    let mid = format!("````rs title\n{}    ```\n  ````\n\n## Other file\n\n~~~ts\n{}~~~ \t", &first[..first.floor_char_boundary(first.len() / 4)], second);
    assert!((96 * 1024 + 1..=256 * 1024).contains(&mid.len()));
    assert!(compact_large_fence(&mid).is_some());
    assert_eq!(format!("{:?}", parse_blocks(&mid)), format!("{:?}", full(&mid)));

    let source = format!("````rust title\n{first}```\n  ````\n\n# Other file\n\n~~~~js\n{second}  ~~~~ \t\n");
    assert!((256 * 1024 + 1..=1024 * 1024).contains(&source.len()));
    assert!(compact_large_fence(&source).is_some());
    assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{:?}", full(&source)));

    let single = format!("~~~txt\n{first}{second}  ~~~~\n");
    assert!(compact_large_fence(&single).is_some());
    assert_eq!(format!("{:?}", parse_blocks(&single)), format!("{:?}", full(&single)));

    let open = format!("````rust\n{first}{second}");
    assert!(compact_large_fence(&open).is_some());
    assert_eq!(format!("{:?}", parse_blocks(&open)), format!("{:?}", full(&open)));

    for rejected in [
        format!("<script>\n{source}</script>"),
        source.replacen("let field", "let\rfield", 1),
        format!("{source}\n"),
        format!("```x`\n{first}{second}```\n"),
    ] {
        assert!(compact_large_fence(&rejected).is_none());
        assert_eq!(format!("{:?}", parse_blocks(&rejected)), format!("{:?}", full(&rejected)));
    }
}

#[cfg(test)]
#[test]
fn introduced_large_table_matches_full_gfm_and_preserves_fallback() {
    let row = "| Measured node | 32.5 | Проверено |\n";
    let table = format!("| Module | Value | Status |\n| :--- | ---: | :---: |\n{}", row.repeat(2200));
    for intro in ["Here are the measured results:", "Результаты **проверки**:", "Review the `report` below."] {
        let source = format!("{intro}\n\n{table}");
        assert!(introduced_table(&source).is_some());
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut full = Vec::new();
        collect_children(&mut full, root.children, 0, "", 0);
        assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{full:?}"));
    }
    for rejected in [
        format!("Here [report]\n\n{table}"),
        format!("Here are the results\n{table}"),
        format!("{}\n\n{table}", "A".repeat(1025)),
        format!("Here are the results:\n\n{table}\nTrailing prose.\nAnother line."),
        format!("Here are the results:\n\n{table}\r"),
        format!("Here are the results:\n\n{table}| ragged | row |\n"),
    ] {
        assert!(introduced_table(&rejected).is_none());
    }
}

#[cfg(test)]
#[test]
fn open_wide_root_fences_match_full_gfm_and_keep_ambiguous_fallback() {
    let body = "  let field = payload; // Заметка 🧪\n    ``` not a close\n".repeat(7000);
    for marker in ["```", "````", "~~~", "~~~~~~"] {
        for ending in ["", "\n", "\n  `", "\n    ~~~"] {
            let source = format!("{marker}rust title\n{body}{ending}");
            assert!((256 * 1024 + 1..=1024 * 1024).contains(&source.len()));
            let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
            let mut full = Vec::new();
            collect_children(&mut full, root.children, 0, "", 0);
            assert!(compact_large_fence(&source).is_some(), "{marker} {ending:?}");
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{full:?}"));
        }
    }
    for rejected in [
        format!("```rs\n{body}\r"),
        format!("```rs\n{body}\0"),
        format!("```rs\n```\n{body}"),
        format!("<div>\n```rs\n{body}"),
    ] {
        assert!(compact_large_fence(&rejected).is_none());
    }
}

#[cfg(test)]
#[test]
fn very_wide_soft_wrapped_prose_matches_exact_gfm_blocks() {
    fn full(source: &str) -> Vec<Block> {
        let Node::Root(root) = to_mdast(source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut out = Vec::new();
        collect_children(&mut out, root.children, 0, "", 0);
        out
    }
    let paragraph = "The visible report retains the original sentence.\nПроверенный результат остался в истории. 🧪\n確認した行をそのまま表示します。";
    let body = format!("{paragraph}\n\n").repeat(1320);
    let doc = body.strip_suffix("\n\n").unwrap();
    assert!((96 * 1024 + 1..=384 * 1024).contains(&doc.len()));
    let last_lf = format!("{doc}\n");
    let single = format!("{paragraph}\n").repeat(1440);
    for valid in [doc, last_lf.as_str(), single.as_str()] {
        let fast = wide_wrapped_prose(valid).expect("proved literal soft wraps");
        let reference = format!("{:?}", full(valid));
        assert_eq!(format!("{fast:?}"), reference);
        let mut cache = Cache::<String>::default();
        let AnswerProjection::Blocks(Projection::Transient(layout)) = cache.answer(valid, true) else {
            panic!("expected transient paragraphs");
        };
        assert_eq!(format!("{layout:?}"), reference);
    }

    let unwrapped = "Regular old paragraphs stay on the existing path.\n\n".repeat(2500);
    for rejected in [
        unwrapped,
        format!("{doc}\n\n"),
        format!("{doc}\n\nSee **new markup**."),
        format!("{doc}  \nA hard break."),
        format!("> Quoted intro\n\n{doc}"),
        doc.replacen("retains", "retains\r", 1),
        format!("{doc}\nsee www.example.invalid"),
        format!("{doc}\n   indented"),
    ] {
        assert!(wide_wrapped_prose(&rejected).is_none());
        assert_eq!(format!("{:?}", parse_blocks(&rejected)), format!("{:?}", full(&rejected)));
    }
}

// Keep the lane filter in sync if the literal classifier gains a contextual byte.
const _: () = {
    let mut i = 0;
    while i < PLAIN_BYTES.len() {
        assert!((PLAIN_BYTES[i] == CONTEXTUAL) == matches!(i as u8, b'w' | b'W' | 0xef));
        i += 1;
    }
};

#[test]
fn table_conclusion_matches_full_gfm() {
    let mut table = String::from("| Name | Result |\n| --- | :---: |\n");
    table.push_str(&"| ordinary unicode café | completed work |\n".repeat(1500));
    for conclusion in ["Conclusion: result.", "Результаты подтверждены.", "Result **strong** and `code`.", "Result https://example.org/", "Result &amp; detail.", "a", "A [reference]", "A <tag>", "A \\ escape", "A\nsecond", "A  ", "4 items", "# Heading", "A\r", ""] {
        for separator in ["\n", "\n\n", "\n\n\n"] {
            for ending in ["", "\n"] {
                let source = format!("{table}{separator}{conclusion}{ending}");
                let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
                let mut expected = Vec::new();
                collect_children(&mut expected, doc.children, 0, "", 0);
                assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"), "{conclusion:?} {separator:?} {ending:?}");
            }
        }
    }
    for conclusion in ["A".repeat(1024), "A".repeat(1025), format!("A{}", "я".repeat(511)), format!("AA{}", "я".repeat(511))] {
        let source = format!("{table}\n{conclusion}");
        assert_eq!(table_with_conclusion(&source).is_some(), conclusion.len() <= 1024);
    }
    for malformed in ["| x |\n", "| x \\| y | z |\n", "\n| x | y |\n"] {
        let source = format!("{table}{malformed}\nConclusion.");
        assert!(table_with_conclusion(&source).is_none());
    }
}

#[cfg(test)]
#[test]
fn literal_intro_quote_preserves_full_gfm() {
    let quoted = "> One observed result.\n> Продолжение.\n>\n> Another observed result.\n> Continuation.\n> \n".repeat(180);
    let quoted = quoted.strip_suffix("> \n").unwrap();
    for intro in ["The excerpt:", "The excerpt", "Доклад:"] {
        let source = format!("{intro}\n\n{quoted}");
        let actual = introduced_quote(&source).unwrap();
        let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let mut expected = Vec::new();
        collect_children(&mut expected, doc.children, 0, "", 0);
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
        for tail in ["\nLazy continuation.", "\n>> nested", "\n> **rich**", "\n> malformed\r\n"] {
            let bad = format!("{source}{tail}");
            assert!(introduced_quote(&bad).is_none(), "{tail}");
        }
    }
}

#[cfg(test)]
#[test]
fn table_report_with_intro_and_conclusion_matches_full_gfm() {
    let table = format!("| Name | Result |\n| --- | :---: |\n{}", "| Benchmark measurement | Completed |\n".repeat(1200));
    for intro in ["Measurements follow:", "Результаты:", "Summary **bold**.", "Review https://example.org/"] {
        for conclusion in ["Conclusion: **done**.", "Результат проверен.", "Review https://example.org/", "Conclusion `data`."] {
            let source = format!("{intro}\n\n{table}\n{conclusion}");
            let actual = introduced_table(&source).unwrap();
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
            let mut expected = Vec::new();
            collect_children(&mut expected, doc.children, 0, "", 0);
            assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
        }
    }
    for bad in [format!("Summary [ref]\n\n{table}\nConclusion."), format!("Summary:\n\n{table}\n[ref]: https://example.org"), format!("Summary:\n\n{table}| ragged |\n\nConclusion."), format!("Summary:\n\n{table}\nConclusion.\nAnother line.")] {
        assert!(introduced_table(&bad).is_none());
    }
}

#[cfg(test)]
#[test]
fn wide_literal_reply_with_early_soft_break_matches_gfm() {
    let body = "The following measured item is ready and available.\n\n".repeat(4300);
    let input = format!("First literal sentence.\nSecond literal sentence.\n\n{body}Last literal result.");
    assert!((96 * 1024 + 1..=384 * 1024).contains(&input.len()));
    let actual = wide_wrapped_prose(&input).unwrap();
    let Node::Root(doc) = to_mdast(&input, &ParseOptions::gfm()).unwrap() else { panic!() };
    let mut expected = Vec::new();
    collect_children(&mut expected, doc.children, 0, "", 0);
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
    for streaming in [false, true] {
        let mut cache = Cache::<String>::default();
        let AnswerProjection::Blocks(Projection::Transient(layout)) = cache.answer(&input, streaming) else {
            panic!("expected transient paragraphs");
        };
        assert_eq!(format!("{layout:?}"), format!("{expected:?}"));
    }
    for tail in ["\n\n**rich**", "\n\nhard break  \nnext", "\n\nwww.example.org", "\n\n\nExtra", "\r\nOther"] {
        assert!(wide_wrapped_prose(&format!("{input}{tail}")).is_none(), "{tail}");
    }
    assert!(wide_wrapped_prose(&format!("{body}Last literal result.")).is_none());
}

#[cfg(test)]
#[test]
fn mixed_literal_links_preserve_display_and_exact_gfm_fallback() {
    let explicit = "<https://docs.example/a%20b?q=1#part> Notes.";
    let named = "[Проверка результата](http://example.org/guide?q=2#ref) Примечание.";
    for (first, last) in [(explicit, named), (named, explicit)] {
        let core = format!("{first}\n\n{last}\n\n").repeat(230);
        let source = core.strip_suffix("\n\n").unwrap();
        for tail in ["", "\n"] {
            let source = format!("{source}{tail}");
            assert!(mixed_literal_http_paragraphs(&source).is_some());
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
            let mut full = Vec::new();
            collect_children(&mut full, doc.children, 0, "", 0);
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{full:?}"));
        }
        for bad in ["[x][ref]", "![Image](https://a.example/x)", "[x](https://a.example/x \"title\")", "[x](https://a.example/a&b)", "<https://a.example/a&b>", "[x](https://a.example) next <https://b.example>", "<https://a.example> next [x](https://b.example)", "<https://docs.example> www.example.org", "<https://docs.example>\r", "<https://docs.example> **rich**", "[[nested]](https://example.org)"] {
            let mixed = format!("{first}\n\n{bad}\n\n{last}");
            assert!(mixed_literal_http_paragraphs(&mixed).is_none(), "{bad}");
        }
    }
}

#[cfg(test)]
#[test]
fn large_inline_html_moves_literal_bytes_and_preserves_style() {
    for length in [16383, 16384, 16385, 128 * 1024] {
        let raw = format!("<!-- {} -->", "a".repeat(length - 9));
        for slack in [0, 4096] {
            for prefix in ["", "Prefix. "] {
                for bold in [false, true] {
                    let style = Style { bold, ..Style::default() };
                    let mut value = String::with_capacity(raw.len()+slack);
                    value.push_str(&raw);
                    let mut expected = Text::default();
                    expected.add(prefix, style.clone());
                    expected.add(&raw, style.clone());
                    expected.add(" suffix.", style.clone());
                    let mut actual = Text::default();
                    actual.add(prefix, style.clone());
                    actual.append(Node::Html(markdown::mdast::Html { value, position: None }), style.clone());
                    if prefix.is_empty() && raw.len() >= 16384 {
                        assert_eq!(actual.value.capacity(), raw.len());
                    }
                    actual.add(" suffix.", style);
                    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
                }
            }
        }
    }
    let raw = format!("<!-- {} -->", "Café русский 中文😀".repeat(4500));
    for source in [format!("Note {raw} then result."), format!("**Note {raw} then result.**"), format!("Note {raw}\r\nthen result.")] {
        let Node::Root(root) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
        let [Node::Paragraph(p)] = root.children.as_slice() else { panic!("actual inline paragraph") };
        fn contains_html(n:&Node)->bool {
            matches!(n, Node::Html(h) if h.value.len()>=16384) || n.children().is_some_and(|children| children.iter().any(contains_html))
        }
        assert!(p.children.iter().any(contains_html));
        assert!(format!("{:?}", parse_blocks(&source)).contains("then result."));
    }
}

#[cfg(test)]
#[test]
fn formatted_intro_reuses_verified_list_rows_exactly() {
    let nested = "- Root item.\n  - [x] Verified task.\n    - Leaf result.\n".repeat(400);
    let flat = "- [x] Verified item and result.\n- [ ] Next item and report.\n".repeat(400);
    let loose = "- First confirmed item.\n\n- Second confirmed item.\n\n".repeat(400);
    let loose = loose.strip_suffix("\n").unwrap().to_owned();
    let ordered = (1..900).map(|i| format!("{i}. Checked result for this test.\n")).collect::<String>();
    for tail in [nested, flat, loose, ordered] {
        for intro in ["Here is **the implementation plan:**", "**Implementation plan:**", "Результаты _проверки_:", "Run `cargo test` and review:"] {
            let source = format!("{intro}\n\n{tail}");
            let actual = introduced_rich_list(&source).unwrap();
            let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
            let mut expected = Vec::new();
            collect_children(&mut expected, doc.children, 0, "", 0);
            assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
            assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
        }
    }
    let list = "- Checked item.\n".repeat(900);
    for intro in ["# **Heading**", "See [**reference**][ref]", "<b>**HTML**</b>", "A **rich** intro.\r", "A plain introduction:", "A **rich** intro. "] {
        assert!(introduced_rich_list(&format!("{intro}\n\n{list}")).is_none(), "{intro}");
    }
    assert!(introduced_rich_list(&format!("A **rich** intro.\n{list}")).is_none());
    assert!(introduced_rich_list(&format!("A **rich** intro.\n\n{list}- **rich tail**")).is_none());
}

#[cfg(test)]
#[test]
fn large_html_cells_move_exact_literal_bytes_and_capacity() {
    let html = format!("<!-- {} -->", "Café русский 中文😀".repeat(6000));
    for slack in [0, 4096] {
        for prefix in ["", "Before "] {
            let mut value = String::with_capacity(html.len() + slack);
            value.push_str(&html);
            let node = Node::Html(markdown::mdast::Html { value, position: None });
            let mut nodes = Vec::new();
            if !prefix.is_empty() {
                nodes.push(Node::Text(markdown::mdast::Text { value: prefix.into(), position: None }));
            }
            nodes.push(node);
            let text = paragraph_text(nodes).value;
            assert_eq!(text, format!("{prefix}{html}"));
            if prefix.is_empty() {
                assert_eq!(text.capacity(), html.len());
            }
        }
    }
    let source = format!("| Name | Result |\n| --- | --- |\n| Label | Before {html} After |\n");
    let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
    let [Node::Table(table)] = doc.children.as_slice() else { panic!("actual GFM table") };
    fn has_leaf(n:&Node)->bool {
        matches!(n, Node::Html(h) if h.value.len()>=16384) || n.children().is_some_and(|c| c.iter().any(has_leaf))
    }
    assert!(table.children.iter().any(has_leaf));
    let blocks = parse_blocks(&source);
    let [Block::Table(rows, _, _)] = blocks.as_slice() else { panic!("table projection") };
    assert_eq!(rows[1][1], format!("Before {html} After"));
}

#[cfg(test)]
#[test]
fn literal_list_conclusion_preserves_verified_items_and_full_gfm() {
    let nested = "- Root item.\n  - [x] Verified task.\n    - Leaf result.\n".repeat(400);
    let flat = "- [x] Verified item and result.\n- [ ] Next item and report.\n".repeat(400);
    let loose = "- First confirmed item.\n\n- Second confirmed item.\n\n".repeat(400).trim_end_matches('\n').to_owned();
    let ordered = (1..900).map(|i| format!("{i}. Checked result for this test.\n")).collect::<String>();
    for list in [nested, flat, loose, ordered] {
        let list = list.trim_end_matches('\n');
        for conclusion in ["Conclusion: **verified**.", "Результат _проверен_.", "See https://example.org/details."] {
            for ending in ["", "\n"] {
                let source = format!("{list}\n\n{conclusion}{ending}");
                assert!(literal_list_with_conclusion(&source).is_some());
                let Node::Root(doc) = to_mdast(&source, &ParseOptions::gfm()).unwrap() else { panic!() };
                let mut expected = Vec::new();
                collect_children(&mut expected, doc.children, 0, "", 0);
                assert_eq!(format!("{:?}", parse_blocks(&source)), format!("{expected:?}"));
            }
        }
        for bad in ["Conclusion [reference]", "Conclusion <b>HTML</b>", "Conclusion.\nExtra.", "  Continuation.", "Conclusion.\r", "# Heading"] {
            assert!(literal_list_with_conclusion(&format!("{list}\n\n{bad}")).is_none(), "{bad}");
        }
    }
}

#[cfg(test)]
#[test]
fn rich_links_and_safe_navigation() {
    let source = "> Outer\n> > Inner\n\n| [**имя**][id] | `x` |\n|:-|-:|\n| ~~s~~ | ![alt](https://test/img) |\n\n[id]: https://example.org/a";
    let blocks = parse_blocks(source);
    let [Block::Paragraph { quote: 1, .. }, Block::Paragraph { quote: 2, .. }, Block::Table(rows, _, _)] = blocks.as_slice() else { panic!("{blocks:?}") };
    assert!(rows.spans(0, 0)[0].1.bold && rows.spans(0, 1)[0].1.code);
    assert_eq!(rows.spans(0, 0)[0].1.target.as_deref(), Some("https://example.org/a"));
    assert!(rows.spans(1, 0)[0].1.strike);
    assert_eq!(rows.spans(1, 1)[0].1.target.as_deref(), Some("https://test/img"));
    assert!(web_url("HTTPS://example.org/a#fragment").is_some());
    for bad in ["file:///private", "intent://app", "javascript:x", "https:/example.org", "https:///host",
        "https://user@example.org", "https://x\\@evil", "http://example.org\n", "content://provider"] {
        assert!(web_url(bad).is_none(), "{bad}");
    }
}

#[cfg(test)]
#[test]
fn named_code_restores_only_the_physical_closing_separator() {
    for count in [1, 5000] {
        for eol in ["\n", "\r\n"] {
            let body = "ls -l".repeat(count);
            for end in ["```", ""] {
                let source = format!("```sh{eol}{body}{eol}{end}");
                let blocks = parse_blocks(&source);
                let [Block::Code(_, _, place)] = blocks.as_slice() else { panic!() };
                assert_eq!(place.copy_suffix(&source), if end.is_empty() { "" } else { eol });
            }
        }
    }
}
