// Shared from Proteus Desktop: packages/usage/src/badge.rs (scripts/sync_desktop.py)
fn compact_tokens(count: Option<i64>) -> String {
    let Some(count) = count else {
        return "—".into();
    };
    if count < 1_000 {
        return count.to_string();
    }
    let count = u128::from(count as u64);
    let mut scale = 1_000;
    for suffix in ["k", "m", "b", "t", "p", "e"] {
        let tenths = (count * 10 + scale / 2) / scale;
        if tenths < 10_000 {
            let (whole, fraction) = (tenths / 10, tenths % 10);
            return if fraction == 0 {
                format!("{whole}{suffix}")
            } else {
                format!("{whole}.{fraction}{suffix}")
            };
        }
        scale *= 1_000;
    }
    count.to_string()
}
