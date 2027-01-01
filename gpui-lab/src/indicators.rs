//! Widget display settings belong to the phone, never to the Desktop session.
use crate::wire::{CacheStats, Setting, TurnInfo};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ring {
    #[default]
    RingNumber,
    Ring,
    Number,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    #[default]
    Title,
    Icon,
    Cache,
    Input,
    Output,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub context: Ring,
    pub quota: Ring,
    pub hide_empty_context: bool,
    pub hide_empty_quota: bool,
    pub hide_empty_speed: bool,
    pub hide_zero_credits: bool,
    pub decimal_speed: bool,
    pub usage: Usage,
    pub exact_tokens: bool,
    pub bare_tokens: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            context: Ring::default(),
            quota: Ring::default(),
            hide_empty_context: false,
            hide_empty_quota: false,
            hide_empty_speed: true,
            hide_zero_credits: true,
            decimal_speed: false,
            usage: Usage::default(),
            exact_tokens: false,
            bare_tokens: false,
        }
    }
}

include!("../../branding/usage_format.rs");
include!("../../branding/speed_format.rs");

impl Preferences {
    pub fn speed(&self, rate: Option<f64>) -> String {
        match rate {
            None => "— TPS".into(),
            Some(n) if self.decimal_speed => {
                let mut label = decimal(n);
                label.reserve_exact(" TPS".len());
                label.push_str(" TPS");
                label
            }
            Some(n) if n > 0. && n < 0.5 => "<1 TPS".into(),
            Some(n) => format!("{:.0} TPS", n.round()),
        }
    }
    pub fn speed_label(&self, turn: Option<&TurnInfo>, live: Option<&TurnInfo>) -> String {
        let mut label = self.speed(turn.and_then(|t| t.tps));
        if is_live(turn, live) {
            label.insert(0, '≈');
        }
        label
    }

    /// Only a session snapshot may supply numbers on this face. Missing
    /// measurements select the ordinary icon + title, not a zero or a dash.
    pub fn usage_face(&self, totals: Option<&TurnInfo>, cache: Option<&CacheStats>) -> UsageFace {
        let input = totals.and_then(|t| t.input_tokens);
        let output = totals.and_then(|t| t.output_tokens);
        let count = |value: u64| match i64::try_from(value) {
            Err(_) => value.to_string(),
            Ok(n) if self.exact_tokens => crate::context::format::exact(Some(n)),
            Ok(n) => compact_tokens(Some(n)),
        };
        let hit = || session_hit(cache).map(|n| format!("{n}%"));
        let text = match self.usage {
            Usage::Title => None,
            Usage::Icon => return UsageFace::Icon,
            Usage::Input => input.map(count),
            Usage::Output => output.map(count),
            Usage::Cache => hit(),
            Usage::All if input.is_none() && output.is_none() => None,
            Usage::All => {
                let dash = || "—".to_owned();
                let cache = hit().unwrap_or_else(dash);
                let input = input.map(count).unwrap_or_else(dash);
                let output = output.map(count).unwrap_or_else(dash);
                Some(if self.bare_tokens {
                    format!("{cache} · {input} · {output}")
                } else {
                    format!("Cache hit {cache} · Вх {input} · Вых {output}")
                })
            }
        };
        text.map_or(UsageFace::Title, UsageFace::Text)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UsageFace {
    Title,
    Icon,
    Text(String),
}

/// Total input may include requests without a cache measurement. Only
/// cache.input and cache.hits describe the same population of requests.
pub(crate) fn session_hit(cache: Option<&CacheStats>) -> Option<impl std::fmt::Display + use<>> {
    let c = cache?;
    crate::turn_caption::cache_hit_percent(c.hits, c.input)
}

pub(crate) fn rate_percent(value: Option<f64>) -> Option<String> {
    let ratio = value.filter(|n| (0.0..=1.0).contains(n))?;
    let tenths = (ratio * 1000.).round() as u16;
    Some(match tenths {
        0 if ratio > 0. => "<0,1 %".into(),
        1000 if ratio < 1. => ">99,9 %".into(),
        n if n % 10 == 0 => format!("{} %", n / 10),
        n => format!("{},{} %", n / 10, n % 10),
    })
}

pub(crate) fn is_live(turn: Option<&TurnInfo>, live: Option<&TurnInfo>) -> bool {
    turn.zip(live).is_some_and(|(a, b)| std::ptr::eq(a, b))
}

/// The wire sends a model name, not the Desktop route ID. Do not attribute a
/// bare name shared by multiple providers (or a multi-model turn) to one route.
/// `history` is newest first: a newer unmeasured answer supersedes an older one.
pub(crate) fn speed_sample<'a>(
    field: &Setting,
    selected: &str,
    live: Option<&'a TurnInfo>,
    mut history: impl Iterator<Item = &'a TurnInfo>,
) -> Option<&'a TurnInfo> {
    let choice = field.options.iter().find(|o| o.value == selected && !selected.is_empty())?;
    let name = choice.name.trim();
    let ambiguous = field.options.iter().any(|o| o.value != selected && o.name.trim() == name);
    let matches = |t: &TurnInfo| {
        let model = t.model.trim();
        !model.is_empty() && !model.contains(" · ") && (
            (!selected.starts_with("route:") && model == selected)
            || (!ambiguous && model == name)
            || choice.group.as_deref().is_some_and(|group| {
                model.strip_prefix(group).and_then(|s| s.strip_prefix('/')) == Some(name)
            })
        )
    };
    live.filter(|t| matches(t) && t.tps.is_some_and(|n| n.is_finite() && n > 0.))
        .or_else(|| history.find(|t| matches(t))
            .filter(|t| t.tps.is_some_and(|n| n.is_finite() && n >= 0.)))
}

