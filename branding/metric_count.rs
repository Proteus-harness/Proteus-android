// Shared from Proteus Desktop: src/ui/extensions/declarative/badge/metric.rs (scripts/sync_desktop.py)
/// Keep the narrow rail label within four glyphs. The tooltip retains the
/// exact measurement, including for counts rounded across a magnitude.
pub(super) fn count(value: u32) -> String {
    match value {
        0..=999 => value.to_string(),
        1_000..=999_499 => format!("{}k", (value + 500) / 1_000),
        999_500..=9_949_999 => format!("{:.1}M", value as f64 / 1e6),
        9_950_000..=999_499_999 => format!("{}M", (value + 500_000) / 1_000_000),
        _ => format!("{:.1}B", value as f64 / 1e9),
    }
}
