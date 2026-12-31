//! GPUI lays out UTF-8 bytes. Android's InputConnection edits UTF-16 ranges.
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Default)]
pub struct Draft {
    pub text: String,
    // Always sorted byte offsets. Only the direction decides which end moves.
    pub selection: Range<usize>,
    pub(crate) reversed: bool,
    #[cfg(target_os = "android")]
    pub(crate) ime_token: std::cell::Cell<u64>,
    pub marked: Option<Range<usize>>,
    text_revision: u64,
}

// Inspect long ASCII runs in batches inside is_ascii. Locate the byte
// within the first mixed full block without revisiting every byte.
fn ascii_prefix(bytes: &[u8]) -> usize {
    if bytes.len() >= 4 * 1024 {
        return ascii_prefix_bulk(bytes);
    }
    ascii_prefix_blocks(bytes)
}

#[inline(never)]
fn ascii_prefix_bulk(bytes: &[u8]) -> usize {
    const LARGE: usize = 1024;
    let (blocks, tail) = bytes.as_chunks::<LARGE>();
    if let Some(block) = blocks.iter().position(|block| !block.is_ascii()) {
        return block * LARGE + ascii_prefix_blocks(&blocks[block]);
    }
    blocks.len() * LARGE + ascii_prefix_blocks(tail)
}

fn ascii_prefix_blocks(bytes: &[u8]) -> usize {
    const BLOCK: usize = 256;
    for (block, chunk) in bytes.chunks(BLOCK).enumerate() {
        if !chunk.is_ascii() {
            let prefix = if let Some(full) = chunk.first_chunk::<BLOCK>() {
                first_non_ascii_word(full)
            } else {
                chunk.iter().position(|byte| !byte.is_ascii()).unwrap()
            };
            return block * BLOCK + prefix;
        }
    }
    bytes.len()
}

#[inline(never)]
fn first_non_ascii_word(block: &[u8; 256]) -> usize {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (words, _) = block.as_chunks::<8>();
    for (i, word) in words.iter().enumerate() {
        // Little-endian assigns the least significant set bit to the
        // first non-ASCII byte, regardless of the machine's byte order.
        let high = u64::from_le_bytes(*word) & HIGH;
        if high != 0 {
            return i * 8 + high.trailing_zeros() as usize / 8;
        }
    }
    block.len()
}

fn utf16_len(text: &str) -> usize {
    if text.len() < 64 {
        return text.encode_utf16().count();
    }
    let bytes = text.as_bytes();
    if bytes.len() >= 256 {
        return utf16_len_batches(bytes);
    }
    utf16_len_words(bytes)
}

#[inline(never)]
fn utf16_len_words(bytes: &[u8]) -> usize {
    // A valid UTF-8 slice contributes one UTF-16 unit per leading byte
    // (including ASCII), plus one per four-byte scalar. A scalar may
    // straddle two words: only its leading byte changes these counts.
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (words, tail) = bytes.as_chunks::<8>();
    let whole = words.iter().fold(0, |units, word| {
        let w = u64::from_ne_bytes(*word);
        let pairs = w & (w << 1);
        // The high bit marks a leader (anything but 10......).
        // A four-byte leader has two adjacent pairs of ones, 1111....
        // Mark its extra unit in the next bit down so the two sets can
        // use one population count without overlapping.
        let leads = (!w | pairs) & HIGH;
        let extra = ((pairs >> 1) & (pairs << 1)) & (HIGH >> 1);
        units + (leads | extra).count_ones() as usize
    });
    whole + tail.iter().map(|&b| {
        usize::from(b & 0xc0 != 0x80) + usize::from(b >= 0xf0)
    }).sum::<usize>()
}

// Reporting the current byte selection to InputConnection need not count
// every UTF-8 leader again after a short non-ASCII header in a large paste.
// Small reports and UTF-16-to-byte edit conversion keep their old paths.
fn utf16_report_len(text: &str) -> usize {
    if text.len() >= 8 * 1024 {
        return utf16_report_long_len(text);
    }
    utf16_len(text)
}

#[inline(never)]
fn utf16_report_long_len(mut text: &str) -> usize {
    const BLOCK: usize = 2 * 1024;
    let mut units = 0;
    while text.len() >= BLOCK {
        let (block, remaining) = text.split_at(text.floor_char_boundary(BLOCK));
        units += if block.is_ascii() {
            block.len()
        } else {
            utf16_len_batches(block.as_bytes())
        };
        text = remaining;
    }
    units + utf16_len(text)
}

#[inline(never)]
fn utf16_len_batches(bytes: &[u8]) -> usize {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    const BYTE_SUM: u64 = 0x0101_0101_0101_0101;
    let (chunks, tail) = bytes.as_chunks::<64>();
    let mut units = 0;
    for chunk in chunks {
        let (words, _) = chunk.as_chunks::<8>();
        let mut lanes = 0;
        for word in words {
            let w = u64::from_ne_bytes(*word);
            let pairs = w & (w << 1);
            let leads = ((!w | pairs) & HIGH) >> 7;
            let extra = (((pairs >> 1) & (pairs << 1)) & (HIGH >> 1)) >> 6;
            lanes += leads + extra;
        }
        // At most eight words contribute 0, 1 or 2 per byte lane.
        // Neither a lane nor the horizontal 64-byte sum can carry.
        units += (lanes.wrapping_mul(BYTE_SUM) >> 56) as usize;
    }
    // Byte chunks may split a scalar. Both counters count only its lead.
    units + utf16_len_words(tail)
}

const SKIP_UTF8_BYTES: usize = 512;
// The initial skip needs enough distance to amortize entering the block
// counter; a smaller remainder can still be skipped once there.
const MIN_SKIP_UTF8_UNITS: usize = 256;

#[inline(never)]
fn skip_utf8_blocks(
    text: &str, mut byte: usize, mut units: usize, target: usize,
) -> (usize, usize) {
    // UTF-16 length never exceeds UTF-8 byte length. A bounded block whose
    // entire byte length fits before the requested position cannot cross
    // it (including a position inside a surrogate pair).
    while target.saturating_sub(units) >= SKIP_UTF8_BYTES && byte < text.len() {
        let end = text.floor_char_boundary((byte + SKIP_UTF8_BYTES).min(text.len()));
        let block = &text[byte..end];
        // A mixed draft often has long ASCII runs after the first Unicode
        // scalar. A proven full ASCII block has one UTF-16 unit per byte.
        units += if block.len() == SKIP_UTF8_BYTES && block.is_ascii() {
            SKIP_UTF8_BYTES
        } else {
            utf16_len(block)
        };
        byte = end;
    }
    // A far caret can still leave hundreds of units for the scalar walk.
    // Below the full block size, the remaining unit count itself bounds a
    // smaller byte block. Keep the scalar walk for actual rounding.
    const TAIL_BYTES: usize = 96;
    while text.len() - byte >= TAIL_BYTES {
        let remaining = target.saturating_sub(units);
        if remaining < TAIL_BYTES {
            break;
        }
        let end = text.floor_char_boundary(byte.saturating_add(remaining).min(text.len()));
        units += utf16_len(&text[byte..end]);
        byte = end;
    }
    (byte, units)
}

