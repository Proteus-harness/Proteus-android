//! GPUI lays out UTF-8 bytes. Android's InputConnection edits UTF-16 ranges.
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Default)]
pub struct Draft {
    pub text: String,
    pub selection: Range<usize>,
    pub marked: Option<Range<usize>>,
    text_revision: u64,
}

// Inspect long ASCII runs in machine-word-sized batches inside is_ascii;
// only the first mixed block needs a byte-by-byte search.
fn ascii_prefix(bytes: &[u8]) -> usize {
    const BLOCK: usize = 256;
    for (block, chunk) in bytes.chunks(BLOCK).enumerate() {
        if !chunk.is_ascii() {
            return block * BLOCK + chunk.iter().position(|byte| !byte.is_ascii()).unwrap();
        }
    }
    bytes.len()
}

fn from_utf16(text: &str, units: Range<usize>, editing: bool) -> Range<usize> {
    // Before the first non-ASCII byte, UTF-16 units and UTF-8 offsets
    // agree. Only inspect the requested prefix, even in a mixed draft.
    let end = units.end.max(units.start).min(text.len());
    let prefix = if end >= 256 {
        let prefix = ascii_prefix(&text.as_bytes()[..end]);
        if prefix == end {
            return units.start.min(end)..end;
        }
        prefix
    } else {
        0
    };
    // Java can ask to replace just one UTF-16 code unit of a surrogate
    // pair. Rust strings cannot contain the other half on its own. Cover
    // the full scalar only for a nonempty mutation; leave caret and query
    // rounding unchanged when Android only inspects a range.
    let cover_start = editing && units.start < units.end;
    let stop = units.end.max(units.start);
    let mut offset = prefix;
    let mut start = (units.start < prefix).then_some(units.start);
    for (relative, ch) in text[prefix..].char_indices() {
        let byte = prefix + relative;
        let next = offset + ch.len_utf16();
        if offset >= units.start || (cover_start && next > units.start) {
            start.get_or_insert(byte);
        }
        if offset >= stop {
            return start.unwrap_or(byte)..byte;
        }
        offset = next;
    }
    start.unwrap_or(text.len())..text.len()
}

impl Draft {
    pub fn text_revision(&self) -> u64 {
        self.text_revision
    }

