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
        self.peek.get_or_init(|| peek(&self.raw).into())
    }

    pub(crate) fn label(&self) -> &Arc<str> {
        self.label.get_or_init(|| label(&self.raw, self.preview()).into())
    }

    pub(crate) fn expanded(&self) -> Arc<str> {
        self.full.get_or_init(|| {
            let rendered = expanded(&self.raw);
            if rendered == self.raw.as_ref() {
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
    // For in-limit LF output the shared formatter would only trim the end.
    // Keep the live/shared buffer intact instead of building another block.
    if source.len() <= FULL_CHARS
        && !source.contains('\r')
        && source.lines().nth(FULL_LINES).is_none()
    {
        Cow::Borrowed(source.trim_end())
    } else {
        Cow::Owned(format::clip_block(source, FULL_LINES, FULL_CHARS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