#[inline]
fn from_utf16_ranges(
    text: &str,
    units: Range<usize>,
    editing: bool,
) -> (Range<usize>, Range<usize>) {
    // Before the first non-ASCII byte, UTF-16 units and UTF-8 offsets
    // agree. Only inspect the requested prefix, even in a mixed draft.
    let end = units.end.max(units.start).min(text.len());
    let prefix = if end >= 256 {
        let prefix = ascii_prefix(&text.as_bytes()[..end]);
        if prefix == end {
            let range = units.start.min(end)..end;
            return (range.clone(), range);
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
    // A near caret uses the existing single scalar walk. A wide selection
    // (e.g. Android's get-text, select-all or replace) only needs scalar
    // rounding near its endpoints; its middle has no visible boundary.
    const WIDE: usize = 4 * SKIP_UTF8_BYTES;
    if stop - units.start >= WIDE && text.len() - prefix >= WIDE {
        return wide_utf16_range(text, prefix, units.start..stop, cover_start);
    }
    let (scan_start, mut offset) = if units.start.saturating_sub(prefix) >= MIN_SKIP_UTF8_UNITS {
        skip_utf8_blocks(text, prefix, prefix, units.start)
    } else {
        (prefix, prefix)
    };
    let mut start = (units.start < prefix).then_some((units.start, units.start));
    for (relative, ch) in text[scan_start..].char_indices() {
        let byte = scan_start + relative;
        let next = offset + ch.len_utf16();
        if start.is_none() && (offset >= units.start || (cover_start && next > units.start)) {
            start = Some((byte, offset));
        }
        if offset >= stop {
            let (byte_start, unit_start) = start.unwrap_or((byte, offset));
            return (byte_start..byte, unit_start..offset);
        }
        offset = next;
    }
    let (byte_start, unit_start) = start.unwrap_or((text.len(), offset));
    (byte_start..text.len(), unit_start..offset)
}

fn scalar_utf16_position(
    text: &str, byte: usize, mut units: usize, target: usize, cover: bool,
) -> (usize, usize) {
    for (relative, ch) in text[byte..].char_indices() {
        let next = units + ch.len_utf16();
        if units >= target || (cover && next > target) {
            return (byte + relative, units);
        }
        units = next;
    }
    (text.len(), units)
}

#[cold]
#[inline(never)]
fn wide_utf16_range(
    text: &str, prefix: usize, target: Range<usize>, cover_start: bool,
) -> (Range<usize>, Range<usize>) {
    let start = (target.start < prefix).then_some(target.start);
    let (byte, offset) = if target.start.saturating_sub(prefix) >= MIN_SKIP_UTF8_UNITS {
        skip_utf8_blocks(text, prefix, prefix, target.start)
    } else {
        (prefix, prefix)
    };
    let (byte, units) = if start.is_some() {
        (byte, offset)
    } else {
        scalar_utf16_position(text, byte, offset, target.start, cover_start)
    };
    let start_byte = start.unwrap_or(byte);
    let start_units = start.unwrap_or(units);
    // Preserve the first endpoint before skipping blocks towards the
    // second. Resume with the UTF-16 count at this actual scalar boundary,
    // not at the requested offset (which can split a surrogate pair).
    let (byte, units) = skip_utf8_blocks(text, byte, units, target.end);
    let (end, end_units) = scalar_utf16_position(text, byte, units, target.end, false);
    (start_byte..end, start_units..end_units)
}

fn from_utf16(text: &str, units: Range<usize>, editing: bool) -> Range<usize> {
    // A full byte-only selection need not rescan a pasted draft: its
    // UTF-16 length cannot exceed its UTF-8 byte length. Keep nonzero
    // starts and reported UTF-16 coordinates on the original path.
    if units.start == 0 && units.end >= text.len() {
        return 0..text.len();
    }
    if text.len() >= 8 * 1024 && units.end >= text.len() {
        return utf16_tail_bytes(text, units.start, editing);
    }
    from_utf16_ranges(text, units, editing).0
}

#[cold]
#[inline(never)]
fn utf16_tail_bytes(text: &str, start: usize, editing: bool) -> Range<usize> {
    let end = text.len();
    // The requested end is at or past this UTF-8 length, which bounds
    // the complete UTF-16 length. A byte-only range need not count the
    // remaining UTF-16 units, including on a stale selection past EOF.
    if start >= end {
        return end..end;
    }
    // An edit covers the full first scalar; keep a nonempty request
    // for that rounding rule even though we only need its start.
    let through = start + usize::from(editing);
    let (prefix, _) = from_utf16_ranges(text, start..through, editing);
    prefix.start..end
}

// Two printable ASCII scalars always have a grapheme break between
// them. CR/LF, controls and any Unicode edge keep Unicode segmentation.
fn plain_grapheme_byte(byte: u8) -> bool {
    (b' '..=b'~').contains(&byte)
}

const LARGE_REPLACEMENT: usize = 16 * 1024;
const PASTE_PREFIX_BYTES: usize = 4 * 1024;

#[cold]
#[inline(never)]
fn overwrite_large_draft(text: &mut String, replacing: &Range<usize>, new: &str) -> bool {
    if replacing.end != text.len() {
        return overwrite_near_complete_draft(text, replacing, new);
    }
    if replacing.start != 0 {
        // Splice need not stage an iterator when there is no suffix to move.
        text.truncate(replacing.start);
        text.push_str(new);
        return true;
    }
    let old = text.capacity();
    if new.len() <= old {
        text.clear();
    } else {
        let Some(capacity) = old.checked_mul(2).filter(|&n| n <= isize::MAX as usize) else {
            return false;
        };
        if old < LARGE_REPLACEMENT || new.len() - old > old / 2 {
            return false;
        }
        // Keep the same geometric reserve as replace_range for later
        // typing, but don't move the old buffer before overwriting it.
        *text = String::new();
        text.reserve_exact(capacity);
    }
    text.push_str(new);
    true
}

// Large replacements with only a short surviving prefix/suffix can copy
// those edges once instead of driving a byte-by-byte splice. Stack use is
// bounded and ordinary edits still go through the regular replacement.
#[cold]
#[inline(never)]
fn overwrite_near_complete_draft(text: &mut String, replacing: &Range<usize>, new: &str) -> bool {
    const EDGE_BYTES: usize = 4 * 1024;
    let prefix = replacing.start;
    let suffix = &text[replacing.end..];
    let keep = prefix + suffix.len();
    if keep > EDGE_BYTES || replacing.len() < LARGE_REPLACEMENT {
        return false;
    }
    let old = text.capacity();
    let Some(required) = keep.checked_add(new.len()) else { return false };
    let growth = if required > old {
        // Preserve the regular geometric capacity and don't discard the
        // old allocation for an exceptional growth request.
        let Some(cap) = old.checked_mul(2).filter(|&n| n <= isize::MAX as usize) else {
            return false;
        };
        if old < LARGE_REPLACEMENT || required - old > old / 2 {
            return false;
        }
        cap
    } else {
        0
    };

    let mut saved = [0; EDGE_BYTES];
    // These are complete UTF-8 slices; their concatenation stays UTF-8.
    // Only retain the prefix if growing retires its original backing.
    let saved_prefix = if growth == 0 { 0 } else { prefix };
    saved[..saved_prefix].copy_from_slice(&text.as_bytes()[..saved_prefix]);
    let saved_end = saved_prefix + suffix.len();
    saved[saved_prefix..saved_end].copy_from_slice(suffix.as_bytes());
    let saved = std::str::from_utf8(&saved[..saved_end]).expect("copied valid draft edges");

    if growth == 0 {
        text.truncate(prefix);
    } else {
        *text = String::new();
        text.reserve_exact(growth);
        text.push_str(&saved[..saved_prefix]);
    }
    text.push_str(new);
    text.push_str(&saved[saved_prefix..]);
    true
}

fn selection_bytes(text: &str, anchor: usize, head: usize) -> Range<usize> {
    // Outward rounding for non-empty selections, forward for a caret.
    from_utf16(text, anchor.min(head)..anchor.max(head), true)
}

// Android sends the selection and composing region in one transaction.
// On a long draft those nearby ranges share the same expensive prefix.
// Prove a small encompassing UTF-8 slice once, then round both boundaries
// inside it with the existing edit/caret rules.
#[inline(never)]
fn nearby_composing_ranges(
    text: &str, anchor: usize, head: usize, mark_start: usize, mark_end: usize,
) -> Option<(Range<usize>, Range<usize>)> {
    const SHARED_PREFIX_UNITS: usize = 8 * 1024;
    const MAX_LOCAL_UNITS: usize = 1024;
    let start = anchor.min(head).min(mark_start).min(mark_end);
    let end = anchor.max(head).max(mark_start).max(mark_end);
    if start < SHARED_PREFIX_UNITS || end - start > MAX_LOCAL_UNITS {
        return None;
    }
    let (bytes, units) = from_utf16_ranges(text, start..end, true);
    let slice = &text[bytes.clone()];
    let local = |a: usize, b: usize| {
        let range = selection_bytes(slice, a.saturating_sub(units.start), b.saturating_sub(units.start));
        bytes.start + range.start..bytes.start + range.end
    };
    Some((local(anchor, head), local(mark_start, mark_end)))
}

impl Draft {
    pub(crate) fn select_utf16(&mut self, anchor: usize, head: usize) {
        self.selection = selection_bytes(&self.text, anchor, head);
        self.reversed = anchor > head && !self.selection.is_empty();
    }

    pub(crate) fn head(&self) -> usize {
        if self.reversed { self.selection.start } else { self.selection.end }
    }

    pub(crate) fn extend_selection(&mut self, forward: bool) {
        let anchor = if self.reversed { self.selection.end } else { self.selection.start };
        let head = self.adjacent_grapheme(self.head(), forward);
        self.selection = anchor.min(head)..anchor.max(head);
        self.reversed = head < anchor;
        self.marked = None;
    }

    // One complete EditText transaction. Only the first seven separators are
    // protocol; arbitrary user text (including colons and NUL) follows.
    pub(crate) fn apply_proxy_edit(&mut self, token: u64, event: &str) -> bool {
        if self.text.len() >= 8 * 1024 {
            self.proxy_transaction::<true>(token, event)
        } else {
            self.proxy_transaction::<false>(token, event)
        }
    }

    #[inline(never)]
    fn proxy_transaction<const PAIR: bool>(&mut self, token: u64, event: &str) -> bool {
        let mut parts = event.splitn(8, ':');
        let mut number = || parts.next()?.parse::<u64>().ok();
        let (Some(id), Some(anchor), Some(head), Some(start), Some(end), Some(a), Some(b)) =
            (number(), number(), number(), number(), number(), number(), number()) else { return false };
        let Some(text) = parts.next() else { return false };
        if token == 0 || id != token || a > b || b > self.text.len() as u64 {
            return false;
        }
        if a != b || !text.is_empty() {
            self.edit(Some(a as usize..b as usize), text, false, None);
        }
        if PAIR && start < end && self.text.len() >= 8 * 1024
            && self.apply_nearby_composing_ranges(
                anchor as usize, head as usize, start as usize, end as usize,
            )
        {
            return true;
        }
        self.select_utf16(anchor as usize, head as usize);
        self.marked = (start < end).then(|| selection_bytes(&self.text, start as usize, end as usize))
            .filter(|r| !r.is_empty());
        true
    }

    #[cold]
    #[inline(never)]
    fn apply_nearby_composing_ranges(
        &mut self, anchor: usize, head: usize, start: usize, end: usize,
    ) -> bool {
        let Some((selection, marked)) = nearby_composing_ranges(&self.text, anchor, head, start, end) else {
            return false;
        };
        self.reversed = anchor > head && !selection.is_empty();
        self.selection = selection;
        self.marked = (!marked.is_empty()).then_some(marked);
        true
    }

    pub fn text_revision(&self) -> u64 {
        self.text_revision
    }

    pub fn bytes(&self, range: Range<usize>) -> Range<usize> {
        from_utf16(&self.text, range, false)
    }
    /// Get an IME query's borrowed UTF-8 text and the UTF-16 range after
    /// rounding/clamping. Both offsets are already known during the walk.
    pub(crate) fn text_for_utf16(&self, range: Range<usize>) -> (&str, Range<usize>) {
        let (bytes, actual) = from_utf16_ranges(&self.text, range, false);
        (&self.text[bytes], actual)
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
        let before = unicode_at + utf16_report_len(&self.text[unicode_at..range.start]);
        let selected_ascii = prefix.saturating_sub(range.start);
        let selected_unicode = utf16_report_len(&self.text[prefix.max(range.start)..range.end]);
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
            if new.len() < LARGE_REPLACEMENT || !overwrite_large_draft(&mut self.text, &replace, new) {
                self.text.replace_range(replace, new);
            }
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
        self.reversed = cursor.as_ref().is_some_and(|r| r.start > r.end);
        self.selection = cursor
            .map(|offset| {
                // Composition cursors are queries into the replacement text,
                // not edits. Preserve forward rounding inside a surrogate pair.
                let local = from_utf16(new, offset.start.min(offset.end)..offset.start.max(offset.end), false);
                start + local.start..start + local.end
            })
            .unwrap_or(end..end);
    }
    pub fn paste(&mut self, mut text: String) {
        self.reversed = false;
        let replaced = self.marked.as_ref().unwrap_or(&self.selection);
        if replaced.start != 0 || replaced.end != self.text.len() {
            // A large paste at the front only needs the small remaining
            // suffix. Grow the clipboard buffer exactly and append that
            // suffix instead of growing the old draft while both are live.
            if replaced.start == 0
                && text.len() >= 16 * 1024
                && let Some(suffix) = self.text.get(replaced.end..)
                && suffix.len() <= 4 * 1024
                && let Some(total) = text.len().checked_add(suffix.len())
                && self.text.capacity() < total
                && text.capacity() <= total
            {
                let caret = text.len();
                text.reserve_exact(suffix.len());
                text.push_str(suffix);
                self.text = text;
                self.text_revision = self.text_revision.wrapping_add(1);
                self.marked = None;
                self.selection = caret..caret;
                return;
            }
            // A long, exact-size clipboard replacing a suffix already
            // owns most of the final draft. Do not grow the old draft
            // alongside it when only a short prefix needs to survive.
            let old_capacity = self.text.capacity();
            if old_capacity >= 512 * 1024
                && replaced.end == self.text.len()
                && replaced.start <= PASTE_PREFIX_BYTES
                && self.text.is_char_boundary(replaced.start)
                && text.capacity() == text.len()
                && let Some(total) = replaced.start.checked_add(text.len())
                && total > old_capacity && total - old_capacity <= old_capacity / 2
                && let Some(capacity) = old_capacity.checked_mul(2).filter(|&n| n <= isize::MAX as usize)
            {
                self.paste_large_tail(text, replaced.start, capacity);
                return;
            }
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

    #[cold]
    #[inline(never)]
    fn paste_large_tail(&mut self, mut text: String, prefix: usize, capacity: usize) {
        let mut saved = [0; PASTE_PREFIX_BYTES];
        saved[..prefix].copy_from_slice(&self.text.as_bytes()[..prefix]);
        let saved = std::str::from_utf8(&saved[..prefix]).expect("UTF-8 draft prefix");
        self.text = String::new();
        // Preserve the same amortized reserve for subsequent edits.
        text.reserve_exact(capacity - text.len());
        text.insert_str(0, saved);
        self.text = text;
        self.text_revision = self.text_revision.wrapping_add(1);
        self.marked = None;
        self.selection = self.text.len()..self.text.len();
    }

    fn adjacent_grapheme(&self, at: usize, forward: bool) -> usize {
        let bytes = self.text.as_bytes();
        if forward && at < bytes.len() {
            let next = at + 1;
            if plain_grapheme_byte(bytes[at])
                && (next == bytes.len() || plain_grapheme_byte(bytes[next]))
            {
                return next;
            }
        } else if !forward && at > 0 && at <= bytes.len() {
            let prev = at - 1;
            if plain_grapheme_byte(bytes[prev])
                && (prev == 0 || plain_grapheme_byte(bytes[prev - 1]))
            {
                return prev;
            }
        }
        let mut cursor = GraphemeCursor::new(at, self.text.len(), true);
        let boundary = if forward {
            cursor.next_boundary(&self.text, 0)
        } else {
            cursor.prev_boundary(&self.text, 0)
        };
        boundary.ok().flatten().unwrap_or(at)
    }

    fn inside_grapheme(&self, at: usize) -> bool {
        let bytes = self.text.as_bytes();
        if at == 0 || at == bytes.len()
            || (at < bytes.len() && plain_grapheme_byte(bytes[at - 1]) && plain_grapheme_byte(bytes[at]))
        {
            return false;
        }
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
        self.reversed = false;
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

// LF and ASCII space before an ASCII letter/digit are cheap restart
// points. A space also starts or extends a WSegSpace segment for the
// Unicode iterator. Its next observed boundary is safe even when the
// space belongs to a longer run on the left.
fn word_restart(text: &str, at: usize) -> usize {
    const UNICODE_SPACE_PROBES: usize = 8;
    if at < WORD_LOOKBEHIND {
        return 0;
    }
    let lo = text.floor_char_boundary(at - WORD_LOOKBEHIND);
    let hi = text.floor_char_boundary(at);
    let before = &text.as_bytes()[lo..hi];
    if before.last() == Some(&b'\n') {
        return hi;
    }

    const UNICODE_PROBE_BYTES: usize = 128;
    let mut probes = 0;
    for (i, pair) in before.windows(2).enumerate().rev() {
        match pair[0] {
            b'\n' => return lo + i + 1,
            b' ' if pair[1].is_ascii_alphanumeric() => return lo + i + 1,
            b' ' if !pair[1].is_ascii() && probes < UNICODE_SPACE_PROBES => {
                // ' ' is always a scalar boundary. Let the existing Unicode
                // iterator, not script guesses, handle WSegSpace, format,
                // combining and ZWJ cases. Try one bounded fragment, then
                // only a single following scalar for earlier candidates.
                let start = lo + i;
                let cap = if probes == 0 {
                    text.floor_char_boundary(hi.min(start + UNICODE_PROBE_BYTES))
                } else {
                    text.ceil_char_boundary(start + 2)
                };
                probes += 1;
                let slice = &text[start..cap];
                if let Some(first) = slice.split_word_bounds().next()
                    && first.len() < slice.len()
                {
                    // A boundary at the truncated end is not evidence.
                    return start + first.len();
                }
            }
            _ => {}
        }
    }
    0
}

#[inline]
fn selection_word_restart(text: &str, at: usize) -> usize {
    if at < WORD_LOOKBEHIND {
        return 0;
    }
    let boundary = word_restart(text, at);
    if boundary == 0 {
        compact_word_restart(text.as_bytes(), at)
    } else {
        boundary
    }
}

#[cold]
#[inline(never)]
fn compact_word_restart(bytes: &[u8], at: usize) -> usize {
    // Only try this for a long prefix with no ordinary restart. Look near
    // the caret for a separator in a compact path or source line, without
    // another full scan if the input really is one long word.
    const PROBE: usize = 64;
    let start = at.saturating_sub(PROBE);
    for (i, pair) in bytes[start..at].windows(2).enumerate().rev() {
        // Word_Break=Other cannot join an ASCII letter/digit to the left.
        // Period, colon, quotes and other joiners stay with the Unicode walk.
        if matches!(pair[0], b'\t' | b'(' | b')' | b'/' | b'=' | b'[' | b'\\' | b']' | b'{' | b'}')
            && pair[1].is_ascii_alphanumeric()
        {
            return start + i + 1;
        }
    }
    if bytes.get(at).is_some_and(|byte| !byte.is_ascii()) {
        return nearby_ideographic_punctuation(bytes, at);
    }
    0
}

#[cold]
#[inline(never)]
fn nearby_ideographic_punctuation(bytes: &[u8], at: usize) -> usize {
    // UTF-8 lead byte E3 cannot be inside another scalar. 、 and 。
    // are Word_Break=Other and not Extended_Pictographic, so it is safe
    // to restart at them even after a ZWJ or a combining mark. Continue
    // with the complete Unicode iterator to their right; numeric joiners
    // and any punctuation not proved here stay on the old path.
    let start = at.saturating_sub(64);
    let end = at.saturating_add(3).min(bytes.len());
    bytes[start..end]
        .windows(3)
        .rposition(|word| matches!(word, [0xe3, 0x80, 0x81 | 0x82]))
        .map_or(0, |offset| start + offset)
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

// ASCII letters and digits form one word between ASCII spaces/newlines
// (or a true text edge). Don't guess at punctuation or other Unicode word
// boundaries, and keep rejections of huge identifiers cheap.
#[inline]
fn space_delimited_ascii_word(bytes: &[u8], at: usize) -> Option<Range<usize>> {
    const PROBE: usize = 48;
    let left = &bytes[..at];
    let right = &bytes[at + 1..];
    let start = match left.iter().rev().take(PROBE).position(|b| !b.is_ascii_alphanumeric()) {
        Some(n) if matches!(left[at - 1 - n], b' ' | b'\n') => at - n,
        None if left.len() <= PROBE => 0,
        _ => return None,
    };
    let end = match right.iter().take(PROBE).position(|b| !b.is_ascii_alphanumeric()) {
        Some(n) if matches!(right[n], b' ' | b'\n') => at + 1 + n,
        None if right.len() <= PROBE => bytes.len(),
        _ => return None,
    };
    Some(start..end)
}

// Basic Han uses a three-byte UTF-8 scalar starting E4..E9. A touch
// index can also point at its continuation byte.
fn possible_han_byte(byte: u8) -> bool {
    matches!(byte, 0x80..=0xbf | 0xe4..=0xe9)
}

fn basic_han(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

fn isolated_han_word(text: &str, at: usize) -> Option<Range<usize>> {
    let start = text.floor_char_boundary(at);
    let ch = text[start..].chars().next().filter(|&ch| basic_han(ch))?;
    let end = start + ch.len_utf8();
    // The pinned Unicode word tables classify basic Han as Other, not
    // Extended_Pictographic. Two adjacent Han scalars have a boundary.
    // Any other neighbor (including a variation selector, combining mark
    // or ZWJ) can use the ordinary Unicode walk instead.
    if (start != 0 && !text[..start].chars().next_back().is_some_and(basic_han))
        || (end != text.len() && !text[end..].chars().next().is_some_and(basic_han))
    {
        return None;
    }
    Some(start..end)
}

#[inline(never)]
fn han_selection(text: &str, a: usize, b: usize) -> Option<Range<usize>> {
    let first = isolated_han_word(text, a)?;
    if b < first.end {
        return Some(first);
    }
    Some(first.start..isolated_han_word(text, b)?.end)
}

// Expand on word boundaries in either direction. A long press on punctuation
// should still select something, including when it lands at the very end.
pub fn words(text: &str, first: usize, last: usize) -> Range<usize> {
    let limit = text.len().saturating_sub(1);
    let (a, b) = (first.min(last).min(limit), first.max(last).min(limit));
    let bytes = text.as_bytes();
    if bytes.get(b).is_some_and(u8::is_ascii_alphanumeric)
        && bytes[a].is_ascii_alphanumeric()
        && let Some(first) = space_delimited_ascii_word(bytes, a)
    {
        if b < first.end {
            return first;
        }
        if let Some(last) = space_delimited_ascii_word(bytes, b) {
            return first.start..last.end;
        }
    }
    if b >= WORD_LOOKBEHIND
        && possible_han_byte(bytes[a])
        && possible_han_byte(bytes[b])
        && let Some(selected) = han_selection(text, a, b)
    {
        return selected;
    }
    let start_at = selection_word_restart(text, a);
    if b - a >= WORD_LOOKBEHIND {
        let end_at = selection_word_restart(text, b);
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
    fn basic_han_long_drag_preserves_default_unicode_boundaries() {
        let source: String = (0x4e00..=0x9fff).map(|n| char::from_u32(n).unwrap()).collect();
        let mut samples = source.split_word_bound_indices();
        for (i, (start, text)) in samples.by_ref().enumerate() {
            assert_eq!((start, text.len()), (i * 3, 3));
            assert_eq!(words(&source, start + 1, start + 2), start..start + 3);
        }
        assert_eq!(words(&source, source.len(), 13), 12..source.len());
        let mut mixed = "汉字阅读".repeat(400);
        let start = mixed.len();
        mixed.push_str("中\u{e0100}文");
        assert_eq!(words(&mixed, start, start), start..start + 7);
    }

    #[test]
    fn ideographic_punctuation_restarts_without_splitting_following_unicode() {
        let base = "複数の言語を使えるテキスト表示".repeat(120);
        for punctuation in ['、', '。'] {
            let text = format!("{base}👩\u{200d}{punctuation}\u{0301}日本語");
            let at = text.find(punctuation).unwrap();
            assert_eq!(compact_word_restart(text.as_bytes(), at + 1), at);
            assert_eq!(words(&text, at + 1, at + 2), at..at + punctuation.len_utf8() + 2);
        }
        let numeric = format!("{base}１，２");
        let at = numeric.find('，').unwrap();
        assert_eq!(compact_word_restart(numeric.as_bytes(), at), 0);
        assert_eq!(words(&numeric, at, at), base.len()..numeric.len());
    }

    #[test]
    fn long_compact_words_restart_after_proven_ascii_separators() {
        let prefix = "internal".repeat(550);
        for separator in ['\t', '(', ')', '/', '=', '[', '\\', ']', '{', '}'] {
            let text = format!("{prefix}{separator}module.version");
            let begin = prefix.len() + separator.len_utf8();
            assert_eq!(selection_word_restart(&text, begin + 3), begin);
            assert_eq!(words(&text, begin + 3, begin + 10), begin..text.len());
        }
        for joined in [".", "_", "'", ":", ",", ";"] {
            let text = format!("{prefix}{joined}suffix");
            assert_eq!(selection_word_restart(&text, text.len() - 1), 0);
        }
        let text = format!("{prefix}/a\u{301}b");
        assert_eq!(words(&text, prefix.len() + 2, text.len()), prefix.len() + 1..text.len());
    }

    #[test]
    fn byte_only_tail_selection_keeps_query_and_edit_rounding_distinct() {
        let text = "a🐾".to_owned() + &"内容 🧪".repeat(5000);
        let end = text.len();
        assert_eq!(from_utf16(&text, 2..end, false), 5..end);
        assert_eq!(from_utf16(&text, 2..end, true), 1..end);
        assert_eq!(from_utf16(&text, (end + 1)..end, true), end..end);
        assert_eq!(from_utf16(&text, usize::MAX..usize::MAX, false), end..end);
    }

    #[test]
    fn partial_utf8_blocks_keep_surrogate_rounding_and_actual_query_range() {
        let mut draft = Draft::default();
        draft.paste("汉".repeat(408) + "🙂" + &"🍵界".repeat(219));
        let before = draft.text.clone();
        let emoji = 408 * 3..408 * 3 + 4;
        assert_eq!(from_utf16_ranges(&before, 409..410, true), (emoji.clone(), 408..410));
        assert_eq!(draft.text_for_utf16(409..410), ("", 410..410));
        assert_eq!(draft.text_for_utf16(408..411), ("🙂🍵", 408..412));
        draft.edit(Some(409..410), "好", false, None);
        assert_eq!(draft.text, before[..emoji.start].to_owned() + "好" + &before[emoji.end..]);
        assert_eq!(draft.selection, 408 * 3 + 3..408 * 3 + 3);
    }

    #[test]
    fn long_ascii_blocks_after_unicode_preserve_utf16_positions() {
        for n in [255, 256, 257, 511, 512, 513, 2048] {
            let ascii = "a".repeat(n);
            assert_eq!(utf16_len(&ascii), n);
            let late_unicode = format!("{ascii}𠮷");
            assert_eq!(utf16_len(&late_unicode), n + 2);
            let text = format!("🧪{ascii}{ascii}終");
            let mut draft = Draft::default();
            draft.text = text;
            assert_eq!(draft.bytes(n + 1..2 * n + 2), n + 3..2 * n + 4);
            assert_eq!(draft.utf16(4..n + 4), 2..n + 2);
        }
    }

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
    fn queried_text_and_actual_units_match_the_two_conversions() {
        for text in [
            String::new(),
            "ascii only".repeat(40),
            "x".repeat(255) + "🦀e\u{301} বাংলা",
            "x".repeat(257) + "🦀\u{200d}🛠я",
            "я🦀e\u{301}💧".repeat(100),
        ] {
            let draft = Draft { text, ..Draft::default() };
            let len = draft.text.encode_utf16().count();
            let units = [0, 1, 2, 3, 4, 253, 254, 255, 256, 257, 258, 259,
                len.saturating_sub(1), len, len + 1, usize::MAX];
            for a in units {
                for b in units {
                    let bytes = draft.bytes(a..b);
                    assert_eq!(
                        draft.text_for_utf16(a..b),
                        (&draft.text[bytes.clone()], draft.utf16(bytes)),
                        "{a}..{b}, UTF-16 length {len}",
                    );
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
    fn overwriting_a_large_draft_keeps_caret_and_ordinary_growth() {
        let mut draft = Draft::default();
        draft.paste("a".repeat(LARGE_REPLACEMENT));
        draft.selection = 0..draft.text.len();
        let previous_capacity = draft.text.capacity();
        let revision = draft.text_revision();
        let new = "🙂界".repeat(3_000);
        draft.edit(None, &new, true, Some(1..2));
        assert_eq!(draft.text, new);
        assert_eq!(draft.marked, Some(0..new.len()));
        assert_eq!(draft.selection, 4..4);
        assert_eq!(draft.text_revision(), revision + 1);
        assert_eq!(draft.text.capacity(), 2 * previous_capacity);
        let capacity = draft.text.capacity();
        draft.marked = None;
        draft.selection = new.len()..new.len();
        draft.edit(None, " extra", false, None);
        assert_eq!(draft.text.capacity(), capacity);
        assert_eq!(draft.text, format!("{new} extra"));
        draft.selection = 0..draft.text.len();
        draft.edit(None, &new, false, None);
        assert_eq!(draft.text.capacity(), capacity);
        assert_eq!(draft.selection, new.len()..new.len());
        assert_eq!(draft.text, new);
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
    fn large_front_paste_keeps_suffix_and_the_original_ime_edit_outcome() {
        let text = "Строка с 🦀\n".repeat(2048);
        let first = "выбор 💡";
        let old = format!("{first} e\u{301} и остаток");
        for (selection, marked, end) in [
            (0..0, None, 0),
            (0..first.len(), None, first.len()),
            (old.len()..old.len(), Some(0..first.len()), first.len()),
        ] {
            let mut pasted = Draft {
                text: old.clone(), selection: selection.clone(), marked: marked.clone(),
                text_revision: u64::MAX, ..Draft::default()
            };
            let mut edited = Draft {
                text: old.clone(), selection, marked,
                text_revision: u64::MAX, ..Draft::default()
            };
            pasted.paste(text.clone());
            edited.edit(None, &text, false, None);
            assert_eq!(pasted.text, edited.text);
            assert_eq!(pasted.selection, text.len()..text.len());
            assert_eq!(pasted.text_revision(), edited.text_revision());
            assert_eq!(pasted.marked, None);
            assert!(pasted.text.ends_with(&old[end..]));
        }
    }

    #[test]
    fn large_owned_tail_paste_matches_borrowed_edit_and_its_growth_reserve() {
        let prefix = "Инструкция 🦀 ";
        let mut previous = String::with_capacity(768 * 1024);
        previous.push_str(prefix);
        previous.push_str(&"o".repeat(650 * 1024));
        let tail = prefix.len()..previous.len();
        let clipboard = "x".repeat(1024 * 1024);
        let mut owned = Draft {
            text: previous, selection: 0..0, marked: Some(tail.clone()),
            text_revision: u64::MAX, ..Draft::default()
        };
        let mut reference = Draft {
            text: String::with_capacity(768 * 1024), selection: tail, marked: None,
            text_revision: u64::MAX, ..Draft::default()
        };
        reference.text.push_str(&owned.text);
        reference.edit(None, &clipboard, false, None);
        owned.paste(clipboard);
        assert_eq!(owned.text, reference.text);
        assert_eq!(owned.text.capacity(), reference.text.capacity());
        assert_eq!(owned.selection, reference.selection);
        assert_eq!(owned.text_revision(), reference.text_revision());
        assert_eq!(owned.marked, None);
        owned.edit(None, "end", false, None);
        assert!(owned.text.ends_with("end"));
        assert_eq!(owned.text.capacity(), reference.text.capacity());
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
    fn wide_byte_only_ranges_keep_eof_and_surrogate_side() {
        let mut draft = Draft::default();
        draft.text = "a🦀b".to_owned() + &"Данные 🧪 ".repeat(4_000);
        let eof = draft.text.len();
        for end in [eof, eof + 1, usize::MAX] {
            assert_eq!(draft.bytes(0..end), 0..eof);
            assert_eq!(draft.bytes(2..end), 5..eof);
            assert_eq!(from_utf16(&draft.text, 2..end, true), 1..eof);
            let (same_text, actual) = draft.text_for_utf16(2..end);
            assert_eq!(same_text, &draft.text[5..]);
            assert_eq!(actual, 3..draft.text.encode_utf16().count());
        }
        draft.edit(Some(2..usize::MAX), "новый", false, None);
        assert_eq!(draft.text, "aновый");
        assert_eq!(draft.selection, 11..11);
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
    fn hardware_navigation_preserves_clusters_next_to_ascii() {
        for (text, at, forward, expected) in [
            ("ab", 1, false, 0),
            ("ab", 1, true, 2),
            ("a\u{301}b", 0, true, 3),
            ("\u{0600}ab", 3, false, 0),
            ("a\r\nb", 1, true, 3),
            ("a👨‍💻b", 1, true, 12),
        ] {
            let mut draft = Draft::default();
            draft.edit(None, text, false, None);
            draft.selection = at..at;
            draft.move_caret(forward);
            assert_eq!(draft.selection, expected..expected, "{text:?}");
            assert_eq!(draft.text, text);
        }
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
    fn unicode_word_restart_checks_real_boundaries_and_keeps_full_range_selection() {
        let body = "длинная строка с несколькими словами ".repeat(600);
        let before = body.len();
        for (tail, valid) in [
            ("язык", true), ("日本語", true), ("🇷🇺", true),
            ("\u{200d}🦀", false), ("\u{0345}я", false), ("\u{200e}я", false), ("\u{2003}я", false),
        ] {
            let text = format!("{body}{tail}");
            assert_eq!(word_restart(&text, text.len()) == before, valid, "{tail:?}");
        }

        let complex = "Русский  также \u{200d}🧑‍💻 и \u{200e}текст \u{2003}с \u{0345}языком 1,234 אב\"ג 🇦🇺🇧🇪 カタカナ";
        let text = format!("{body}{complex}");
        let ranges: Vec<_> = text.split_word_bound_indices().map(|(start, word)| start..start+word.len()).collect();
        let at = |at:usize| ranges.iter().find(|word| word.contains(&at.min(text.len()-1))).unwrap();
        for a in (before - 32)..text.len() {
            for b in [before - 5000, a, (a+17).min(text.len()-1), text.len()] {
                let expected = at(a.min(b)).start..at(a.max(b)).end;
                assert_eq!(words(&text, a, b), expected, "{a}..{b}");
                assert_eq!(words(&text, b, a), expected, "{b}..{a}");
            }
        }
    }

    #[test]
    fn unicode_word_restart_uses_a_proven_boundary_not_the_truncated_end() {
        for tail in ["Русская строка", "λέξη και άλλη", "العربية العربية", "🦀 тесно"] {
            let text = "Кириллица без латиницы ".repeat(600) + tail;
            let at = text.len() - 1;
            let floor = word_restart(&text, at);
            assert!(floor > at - 80, "{tail}");
            assert!(text.split_word_bound_indices().any(|(byte, _)| byte == floor));
            let expected = text.split_word_bound_indices().find(|(byte, word)| {
                *byte <= at && at < *byte + word.len()
            }).map(|(byte, word)| byte..byte + word.len()).unwrap();
            assert_eq!(words(&text, at, at), expected);
        }

        // The last space joins these format characters. No boundary at
        // the probe's artificial end may become the start of the drag.
        let text = "я".repeat(3000) + " \u{200d}🦀";
        let at = text.len() - 1;
        assert_eq!(word_restart(&text, at), 0);

        let text = "я".repeat(3000) + " " + &"\u{301}".repeat(1200);
        assert_eq!(selection_word_restart(&text, text.len() - 1), 0);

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
    fn ascii_drag_endpoints_require_proven_delimiters_and_keep_the_exact_range() {
        fn reference(text: &str, anchor: usize, cursor: usize) -> Range<usize> {
            let limit = text.len().saturating_sub(1);
            let a = anchor.min(cursor).min(limit);
            let b = anchor.max(cursor).min(limit);
            let mut selected = 0..text.len();
            for (start, word) in text.split_word_bound_indices() {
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
        for text in [
            String::new(),
            "alpha beta12 gamma9".into(),
            " \n10a  a2z \nZ89\n".into(),
            "👩\u{200d}🔬e\u{301} abc99 DEF42 \u{2060} 🇧🇷".into(),
            "a-b a_b a.b a:b a'b 1.25 A1a2 a🦀b  a\u{200d}b\r\n".into(),
            format!("{} {} last", "A".repeat(48), "z".repeat(49)),
            format!("abc {} def", "e\u{301}👨\u{200d}🔧\n".repeat(4096)),
        ] {
            let len = text.len();
            let offsets = (0..len.min(115))
                .chain([len / 2, len.saturating_sub(2), len, usize::MAX]);
            for a in offsets.clone() {
                for b in offsets.clone() {
                    assert_eq!(words(&text, a, b), reference(&text, a, b), "{a}..{b}");
                }
            }
        }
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
#[test]
fn wide_selection_and_edit_round_both_surrogate_endpoints() {
    let source = format!("A🦀{}👩B", "中文яe\u{301}".repeat(2050));
    let bytes_before_emoji = source.len() - "👩B".len();
    let units_before_emoji = source[..bytes_before_emoji].encode_utf16().count();
    let requested = 2..units_before_emoji + 1;
    assert_eq!(from_utf16(&source, requested.clone(), false), 5..source.len() - 1);
    assert_eq!(from_utf16(&source, requested.clone(), true), 1..source.len() - 1);
    assert_eq!(from_utf16_ranges(&source, requested.clone(), false).1, 3..units_before_emoji + 2);
    assert_eq!(from_utf16_ranges(&source, requested.clone(), true).1, 1..units_before_emoji + 2);
    let mut draft = Draft { text: source, ..Draft::default() };
    draft.edit(Some(requested), "é", false, None);
    assert_eq!(draft.text, "AéB");
    assert_eq!(draft.selection, 3..3);
    assert_eq!(draft.text_revision(), 1);
}

#[cfg(test)]
#[test]
fn utf16_word_lanes_and_skip_boundaries_match_scalar_coordinates() {
    // Every valid lead length, misalignment through word boundaries,
    // a split surrogate pair, combining marks and a ZWJ sequence.
    let mixture = "\0Aя\u{80}\u{7ff}\u{800}\u{d7ff}\u{e000}\u{ffff}🦀\u{10ffff}👩‍💻e\u{301}";
    for alignment in 0..16 {
        let text = format!("{}{}", "a".repeat(alignment), mixture.repeat(160));
        let mut utf16 = 0;
        let mut boundaries: Vec<_> = text.char_indices().map(|(b, ch)| {
            let pair = (b, utf16);
            utf16 += ch.len_utf16();
            pair
        }).collect();
        boundaries.push((text.len(), utf16));
        let ceil = |wanted| boundaries.get(boundaries.partition_point(|&(_, n)| n < wanted))
            .map_or(text.len(), |&(b, _)| b);
        let floor = |wanted| boundaries[boundaries.partition_point(|&(_, n)| n <= wanted)
            .saturating_sub(1)].0;
        let draft = Draft { text: text.clone(), ..Draft::default() };
        for first in [0, 1, 63, 64, 254, 255, 256, 507, 508, 509, 510, 511,
            512, 513, 514, 1023, 1024, 1025, utf16 - 2, utf16 - 1, utf16, usize::MAX] {
            for last in [first.saturating_sub(1), first, first.saturating_add(1), 2816, usize::MAX] {
                assert_eq!(draft.bytes(first..last), ceil(first)..ceil(first.max(last)));
                let begin = if first < last { floor(first) } else { ceil(first) };
                assert_eq!(from_utf16(&text, first..last, true), begin..ceil(first.max(last)));
            }
        }
        for i in (0..boundaries.len()).step_by(7) {
            let (byte, units) = boundaries[i];
            let (end, end_units) = boundaries[(i + i % 133).min(boundaries.len() - 1)];
            assert_eq!(utf16_len(&text[byte..end]), end_units - units);
            assert_eq!(draft.utf16(byte..end), units..end_units);
        }
    }
}

#[cfg(test)]
#[test]
fn utf16_unit_bits_keep_scalars_straddling_words() {
    for prefix in [0, 7, 15, 31, 55, 61, 62, 63, 64, 65] {
        for scalar in ['🦀', '中', 'я', '\u{10ffff}', 'a', '\0'] {
            for count in [1, 17, 32, 64, 128] {
                let text = "a".repeat(prefix) + &scalar.to_string().repeat(count) + "🧪Z";
                assert_eq!(utf16_len(&text), text.encode_utf16().count());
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

#[cfg(test)]
#[test]
fn large_partial_ime_edit_matches_string_splice_across_growth_and_edge_limits() {
    use unicode_segmentation::UnicodeSegmentation;
    let old_seed = "aЖ🦀文e\u{301} ";
    let new_seed = "новый 🦀 世界; ";
    for (n, new_n, l, r) in [
        (2_048, 1_102, 1, 55),
        (32_768, 25_000, 12, 17),
        (32_768, 45_000, 15, 33),
        (65_536, 80_000, 2_048, 2_048),
        (65_536, 81_000, 2_051, 2_052),
        (65_536, 100_000, 26, 52),
        (65_536, 82_000, 17, 0),
        (65_536, 22_000, 65_536, 0),
        (262_144, 21_000, 37, 139),
        (262_144, 317_000, 56, 93),
    ] {
        let mut old = old_seed.repeat(n / old_seed.len());
        old.extend(std::iter::repeat_n('a', n - old.len()));
        let mut new = new_seed.repeat(new_n / new_seed.len());
        new.extend(std::iter::repeat_n('Z', new_n - new.len()));
        let start = old.floor_char_boundary(l);
        let end = old.ceil_char_boundary(n - r);
        let replaced = start..end;
        let units = old[..start].encode_utf16().count()..old[..end].encode_utf16().count();

        let mut expected = old.clone();
        expected.replace_range(replaced.clone(), &new);
        if new.len() < replaced.len() && expected.capacity() >= 64 * 1024
            && expected.len() <= expected.capacity() / 4
        {
            expected.shrink_to(expected.len().saturating_mul(2).max(4096));
        }
        let local = new.grapheme_indices(true).nth(3).unwrap().0;
        let unit = new[..local].encode_utf16().count();
        for mode in 0..4 {
            let mut draft = Draft {
                text: old.clone(), selection: replaced.clone(), ..Draft::default()
            };
            if mode == 3 {
                draft.paste(new.clone());
                assert_eq!(draft.selection, start + new.len()..start + new.len());
                assert!(draft.marked.is_none());
            } else {
                if mode == 1 {
                    draft.marked = Some(replaced.clone());
                    draft.selection = 0..0;
                }
                draft.edit((mode == 2).then(|| units.clone()), &new, true, Some(unit..unit));
                assert_eq!(draft.selection, start + local..start + local);
                assert_eq!(draft.marked, Some(start..start + new.len()));
            }
            assert_eq!(draft.text, expected, "{n} {new_n} {l} {r} {mode}");
            assert_eq!(draft.text.capacity(), expected.capacity(), "{n} {new_n} {l} {r} {mode}");
            assert_eq!(draft.text_revision(), 1);
        }
    }
}

#[cfg(test)]
#[test]
fn reporting_long_selection_counts_exact_utf16_across_ascii_blocks() {
    let mut draft = Draft::default();
    for unicode in ["🦀", "漢", "я", "e\u{301}", "👩\u{200d}🔧"] {
        for run in [2046, 2047, 2048, 4093, 4096] {
            draft.text = format!("Пролог\n{}{}\n", "x".repeat(run), unicode).repeat(12);
            // Include marks on both sides of tile and route boundaries,
            // with two-, three-, and four-byte UTF-8 scalars nearby.
            for start in [0, 1, 2, 2047, 2048, 2049, 8191, 8192, 8193, draft.text.len() - 1] {
                let a = draft.text.floor_char_boundary(start);
                for end in [a, a + 511, a + 8191, a + 8192, a + 8193, draft.text.len()] {
                    let b = draft.text.floor_char_boundary(end.min(draft.text.len()));
                    let expected = draft.text[..a].encode_utf16().count()
                        ..draft.text[..b].encode_utf16().count();
                    assert_eq!(draft.utf16(a..b), expected, "{unicode:?} run {run} {a}..{b}");
                }
            }
        }
    }
    draft.text = "opened plain text ".repeat(3000) + &"🦀 + λ\u{0301} ".repeat(1800);
    let split = draft.text.floor_char_boundary(54_001);
    assert_eq!(
        draft.utf16(split..draft.text.len()),
        draft.text[..split].encode_utf16().count()..draft.text.encode_utf16().count(),
    );
    draft.text = "Смешанный текст 🧪 原文 ".repeat(1200);
    let split = draft.text.floor_char_boundary(draft.text.len() / 2);
    assert_eq!(
        draft.utf16(split..draft.text.len()),
        draft.text[..split].encode_utf16().count()..draft.text.encode_utf16().count(),
    );
}

#[cfg(test)]
#[test]
fn utf16_batching_counts_only_scalar_leads_at_word_and_tile_edges() {
    for prefix in 0..72 {
        let text = " ".repeat(prefix) + &"Aø漢🐳́👨‍🚀з".repeat(50);
        for end in [63, 64, 65, 255, 256, 257, 511, 512, 513, text.len()] {
            let end = end.min(text.len());
            for start in [0, 1, 3, 7, 8, 63, 64, 65] {
                let start = start.min(end);
                // Deliberately allow a slice to begin/end inside a
                // multibyte scalar. Its units belong to its leading byte.
                let expected: usize = text.char_indices()
                    .filter(|(at, _)| (start..end).contains(at))
                    .map(|(_, c)| c.len_utf16())
                    .sum();
                assert_eq!(utf16_len_batches(&text.as_bytes()[start..end]), expected);
            }
        }
        assert_eq!(utf16_len(&text), text.encode_utf16().count());
    }
}

#[cfg(test)]
mod ime_proxy_tests {
    use super::Draft;

    #[test]
    fn swipe_in_both_directions_cancel_and_delete_without_eating_the_previous_letter() {
        for selection in ["7:15:11:0:0:0:0:", "7:11:15:0:0:0:0:"] {
            let mut d = Draft::default();
            d.edit(None, "Alpha Beta Zeta", false, None);
            let revision = d.text_revision();
            assert!(d.apply_proxy_edit(7, selection));
            assert_eq!(&d.text[d.selection.clone()], "Zeta");
            assert_eq!(d.head(), if d.reversed { 11 } else { 15 });
            assert!(d.apply_proxy_edit(7, "7:15:15:0:0:0:0:"));
            assert_eq!(d.selection, 15..15);
            assert_eq!(d.text_revision(), revision);
            assert!(d.apply_proxy_edit(7, selection));
            assert!(d.apply_proxy_edit(7, "7:11:11:0:0:11:15:"));
            assert_eq!(d.text, "Alpha Beta ");
            assert_eq!(d.selection, 11..11);
            assert_eq!(d.text_revision(), revision + 1);
        }
    }

    #[test]
    fn reverse_swipe_grows_and_retracts_across_whole_graphemes() {
        let mut d = Draft::default();
        d.edit(None, "я👩‍🚀e\u{301}", false, None);
        d.extend_selection(false);
        assert!(d.reversed);
        assert_eq!(&d.text[d.selection.clone()], "e\u{301}");
        d.extend_selection(false);
        assert_eq!(d.head(), "я".len());
        d.extend_selection(true);
        d.extend_selection(true);
        assert!(d.selection.is_empty());
        assert!(!d.reversed);
        assert_eq!(d.head(), d.text.len());
    }

    #[test]
    fn split_surrogate_selection_is_outward_and_caret_is_forward() {
        let mut d = Draft::default();
        d.edit(None, "я😀z", false, None);
        for (a, b) in [(1, 2), (2, 1), (2, 3), (3, 2)] {
            d.select_utf16(a, b);
            assert_eq!(d.reversed, a > b);
            assert_eq!(&d.text[d.selection.clone()], "😀");
        }
        d.select_utf16(2, 2);
        assert_eq!(d.selection, 6..6);
        assert!(d.apply_proxy_edit(1, "1:1:1:0:0:1:3:"));
        assert_eq!(d.text, "яz");
        assert_eq!(d.selection, 2..2);
    }

    #[test]
    fn nearby_composing_selection_preserves_edit_rounding_and_reuses_prefix() {
        use super::{nearby_composing_ranges, selection_bytes};
        for prefix in [
            "x".repeat(8192),
            "Д".repeat(8192),
            "🦀".repeat(8192),
            "aЯ🧪".repeat(4096),
        ] {
            let base = prefix.encode_utf16().count();
            let text = prefix + "я😀z🦀👩‍🚀";
            for a in base - 2..=base + 14 {
                for b in base - 2..=base + 14 {
                    for m in [base-1, base+1, base+2, base+6, base+13] {
                        for n in [m, m + 1, m + 3] {
                            if let Some((selection, mark)) = nearby_composing_ranges(&text, a, b, m, n) {
                                assert_eq!(selection, selection_bytes(&text, a, b));
                                assert_eq!(mark, selection_bytes(&text, m, n));
                            }
                        }
                    }
                }
            }
            let mut d = Draft::default();
            d.paste(text.clone());
            let revision = d.text_revision();
            for (a, b, m, n) in [(base+2,base+2,base+1,base+3), (base+3,base+1,base+2,base+4),
                (base+14,base+12,base+13,base+15), (usize::MAX-2,usize::MAX-1,usize::MAX-3,usize::MAX)]
            {
                assert!(d.apply_proxy_edit(9, &format!("9:{a}:{b}:{m}:{n}:0:0:")));
                let selection = selection_bytes(&text, a, b);
                let mark = selection_bytes(&text, m, n);
                assert_eq!(d.selection, selection);
                assert_eq!(d.reversed, a > b && !selection.is_empty());
                assert_eq!(d.marked, (!mark.is_empty()).then_some(mark));
                assert_eq!(d.text_revision(), revision);
            }
        }
    }

    #[test]
    fn marked_deltas_are_not_cumulative_and_stale_edits_cannot_clear_composition() {
        let mut d = Draft::default();
        assert!(d.apply_proxy_edit(5, "5:4:4:2:4:0:0:😀ni!"));
        assert_eq!(d.marked, Some(4..6));
        assert!(!d.apply_proxy_edit(5, "4:0:0:0:0:0:5:"));
        assert!(!d.apply_proxy_edit(5, "5:0:0:0:0:4:2:"));
        assert!(!d.apply_proxy_edit(5, "5:0:0:0:0:0:"));
        assert_eq!(d.marked, Some(4..6));
        assert_eq!(d.text, "😀ni!");
        assert!(d.apply_proxy_edit(5, "5:3:3:2:3:2:4:你"));
        assert_eq!(d.text, "😀你!");
        assert_eq!(d.marked, Some(4..7));
        assert!(d.apply_proxy_edit(5, "5:5:5:0:0:2:3::\0:"));
        assert_eq!(d.text, "😀:\0:!");
        assert_eq!(d.marked, None);
        assert_eq!(d.selection, 7..7);
    }
}
