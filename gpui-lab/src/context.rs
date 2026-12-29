//! Adapt the current Desktop sample, never the phone's partial transcript.
use crate::{
    context_map::{Part, chart},
    wire::{ContextBreakdown, ContextUsage},
};

use std::cell::OnceCell;

#[path = "../../branding/token_format.rs"]
pub(crate) mod format;

pub(crate) fn percent_of(tokens: f64, limit: f64) -> f64 {
    // Match Desktop's order of operations at one-decimal rounding boundaries.
    tokens / limit * 100.
}

fn breakdown(sample: &ContextUsage) -> Option<&ContextBreakdown> {
    sample.breakdown.as_ref().filter(|data| {
        data.categories.len() <= 128 && data.categories.iter().all(|c| c.name.len() <= 256)
    })
}

fn same_chart_breakdown(old: &ContextUsage, next: &ContextUsage) -> bool {
    // Once the old breakdown is admitted, exact equality also proves the
    // new one meets the same display limits. If the old one was rejected,
    // only another absent or rejected breakdown can match its projection.
    match breakdown(old) {
        Some(value) => next.breakdown.as_ref() == Some(value),
        None => breakdown(next).is_none(),
    }
}

type Chart = (Vec<Part>, f64);

/// Only the currently visible popup keeps a chart. Use the same bounded
/// input as the projector when deciding if a new snapshot invalidates it.
#[derive(Default)]
pub(crate) struct ChartMemo(OnceCell<Option<Chart>>);

impl ChartMemo {
    pub(crate) fn get(&self, sample: &ContextUsage) -> Option<&Chart> {
        self.0.get_or_init(|| parts(sample)).as_ref()
    }

