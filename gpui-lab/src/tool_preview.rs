//! Presentation of a single command or result. The source is always kept
//! separate from the preview so Copy never copies a truncation marker.
use std::{borrow::Cow, cell::OnceCell, sync::Arc};

#[path = "../../branding/tool_format.rs"]
pub(crate) mod format;
include!("../../branding/tool_preview.rs");

pub(crate) const PREVIEW_ROWS: usize = PEEK_LINES;

// One admitted tool detail owns the lazily prepared text for each branch.
// It is dropped with that detail, not added to a transcript-wide cache.
pub(crate) struct ToolText {
    raw: Arc<str>,
    needs_preview: OnceCell<bool>,
    peek: OnceCell<Arc<str>>,
    label: OnceCell<Arc<str>>,
    full: OnceCell<Arc<str>>,
}

impl ToolText {
    pub(crate) fn new(source: impl Into<Arc<str>>) -> Self {
        Self {
            raw: source.into(),
            needs_preview: OnceCell::new(),
            peek: OnceCell::new(),
            label: OnceCell::new(),
            full: OnceCell::new(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    pub(crate) fn original(&self) -> Arc<str> {
        self.raw.clone()
    }

    pub(crate) fn needs_preview(&self) -> bool {
        *self.needs_preview.get_or_init(|| needs_preview(&self.raw))
    }

    pub(crate) fn preview(&self) -> &Arc<str> {
        self.peek.get_or_init(|| {
            if self.raw.len() >= 512
                && let Some(prefix) = borrowed_preview(&self.raw)
            {
                return Arc::from(prefix);
            }
            peek(&self.raw).into()
        })
    }

    pub(crate) fn label(&self) -> &Arc<str> {
        self.label.get_or_init(|| label(&self.raw, self.preview()).into())
    }

    pub(crate) fn expanded(&self) -> Arc<str> {
        self.full.get_or_init(|| {
            let raw = self.raw.as_ref();
            let rendered = expanded(raw);
            let shown = rendered.as_ref();
            // In-limit output can borrow the whole source. Equal data
            // pointers and lengths already prove byte equality in that case.
            if std::ptr::eq(shown, raw) || shown == raw {
                self.raw.clone()
            } else {
                rendered.into()
            }
        }).clone()
    }
}

pub(crate) fn needs_preview(source: &str) -> bool {
    source.len() > PEEK_CHARS || source.lines().nth(PEEK_LINES).is_some()
}

pub(crate) fn peek(source: &str) -> String {
    format::peek_block(source, PEEK_LINES, PEEK_CHARS)
}

// With no CR in the visible prefix, every formatted byte already exists
// in the source. Stop at the same line or byte boundary as the shared
// preview. Keep CRLF and other unproven cases on the shared formatter.
#[inline(never)]
fn borrowed_preview(source: &str) -> Option<&str> {
    let cap = source.len().min(PEEK_CHARS);
    let bytes = &source.as_bytes()[..cap];
    for (line, at) in memchr::memchr2_iter(b'\n', b'\r', bytes).take(PEEK_LINES).enumerate() {
        if bytes[at] == b'\r' {
            return None;
        }
        if line + 1 == PEEK_LINES {
            return Some(source[..at].trim_end());
        }
    }
    Some(source[..source.floor_char_boundary(cap)].trim_end())
}

pub(crate) fn label(source: &str, preview: &str) -> String {
    let hidden = if source.len() <= FULL_CHARS {
        line_count(source).saturating_sub(line_count(preview))
    } else {
        0
    };
    more_label(hidden)
}

// Short labels and blocks still use the standard line iterator. For long
// output, count separators in bulk without constructing per-line slices.
const BULK_LINES_THRESHOLD: usize = 512;

fn line_count(text: &str) -> usize {
    if text.len() < BULK_LINES_THRESHOLD {
        return text.lines().count();
    }
    // Lines only needs slices when displaying them. Counting needs only
    // the LF bytes and an unterminated last line, not a row after the final LF.
    memchr::memchr_iter(b'\n', text.as_bytes()).count()
        + usize::from(!text.ends_with('\n'))
}

pub(crate) fn expanded(source: &str) -> Cow<'_, str> {
    if (4 * 1024..=FULL_CHARS).contains(&source.len()) {
        return match memchr::memchr(b'\r', source.as_bytes()) {
            Some(first_cr) => expanded_with_cr(source, first_cr),
            None => wide_lf_expansion(source),
        };
    }
    // Look for a dense hidden tail before using bulk counting. A single
    // huge line or a few wide rows keep the existing sparse formatter.
    if source.len() >= 80 * 1024
        && memchr::memchr_iter(b'\n', &source.as_bytes()[source.len() - 512..]).nth(5).is_some()
    {
        return Cow::Owned(format::clip_block_counting(source, FULL_LINES, FULL_CHARS, |lines| {
            count_wide_hidden_lines(source, lines)
        }));
    }
    standard_expansion(source)
}

#[inline(never)]
fn count_wide_hidden_lines<'a>(source: &'a str, mut lines: std::iter::Skip<std::str::Lines<'a>>) -> usize {
    // The shared formatter already proved the normalized visible prefix
    // and discarded any partial line. Find a nonempty borrowed line so
    // its end has an unambiguous position within the original text.
    const EMPTY_LIMIT: usize = 32;
    for counted in 1..=EMPTY_LIMIT {
        let Some(line) = lines.next() else { return counted - 1 };
        if line.is_empty() {
            continue;
        }
        let rest = line.as_ptr().addr().checked_sub(source.as_ptr().addr())
            .and_then(|offset| offset.checked_add(line.len()))
            .and_then(|end| source.get(end..))
            .and_then(|rest| rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')));
        return counted + match rest {
            Some(rest) if rest.len() >= 16 * 1024 => line_count(rest),
            _ => lines.count(),
        };
    }
    EMPTY_LIMIT + lines.count()
}

#[inline(never)]
fn standard_expansion(source: &str) -> Cow<'_, str> {
    // For in-limit LF output the shared formatter would only trim the end.
    // Keep the live/shared buffer intact instead of building another block.
    if source.len() <= FULL_CHARS
        && if source.len() > PEEK_CHARS {
            if let Some(first_cr) = memchr::memchr(b'\r', source.as_bytes()) {
                return expanded_with_cr(source, first_cr);
            }
            true
        } else {
            !source.contains('\r')
        }
    {
        let Some(first_hidden) = source.lines().nth(FULL_LINES) else {
            return Cow::Borrowed(source.trim_end());
        };
        if let Some(clipped) = expand_clipped_lf(source, first_hidden) {
            return Cow::Owned(clipped);
        }
    }
    Cow::Owned(format::clip_block(source, FULL_LINES, FULL_CHARS))
}

#[inline(never)]
fn expand_clipped_lf(source: &str, first_hidden: &str) -> Option<String> {
    // Lines already found the first omitted row in this exact string.
    // With no CR and the byte budget satisfied, the visible prefix is
    // already in its final form. Reuse it instead of rebuilding 400 lines.
    let offset = first_hidden.as_ptr().addr().checked_sub(source.as_ptr().addr())?;
    let (prefix, tail) = source.split_at_checked(offset)?;
    if !prefix.ends_with('\n') || tail.is_empty() {
        return None;
    }
    Some(clipped_lf(prefix, line_count(tail)))
}

#[inline(never)]
fn wide_lf_expansion(source: &str) -> Cow<'_, str> {
    let omitted = line_count(source).saturating_sub(FULL_LINES);
    if omitted == 0 {
        return Cow::Borrowed(source.trim_end());
    }

