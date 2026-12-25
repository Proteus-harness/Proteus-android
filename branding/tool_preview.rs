// Shared from Proteus Desktop: src/ui/chat/tool_row.rs (scripts/sync_desktop.py)
/// Lines of a long block shown until the user asks for all of them.
const PEEK_LINES: usize = 12;
const PEEK_CHARS: usize = 2_000;
/// Even a block shown in full stops somewhere.
const FULL_LINES: usize = 400;
const FULL_CHARS: usize = 40_000;
fn more_label(hidden: usize) -> String {
    if hidden == 0 {
        return "Показать больше".into();
    }
    let noun = format::count_form(hidden, ["строку", "строки", "строк"]);
    format!("Показать ещё {hidden} {noun}")
}
