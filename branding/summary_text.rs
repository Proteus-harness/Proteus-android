// Shared from Proteus Desktop: src/ui/chat/reasoning.rs (scripts/sync_desktop.py)
// Keep all headings of a public summary in a single selectable text run.
// Substantive Markdown still uses the existing paged disclosure.
fn summary_text(text: &str, streaming: bool) -> Option<String> {
    if text.len() > 1024 {
        return None;
    }
    let text = text.trim();
    let mut summary = String::new();
    let mut parts = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
        .peekable();
    while let Some((i, line)) = parts.next() {
        // OpenAI can split either delimiter between deltas. Only the last
        // paragraph may still be incomplete.
        let partial = streaming && parts.peek().is_none();
        if partial && matches!(line, "*" | "**") {
            break;
        }
        let label = if let Some(title) = line.strip_prefix("**") {
            let title = match title.strip_suffix("**") {
                Some(title) => title,
                None if partial => title.strip_suffix('*').unwrap_or(title),
                None => return None,
            };
            if title.contains("**") {
                return None;
            }
            title.trim()
        } else if line == text && !line.contains(['#', '*', '`', '>', '[']) {
            line
        } else {
            return None;
        };
        if label.is_empty() || label.chars().count() > 120 || i == 4 {
            return None;
        }
        if i != 0 {
            summary.push('\n');
        }
        summary.push_str(label);
    }
    (streaming || !summary.is_empty()).then_some(summary)
}
