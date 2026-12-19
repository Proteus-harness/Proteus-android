// Shared from Proteus Desktop: src/ui/motion/shimmer.rs (scripts/sync_desktop.py)
fn caption_runs(
    text: &str,
    style: &TextStyle,
    base: Hsla,
    highlight: Hsla,
    phase: Option<f32>,
) -> Vec<TextRun> {
    if text.is_empty() {
        return Vec::new();
    }
    let run = |len, color| {
        let mut run = style.to_run(len);
        run.color = color;
        run
    };
    let Some(phase) = phase else {
        return vec![run(text.len(), base)];
    };

    let count = text.chars().count() as f32;
    let center = phase * 1.4 - 0.2;
    let mut runs: Vec<TextRun> = Vec::new();
    for (index, ch) in text.chars().enumerate() {
        let distance = (index as f32 / count - center).abs();
        let opacity = (1. - distance / 0.2).max(0.);
        let color = base.blend(highlight.opacity(opacity));
        // GPUI merges equal adjacent styles during shaping. Do it before
        // building the runs, so the unlit text does not clone a font per char.
        if let Some(last) = runs.last_mut()
            && last.color == color
        {
            last.len += ch.len_utf8();
        } else {
            runs.push(run(ch.len_utf8(), color));
        }
    }
    runs
}
