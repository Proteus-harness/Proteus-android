// Shared from Proteus Desktop: packages/quota/src/describe.rs (scripts/sync_desktop.py)
pub const INFORMATIONAL_SCOPE: &str = "Справочный лимит · применимость к модели неизвестна";
/// Replace the first decimal point in an already formatted string.
pub(crate) fn decimal_comma(mut text: String) -> String {
    if let Some(dot) = text.find('.') {
        text.replace_range(dot..dot + 1, ",");
    }
    text
}

/// One decimal without a trailing zero, with a decimal comma: `7,5`, `80`.
pub fn number(value: f64) -> String {
    let mut text = format!("{value:.1}");
    text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    decimal_comma(text)
}

/// Decimal rounding must not present a partial remainder as empty or full.
pub fn remaining_number(left: f64) -> Cow<'static, str> {
    if left > 0. && left < 0.05 {
        "<0,1".into()
    } else if (99.95..100.).contains(&left) {
        ">99,9".into()
    } else {
        number(left).into()
    }
}

fn remaining(used: f64) -> f64 {
    (100. - used).clamp(0., 100.)
}
/// Informational windows never determine the enforced ring.
pub fn include_window(limiting: &mut Option<f64>, remaining: f64, informational: bool) {
    if !informational {
        *limiting = Some(limiting.map_or(remaining, |known| known.min(remaining)));
    }
}

/// Extra text only when the reported percentage actually exceeds the limit.
fn overage(used: f64) -> Cow<'static, str> {
    if used <= 100. {
        return "".into();
    }
    if used < 100.1 {
        return " · сверх лимита <0,1%".into();
    }
    format!(" · сверх лимита {}%", number(used - 100.)).into()
}

fn duration(seconds: Option<i64>, fallback: &str) -> Cow<'_, str> {
    let Some(seconds) = seconds else {
        return Cow::Borrowed(match fallback {
            "monthly" => "Месяц",
            "weekly" => "7 дн.",
            "rolling" => "Скользящее окно",
            "budget" => "Бюджет",
            other => other,
        });
    };
    for (size, label) in [(86400, "дн."), (3600, "ч"), (60, "мин")] {
        if seconds > 0 && seconds % size == 0 {
            return format!("{} {label}", seconds / size).into();
        }
    }
    format!("{seconds} с").into()
}
fn countdown(seconds: f64) -> String {
    if seconds < 60. {
        return "сброс менее чем через минуту".into();
    }
    let minutes = (seconds / 60.).ceil() as u64;
    let mut label = String::from("сброс через");
    for (n, unit) in [
        (minutes / 1440, "дн."),
        (minutes / 60 % 24, "ч"),
        (minutes % 60, "мин"),
    ] {
        if n > 0 {
            use std::fmt::Write;
            let _ = write!(label, " {n} {unit}");
        }
    }
    label
}
