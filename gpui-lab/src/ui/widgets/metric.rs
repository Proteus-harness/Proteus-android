use super::*;
include!("../../../../branding/metric_count.rs");

// Same 18px, 12%-stroke ProgressCircle as Desktop's horizontal badges.
// gpui-pre has PathBuilder but no gpui-component registry on Android.
pub(super) fn ring(
    usage: &wire::ContextUsage,
    fraction: f32,
    scale: f32,
) -> impl IntoElement + use<> {
    let color = match usage.trigger.filter(|&limit| limit > 0) {
        Some(limit) if usage.used >= limit => RED,
        Some(limit) if u64::from(usage.used) * 5 >= u64::from(limit) * 4 => 0xeab96a,
        _ => QUIET,
    };
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = bounds.size.width * 0.12;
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
    .size(px(18. * scale))
    .flex_none()
}

fn shade(part: &crate::context_map::Part) -> u32 {
    u32::from_str_radix(part.color.trim_start_matches('#'), 16).unwrap_or(QUIET)
}

// One draw node, not 96 hit targets. A touch screen has no persistent hover,
// so the complete legend follows the chart in the same scrollable popup.
fn grid(parts: &[crate::context_map::Part], corners: Pixels) -> impl IntoElement + use<> {
    use crate::context_map::{CELLS, COLUMNS};
    let mut colors = [QUIET; CELLS as usize];
    let mut start = 0;
    for part in parts {
        let end = start + usize::from(part.cells);
        colors[start..end].fill(shade(part));
        start = end;
    }
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let pitch = ((bounds.size.width + px(3.)) / f32::from(COLUMNS)).min(px(17.));
            let side = (pitch - px(3.)).max(px(1.));
            let radius = (corners * 0.5).min(side * 0.25);
            let x = bounds.center().x - (pitch * f32::from(COLUMNS) - px(3.)) * 0.5;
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
    .w_full()
    .h(px(f32::from(CELLS / COLUMNS) * 17. - 3.))
    .flex_none()
}

pub(super) fn popup(value: Option<&wire::ContextUsage>, corners: Pixels) -> Div {
    use crate::context::{
        format::{exact, tokens},
        parts,
    };
    let mut body = col().gap(px(6.)).p_1().min_w_0();
    let Some(value) = value else {
        return body.child(small().child("Нет данных о контексте"));
    };
    let max = value.max.filter(|&n| n > 0);
    let used = exact(Some(value.used.into()));
    let headline = match max {
        Some(n) => format!(
            "Занято {used} / {} · {:.1}%",
            exact(Some(n.into())),
            f64::from(value.used) * 100. / f64::from(n)
        ),
        None => format!("Занято {used}"),
    };
    body = body.child(
        div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .child(headline),
    );
    if let Some(n) = max {
        let mut headroom = format!(
            "Свободно {}",
            exact(Some(n.saturating_sub(value.used).into()))
        );
        if let Some(at) = value.trigger.filter(|&n| n > 0) {
            headroom.push_str(&format!(" · Автокомпакт {}", exact(Some(at.into()))));
        }
        body = body.child(small().flex_none().child(headroom));
    } else {
        body = body.child(
            small()
                .flex_none()
                .child("Размер окна неизвестен. Показаны только занятые токены."),
        );
    }
    if value.breakdown.as_ref().is_some_and(|b| b.estimated) {
        body = body.child(small().flex_none().child("Локальная оценка"));
    }
    let Some((segments, basis)) = parts(value) else {
        return body;
    };
    body.child(grid(&segments, corners))
        .children(segments.into_iter().map(|part| {
            let amount = tokens(Some(part.value.round()));
            let prefix = if part.estimated { "≈ " } else { "" };
            let percent = format!("{:.1}%", part.value * 100. / basis);
            row()
                .gap(px(6.))
                .flex_none()
                .text_size(px(13.))
                .line_height(px(18.))
                .child(
                    div()
                        .size(px(9.))
                        .rounded_full()
                        .bg(rgb(shade(&part)))
                        .flex_none(),
                )
                .child(div().flex_1().min_w_0().child(part.label.into_owned()))
                .child(div().flex_none().child(format!("{prefix}{amount}")))
                .child(
                    small()
                        .flex_none()
                        .min_w(px(46.))
                        .text_right()
                        .child(percent),
                )
        }))
}
