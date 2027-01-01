//! The run survives streaming, prompts and virtual-list unmounts; its painted
//! caption and stopwatch subscribe independently, only where actually shown.
use super::*;
use crate::animation::activity::{self as model, Placement, Stopwatch};

use crate::ui::motion::busy_indicator::caption_runs;

// Keep the ticker on the label entity, not on the chat or its virtual list.
// Rebinding a recycled row must never paint the previous occupant's name.
#[derive(IntoElement)]
struct BusyTitle(SharedString);

pub(in crate::ui) fn title(text: SharedString, running: bool) -> AnyElement {
    if running {
        BusyTitle(text).into_any_element()
    } else {
        faded(text).into_any_element()
    }
}

impl RenderOnce for BusyTitle {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        w.with_global_id("busy-title".into(), |id, w| {
            w.with_element_state(id, |view: Option<Entity<TitleView>>, _| {
                let view = view.filter(|v| v.read(cx).0 == self.0)
                    .unwrap_or_else(|| cx.new(|_| TitleView(self.0)));
                (view.clone(), view)
            })
        })
    }
}

struct TitleView(SharedString);

impl Render for TitleView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sweep(&self.0, w, cx)
    }
}

fn sweep(text: &SharedString, w: &Window, cx: &mut App) -> AnyElement {
    let phase = motion::phase(w, cx);
    let runs = caption_runs(text, &w.text_style(), rgb(theme().dim).into(), rgb(theme().ink).into(), phase);
    let child = div().min_w_0().max_w_full().truncate()
        .child(StyledText::new(text.clone()).with_runs(runs));
    if phase.is_some() {
        motion::Ticking { child, second: None }.into_any_element()
    } else {
        child.into_any_element()
    }
}

pub(in crate::ui) struct Activity {
    text: SharedString,
    inline: bool,
    queued: usize,
    elapsed: Entity<Elapsed>,
    model_elapsed: Option<Entity<Elapsed>>,
}

impl Activity {
    pub(in crate::ui) fn window_activation_changed(&mut self, active: bool, cx: &mut Context<Self>) {
        if active {
            cx.notify();
        } else {
            motion::pause(cx);
        }
    }
}

impl Render for Activity {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        surfaces::feedback::activity().flex_initial().max_w_full().truncate()
            .text_size(px(14.)).line_height(px(20.))
            .child(sweep(&self.text, w, cx))
    }
}

struct Elapsed(Stopwatch);

impl Render for Elapsed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, next) = self.0.sample(motion::frame_time(cx));
        let timer = surfaces::feedback::timer(rgb(theme().dim).into())
            .text_size(px(14.)).line_height(px(20.));
        // The paint-only subscription needs a nonzero, visible anchor even
        // before the first delayed tick. Offscreen timers never keep it alive.
        let child = match text {
            Some(label) => timer.child(label),
            None => timer.size(px(1.)),
        };
        motion::Ticking { child, second: Some(next) }
    }
}

// Start at first observed execution, never at approval or at a timestamp
// from a different device's wall clock. The enclosing tool row supplies its ID.
#[derive(IntoElement)]
pub(super) struct CommandTimer;

impl RenderOnce for CommandTimer {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        w.with_global_id("command-elapsed".into(), |id, w| {
            w.with_element_state(id, |old: Option<Entity<Elapsed>>, _| {
                let view = old.unwrap_or_else(|| cx.new(|_| Elapsed(Stopwatch::delayed(0, Instant::now()))));
                (view.clone(), view)
            })
        })
    }
}

#[derive(Default)]
pub(super) struct ToolActivity<'a> {
    pub(super) header: Option<Entity<Activity>>,
    pub(super) clock: Option<AnyElement>,
    inline: Option<(&'a str, Entity<Activity>)>,
}

impl ToolActivity<'_> {
    pub(super) fn name(&self, id: &str, name: SharedString) -> AnyElement {
        if let Some((last, caption)) = &self.inline && *last == id {
            return caption.clone().into_any_element();
        }
        div().min_w_0().text_size(px(14.)).child(faded(name)).into_any_element()
    }
}