    pub fn bytes(&self, range: Range<usize>) -> Range<usize> {
        from_utf16(&self.text, range, false)
    }
    pub fn utf16(&self, range: Range<usize>) -> Range<usize> {
        // Report IME ranges without re-encoding a long plain prefix just
        // because the selection reaches into a Unicode suffix.
        let prefix = if range.end >= 256
            && range.start <= range.end
            && let Some(bytes) = self.text.as_bytes().get(..range.end)
        {
            let prefix = ascii_prefix(bytes);
            if prefix == range.end {
                return range;
            }
            prefix
        } else {
            0
        };
        let unicode_at = prefix.min(range.start);
        let before = unicode_at + self.text[unicode_at..range.start].encode_utf16().count();
        let selected_ascii = prefix.saturating_sub(range.start);
        let selected_unicode = self.text[prefix.max(range.start)..range.end].encode_utf16().count();
        before..before + selected_ascii + selected_unicode
    }
    pub fn edit(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        composing: bool,
        cursor: Option<Range<usize>>,
    ) {
        let replace = range
            .map(|r| from_utf16(&self.text, r, true))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection.clone());
        let start = replace.start;
        let end = start + new.len();
        if &self.text[replace.clone()] != new {
            let shortened = new.len() < replace.len();
            self.text.replace_range(replace, new);
            self.text_revision = self.text_revision.wrapping_add(1);
            // A deleted large paste must not leave megabytes behind in
            // this or a parked composer. Keep slack for ordinary typing.
            let capacity = self.text.capacity();
            if shortened && capacity >= 64 * 1024 && self.text.len() <= capacity / 4 {
                let spare = if self.text.is_empty() {
                    0
                } else {
                    self.text.len().saturating_mul(2).max(4096)
                };
                self.text.shrink_to(spare);
            }
        }
        self.marked = (composing && !new.is_empty()).then_some(start..end);
        self.selection = cursor
            .map(|offset| {
                let local = from_utf16(new, offset, false);
                start + local.start..start + local.end
            })
            .unwrap_or(end..end);
    }
    pub fn paste(&mut self, text: String) {
        let replaced = self.marked.as_ref().unwrap_or(&self.selection);
        if replaced.start != 0 || replaced.end != self.text.len() {
            self.edit(None, &text, false, None);
            return;
        }
        // The platform already handed us an owned buffer. When pasting
        // into an empty draft or replacing all of it, move it directly.
        if self.text != text {
            self.text = text;
            self.text_revision = self.text_revision.wrapping_add(1);
        }
        self.marked = None;
        self.selection = self.text.len()..self.text.len();
    }

    fn adjacent_grapheme(&self, at: usize, forward: bool) -> usize {
        let mut cursor = GraphemeCursor::new(at, self.text.len(), true);
        let boundary = if forward {
            cursor.next_boundary(&self.text, 0)
        } else {
            cursor.prev_boundary(&self.text, 0)
        };
        boundary.ok().flatten().unwrap_or(at)
    }

    fn inside_grapheme(&self, at: usize) -> bool {
        GraphemeCursor::new(at, self.text.len(), true)
            .is_boundary(&self.text, 0)
            .is_ok_and(|boundary| !boundary)
    }

    pub(crate) fn move_caret(&mut self, forward: bool) {
        let edge = if forward { self.selection.end } else { self.selection.start };
        // Android may select UTF-16 positions within a shown glyph. Keep
        // normal selection collapse, but don't leave hardware navigation
        // inside a ZWJ sequence or between a letter and its combining mark.
        let at = if self.selection.is_empty() || self.inside_grapheme(edge) {
            self.adjacent_grapheme(edge, forward)
        } else {
            edge
        };
        self.selection = at..at;
        self.marked = None;
    }

    fn delete_grapheme(&mut self, forward: bool) {
        if self.marked.is_none() && !self.selection.is_empty() {
            // Android's selection endpoints are scalar-aligned, not
            // necessarily whole glyphs. Hardware delete must not leave
            // the unselected half of an emoji or a combining mark.
            if self.inside_grapheme(self.selection.start) {
                self.selection.start = self.adjacent_grapheme(self.selection.start, false);
            }
            if self.inside_grapheme(self.selection.end) {
                self.selection.end = self.adjacent_grapheme(self.selection.end, true);
            }
        }
        if self.selection.is_empty() && self.marked.is_none() {
            let at = self.selection.start;
            // The IME can leave a scalar-aligned caret inside a cluster.
            // Hardware deletion must not strand half of that cluster.
            let inside = self.inside_grapheme(at);
            if !forward || inside {
                self.selection.start = self.adjacent_grapheme(at, false);
            }
            if forward || inside {
                self.selection.end = self.adjacent_grapheme(at, true);
            }
        }
        self.edit(None, "", false, None);
    }

    pub(crate) fn delete_forward(&mut self) {
        self.delete_grapheme(true);
    }

    pub fn backspace(&mut self) {
        self.delete_grapheme(false);
    }
}

const WORD_LOOKBEHIND: usize = 4096;

// LF and ASCII space followed by an ASCII letter or digit are guaranteed
// boundaries. Other cases still need the original Unicode context.
fn word_restart(text: &str, at: usize) -> usize {
    if at < WORD_LOOKBEHIND {
        return 0;
    }
    let lo = text.floor_char_boundary(at - WORD_LOOKBEHIND);
    let hi = text.floor_char_boundary(at);
    let before = &text.as_bytes()[lo..hi];
    if before.last() == Some(&b'\n') {
        hi
    } else {
        before
            .windows(2)
            .rposition(|pair| {
                pair[0] == b'\n' || (pair[0] == b' ' && pair[1].is_ascii_alphanumeric())
            })
            .map_or(0, |i| lo + i + 1)
    }
}

fn word_bounds_at(text: &str, restart: usize, at: usize) -> Range<usize> {
    for (offset, word) in text[restart..].split_word_bound_indices() {
        let start = restart + offset;
        let end = start + word.len();
        if end > at {
            return start..end;
        }
    }
    text.len()..text.len()
}

