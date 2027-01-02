use super::*;
use crate::indicators::Ring;
use std::sync::LazyLock;
// GPUI Mobile still exposes the tuple constructor for font features.
static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
include!("../../../../branding/ring_label.rs");

#[derive(IntoElement)]
struct Digits(SharedString, Pixels);

impl RenderOnce for Digits {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        ring_label(self.0, self.1, window.text_style().color, window)
    }
}
include!("../../../../branding/metric_count.rs");

pub(super) fn diameter(scale: f32) -> Pixels {
    px(STRIP_DIAMETER * scale)
}

pub(super) fn percent(fraction: f32) -> String {
    format!("{:.0}%", 100. * fraction.clamp(0., 1.))
}

// Reserve the same square on both hosts; only the number-only mode is text.
pub(super) fn ring(fraction: f32, scale: f32, color: u32, display: Ring) -> Div {
    let fraction = fraction.clamp(0., 1.);
    if display == Ring::Number {
        return div()
            .flex_none()
            .whitespace_nowrap()
            .line_height(relative(1.))
            .when(color != theme().quiet, |d| d.text_color(rgb(color)))
            .font_features(TABULAR.clone())
            .child(percent(fraction));
    }
    let diameter = diameter(scale);
    let percent = fraction.clamp(0., 1.) * 100.;
    let arc = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = bounds.size.width * STROKE_RATIO;
            let radius = (bounds.size.width - width) * 0.5;
            let center = bounds.center();
            let ink: Hsla = rgb(color).into();
            for (value, color) in [(1., ink.opacity(0.2)), (fraction.min(1.), ink)] {
                if value <= 0. {
                    continue;
                }
                let mut line = PathBuilder::stroke(width);
                line.move_to(point(center.x, center.y - radius));
                // Two arcs also work for a complete circle (start == end).
                for f in [value * 0.5, value] {
                    let angle = f * std::f32::consts::TAU;
                    let at = point(
                        center.x + radius * angle.sin(),
                        center.y - radius * angle.cos(),
                    );
                    line.arc_to(point(radius, radius), px(0.), false, true, at);
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0();
    div()
        .relative()
        .size(diameter)
        .flex_none()
        .when(color != theme().quiet, |d| d.text_color(rgb(color)))
        .child(arc)
        .when(display == Ring::RingNumber, |d| {
            d.child(Digits(format!("{percent:.0}").into(), diameter))
        })
}

fn shade(part: &crate::context_map::Part) -> u32 {
    u32::from_str_radix(part.color.trim_start_matches('#'), 16).unwrap_or(theme().quiet)
}

// One hit region, shared by all cells. Touch selects the nearest square;
// there is no permanent legend or separate row of touch targets.
fn grid(
    parts: &[crate::context_map::Part],
    corners: Pixels,
    cx: &Context<Chat>,
) -> impl IntoElement + use<> {
    use crate::context_map::{CELLS, COLUMNS};
    let mut colors = [theme().quiet; CELLS as usize];
    let mut start = 0;
    for part in parts {
        let end = start + usize::from(part.cells);
        colors[start..end].fill(shade(part));
        start = end;
    }
    let geometry = Rc::new(Cell::new(None));
    let saved = geometry.clone();
    let grid = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let pitch = ((bounds.size.width + px(3.)) / f32::from(COLUMNS)).min(px(17.));
            let side = (pitch - px(3.)).max(px(1.));
            let radius = (corners * 0.5).min(side * 0.25);
            let x = bounds.center().x - (pitch * f32::from(COLUMNS) - px(3.)) * 0.5;
            saved.set(Some((point(x, bounds.top()), pitch)));
            for (i, color) in colors.into_iter().enumerate() {
                let at = point(
                    x + pitch * (i % COLUMNS as usize) as f32,
                    bounds.top() + pitch * (i / COLUMNS as usize) as f32,
                );
                window.paint_quad(
                    fill(Bounds::new(at, size(side, side)), rgb(color)).corner_radii(radius),
                );
            }
        },
    )
    .size_full();
    div()
        .id("context-map")
        .w_full()
        .h(px(f32::from(CELLS / COLUMNS) * 17. - 3.))
        .flex_none()
        .child(grid)
        .on_click(cx.listener(move |chat, event: &ClickEvent, _, cx| {
            let Some((start, pitch)) = geometry.get() else {
                return;
            };
            let at = event.position() - start;
            let col = ((at.x + px(1.5)) / pitch).floor();
            let row = ((at.y + px(1.5)) / pitch).floor();
            if !(0.0..f32::from(COLUMNS)).contains(&col)
                || !(0.0..f32::from(CELLS / COLUMNS)).contains(&row)
            {
                return;
            }
            let index = row as usize * usize::from(COLUMNS) + col as usize;
            chat.context_cell = (chat.context_cell != Some(index)).then_some(index);
            cx.notify();
        }))
}

// Desktop declarative notes use small muted text, not chat secondary text.
pub(super) fn note() -> Div {
    small().min_w_0().text_xs().text_color(rgb(theme().quiet))
}

use crate::context::percent_of;

pub(super) fn popup(chat: &Chat, cx: &Context<Chat>) -> Div {
    let value = chat.thread.tail.context.as_ref();
    use crate::context::format::{exact, tokens};
    let mut body = col().gap_3().min_w_0();
    let Some(value) = value else {
        return body
            .child(div().flex_none().child("Занято — / —"))
            .child(note().flex_none().child("Нет данных о расходе окна контекста."));
    };
    let max = value.max.filter(|&n| n > 0);
    let used = exact(Some(value.used.into()));
    let headline = match max {
        Some(n) => format!(
            "Занято {used} / {} · {:.1}%",
            exact(Some(n.into())),
            percent_of(f64::from(value.used), f64::from(n))
        ),
        None => format!("Занято {used}"),
    };
    body = body.child(div().flex_none().child(headline));
    let chart = chat.context_chart.get(value);
    let detail = chart.and_then(|(segments, basis)| {
        let mut at = chat.context_cell?;
        for part in segments {
            if at < usize::from(part.cells) {
                let amount = tokens(Some(part.value.round()));
                let prefix = if part.estimated { "≈ " } else { "" };
                return Some(format!(
                    "{} · {prefix}{amount} · {prefix}{:.1}%",
                    part.label,
                    percent_of(part.value, *basis)
                ));
            }
            at -= usize::from(part.cells);
        }
        None
    });
    if max.is_none() {
        let message = if chart.is_some() {
            "Размер окна контекста неизвестен. Карта показывает только занятые токены."
        } else {
            "Размер окна контекста неизвестен."
        };
        body = body.child(note().flex_none().child(message));
    }
    let free = max.map(|n| {
        format!(
            "Свободно {}",
            exact(Some(n.saturating_sub(value.used).into()))
        )
    });
    let trigger = value
        .trigger
        .filter(|&at| at > 0)
        .map(|at| format!("Автокомпакт {}", exact(Some(at.into()))));
    let headroom = [free, trigger]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    if !headroom.is_empty() {
        body = body.child(note().flex_none().child(headroom));
    }
    if value.breakdown.as_ref().is_some_and(|b| b.estimated) {
        body = body.child(note().flex_none().child("Локальная оценка"));
    }
    if let Some((segments, _)) = chart {
        body = body.child(grid(segments, chat.corners(), cx));
    }
    // A tap is the mobile equivalent of a tooltip, not a replacement for headroom.
    if let Some(label) = detail {
        body = body.child(note().flex_none().child(label));
    }
    body
}