impl Chat {
    pub(super) fn sync_activity(&mut self, state: &wire::State, reset: bool, cx: &mut Context<Self>) {
        if state.run_id.is_none() {
            self.thinking = None;
            return;
        }
        let (text, inline, age) = model::caption(&state.messages, state.model_wait_ms);
        let now = Instant::now();
        let waiting = age.map(|ms| Stopwatch::delayed(ms, now));
        let queued = state.messages.iter().rev().take_while(|m| m.id.starts_with("queued-")).count();
        if !reset && self.thread.tail.run_id == state.run_id && let Some(view) = &self.thinking {
            view.update(cx, |view, cx| {
                view.queued = queued;
                view.inline = inline;
                match (waiting, &view.model_elapsed) {
                    (Some(timer), Some(entity)) => entity.update(cx, |elapsed, cx| {
                        elapsed.0 = timer;
                        cx.notify();
                    }),
                    (Some(timer), None) => view.model_elapsed = Some(cx.new(|_| Elapsed(timer))),
                    (None, _) => view.model_elapsed = None,
                }
                if view.text.as_ref() != text {
                    view.text = text.into();
                    cx.notify();
                }
            });
        } else {
            // The wire has a run ID but no start timestamp. Anchor on first
            // observation even if the first snapshot already streams text.
            let elapsed = cx.new(|_| Elapsed(Stopwatch::run(now)));
            let model_elapsed = waiting.map(|timer| cx.new(|_| Elapsed(timer)));
            self.thinking = Some(cx.new(|_| Activity { text: text.into(), inline, queued, elapsed, model_elapsed }));
        }
    }

    // Re-evaluate placement from the projected neighbors, not a saved index:
    // history prepends, chain toggles and compact mode can all move the head.
    fn activity_placement(&self, index: usize, view: &Activity) -> (Placement, bool) {
        let Some(Row::Tools(range, _)) = index.checked_sub(1).and_then(|i| self.items.get(i)) else {
            return (Placement::Footer, false);
        };
        if range.end + view.queued != self.thread.rows.len() {
            return (Placement::Footer, false);
        }
        let open = tool_header(&self.thread, range)
            .map(|id| self.thread.open.contains(&format!("chain:{id}")));
        model::placement(open, view.inline)
    }

    pub(super) fn tool_activity(&self, index: usize, cx: &App) -> ToolActivity<'_> {
        if !matches!(self.items.get(index + 1), Some(Row::Activity)) {
            return ToolActivity::default();
        }
        let Some(caption) = &self.thinking else { return ToolActivity::default() };
        let view = caption.read(cx);
        let (placement, chain) = self.activity_placement(index + 1, view);
        ToolActivity {
            header: (placement == Placement::Header).then(|| caption.clone()),
            clock: chain.then(|| view.elapsed.clone().into_any_element()),
            inline: (placement == Placement::LastTool).then(|| {
                let last = &self.thread.rows[self.thread.rows.len() - view.queued - 1];
                (last.id.as_str(), caption.clone())
            }),
        }
    }

    pub(super) fn activity_footer(&self, index: usize, cx: &App) -> Div {
        // Reserve the same 24px timestamp line when the caption moves into a
        // tool. No hidden view, no extra remeasurement on a chain toggle.
        let line = surfaces::feedback::activity().h(px(24.));
        let Some(caption) = &self.thinking else { return line };
        let (placement, chain) = self.activity_placement(index, caption.read(cx));
        if placement != Placement::Footer {
            return line;
        }
        // Compact chains already own a root-run timer in their header.
        line.when(chain, |line| line.pl_4()).child(caption.clone())
            .when(!chain, |line| line.gap_2().children(caption.read(cx).model_elapsed.clone()))
    }
}

#[cfg(test)]
#[::core::prelude::v1::test]
fn caption_paint_moves_the_highlight_without_splitting_cyrillic() {
    let style = TextStyle::default();
    let base = Hsla::from(rgb(theme().dim));
    let bright = Hsla::from(rgb(theme().ink));
    let text = "Думаю";
    let colors = |phase| {
        let runs = caption_runs(text, &style, base, bright, phase);
        assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
        let mut colors = Vec::new();
        for run in runs {
            assert_eq!(run.len % 2, 0);
            colors.extend(std::iter::repeat_n(run.color, run.len / 2));
        }
        colors
    };
    assert_eq!(colors(None), vec![base; 5]);
    let first = colors(Some(1. / 7.));
    let last = colors(Some(5. / 7.));
    assert!(first[0].l > last[0].l);
    assert!(first[4].l < last[4].l);
}
