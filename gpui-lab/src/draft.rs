//! GPUI lays out UTF-8 bytes. Android's InputConnection edits UTF-16 ranges.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Draft {
    pub text: String,
    pub selection: Range<usize>,
    pub marked: Option<Range<usize>>,
    text_revision: u64,
}

fn from_utf16(text: &str, units: Range<usize>) -> Range<usize> {
    let mut offset = 0;
    let mut start = None;
    for (byte, ch) in text.char_indices() {
        if offset >= units.start {
            start.get_or_insert(byte);
        }
        if offset >= units.end.max(units.start) {
            return start.unwrap_or(byte)..byte;
        }
        offset += ch.len_utf16();
    }
    start.unwrap_or(text.len())..text.len()
}

impl Draft {
    pub fn text_revision(&self) -> u64 {
        self.text_revision
    }

    pub fn bytes(&self, range: Range<usize>) -> Range<usize> {
        from_utf16(&self.text, range)
    }
    pub fn utf16(&self, range: Range<usize>) -> Range<usize> {
        let at = self.text[..range.start].encode_utf16().count();
        at..at + self.text[range].encode_utf16().count()
    }
    pub fn edit(
        &mut self,
        range: Option<Range<usize>>,
        new: &str,
        composing: bool,
        cursor: Option<Range<usize>>,
    ) {
        let replace = range
            .map(|r| self.bytes(r))
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection.clone());
        let start = replace.start;
        let end = start + new.len();
        if &self.text[replace.clone()] != new {
            self.text.replace_range(replace, new);
            self.text_revision = self.text_revision.wrapping_add(1);
        }
        self.marked = (composing && !new.is_empty()).then_some(start..end);
        self.selection = cursor
            .map(|offset| {
                let local = from_utf16(new, offset);
                start + local.start..start + local.end
            })
            .unwrap_or(end..end);
    }
    pub fn backspace(&mut self) {
        if self.selection.is_empty() && self.marked.is_none() {
            self.selection.start = self.text[..self.selection.start]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i);
        }
        self.edit(None, "", false, None);
    }
}

// Expand on word boundaries in either direction. A long press on punctuation
// should still select something, including when it lands at the very end.
pub fn words(text: &str, first: usize, last: usize) -> Range<usize> {
    let limit = text.len().saturating_sub(1);
    let (a, b) = (first.min(last).min(limit), first.max(last).min(limit));
    // A word boundary always follows LF, including the CRLF case.
    // Start at that known boundary without changing Unicode segmentation.
    // Searching for it is bounded even in one enormous unbroken line.
    const LOOKBEHIND: usize = 4096;
    let start_at = if a >= LOOKBEHIND {
        let lo = text.floor_char_boundary(a - LOOKBEHIND);
        let hi = text.floor_char_boundary(a);
        text[lo..hi].rfind('\n').map_or(0, |i| lo + i + 1)
    } else {
        0
    };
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
    fn drag_selects_whole_words_in_both_directions() {
        let s = "Вот мой текст";
        assert_eq!(&s[words(s, 9, 9)], "мой");
        assert_eq!(&s[words(s, usize::MAX, 9)], "мой текст");
        assert_eq!(&s[words(s, 9, 20)], "мой текст");
    }
}
