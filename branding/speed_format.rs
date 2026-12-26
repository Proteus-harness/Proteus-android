// Shared from Proteus Desktop: packages/tps/src/sample.rs (scripts/sync_desktop.py)
pub fn decimal(value: f64) -> String {
    // A small positive rate or duration would otherwise read exactly like zero.
    if value > 0.0 && value < 0.05 {
        return "<0,1".into();
    }
    let mut text = format!("{value:.1}");
    if let Some(separator) = text.find('.') {
        text.replace_range(separator..separator + 1, ",");
    }
    text
}
