// Shared from Proteus Desktop: src/ui/extensions/declarative/badge/metric.rs (scripts/sync_desktop.py)
const STRIP_DIAMETER: f32 = 18.;
const STROKE_RATIO: f32 = 0.12;
const INNER_DIAMETER_RATIO: f32 = 1. - 2. * STROKE_RATIO;
static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
// Shared GPUI label: scale digits to the existing ring, never the other way around.
fn ring_label(
    text: SharedString,
    diameter: Pixels,
    ink: Hsla,
    window: &Window,
) -> impl IntoElement + use<> {
    let mut style = window.text_style();
    style.color = ink;
    style.font_features = TABULAR.clone();
    style.font_weight = FontWeight::SEMIBOLD;
    let runs = [style.to_run(text.len())];
    let system = window.text_system();
    let mut size = diameter * if text.len() == 1 { 0.52 } else { 0.46 };
    let mut line = system.shape_line(text.clone(), size, &runs, None);
    // Leave a gap even at the outside corners of “100”. Fitting just
    // the baseline width lets those corners touch the circular stroke.
    let mut digit_height = line
        .runs
        .first()
        .map(|run| system.cap_height(run.font_id, size))
        .filter(|height| *height > px(0.))
        .unwrap_or(size * 0.7);
    let inner = diameter * (INNER_DIAMETER_RATIO - 0.08);
    let diagonal = px(line.width().as_f32().hypot(digit_height.as_f32()));
    if diagonal > inner {
        let ratio = inner / diagonal;
        size *= ratio;
        digit_height *= ratio;
        line = system.shape_line(text, size, &runs, None);
    }
    let line_height = size.round();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let origin = centered_origin(&line, bounds.center(), line_height, digit_height);
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
        },
    )
    .absolute()
    .inset_0()
}

fn centered_origin(
    line: &LineLayout,
    center: Point<Pixels>,
    line_height: Pixels,
    digit_height: Pixels,
) -> Point<Pixels> {
    let baseline = (line_height + line.ascent - line.descent) / 2.;
    center - point(line.width / 2., baseline - digit_height / 2.)
}
