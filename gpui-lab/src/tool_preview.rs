//! Presentation of a single command or result. The source is always kept
//! separate from the preview so Copy never copies a truncation marker.
#[path = "../../branding/tool_format.rs"]
pub(crate) mod format;
include!("../../branding/tool_preview.rs");

pub(crate) const PREVIEW_ROWS: usize = PEEK_LINES;

pub(crate) struct Preview {
    pub text: String,
    pub label: String,
}

pub(crate) fn preview(source: &str) -> Option<Preview> {
    if source.len() <= PEEK_CHARS && source.lines().nth(PEEK_LINES).is_none() {
        return None;
    }
    let text = format::peek_block(source, PEEK_LINES, PEEK_CHARS);
    let hidden = if source.len() <= FULL_CHARS {
        source.lines().count().saturating_sub(text.lines().count())
    } else {
        0
    };
    Some(Preview {
        text,
        label: more_label(hidden),
    })
}

pub(crate) fn expanded(source: &str) -> String {
    format::clip_block(source, FULL_LINES, FULL_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_outputs_have_desktop_limits_and_grammar() {
        let short = "видно\r\n".repeat(12);
        assert!(preview(&short).is_none());
        let source = format!("{short}скрыто\r\n");
        let peek = preview(&source).unwrap();
        assert_eq!(peek.label, "Показать ещё 1 строку");
        assert_eq!(peek.text, "видно\n".repeat(12).trim_end());
        assert!(expanded(&source).ends_with("скрыто"));
        assert!(expanded(&"x\n".repeat(401)).ends_with("Ещё строк: 1"));
    }

    #[test]
    fn byte_limit_respects_utf8_and_a_single_long_line() {
        let text = "界".repeat(1000);
        let peek = preview(&text).unwrap();
        assert_eq!(peek.label, "Показать больше");
        assert_eq!(peek.text, "界".repeat(666));
        assert_eq!(expanded(&text), text);
    }
}