    pub(crate) fn update(&mut self, old: Option<&ContextUsage>, next: Option<&ContextUsage>) {
        if self.0.get().is_none() {
            return;
        }
        let (Some(old), Some(next)) = (old, next) else {
            self.clear();
            return;
        };
        if old.used != next.used
            || old.max != next.max
            || old.trigger != next.trigger
            || !same_chart_breakdown(old, next)
        {
            self.clear();
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0 = OnceCell::new();
    }
}

pub(crate) fn parts(sample: &ContextUsage) -> Option<Chart> {
    let breakdown = breakdown(sample);
    if sample.used != 0
        && let Some(data) = breakdown
        && data.categories.len() >= 16
        && data.categories[..16].iter().filter(|c| c.tokens == 0).nth(7).is_some()
    {
        return sparse_parts(sample, data);
    }
    // These are local category estimates even for a measured total. Desktop
    // omits the provider origin from the lightweight inline sample as well.
    let categories = breakdown
        .into_iter()
        .flat_map(|b| b.categories.iter())
        .map(|c| (c.name.clone(), f64::from(c.tokens), true));
    chart(
        sample.used.into(),
        breakdown.is_none_or(|data| data.estimated),
        sample.max.filter(|&n| n > 0).map(i64::from),
        sample.trigger.map(i64::from),
        categories,
    )
}

#[cold]
#[inline(never)]
fn sparse_parts(sample: &ContextUsage, data: &ContextBreakdown) -> Option<Chart> {
    // Sample admission still covers every category. At this point the
    // chart itself would discard zero-token entries, so skip cloning
    // their labels in a sample already proved to have many of them.
    let categories = data.categories.iter()
        .filter(|c| c.tokens != 0)
        .map(|c| (c.name.clone(), f64::from(c.tokens), true));
    chart(
        sample.used.into(),
        data.estimated,
        sample.max.filter(|&n| n > 0).map(i64::from),
        sample.trigger.map(i64::from),
        categories,
    )
}

/// Always use a complete pair from one request, even during streaming.
pub(crate) fn cache_percent(turn: &crate::wire::TurnInfo) -> Option<String> {
    let percent =
        crate::turn_caption::cache_hit_percent(turn.cached_input_tokens?, turn.input_tokens?)?;
    Some(format!("{percent}%"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_map::CELLS;
    use crate::wire::State;

    #[test]
    fn cache_badge_never_turns_unknown_or_partial_hits_into_zero_or_full() {
        let mut turn: crate::wire::TurnInfo =
            serde_json::from_str(r#"{"input_tokens":10000,"output_tokens":51}"#).unwrap();
        assert_eq!(cache_percent(&turn), None);
        for (hit, expected) in [
            (0, Some("0%")),
            (1, Some("<0,1%")),
            (9721, Some("97,2%")),
            (9999, Some(">99,9%")),
            (10000, Some("100%")),
            (10001, None),
        ] {
            turn.cached_input_tokens = Some(hit);
            assert_eq!(cache_percent(&turn).as_deref(), expected);
        }
        turn.input_tokens = Some(0);
        turn.cached_input_tokens = Some(0);
        assert_eq!(cache_percent(&turn), None);
    }

    #[test]
    fn preview_and_live_context_use_the_desktop_chart() {
        let mut sample = serde_json::from_str::<State>(include_str!("preview.json"))
            .unwrap()
            .context
            .unwrap();
        let (chart, basis) = parts(&sample).unwrap();
        assert_eq!(basis, 200_000.);
        assert_eq!(chart.len(), 7);
        assert_eq!(chart[1].label, "история сообщений");
        assert_eq!(chart[1].color, "#5cc784");
        assert!(chart[1].estimated);
        assert_eq!(chart[5].value, 48_726.);
        assert_eq!(chart[6].value, 25_000.);
        assert_eq!(chart.iter().map(|s| s.cells).sum::<u8>(), CELLS);
        sample.used = 201_000;
        let (chart, basis) = parts(&sample).unwrap();
        assert_eq!(chart.len(), 5);
        assert_eq!(basis, 200_000.);
        assert_eq!(chart.iter().map(|s| s.cells).sum::<u8>(), CELLS);
        assert_eq!(format::exact(Some(sample.used.into())), "201\u{202f}000");
        assert_eq!(format::tokens(Some(5_000.)), "5k");
    }

    #[test]
    fn sparse_chart_keeps_display_order_estimates_and_bound_checks() {
        let mut sample = serde_json::from_str::<State>(include_str!("preview.json"))
            .unwrap()
            .context
            .unwrap();
        let categories = &mut sample.breakdown.as_mut().unwrap().categories;
        categories.extend((0..22).map(|i| crate::wire::ContextCategory {
            name: format!("disabled_category_{i}"),
            tokens: 0,
        }));
        categories.push(crate::wire::ContextCategory {
            name: "user_memory".into(),
            tokens: 757,
        });
        let project = |result: Option<Chart>| {
            let (segments, basis) = result.unwrap();
            (basis.to_bits(), segments.into_iter().map(|part| {
                (part.label, part.color, part.value.to_bits(), part.estimated, part.cells)
            }).collect::<Vec<_>>())
        };
        let expected = |sample: &ContextUsage, data: Option<&ContextBreakdown>| chart(
            sample.used.into(),
            data.is_none_or(|value| value.estimated),
            sample.max.filter(|&n| n > 0).map(i64::from),
            sample.trigger.map(i64::from),
            data.into_iter().flat_map(|value| value.categories.iter())
                .map(|c| (c.name.clone(), f64::from(c.tokens), true)),
        );
        assert_eq!(project(parts(&sample)), project(expected(&sample, sample.breakdown.as_ref())));
        sample.breakdown.as_mut().unwrap().categories[5].name = "X".repeat(257);
        assert_eq!(project(parts(&sample)), project(expected(&sample, None)));
    }

    #[test]
    fn legacy_and_unknown_windows_never_invent_categories_or_capacity() {
        let mut sample: ContextUsage =
            serde_json::from_str(r#"{"used":60,"max":100,"trigger":90}"#).unwrap();
        let (chart, _) = parts(&sample).unwrap();
        assert_eq!(
            chart.iter().map(|s| s.label.as_ref()).collect::<Vec<_>>(),
            ["занято", "до автокомпакта", "резерв автокомпакта"]
        );
        sample.max = Some(0);
        let (chart, basis) = parts(&sample).unwrap();
        assert_eq!(basis, 60.);
        assert_eq!(chart.len(), 1);
        assert_eq!(chart[0].cells, CELLS);
        sample.used = 0;
        assert!(parts(&sample).is_none());
    }

    #[test]
    fn wide_breakdown_comparison_keeps_the_same_admitted_view() {
        let categories = (0..64)
            .map(|i| crate::wire::ContextCategory { name: format!("category_{i}"), tokens: i })
            .collect();
        let mut a = ContextUsage {
            used: 1000,
            max: Some(2000),
            trigger: None,
            breakdown: Some(ContextBreakdown { estimated: false, categories }),
        };
        let mut b = a.clone();
        assert!(same_chart_breakdown(&a, &b));
        b.breakdown.as_mut().unwrap().categories[63].tokens += 1;
        assert!(!same_chart_breakdown(&a, &b));
        a.breakdown.as_mut().unwrap().categories[40].name = "a".repeat(257);
        assert!(!same_chart_breakdown(&a, &b));
        b.breakdown.as_mut().unwrap().categories[10].name = "b".repeat(257);
        assert!(same_chart_breakdown(&a, &b));
        assert!(same_chart_breakdown(&b, &a));
        a.breakdown = None;
        assert!(same_chart_breakdown(&a, &b));
        assert!(same_chart_breakdown(&b, &a));
    }

    #[test]
    fn chart_memo_tracks_current_totals_breakdowns_and_popup_lifetime() {
        let sample = serde_json::from_str::<State>(include_str!("preview.json"))
            .unwrap()
            .context
            .unwrap();
        let mut memo = ChartMemo::default();
        let latest = sample.clone();
        let saved = memo.get(&sample).unwrap() as *const Chart;
        memo.update(Some(&sample), Some(&latest));
        assert!(std::ptr::eq(memo.get(&latest).unwrap(), saved));
        let mut changed = latest.clone();
        changed.used = latest.used + 1;
        memo.update(Some(&latest), Some(&changed));
        assert!(memo.0.get().is_none());
        assert_eq!(
            memo.get(&changed).unwrap().0.iter().map(|part| part.cells).sum::<u8>(),
            CELLS
        );
        let mut renamed = changed.clone();
        let category = &mut renamed.breakdown.as_mut().unwrap().categories[0];
        category.name = "новая_категория".into();
        memo.update(Some(&changed), Some(&renamed));
        assert!(memo.0.get().is_none());
        let (parts, _) = memo.get(&renamed).unwrap();
        assert!(parts.iter().any(|part| part.label == "новая категория"));
        memo.update(Some(&renamed), None);
        assert!(memo.0.get().is_none());
        memo.get(&renamed);
        memo.clear(); // Dismissed or hidden behind a child.
        assert!(memo.0.get().is_none());
    }

    #[test]
    fn invalid_breakdowns_compare_as_unavailable_without_retaining_names() {
        let category = |name| crate::wire::ContextCategory { name, tokens: 5 };
        let mut data = ContextUsage {
            used: 100,
            max: None,
            trigger: None,
            breakdown: Some(ContextBreakdown {
                estimated: false,
                categories: vec![category("x".repeat(257))],
            }),
        };
        let mut memo = ChartMemo::default();
        assert_eq!(memo.get(&data).unwrap().0[0].label, "занято");
        let mut bad = data.clone();
        bad.breakdown.as_mut().unwrap().categories = vec![category("один".into()); 129];
        memo.update(Some(&data), Some(&bad));
        assert!(memo.0.get().is_some());
        data.breakdown.as_mut().unwrap().categories = vec![category("сообщение".into())];
        memo.update(Some(&bad), Some(&data));
        assert!(memo.0.get().is_none());
        assert_eq!(memo.get(&data).unwrap().0[0].label, "сообщение");
        memo.clear();
        data.used = 0;
        assert!(memo.get(&data).is_none());
        memo.update(Some(&data), Some(&data));
        assert!(matches!(memo.0.get(), Some(None)));
    }

}

#[cfg(test)]
mod percentage_tests {
    use super::percent_of;

    #[test]
    fn context_percent_matches_desktop_rounding_and_preserves_overage() {
        assert_eq!(format!("{:.1}", percent_of(7., 2000.)), "0.4");
        assert_eq!(percent_of(125., 100.), 125.);
    }
}
