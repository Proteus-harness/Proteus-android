//! Session volume is independent of the bounded mobile transcript.
use super::*;
use crate::indicators::{rate_percent, session_hit};

fn exact(n: Option<u64>) -> String {
    match n {
        Some(n) if n > i64::MAX as u64 => n.to_string(),
        _ => crate::context::format::exact(n.map(|n| n as i64)),
    }
}

fn line(label: &'static str, value: Option<String>) -> Div {
    row().min_w_0().flex_none().gap_2().justify_between()
        .child(metric::note().child(label))
        .child(div().flex_none().text_sm().child(value.unwrap_or_else(|| "—".into())))
}

pub(super) fn popup(chat: &Chat) -> Div {
    let state = &chat.thread.tail;
    let mut body = col().min_w_0().gap_1p5();
    let totals = state.session_usage.as_ref();
    let cache = state.cache.as_ref();
    if totals.is_none() && cache.is_none() {
        body = body.child(metric::note().child("Итоги сессии недоступны."));
        // Live TPS can arrive without token counters. Do not let that sample
        // replace an actual reading, or present either as a session total.
        let measured = |t: &&wire::TurnInfo| t.input_tokens.is_some() || t.output_tokens.is_some();
        let live = state.live_usage.as_ref().filter(measured);
        let Some(t) = live.or_else(|| chat.thread.last_turn().filter(measured)) else { return body };
        body = body.child(div().text_sm().child(if live.is_some() { "Последний запрос" } else { "Последний ответ" }));
        if !t.model.is_empty() {
            body = body.child(metric::note().child(t.model.clone()));
        }
        return body.child(line("Вход", Some(exact(t.input_tokens))))
            .child(line("Из кэша", Some(exact(t.cached_input_tokens))))
            .child(line("Выход", Some(exact(t.output_tokens))))
            .child(line("Cache hit", crate::context::cache_percent(t)));
    }
    let input = exact(totals.and_then(|t| t.input_tokens));
    let output = exact(totals.and_then(|t| t.output_tokens));
    let hit = session_hit(cache).map_or_else(|| "—".into(), |n| format!("{n} %"));
    body = body.child(row().flex_none().min_w_0().flex_wrap().gap_3().text_sm()
        .child(div().child(format!("Вход {input}")))
        .child(div().child(format!("Выход {output}")))
        .child(div().child(format!("Cache hit {hit}"))));
    if let Some(c) = cache {
        if c.unmeasured > 0 {
            body = body.child(metric::note().child(format!("Без замера Cache hit: {} из {} запросов.", c.unmeasured, c.requests)));
        }
        if c.requests >= 2 && let Some(mean) = rate_percent(c.mean) {
            body = body.child(line("Среднее по запросам", Some(mean)));
            if c.requests > 20 {
                body = body.child(line("За последние 20", rate_percent(c.recent)));
            }
            body = body.child(line("Последний запрос", rate_percent(c.last)));
        }
    }
    body
}
