//! Use the Desktop reading, never infer remaining capacity from chat tokens.
use super::*;
use crate::indicators::quota::{self, Notice};
use chrono::{DateTime, Local};

pub(super) fn face(chat: &Chat, scale: f32) -> Div {
    let q = chat.thread.tail.quota.as_ref();
    let notice = q.and_then(quota::warning);
    if notice.is_none()
        && let Some(left) = q.and_then(quota::left)
    {
        let color = if left <= 10. {
            RED
        } else if left <= 25. {
            0xeab96a
        } else {
            QUIET
        };
        return metric::ring(left as f32 / 100., scale, color, chat.look.indicators.quota);
    }
    let color = match notice {
        Some(Notice::Exhausted) => RED,
        Some(Notice::Unavailable) => 0xeab96a,
        None => QUIET,
    };
    div().child(icon("gauge", 16. * scale, color))
}

#[inline(never)]
fn quota_heading_meta(plan: Option<&str>, time: Option<&str>) -> Option<String> {
    const PREFIX: &str = "· ";
    const SEP: &str = " · ";
    // Two present values retain the separator even if one is empty.
    let (first, second) = match (plan, time) {
        (Some(plan), Some(time)) => (plan, Some(time)),
        (Some(value), None) | (None, Some(value)) if !value.is_empty() => (value, None),
        _ => return None,
    };
    let extra = second.map_or(0, |text| SEP.len() + text.len());
    let mut text = String::with_capacity(PREFIX.len() + first.len() + extra);
    text.push_str(PREFIX);
    text.push_str(first);
    if let Some(second) = second {
        text.push_str(SEP);
        text.push_str(second);
    }
    Some(text)
}

pub(super) fn popup(chat: &Chat) -> Div {
    let mut body = col().p_1().gap_2().min_w_0();
    let Some(q) = &chat.thread.tail.quota else {
        return body.child(small().child("Нет данных о лимитах"));
    };
    let now = if chat.demo {
        q.observed_at
    } else {
        Local::now().timestamp().max(0) as u64
    };
    let time = i64::try_from(q.observed_at)
        .ok()
        .and_then(|t| DateTime::from_timestamp(t, 0))
        .map(|t| t.with_timezone(&Local))
        .map(|t| {
            let fmt = if t.date_naive() == Local::now().date_naive() {
                "%H:%M"
            } else {
                "%d.%m %H:%M"
            };
            t.format(fmt).to_string()
        });
    let mut meta = quota_heading_meta(q.plan.as_deref(), time.as_deref().filter(|_| !chat.demo));
    let mut heading = |title: String, first| {
        row()
            .flex_none()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when_some(if first { meta.take() } else { None }, |r, meta| {
                r.child(small().child(meta))
            })
    };
    if q.buckets.is_empty() {
        body = body.child(heading("Лимиты".into(), true));
    }
    for (i, b) in q.buckets.iter().enumerate() {
        let title = b
            .name
            .as_ref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&b.id);
        let mut section = col()
            .gap_1()
            .flex_none()
            .child(heading(title.clone(), i == 0));
        if b.informational {
            section = section.child(small().child(quota::INFORMATIONAL_SCOPE));
        }
        if let Some(status) = quota::notice(b) {
            let (label, color) = match status {
                Notice::Exhausted => ("Лимит исчерпан", RED),
                Notice::Unavailable => ("Использование недоступно", 0xeab96a),
            };
            section = section.child(small().text_color(rgb(color)).child(label));
        } else if b.windows.is_empty() {
            section = section.child(small().child("Провайдер не сообщил окна лимита"));
        }
        for w in &b.windows {
            let (fraction, label) = quota::line(w, now);
            section = section.child(small().child(label)).child(
                div()
                    .h(px(4.))
                    .w_full()
                    .bg(rgb(TRACK))
                    .rounded_full()
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            .bg(rgb(BLUE)),
                    ),
            );
            if let Some(a) = &w.amount {
                for (name, n) in [
                    ("Потрачено", a.used),
                    ("Лимит", a.limit),
                    ("Осталось", (a.limit - a.used).max(0.)),
                ] {
                    let value = if n > 0. && n < 0.005 {
                        "<0,01".into()
                    } else {
                        quota::decimal_comma(format!("{n:.2}"))
                    };
                    section = section.child(
                        row()
                            .justify_between()
                            .child(small().child(name))
                            .child(small().child(format!("{value} {}", a.unit))),
                    );
                }
            }
        }
        body = body.child(section);
    }
    if let Some(credit) = q
        .credits
        .as_ref()
        .and_then(|c| quota::credit(c, chat.look.indicators.hide_zero_credits))
    {
        body = body.child(div().flex_none().child(format!("Кредиты · {credit}")));
    }
    body
}