    let mut bytes = source.as_bytes();
    let from_end = omitted - usize::from(!source.ends_with('\n'));
    let lf = if from_end < 16 {
        // When only a few rows are omitted, the exact split is near the end.
        memchr::memrchr_iter(b'\n', bytes).nth(from_end)
    } else {
        // The original count proves the 400th separator exists. Skip whole
        // byte ranges by their LF count; inspect individual LFs only in the
        // final tile. Intermediate byte splits need not be UTF-8 boundaries.
        let mut before = 0;
        let mut index = FULL_LINES - 1;
        while bytes.len() > 128 {
            let (left, right) = bytes.split_at(bytes.len() / 2);
            let count = memchr::memchr_iter(b'\n', left).count();
            if index < count {
                bytes = left;
            } else {
                before += left.len();
                index -= count;
                bytes = right;
            }
        }
        memchr::memchr_iter(b'\n', bytes).nth(index).map(|i| before + i)
    }.expect("the counted lines include the clipping boundary");
    // An LF is an ASCII byte, so its following offset is a UTF-8 boundary.
    Cow::Owned(clipped_lf(&source[..lf + 1], omitted))
}

fn clipped_lf(prefix: &str, omitted: usize) -> String {
    use std::fmt::Write as _;
    const REMAINING: &str = "Ещё строк: ";
    // The prefix and omitted count are already exact. Write the same
    // marker as the shared formatter without a temporary label buffer.
    let digits = omitted.checked_ilog10().map_or(1, |n| n as usize + 1);
    let mut out = String::with_capacity(prefix.len() + REMAINING.len() + digits);
    out.push_str(prefix);
    out.push_str(REMAINING);
    write!(&mut out, "{omitted}").expect("writing into a string");
    out
}