// Expand on word boundaries in either direction. A long press on punctuation
// should still select something, including when it lands at the very end.
pub fn words(text: &str, first: usize, last: usize) -> Range<usize> {
    let limit = text.len().saturating_sub(1);
    let (a, b) = (first.min(last).min(limit), first.max(last).min(limit));
    let start_at = word_restart(text, a);
    if b - a >= WORD_LOOKBEHIND {
        let end_at = word_restart(text, b);
        if end_at > a {
            // The two ends have independent, proven boundaries. Avoid
            // segmenting the entire middle again on every drag update.
            return word_bounds_at(text, start_at, a).start..word_bounds_at(text, end_at, b).end;
        }
    }
    let mut selected = start_at..text.len();
    for (offset, word) in text[start_at..].split_word_bound_indices() {
        let start = start_at + offset;
        if start <= a {
            selected.start = start;
        }
        if start + word.len() > b {
            selected.end = start + word.len();
            break;
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_ranges_match_the_scalar_conversion() {
        fn scalar(text: &str, range: Range<usize>) -> Range<usize> {
            let mut boundaries = Vec::new();
            let mut units = 0;
            for (byte, ch) in text.char_indices() {
                boundaries.push((units, byte));
                units += ch.len_utf16();
            }
            let byte_at = |requested| {
                boundaries.iter().find(|&&(at, _)| at >= requested)
                    .map_or(text.len(), |&(_, byte)| byte)
            };
            byte_at(range.start)..byte_at(range.end.max(range.start))
        }
        for text in ["", "alpha beta\nrest", "ascii prefix 🦀 я", "😀z", "กุ"] {
            let offsets = (0..text.len() + 2).chain([usize::MAX]);
            for a in offsets.clone() {
                for b in offsets.clone() {
                    let range = a..b;
                    assert_eq!(from_utf16(text, range.clone(), false), scalar(text, range));
                }
            }
        }
    }

    #[test]
    fn byte_selections_report_the_same_utf16_units_as_scalar_conversion() {
        for text in ["", "alpha beta", "ascii before 🦀 and после", "😀z"] {
            let draft = Draft { text: text.into(), ..Draft::default() };
            let boundaries: Vec<_> = text.char_indices().map(|(byte, _)| byte)
                .chain([text.len()]).collect();
            for &start in &boundaries {
                for &end in boundaries.iter().filter(|&&end| end >= start) {
                    let range = start..end;
                    assert_eq!(
                        draft.utf16(range),
                        text[..start].encode_utf16().count()..text[..end].encode_utf16().count()
                    );
                }
            }
        }
    }

    #[test]
    fn a_whole_draft_paste_moves_the_clipboard_buffer() {
        let mut draft = Draft::default();
        let pasted = "Строка с 🦀\n".repeat(100_000);
        let pointer = pasted.as_ptr();
        let length = pasted.len();
        draft.paste(pasted);
        assert_eq!(draft.text.as_ptr(), pointer);
        assert_eq!(draft.selection, length..length);
        assert_eq!(draft.text_revision(), 1);

        draft.selection = 0..length;
        let shorter = String::from("Новый черновик");
        let pointer = shorter.as_ptr();
        draft.paste(shorter);
        assert_eq!(draft.text.as_ptr(), pointer);
        assert_eq!(draft.text, "Новый черновик");
        assert_eq!(draft.text_revision(), 2);
    }

    #[test]
    fn owned_paste_preserves_selection_and_ime_replacement_semantics() {
        let mut draft = Draft::default();
        draft.edit(None, "я🦀終", true, None);
        draft.paste("Новая строка".into());
        assert_eq!(draft.text, "Новая строка");
        assert!(draft.marked.is_none());
        let revision = draft.text_revision();
        draft.selection = 0..draft.text.len();
        draft.paste("Новая строка".into());
        assert_eq!(draft.text_revision(), revision);
        let start = "Новая ".len();
        draft.selection = start..draft.text.len();
        draft.paste("字".into());
        assert_eq!(draft.text, "Новая 字");
        assert_eq!(draft.selection, draft.text.len()..draft.text.len());
    }

    #[test]
    fn replacing_a_large_paste_releases_unused_capacity_and_keeps_ime_state() {
        const SIZE: usize = 2 * 1024 * 1024;
        let mut draft = Draft::default();
        draft.edit(None, &"x".repeat(SIZE), false, None);
        let before = draft.text.capacity();
        assert!(before >= SIZE);
        let revision = draft.text_revision();

        draft.edit(Some(0..SIZE), "Я🦀", true, Some(1..1));
        assert_eq!(draft.text, "Я🦀");
        assert_eq!(draft.utf16(draft.selection.clone()), 1..1);
        assert_eq!(draft.marked, Some(0.."Я🦀".len()));
        assert_eq!(draft.text_revision(), revision + 1);
        let after = draft.text.capacity();
        eprintln!("large draft capacity {before} → {after}");
        assert!(after <= 8192);
    }

    #[test]
    fn deleting_a_large_draft_releases_it_without_shrinking_small_edits() {
        let mut draft = Draft::default();
        draft.edit(None, &"x".repeat(1024 * 1024), false, None);
        let before = draft.text.capacity();
        draft.backspace();
        assert_eq!(draft.text.capacity(), before);
        draft.edit(Some(0..usize::MAX), "", false, None);
        assert_eq!(draft.text.capacity(), 0);
        assert_eq!(draft.selection, 0..0);

        draft.edit(None, &"x".repeat(1024), false, None);
        let small = draft.text.capacity();
        draft.edit(Some(0..1024), "x", false, None);
        assert_eq!(draft.text.capacity(), small);
    }

    #[test]
    fn long_ascii_selection_and_mixed_utf16_ranges_match() {
        let mut draft = Draft::default();
        draft.paste(format!("{}🙂é", "a".repeat(8192)));
        assert_eq!(draft.utf16(8190..8192), 8190..8192);
        assert_eq!(draft.utf16(8190..8196), 8190..8194);
        assert_eq!(draft.utf16(8196..8198), 8194..8195);
        assert_eq!(draft.utf16(8198..8198), 8195..8195);
    }

    #[test]
    fn composition_replaces_just_the_marked_text() {
        let mut d = Draft::default();
        d.edit(None, "Я🦀!", false, None);
        d.edit(Some(1..3), "с", true, Some(1..1));
        d.edit(None, "скажу", true, Some(2..2));
        assert_eq!(d.text, "Яскажу!");
        assert_eq!(d.utf16(d.selection.clone()), 3..3);
        d.edit(None, "сказал", false, None);
        assert_eq!(d.text, "Ясказал!");
        assert!(d.marked.is_none());
    }
    #[test]
    fn ime_delete_of_either_utf16_half_removes_the_whole_scalar() {
        for range in [1..2, 2..3, 1..3] {
            let mut draft = Draft::default();
            draft.edit(None, "A🦀B", false, None);
            let revision = draft.text_revision();
            draft.edit(Some(range), "", false, None);
            assert_eq!(draft.text, "AB");
            assert_eq!(draft.selection, 1..1);
            assert_eq!(draft.text_revision(), revision + 1);
        }
    }

    #[test]
    fn ime_insertion_inside_a_pair_keeps_the_scalar_and_a_valid_caret() {
        let mut draft = Draft::default();
        draft.edit(None, "A🦀B", false, None);
        draft.edit(Some(2..2), "字", false, None);
        assert_eq!(draft.text, "A🦀字B");
        assert_eq!(draft.utf16(draft.selection.clone()), 4..4);
    }

    #[test]
    fn ime_replacement_of_one_half_preserves_the_rest_of_the_draft() {
        let mut draft = Draft::default();
        draft.edit(None, "я🦀終", false, None);
        draft.edit(Some(2..3), "あ", true, Some(1..1));
        assert_eq!(draft.text, "яあ終");
        assert_eq!(draft.marked, Some(2..5));
        assert_eq!(draft.utf16(draft.selection.clone()), 2..2);
        draft.edit(None, "ありがとう", false, None);
        assert_eq!(draft.text, "яありがとう終");
        assert!(draft.marked.is_none());
    }

    #[test]
    fn hardware_navigation_and_forward_delete_use_grapheme_boundaries() {
        let mut d = Draft::default();
        d.edit(None, "a👨‍💻e\u{301}z", false, None);
        d.selection = 1..1;
        let revision = d.text_revision();
        d.move_caret(true);
        let family_end = "a👨‍💻".len();
        assert_eq!(d.selection, family_end..family_end);
        assert_eq!(d.text_revision(), revision);
        d.delete_forward();
        assert_eq!(d.text, "a👨‍💻z");
        d.move_caret(false);
        assert_eq!(d.selection, 1..1);
        d.selection = 0..1;
        d.move_caret(true);
        assert_eq!(d.selection, 1..1, "collapse selection before moving another cluster");
        d.delete_forward();
        assert_eq!(d.text, "az");
        assert_eq!(d.selection, 1..1);
    }
    #[test]
    fn hardware_arrow_collapses_an_ime_selection_to_the_edge_of_a_glyph() {
        let text = "a👨‍💻e\u{301}z";
        let family_end = "a👨‍💻".len();
        let accent_end = text.len() - 1;
        for (range, forward, expected) in [
            (0..3, true, family_end), // after the first emoji scalar, before ZWJ
            (3..6, false, 1), // after the first emoji scalar
            (6..7, true, accent_end), // between e and its combining mark
            (7..9, false, family_end),
            (1..6, true, family_end), // already on the right boundary
            (1..6, false, 1), // already on the left boundary
        ] {
            let mut draft = Draft::default();
            draft.paste(text.to_owned());
            draft.selection = draft.bytes(range.clone());
            let revision = draft.text_revision();
            draft.move_caret(forward);
            assert_eq!(draft.selection, expected..expected, "range {range:?}, right={forward}");
            assert_eq!(draft.text, text);
            assert_eq!(draft.text_revision(), revision);
        }
    }

    #[test]
    fn deletion_respects_clusters_and_surrogate_pairs() {
        let mut d = Draft::default();
        d.edit(None, "я👨‍💻", false, None);
        assert_eq!(d.bytes(0..usize::MAX), 0..d.text.len());
        assert!(d.text.is_char_boundary(d.bytes(2..2).start));
        d.backspace();
        assert_eq!(d.text, "я");
        d.backspace();
        d.backspace();
        assert!(d.text.is_empty());
    }
    #[test]
    fn ascii_word_restart_preserves_unicode_selection_in_long_lines() {
        fn entire_line(text: &str, first: usize, last: usize) -> Range<usize> {
            let limit = text.len().saturating_sub(1);
            let (a, b) = (first.min(last).min(limit), first.max(last).min(limit));
            let mut result = 0..text.len();
            for (start, word) in text.split_word_bound_indices() {
                if start <= a {
                    result.start = start;
                }
                if start + word.len() > b {
                    result.end = start + word.len();
                    break;
                }
            }
            result
        }

        let text = "begin ".repeat(710)
            + "  a\u{200d}b school's 123,456 x_2 Язык 🧑‍💻 ה׳ט கி  end";
        for i in text.len() - 80..=text.len() {
            for end in [i, i + 16, text.len() + 5] {
                assert_eq!(words(&text, i, end), entire_line(&text, i, end));
                assert_eq!(words(&text, end, i), entire_line(&text, end, i));
            }
        }
    }

    #[test]
    fn far_drag_expands_both_ends_without_losing_unicode_context() {
        let prefix = "🦀 begin ";
        let middle = "different words ".repeat(400);
        let text = format!("{prefix}{middle}Язык a\u{200d}b end");
        let first = "🦀 ".len() + 2;
        let last = prefix.len() + middle.len() + "Язык a\u{200d}".len();
        let expected_start = "🦀 ".len();
        let expected_end = prefix.len() + middle.len() + "Язык a\u{200d}b".len();
        assert_eq!(words(&text, first, last), expected_start..expected_end);
        assert_eq!(words(&text, last, first), expected_start..expected_end);

        // One uninterrupted word has no restart near the far end.
        let single = "x".repeat(9000);
        assert_eq!(words(&single, 5, 8990), 0..single.len());
    }

    #[test]
    fn drag_selects_whole_words_in_both_directions() {
        let s = "Вот мой текст";
        assert_eq!(&s[words(s, 9, 9)], "мой");
        assert_eq!(&s[words(s, usize::MAX, 9)], "мой текст");
        assert_eq!(&s[words(s, 9, 20)], "мой текст");
    }
}

#[cfg(test)]
#[test]
fn hardware_delete_and_backspace_from_ime_caret_inside_cluster_remove_one_cluster() {
    for forward in [true,false] {
        let mut d = Draft::default();
        d.edit(None, "a👨‍💻z", false, None);
        d.selection = d.bytes(3..3);
        assert_eq!(d.selection, 5..5); // After the first emoji, before the ZWJ.
        if forward { d.delete_forward(); } else { d.backspace(); }
        assert_eq!(d.text, "az");
        assert_eq!(d.selection, 1..1);
    }
}


#[cfg(test)]
#[test]
fn utf16_fast_ascii_prefix_preserves_mixed_draft_and_clamped_range_semantics() {
    let mut draft = Draft::default();
    let mut text = "a".repeat(512);
    text.push_str("🦀tail");
    draft.paste(text);
    assert_eq!(draft.bytes(500..512), 500..512);
    assert_eq!(draft.bytes(512..513), 512..516);
    assert_eq!(draft.bytes(513..513), 516..516);
    assert_eq!(draft.bytes(usize::MAX..usize::MAX), 520..520);
    draft.edit(Some(513..514), "!", false, None);
    assert_eq!(&draft.text[512..], "!tail");

    draft.selection = 0..draft.text.len();
    draft.paste("b".repeat(512));
    assert_eq!(draft.bytes(500..usize::MAX), 500..512);
    assert_eq!(draft.bytes(usize::MAX..usize::MAX), 512..512);
}


#[cfg(test)]
#[test]
fn mixed_draft_utf16_conversion_crosses_ascii_prefix_without_changing_rounding() {
    let n = 512 * 1024;
    let mut draft = Draft::default();
    draft.paste(format!("{}🦀яZ", " ".repeat(n)));
    assert_eq!(draft.bytes(n - 17..n + 1), n - 17..n + 4);
    assert_eq!(draft.bytes(n + 1..n + 1), n + 4..n + 4);
    assert_eq!(draft.bytes(n + 1..n + 3), n + 4..n + 6);
    assert_eq!(draft.bytes(n + 2..n + 4), n + 4..n + 7);
    assert_eq!(draft.bytes(n + 2..usize::MAX), n + 4..n + 7);
    assert_eq!(draft.bytes(n + 4..n - 1), n + 7..n + 7);
    draft.edit(Some(n + 1..n + 2), "!", false, None);
    assert_eq!(&draft.text[n..], "!яZ");
    assert_eq!(draft.selection, n + 1..n + 1);
}


#[cfg(test)]
#[test]
fn selection_utf16_counts_mixed_prefix_ranges_with_exact_rounding() {
    for size in [0, 255, 256, 257, 4096, 512 * 1024] {
        let text = format!("{}🦀яe\u{301}!", "a".repeat(size));
        let mut draft = Draft::default();
        draft.edit(None, &text, false, None);
        let bounds = [
            0, size.saturating_sub(1), size, size + 4, size + 6,
            size + 7, size + 9, size + 10,
        ];
        for &start in &bounds {
            for &end in &bounds {
                if start > end { continue; }
                let at = text[..start].encode_utf16().count();
                let expected = at..at + text[start..end].encode_utf16().count();
                assert_eq!(draft.utf16(start..end), expected, "range {start}..{end} in size {size}");
            }
        }
    }
}

#[cfg(test)]
mod hardware_selection_deletion_tests {
    use super::*;

    #[test]
    fn hardware_deletion_expands_partial_ime_selections_to_whole_glyphs() {
        let text = "a👨‍💻e\u{301}z";
        for delete in [Draft::backspace, Draft::delete_forward as fn(&mut Draft)] {
            for (units, expected, caret) in [
                (3..5, "ae\u{301}z", 1), // inside emoji: starts after 👨
                (6..7, "a👨‍💻z", "a👨‍💻".len()), // base letter, but not its mark
                (3..7, "az", 1), // partial glyph at both edges
                (1..6, "ae\u{301}z", 1), // whole glyph: keep both neighbors
                (6..8, "a👨‍💻z", "a👨‍💻".len()), // pre-aligned combining sequence
                (0..1, "👨‍💻e\u{301}z", 0),
            ] {
                let mut draft = Draft::default();
                draft.edit(None, text, false, None);
                draft.selection = draft.bytes(units.clone());
                let revision = draft.text_revision();
                delete(&mut draft);
                assert_eq!(draft.text, expected, "UTF-16 selection {units:?}");
                assert_eq!(draft.selection, caret..caret);
                assert_eq!(draft.text_revision(), revision + 1);
            }
        }
    }

    #[test]
    fn hardware_deletion_keeps_active_composition_as_the_edit_target() {
        let mut draft = Draft::default();
        draft.edit(None, "a👨‍💻e\u{301}z", false, None);
        draft.edit(Some(0..1), "x", true, None);
        draft.selection = draft.bytes(3..5);
        draft.backspace();
        assert_eq!(draft.text, "👨‍💻e\u{301}z");
        assert_eq!(draft.selection, 0..0);
        assert!(draft.marked.is_none());
    }
}