pub(crate) mod quota {
    use crate::wire::{Quota, QuotaBucket, QuotaCredits, QuotaWindow};
    use std::borrow::Cow;
    include!("../../branding/quota_format.rs");

    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
    pub enum Notice {
        Unavailable,
        Exhausted,
    }

    #[inline(never)]
    pub(crate) fn quota_heading_meta(plan: Option<&str>, time: Option<&str>) -> Option<String> {
        const PREFIX: &str = "· ";
        const SEP: &str = " · ";
        let plan = plan.map(str::trim).filter(|s| !s.is_empty());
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

    #[cfg(test)]
    mod heading_tests {
        use super::quota_heading_meta;

        #[test]
        fn quota_heading_skips_blank_plan_without_an_extra_separator() {
            assert_eq!(quota_heading_meta(Some(" "), None), None);
            assert_eq!(quota_heading_meta(Some(" "), Some("09:41")).as_deref(), Some("· 09:41"));
            assert_eq!(quota_heading_meta(Some(" Pro "), Some("09:41")).as_deref(), Some("· Pro · 09:41"));
        }
    }

    pub fn notice(bucket: &QuotaBucket) -> Option<Notice> {
        if bucket.limit_reached == Some(true) {
            Some(Notice::Exhausted)
        } else if bucket.allowed == Some(false) {
            Some(Notice::Unavailable)
        } else {
            None
        }
    }
    pub fn warning(data: &Quota) -> Option<Notice> {
        data.buckets
            .iter()
            .filter(|b| !b.informational)
            .filter_map(notice)
            .max()
    }
    pub fn left(data: &Quota) -> Option<f64> {
        let mut minimum = None;
        for b in &data.buckets {
            // Informational windows are displayed in the details, but they
            // cannot contribute to the ring. Don't walk the unneeded list.
            if b.informational {
                continue;
            }
            for w in &b.windows {
                if w.used_percent.is_finite() && w.used_percent >= 0. {
                    include_window(&mut minimum, remaining(w.used_percent), false);
                }
            }
        }
        minimum
    }
    pub fn credit(c: &QuotaCredits, hide_zero: bool) -> Option<&str> {
        if c.unlimited {
            return Some("без ограничений");
        }
        if let Some(balance) = &c.balance {
            let trimmed = balance.trim();
            if hide_zero
                && !nonzero_significand(trimmed)
                && trimmed.parse::<f64>().ok() == Some(0.)
            {
                return None;
            }
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        Some(if c.available {
            "доступны"
        } else {
            "нет доступных"
        })
    }
    fn nonzero_significand(text: &str) -> bool {
        // Stop at the first nonzero digit or the exponent. The float
        // parser still decides whether an all-zero significand is valid.
        matches!(
            text.bytes().find(|&b| matches!(b, b'e' | b'E' | b'1'..=b'9')),
            Some(b'1'..=b'9')
        )
    }

    pub fn visible(data: &Quota, hide_zero: bool) -> bool {
        data.buckets.iter().any(|b| {
            b.informational
                || b.allowed.is_some()
                || b.limit_reached.is_some()
                || !b.windows.is_empty()
        }) || data
            .credits
            .as_ref()
            .and_then(|c| credit(c, hide_zero))
            .is_some()
    }
    pub fn line(w: &QuotaWindow, now: u64) -> (f32, String) {
        let left = remaining(w.used_percent);
        let period = duration(
            w.duration_seconds.and_then(|s| i64::try_from(s).ok()),
            &w.id,
        );
        let reset = match w.resets_at {
            None => "Время сброса не указано".into(),
            Some(t) if t <= now => "Время сброса прошло · ожидаем новые данные".into(),
            Some(t) => countdown((t - now) as f64),
        };
        (
            left as f32 / 100.,
            format!(
                "{period} · осталось {}%{} · {reset}",
                remaining_number(left),
                overage(w.used_percent)
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{appearance::Appearance, wire::State};
    fn demo() -> State {
        serde_json::from_str(include_str!("preview.json")).unwrap()
    }
    #[test]
    fn widget_text_preserves_speed_rounding_and_full_usage_fields() {
        let mut prefs = Preferences {
            decimal_speed: true,
            usage: Usage::All,
            ..Preferences::default()
        };
        assert_eq!(prefs.speed(None), "— TPS");
        assert_eq!(prefs.speed(Some(0.03)), "<0,1 TPS");
        assert_eq!(prefs.speed(Some(21.25)), "21,2 TPS");
        prefs.decimal_speed = false;
        assert_eq!(prefs.speed(Some(0.03)), "<1 TPS");
        assert_eq!(prefs.speed(Some(21.5)), "22 TPS");
        let sample = TurnInfo {
            input_tokens: Some(19204),
            cached_input_tokens: Some(19155),
            output_tokens: Some(77),
            tps: None,
            model: String::new(),
        };
        let cache = CacheStats {
            requests: 3, input: 19204, hits: 19155, unmeasured: 1,
            mean: Some(0.5), recent: None, last: Some(1.),
        };
        assert_eq!(prefs.usage_face(Some(&sample), Some(&cache)),
            UsageFace::Text("Cache hit 99,7% · Вх 19.2k · Вых 77".into()));
        prefs.exact_tokens = true;
        prefs.bare_tokens = true;
        assert_eq!(prefs.usage_face(Some(&sample), Some(&cache)),
            UsageFace::Text("99,7% · 19\u{202f}204 · 77".into()));
        assert_eq!(prefs.usage_face(None, None), UsageFace::Title);
        assert_eq!(prefs.usage_face(Some(&sample), None),
            UsageFace::Text("— · 19\u{202f}204 · 77".into()));
    }

    #[test]
    fn cache_uses_only_measured_input_and_does_not_confuse_average_with_total() {
        let prefs = Preferences { usage: Usage::Cache, ..Default::default() };
        let totals: TurnInfo = serde_json::from_str(r#"{"input_tokens":2000,"cached_input_tokens":100}"#).unwrap();
        let mut cache = CacheStats {
            requests: 3, input: 1000, hits: 100, unmeasured: 1,
            mean: Some(0.5), recent: None, last: Some(0.),
        };
        let face = |c: Option<&CacheStats>| prefs.usage_face(Some(&totals), c);
        assert_eq!(face(None), UsageFace::Title);
        assert_eq!(face(Some(&cache)), UsageFace::Text("10%".into()));
        assert_eq!(rate_percent(cache.mean).as_deref(), Some("50 %"));
        assert_eq!(rate_percent(cache.last).as_deref(), Some("0 %"));
        for n in [-0.1, 1.01, f64::NAN] { assert_eq!(rate_percent(Some(n)), None); }
        cache.hits = 0;
        assert_eq!(face(Some(&cache)), UsageFace::Text("0%".into()));
        cache.input = 0;
        assert_eq!(face(Some(&cache)), UsageFace::Title);
    }

    #[test]
    fn tps_follows_selected_model_and_never_revives_a_superseded_measurement() {
        let mut settings: Vec<Setting> = serde_json::from_str(include_str!("preview-options.json")).unwrap();
        let field = &mut settings[0];
        let turn = |name: &str, tps| TurnInfo {
            model: name.into(), tps, input_tokens: None, output_tokens: None, cached_input_tokens: None,
        };
        let a = turn(&field.options[0].name, Some(24.));
        let b = turn(&field.options[1].name, Some(12.));
        let missing = turn(&b.model, None);
        let prefs = Preferences::default();
        assert!(speed_sample(field, "a", None, [&a].into_iter()).is_none()); // duplicate provider label
        field.options.pop();
        let speed = |id: &str, live: Option<&TurnInfo>, rows: [&TurnInfo; 2]| {
            let sample = speed_sample(field, id, live, rows.into_iter());
            prefs.speed_label(sample, live)
        };
        assert_eq!(speed("b", Some(&a), [&a, &a]), "— TPS");
        assert_eq!(speed("b", None, [&a, &b]), "12 TPS");
        assert_eq!(speed("b", None, [&missing, &b]), "— TPS");
        assert_eq!(speed("b", Some(&b), [&a, &missing]), "≈12 TPS");
        assert_eq!(speed("a", Some(&missing), [&a, &b]), "24 TPS");
    }

    #[test]
    fn applied_quota_is_the_tightest_non_informational_window() {
        let mut q = demo().quota.unwrap();
        assert_eq!(quota::left(&q), Some(42.));
        assert_eq!(
            quota::line(&q.buckets[0].windows[0], q.observed_at).1,
            "5 ч · осталось 42% · сброс через 1 ч"
        );
        let mut weekly = q.buckets[0].windows[1].clone();
        weekly.resets_at = Some(q.observed_at + 5 * 86400 + 4 * 3600 + 600);
        assert!(quota::line(&weekly, q.observed_at).1.ends_with("сброс через 5 дн. 4 ч 10 мин"));
        let mut info = q.buckets[0].clone();
        info.informational = true;
        info.limit_reached = Some(true);
        info.windows[0].used_percent = 110.;
        q.buckets.push(info);
        assert_eq!(quota::left(&q), Some(42.));
        assert_eq!(quota::warning(&q), None);
        q.buckets[0].windows[1].used_percent = 99.99;
        assert!(quota::line(&q.buckets[0].windows[1], 0).1.contains("<0,1%"));
        q.buckets[0].allowed = Some(false);
        assert_eq!(quota::warning(&q), Some(quota::Notice::Unavailable));
        q.buckets.remove(0);
        assert_eq!(quota::left(&q), None);
        q.buckets.clear();
        assert!(!quota::visible(&q, true));
        assert!(quota::visible(&q, false));
        q.credits.as_mut().unwrap().unlimited = true;
        assert!(quota::visible(&q, true));
    }
    #[test]
    fn quota_ring_skips_entire_informational_lists_and_keeps_valid_zero() {
        let mut data = demo().quota.unwrap();
        let mut info = data.buckets[0].clone();
        info.informational = true;
        info.windows[0].used_percent = 111.;
        let mut applicable = data.buckets.pop().unwrap();
        applicable.windows[0].used_percent = -0.;
        applicable.windows[1].used_percent = f64::NAN;

        data.buckets = vec![info.clone(), applicable.clone(), info.clone()];
        assert_eq!(quota::left(&data), Some(100.));
        applicable.windows[0].used_percent = f64::INFINITY;
        data.buckets[1] = applicable.clone();
        assert_eq!(quota::left(&data), None);
        applicable.windows[1].used_percent = 100.;
        data.buckets[1] = applicable;
        assert_eq!(quota::left(&data).map(f64::to_bits), Some(0_f64.to_bits()));

        data.buckets = vec![info.clone(), info];
        assert_eq!(quota::left(&data), None);
    }
    #[test]
    fn hide_zero_credits_keeps_nonzero_significands_and_invalid_labels() {
        use crate::wire::QuotaCredits;
        for (text, hidden) in [
            ("0", true), (" -0.00E-400 ", true), ("0e+6000", true),
            ("1e-6000", false), ("-.009e-6000", false),
            ("0e+bad", false), ("0x0", false), ("NaN", false), ("０", false),
        ] {
            let c = QuotaCredits { available: false, unlimited: false, balance: Some(text.into()) };
            assert_eq!(quota::credit(&c, true), (!hidden).then_some(text.trim()));
            assert_eq!(quota::credit(&c, false), Some(text.trim()));
        }
    }

    #[test]
    fn independent_display_settings_round_trip_and_format_measurements() {
        let mut a = Appearance::default();
        a.indicators = Preferences {
            context: Ring::Number,
            quota: Ring::Ring,
            decimal_speed: true,
            usage: Usage::All,
            bare_tokens: true,
            ..Default::default()
        };
        let b = Appearance::load(&serde_json::to_string(&a).unwrap());
        assert_eq!(b.indicators, a.indicators);
        assert_eq!(b.indicators.speed(Some(1.21)), "1,2 TPS");
        let t = serde_json::from_str(
            r#"{"input_tokens":23000000,"cached_input_tokens":11500000,"output_tokens":521}"#,
        )
        .unwrap();
        assert_eq!(b.indicators.usage_face(Some(&t), None), UsageFace::Text("— · 23m · 521".into()));
        assert_eq!(Preferences::default().usage_face(None, None), UsageFace::Title);
        assert_eq!(Preferences::default().speed(Some(0.02)), "<1 TPS");
        let bad = Appearance::load(r#"{"corners":5,"indicators":{"quota":"unknown"}}"#);
        assert_eq!(bad.corners, 5.);
        assert_eq!(bad.indicators, Preferences::default());
    }
}
