use super::*;
include!("../../../../branding/metric_count.rs");

// Same 18px, 12%-stroke ProgressCircle as Desktop's horizontal badges.
// gpui-pre has PathBuilder but no gpui-component registry on Android.
pub(super) fn ring(usage: wire::ContextUsage, fraction: f32, scale: f32) -> impl IntoElement {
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

pub(super) fn popup(value: Option<wire::ContextUsage>) -> Div {
    let mut body = col()
        .gap_2()
        .p_1()
        .child(div().font_weight(FontWeight::SEMIBOLD).child("Контекст"));
    let Some(value) = value else {
        return body.child(small().child("Нет данных"));
    };
    for (label, number) in [
        ("Занято", Some(value.used)),
        ("Размер окна", value.max.filter(|&n| n > 0)),
        ("Автосжатие", value.trigger.filter(|&n| n > 0)),
    ] {
        if let Some(number) = number {
            body = body.child(
                row()
                    .justify_between()
                    .child(label)
                    .child(number.to_string()),
            );
        }
    }
    body
}
