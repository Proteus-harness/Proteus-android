// Shared from Proteus Desktop: sdk/src/format.rs (scripts/sync_desktop.py)
/// Compact token count: `950`, `14k`, `1.2M`; `—` when unknown.
pub fn tokens(value: Option<f64>) -> String {
    match value {
        None => "—".to_owned(),
        Some(value) if value < 1000. => format!("{value:.0}"),
        Some(value) if value < 1_000_000. => format!("{:.0}k", value / 1000.),
        Some(value) => format!("{:.1}M", value / 1_000_000.),
    }
}

/// Exact number with thin-space thousands: `14 021`; `—` when unknown.
pub fn exact(value: Option<i64>) -> String {
    let Some(value) = value else {
        return "—".to_owned();
    };
    if (-999..=999).contains(&value) {
        return value.to_string();
    }

    // The temporary decimal representation fits on the stack even for
    // i64::MIN (19 digits plus sign). Only the grouped label needs ownership.
    use std::io::Write as _;
    let mut ascii = [0; 20];
    let mut spare = ascii.as_mut_slice();
    write!(&mut spare, "{value}").expect("i64 decimal fits into 20 bytes");
    let len = 20 - spare.len();
    let digits = std::str::from_utf8(&ascii[..len]).expect("i64 decimal is ASCII");
    let sign = usize::from(value < 0);
    let separators = (digits.len() - sign - 1) / 3;
    const SEPARATOR: char = '\u{202f}';
    let first_group = digits.len() - separators * 3;
    let mut out = String::with_capacity(digits.len() + separators * SEPARATOR.len_utf8());
    out.push_str(&digits[..first_group]);
    // The decimal digits are ASCII, so these are also UTF-8 boundaries.
    for start in (first_group..digits.len()).step_by(3) {
        out.push(SEPARATOR);
        out.push_str(&digits[start..start + 3]);
    }
    out
}
