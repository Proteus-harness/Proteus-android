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
            theme().danger
        } else if left <= 25. {
            theme().warning
        } else {
            theme().quiet
        };
        return metric::ring(left as f32 / 100., scale, color, chat.look.indicators.quota);
    }
    let color = match notice {
        Some(Notice::Exhausted) => theme().danger,
        Some(Notice::Unavailable) => theme().warning,
        None => theme().quiet,
    };
    row().size(px(22. * scale)).justify_center().child(icon("gauge", 14. * scale, color))
}

pub(super) fn popup(chat: &Chat) -> Div {
    let mut body = col().p_1().gap(px(6.)).min_w_0();
    let Some(q) = &chat.thread.tail.quota else {
        return body.child(metric::note().child("Нет данных о лимитах"));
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
    let mut meta = quota::quota_heading_meta(q.plan.as_deref(), time.as_deref().filter(|_| !chat.demo));
    let mut heading = |title: String, first| {
        row()
            .flex_none()
            .flex_wrap()
            .gap(px(6.))
            .child(
                div()
                    .min_w_0()
                    .when(first, |d| d.text_size(px(18.)).font_weight(FontWeight::SEMIBOLD))
                    .child(title),
            )
            .when_some(if first { meta.take() } else { None }, |r, meta| {
                r.child(metric::note().child(meta))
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
            .gap(px(6.))
            .flex_none()
            .child(heading(title.clone(), i == 0));
        if b.informational {
            section = section.child(metric::note().child(quota::INFORMATIONAL_SCOPE));
        }
        if let Some(status) = quota::notice(b) {
            let (label, color) = match status {
                Notice::Exhausted => ("Лимит исчерпан", theme().danger),
                Notice::Unavailable => ("Использование недоступно", theme().warning),
            };
            section = section.child(metric::note().text_color(rgb(color)).child(label));
        } else if b.windows.is_empty() {
            section = section.child(metric::note().child("Провайдер не сообщил окна лимита"));
        }
        for w in &b.windows {
            let (fraction, label) = quota::line(w, now);
            section = section.child(metric::note().child(label)).child(
                div()
                    .h(px(6.))
                    .w_full()
                    .bg(rgb(theme().track))
                    .rounded_full()
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .rounded_full()
                            // Graphite progress.bar.background and slider.background match.
                            .bg(rgb(theme().slider)),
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
                            .flex_wrap()
                            .gap_1()
                            .justify_between()
                            .child(metric::note().child(name))
                            .child(div().min_w_0().child(format!("{value} {}", a.unit))),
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
