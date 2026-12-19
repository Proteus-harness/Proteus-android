// Shared from Proteus Desktop: src/ui/extensions/declarative/steps.rs (scripts/sync_desktop.py)
/// Height of the track.
const PILL: f32 = 28.;
/// Room between the thumb and the track edge.
const INSET: f32 = 3.;
/// Width and height of a step tick.
const TICK: (f32, f32) = (2., 10.);
/// Share of the way the thumb covers each frame while it moves.
const EASE: f32 = 0.35;
#[derive(Clone, Copy)]
struct Colors {
    rest: Hsla,
    fill: Hsla,
    tick_on: Hsla,
    tick_off: Hsla,
    thumb: Hsla,
}
/// Where the thumb is drawn: it slides toward the chosen step over a few
/// frames, or jumps there when motion is reduced.
fn glide(thumb: &Rc<Cell<Option<f32>>>, target: f32, window: &mut Window, cx: &App) -> f32 {
    let at = match thumb.get() {
        Some(at) if motion::moves(cx) && (target - at).abs() > 0.01 => {
            window.request_animation_frame();
            at + (target - at) * EASE
        }
        _ => target,
    };
    thumb.set(Some(at));
    at
}

/// Centre of a step along the track; the end steps keep the thumb inside.
fn center(bounds: Bounds<Pixels>, count: usize, step: f32) -> Pixels {
    let edge = bounds.size.height / 2.;
    let run = bounds.size.width - edge * 2.;
    let share = if count > 1 {
        step / (count - 1) as f32
    } else {
        0.
    };
    bounds.left() + edge + run * share
}

fn nearest(bounds: Bounds<Pixels>, count: usize, x: Pixels) -> usize {
    (0..count)
        .min_by(|a, b| {
            let distance = |step: usize| (center(bounds, count, step as f32) - x).abs();
            f32::from(distance(*a)).total_cmp(&f32::from(distance(*b)))
        })
        .unwrap_or(0)
}

fn centered(center: Point<Pixels>, extent: gpui_kit::Size<Pixels>, color: Hsla) -> PaintQuad {
    fill(
        Bounds::new(
            center - point(extent.width / 2., extent.height / 2.),
            extent,
        ),
        color,
    )
}

fn pill_quads(
    bounds: Bounds<Pixels>,
    count: usize,
    at: f32,
    colors: Colors,
    corner: Pixels,
) -> [PaintQuad; 3] {
    let edge = bounds.size.height / 2.;
    let middle = bounds.center().y;
    let thumb_x = center(bounds, count, at);
    let filled = Bounds::new(
        bounds.origin,
        size(thumb_x + edge - bounds.left(), bounds.size.height),
    );
    let inset = bounds.size.height / PILL * INSET;
    let side = bounds.size.height - inset * 2.;
    let thumb = centered(point(thumb_x, middle), size(side, side), colors.thumb);
    let thumb_corners =
        Corners::all((corner - inset).max(px(1.))).clamp_radii_for_quad_size(thumb.bounds.size);
    [
        fill(bounds, colors.rest)
            .corner_radii(Corners::all(corner).clamp_radii_for_quad_size(bounds.size)),
        fill(filled, colors.fill)
            .corner_radii(Corners::all(corner).clamp_radii_for_quad_size(filled.size)),
        thumb.corner_radii(thumb_corners),
    ]
}

fn paint_pill(
    bounds: Bounds<Pixels>,
    count: usize,
    at: Option<f32>,
    colors: Colors,
    corner: Pixels,
    window: &mut Window,
) {
    let thumb = if let Some(at) = at {
        let [track, filled, thumb] = pill_quads(bounds, count, at, colors, corner);
        window.paint_quad(track);
        window.paint_quad(filled);
        Some(thumb)
    } else {
        window.paint_quad(
            fill(bounds, colors.rest)
                .corner_radii(Corners::all(corner).clamp_radii_for_quad_size(bounds.size)),
        );
        None
    };
    let edge = bounds.size.height / 2.;
    let middle = bounds.center().y;
    let thumb_x = thumb.as_ref().map(|thumb| thumb.bounds.center().x);
    let unit = bounds.size.height / PILL;
    let tick = size(unit * TICK.0, unit * TICK.1);
    for step in 0..count {
        let x = center(bounds, count, step as f32);
        if thumb_x.is_some_and(|thumb_x| (x - thumb_x).abs() < edge) {
            continue;
        }
        let color = if thumb_x.is_some_and(|thumb_x| x < thumb_x) {
            colors.tick_on
        } else {
            colors.tick_off
        };
        window.paint_quad(centered(point(x, middle), tick, color).corner_radii(tick.width / 2.));
    }
    if let Some(thumb) = thumb {
        window.paint_quad(thumb);
    }
}
