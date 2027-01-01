//! Pure, bounded policies shared by the Android renderer and host tests.
use std::ops::Range;

pub fn plain(language: &str) -> bool {
    [
        "",
        "md",
        "markdown",
        "text",
        "plaintext",
        "txt",
        "text/plain",
        "text/markdown",
    ]
    .iter()
    .any(|name| language.eq_ignore_ascii_case(name))
}

pub fn preview(text: &str, expanded: bool) -> &str {
    let (lines, bytes) = if expanded { (400, 40_000) } else { (12, 2_000) };
    let prefix = &text[..text.floor_char_boundary(bytes.min(text.len()))];
    match prefix.match_indices('\n').nth(lines - 1) {
        Some((end, _)) if end + 1 < text.len() => prefix[..end].trim_end_matches('\r'),
        _ => prefix,
    }
}

// mdast removes one framing line ending. Restore only that separator, not
// an opener's newline, a literal final line of an unclosed fence or metadata.
pub fn closing_eol(source: &str) -> &'static str {
    let source = source.trim_end_matches(['\n', '\r']);
    let Some((before, last)) = source.rsplit_once(['\n', '\r']) else {
        return "";
    };
    let before = before.strip_suffix('\r').unwrap_or(before);
    if !before.contains(['\n', '\r']) {
        return "";
    }
    let open = source.trim_start_matches(' ');
    let Some(&marker @ (b'`' | b'~')) = open.as_bytes().first() else {
        return "";
    };
    let count = open.bytes().take_while(|b| *b == marker).count();
    let close = last.trim_end_matches([' ', '\t']);
    let marks = close.trim_start_matches(' ');
    if count < 3 || close.len() - marks.len() > 3 || marks.len() < count || !marks.bytes().all(|b| b == marker)
    {
        return "";
    }
    if source[..source.len() - last.len()].ends_with("\r\n") {
        "\r\n"
    } else if source.as_bytes()[source.len() - last.len() - 1] == b'\r' {
        "\r"
    } else {
        "\n"
    }
}

pub fn heading_size(base: f32, level: u8) -> f32 {
    base * [1., 1.8, 1.33, 1.13, 1., 0.93, 0.87][level.min(6) as usize]
}

// Single-pass highlighting for common fence languages without loading another
// grammar into the phone. Runs are disjoint and always end on UTF-8 boundaries.
pub fn tokens(language: &str, text: &str) -> Vec<(Range<usize>, &'static str)> {
    if language.len() > 24 || text.len() > 64 * 1024 {
        return Vec::new();
    }
    let language = language.to_ascii_lowercase();
    let (comment, block) = match language.as_str() {
        "py" | "python" | "ruby" | "rb" | "yaml" | "yml" | "toml" => (b"#".as_slice(), false),
        "sql" | "lua" => (b"--".as_slice(), true),
        "rust" | "rs" | "c" | "cpp" | "c++" | "cs" | "csharp" | "go" | "java" | "kt" | "kotlin" | "js"
        | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "json" | "jsonc" | "swift" | "dart" | "php"
        | "css" | "scala" => (b"//".as_slice(), true),
        _ => return Vec::new(),
    };
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() && out.len() < 4096 {
        let start = i;
        let c = bytes[i];
        i += 1;
        let role = if bytes[start..].starts_with(comment) {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            "comment"
        } else if block && bytes[start..].starts_with(b"/*") {
            i += 1;
            while i < bytes.len() && !bytes[i..].starts_with(b"*/") {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            "comment"
        } else if matches!(c, b'\'' | b'"' | b'`') {
            while i < bytes.len() {
                let next = bytes[i];
                i += 1;
                if next == c || (next == b'\n' && c != b'`') {
                    break;
                }
                if next == b'\\' && i < bytes.len() {
                    i += 1;
                }
            }
            if bytes.get(i) == Some(&b':') {
                "property"
            } else {
                "string"
            }
        } else if c.is_ascii_digit() {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'.')) {
                i += 1;
            }
            "number"
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            match &text[start..i] {
                "true" | "false" | "True" | "False" | "None" | "null" | "nil" | "undefined" => "constant",
                "as" | "async" | "await" | "break" | "case" | "catch" | "class" | "const" | "continue"
                | "def" | "do" | "else" | "elif" | "enum" | "export" | "extends" | "final" | "fn" | "for"
                | "from" | "fun" | "func" | "function" | "if" | "impl" | "import" | "in" | "int"
                | "interface" | "let" | "loop" | "match" | "mod" | "mut" | "new" | "package" | "private"
                | "pub" | "public" | "return" | "self" | "static" | "struct" | "switch" | "throw" | "trait"
                | "try" | "type" | "use" | "val" | "var" | "void" | "while" | "with" | "yield" | "SELECT"
                | "FROM" | "WHERE" => "keyword",
                _ if matches!(bytes.get(i), Some(b'(' | b'!')) => "function",
                _ => continue,
            }
        } else {
            continue;
        };
        out.push((start..i, role));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_are_utf8_safe_and_preserve_spaces() {
        assert!(plain("") && plain("Text/Markdown") && !plain("rust"));
        let text = "  строчка  \r\n".repeat(500);
        assert_eq!(preview(&text, false).lines().count(), 12);
        assert_eq!(preview(&text, true).lines().count(), 400);
        assert!(preview(&text, false).ends_with("  "));
        let wide = "界".repeat(20000);
        assert_eq!(preview(&wide, false).len(), 1998);
        assert_eq!(preview(&wide, true).len(), 39999);
        for base in [12., 16., 22.] {
            assert!((1..6).all(|h| heading_size(base, h) > heading_size(base, h + 1)));
        }
    }
    #[test]
    fn only_completed_fences_have_a_copy_suffix() {
        assert_eq!(closing_eol("```sh\nls -l\n```"), "\n");
        assert_eq!(closing_eol("~~~~js\r\nx\r\n  ~~~~~ \r\n"), "\r\n");
        for text in ["```sh\n```", "```sh\nx\n", "````sh\nx\n```", "```sh\nx\n    ```"] {
            assert_eq!(closing_eol(text), "");
        }
    }
    #[test]
    fn syntax_ranges_never_split_multibyte_text() {
        let text = "fn main() { let я = \"🌐\\\"\"; /* ok */ } // λ";
        let runs = tokens("RuSt", text);
        assert_eq!(
            runs.iter().map(|(r, _)| &text[r.clone()]).collect::<Vec<_>>(),
            ["fn", "main", "let", "\"🌐\\\"\"", "/* ok */", "// λ"]
        );
        assert!(tokens("unknown", text).is_empty());
    }
}