#[inline(never)]
fn expanded_with_cr(source: &str, first_cr: usize) -> Cow<'_, str> {
    // Bare CR from terminal progress is preserved by the formatter.
    // CRLF in a trimmed suffix also needs no copy; count all original
    // lines so trailing whitespace never changes the clipping decision.
    if source.len() >= 4096 {
        return normalize_crlf_block(source);
    }
    // For clipped output don't decode a long invisible whitespace tail.
    if line_count(source) > FULL_LINES {
        return Cow::Owned(format::clip_block(source, FULL_LINES, FULL_CHARS));
    }
    let trimmed = source.trim_end();
    let with_cr = trimmed.as_bytes().get(first_cr..).unwrap_or_default();
    if memchr::memmem::find(with_cr, b"\r\n").is_none() {
        Cow::Borrowed(trimmed)
    } else {
        Cow::Owned(format::clip_block(source, FULL_LINES, FULL_CHARS))
    }
}

#[inline(never)]
fn normalize_crlf_block(source: &str) -> Cow<'_, str> {
    // The caller checked the raw byte cap (40,000). Record the CRs
    // that belong to visible newlines while locating the line limit.
    const _: () = assert!(FULL_CHARS <= u16::MAX as usize);
    let mut crs = [0_u16; FULL_LINES];
    let mut count = 0;
    let mut shown = 0;
    let mut lines = 0;
    let bytes = source.as_bytes();
    for lf in memchr::memchr_iter(b'\n', bytes).take(FULL_LINES) {
        shown = lf + 1;
        lines += 1;
        if lf > 0 && bytes[lf - 1] == b'\r' {
            crs[count] = (lf - 1) as u16;
            count += 1;
        }
    }

    // If not clipped, the shared formatter removes trailing whitespace.
    // Normalizing CRLF cannot change which non-whitespace byte ends it.
    let (visible, marker) = if lines == FULL_LINES && shown < source.len() {
        let (prefix, tail) = source.split_at(shown);
        (prefix, format::clip_block_counting(tail, 0, 0, |_| line_count(tail) - 1))
    } else {
        // Never trim an invisible tail: a clipped prefix keeps all its whitespace.
        (source.trim_end(), String::new())
    };

    // Copy the normalized text once, with exact capacity even when
    // nearly every visible byte is a CR or LF.
    let crs = &crs[..count];
    let kept = crs.partition_point(|&cr| usize::from(cr) < visible.len());
    if kept == 0 && marker.is_empty() {
        return Cow::Borrowed(visible);
    }
    let mut out = String::with_capacity(visible.len() - kept + marker.len());
    let mut start = 0;
    for cr in crs[..kept].iter().copied().map(usize::from) {
        out.push_str(&visible[start..cr]);
        start = cr + 1;
    }
    out.push_str(&visible[start..]);
    out.push_str(&marker);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_borrowed_full_source_and_shorter_prefix_keep_identity() {
        for text in [
            "plain byte tail 🧪".repeat(891),
            "step 01%\r02% stable ".repeat(792) + "done",
            String::new(),
        ] {
            let raw: Arc<str> = text.into();
            let view = ToolText::new(raw.clone());
            assert!(Arc::ptr_eq(&raw, &view.expanded()));
            let with_tail: Arc<str> = format!("{raw}\u{2003}\r\n").into();
            let view = ToolText::new(with_tail.clone());
            let shown = view.expanded();
            assert_eq!(shown.as_ref(), raw.as_ref());
            assert!(!Arc::ptr_eq(&with_tail, &shown));
            assert!(Arc::ptr_eq(&shown, &view.expanded()));
            assert!(Arc::ptr_eq(&with_tail, &view.original()));
        }
    }

    #[test]
    fn clipped_lf_marker_keeps_the_exact_text_and_decimal_count() {
        for prefix in ["\n".repeat(400), "ответ 🪶\n".repeat(400)] {
            for rows in [1, 9, 10, 99, 100, 999, 1000, 4096] {
                let text = prefix.clone() + &"\n".repeat(rows);
                assert_eq!(clipped_lf(&prefix, rows), format::clip_block(&text, FULL_LINES, FULL_CHARS));
            }
        }
    }

    #[test]
    fn oversized_expansion_counts_only_the_formatter_remaining_lines() {
        let lf = "completed 🧪".repeat(5) + "\n";
        let crlf = "результат 界".repeat(4) + "\r\n";
        let bare = "step\rprogress🧪\n".to_owned();
        let sources = [
            lf.repeat(400),
            crlf.repeat(400),
            "x".repeat(FULL_CHARS - 2) + "\r\n",
            "界".repeat(FULL_CHARS / 3) + "🧪",
            "x".repeat(65_537) + "\n",
            bare.repeat(399),
        ];
        for prefix in sources {
            for separator in ["", "\n", "\r\n", "\r", "\n\n", "\r\n\n"] {
                for tail in [
                    lf.repeat(4_500),
                    crlf.repeat(5_100),
                    bare.repeat(4_208),
                    "x界".repeat(22_737) + "\r",
                    "\u{2003}\n".repeat(22_000),
                ] {
                    let text = prefix.clone() + separator + &tail;
                    let expected = format::clip_block(&text, FULL_LINES, FULL_CHARS);
                    let rendered = ToolText::new(text.as_str());
                    assert_eq!(rendered.expanded().as_ref(), expected);
                    assert_eq!(rendered.original().as_ref(), text);
                }
            }
        }
        for empty_rows in [0, 1, 7, 8, 9, 31, 32, 33, 64] {
            for eol in ["\n", "\r\n", "\r\r\n"] {
                let text = crlf.repeat(FULL_LINES) + &eol.repeat(empty_rows) + &bare.repeat(6700);
                assert_eq!(expanded(&text), format::clip_block(&text, FULL_LINES, FULL_CHARS));
            }
        }
        for n in [0, 1, 5, 6, 7] {
            for separator in ["\n", "\r\n", "\r\r\n"] {
                let text = "a界🧪".repeat(17_000) + &separator.repeat(n) + "unterminated 🧪";
                assert_eq!(expanded(&text), format::clip_block(&text, FULL_LINES, FULL_CHARS));
            }
        }
        for size in [65_534, 65_535, 65_536, 65_537, 65_538, 81_918, 81_919, 81_920, 81_921, 81_922] {
            for row in ["x", "x\n", "x\r\n"] {
                let mut text = row.repeat(size);
                text.truncate(size);
                assert_eq!(expanded(&text), format::clip_block(&text, FULL_LINES, FULL_CHARS));
            }
        }
    }

    #[test]
    fn long_outputs_have_desktop_limits_and_grammar() {
        let short = "видно\r\n".repeat(12);
        assert!(!needs_preview(&short));
        let source = format!("{short}скрыто\r\n");
        assert!(needs_preview(&source));
        let text = peek(&source);
        assert_eq!(label(&source, &text), "Показать ещё 1 строку");
        assert_eq!(text, "видно\n".repeat(12).trim_end());
        assert!(expanded(&source).ends_with("скрыто"));
        assert!(expanded(&"x\n".repeat(401)).ends_with("Ещё строк: 1"));
    }

    #[test]
    fn borrowing_clip_for_collapsed_tool_keeps_exact_preview_and_label() {
        let cases = [
            "validated transcript row 🧪\n".repeat(110),
            "процесс отработал 🧪 ".repeat(164),
            "a".repeat(1999) + "🧪",
            "x".repeat(1985) + &"\n".repeat(20) + "hidden",
            "line has padding   \n".repeat(13) + "\r\nignored",
            "Windows row 🧪\r\n".repeat(90),
            "bare progress \rstep".repeat(140),
        ];
        for source in cases {
            let detail = ToolText::new(source.as_str());
            assert!(detail.needs_preview());
            let expected = format::peek_block(&source, PEEK_LINES, PEEK_CHARS);
            assert_eq!(detail.preview().as_ref(), expected);
            assert_eq!(detail.label().as_ref(), label(&source, &expected));
            assert_eq!(detail.original().as_ref(), source);
        }
    }

    #[test]
    fn wide_lf_expansion_preserves_boundary_and_hidden_count() {
        for lines in [399, 400, 401, 415, 416, 417, 800, 2200] {
            for row in ["ASCII log row emitted at steady pace\n", "компиляция 🧪\n", "\n"] {
                for tail in ["", "\n", "  \u{2003}", "последняя строка"] {
                    let text = "a".repeat(4096) + &row.repeat(lines) + tail;
                    assert_eq!(expanded(&text), format::clip_block(&text, FULL_LINES, FULL_CHARS));
                }
            }
        }
    }

    #[test]
    fn detail_reuses_rendered_branches_without_mutating_or_parking_the_source() {
        let source = "строка 🛠\r\n".repeat(800);
        let ready = ToolText::new(source.as_str());
        assert!(ready.full.get().is_none(), "collapsed detail prepared the full text");
        assert!(ready.needs_preview());
        let short = ready.preview();
        assert!(Arc::ptr_eq(short, ready.preview()));
        assert!(Arc::ptr_eq(ready.label(), ready.label()));
        assert_eq!(short.as_ref(), peek(&source));
        let full = ready.expanded();
        assert!(Arc::ptr_eq(&full, &ready.expanded()));
        assert_eq!(&*full, expanded(&source));
        assert_eq!(&*ready.original(), source);
        assert!(!full.contains('\r'));
        let retained = Arc::downgrade(short);
        let original = Arc::downgrade(&ready.original());
        let normalized = Arc::downgrade(&full);
        drop(full);
        drop(ready);
        assert!(retained.upgrade().is_none());
        assert!(original.upgrade().is_none());
        assert!(normalized.upgrade().is_none());

        let unchanged = ToolText::new("text with no trailing changes ".repeat(200) + "end");
        assert!(unchanged.needs_preview());
        assert!(Arc::ptr_eq(&unchanged.original(), &unchanged.expanded()));
        assert!(unchanged.peek.get().is_none() && unchanged.label.get().is_none());
    }

    #[test]
    fn byte_limit_respects_utf8_and_a_single_long_line() {
        let text = "界".repeat(1000);
        assert!(needs_preview(&text));
        let shortened = peek(&text);
        assert_eq!(label(&text, &shortened), "Показать больше");
        assert_eq!(shortened, "界".repeat(666));
        assert!(matches!(expanded(&text), Cow::Borrowed(s) if std::ptr::eq(s, text.as_str())));
    }

    #[test]
    fn bulk_line_count_matches_endings_and_caption_rules() {
        for ending in ["", "\n", "\r", "\r\n", "🦀"] {
            for text in [
                "x".repeat(BULK_LINES_THRESHOLD - ending.len() - 1) + ending,
                "x".repeat(BULK_LINES_THRESHOLD - ending.len()) + ending,
                "x".repeat(BULK_LINES_THRESHOLD - ending.len() + 1) + ending,
                "вывод\r\n".repeat(130) + ending,
                "ok\n".repeat(FULL_LINES) + ending,
            ] {
                assert_eq!(line_count(&text), text.lines().count());
                let preview = peek(&text);
                assert_eq!(
                    label(&text, &preview),
                    more_label(text.lines().count().saturating_sub(preview.lines().count())),
                );
            }
        }
    }

    #[test]
    fn wide_progress_preserves_bare_cr_and_the_original_line_cap() {
        let progress = "compiling dependencies\r".repeat(130) + "ready";
        let with_trimmed_end = format!("{progress}\u{2003} \r\n");
        for source in [&progress, &with_trimmed_end] {
            assert!(matches!(expanded(source), Cow::Borrowed(text) if text == progress));
            assert_eq!(expanded(source), format::clip_block(source, FULL_LINES, FULL_CHARS));
        }

        // CRLF followed by display text must still be normalized; the
        // original input (including CR) remains available for copying.
        let raw = format!("{progress}\r\nnext step");
        let detail = ToolText::new(raw.as_str());
        assert!(matches!(expanded(&raw), Cow::Owned(text) if text == progress.clone() + "\nnext step"));
        assert_eq!(detail.original().as_ref(), raw);

        // Invisible CRLF at the end still counts as original lines.
        let over_lines = format!("{progress}{}", "\r\n".repeat(FULL_LINES + 1));
        assert!(matches!(expanded(&over_lines), Cow::Owned(_)));
        assert_eq!(expanded(&over_lines), format::clip_block(&over_lines, FULL_LINES, FULL_CHARS));
        let clipped = format!("\r\n{}{}", "x\n".repeat(FULL_LINES - 1), "\u{2003}".repeat(2048));
        assert!(clipped.len() <= FULL_CHARS);
        assert_eq!(expanded(&clipped), format::clip_block(&clipped, FULL_LINES, FULL_CHARS));
    }

    #[test]
    fn line_clipping_reuses_the_raw_lf_prefix_and_keeps_the_shared_suffix() {
        for row in ["", "ok", "résultat 🧪", "длинная запись", "tail \u{2003}", "NUL\0value"] {
            for count in [399, 400, 401, 402, 640] {
                let visible = format!("{row}\n").repeat(count);
                for end in ["", "last line", "\n", "\n\nlast line", " \u{2003}\n", "a\r\nmixed tail"] {
                    let source = visible.clone() + end;
                    assert_eq!(
                        expanded(&source),
                        format::clip_block(&source, FULL_LINES, FULL_CHARS),
                        "row {row:?}, {count} lines, tail {end:?}",
                    );
                }
            }
        }
        // An existing suffix can already be the exact truncation caption.
        // Keep the original source allocation when the displayed bytes do.
        let source = "step completed\n".repeat(FULL_LINES) + "Ещё строк: 1";
        let t = ToolText::new(source);
        assert!(Arc::ptr_eq(&t.original(), &t.expanded()));
    }

    #[test]
    fn wide_windows_output_preserves_clipping_and_mixed_terminal_line_endings() {
        for endings in ["\r\n", "\n", "\r\r\n", " progress\rstep\n"] {
            for count in [3, 71, 399, 400, 401, 550] {
                for tail in ["", " \u{2003}\r\n", "more", "\r\n\n🦀"] {
                    let line = format!("шаг{endings}");
                    let text = format!("initial 🦀\r\n{}{tail}", line.repeat(count));
                    assert_eq!(
                        expanded(&text),
                        format::clip_block(&text, FULL_LINES, FULL_CHARS)
                    );
                }
            }
        }
    }

    #[test]
    fn large_bare_cr_and_invisible_crlf_keep_the_borrowed_text() {
        let progress = "compiling dependencies\r".repeat(300) + "done";
        let source = format!("{progress}\r\n\u{2003}  ");
        assert!(matches!(expanded(&source), Cow::Borrowed(text) if text == progress));
    }

    #[test]
    fn fast_expansion_keeps_shared_limits_and_blank_ending_rules() {
        for text in [
            "🦀\n".repeat(399) + "last",
            "x\n".repeat(400),
            "x\n".repeat(400) + "over line limit",
            "x".repeat(40_000),
            "x".repeat(40_001),
            "x\r\ny  \n".into(),
            "x\ny\u{2003}\r".into(),
            "x\ny\u{2003}\n".into(),
        ] {
            assert_eq!(expanded(&text), format::clip_block(&text, FULL_LINES, FULL_CHARS));
        }
    }
}
