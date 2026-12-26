//! Adapt the current Desktop sample, never the phone's partial transcript.
use crate::{
    context_map::{Part, chart},
    wire::ContextUsage,
};

#[path = "../../branding/token_format.rs"]
pub(crate) mod format;

pub(crate) fn parts(sample: &ContextUsage) -> Option<(Vec<Part>, f64)> {
    let breakdown = sample.breakdown.as_ref().filter(|data| {
        data.categories.len() <= 128 && data.categories.iter().all(|c| c.name.len() <= 256)
    });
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
}
