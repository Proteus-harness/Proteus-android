// Shared from Proteus Desktop: src/ui/wheel/fades.rs (scripts/sync_desktop.py)
pub(in crate::ui) const PANEL: f32 = 22.;
pub(in crate::ui) const CHAT: f32 = 32.;

/// Also used directly in the existing chat and editor canvases, before
/// painting their native scrollbars and floating controls.
pub(in crate::ui) fn paint(
    bounds: Bounds<Pixels>,
    edges: Edges,
    background: Hsla,
    nominal: f32,
    window: &mut Window,
) {
    if edges == Edges::default() || bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
        return;
    }
    let requested = prefs::scaled(nominal).to_pixels(window.rem_size());
    let height = px(geometry::depth(bounds.size.height.into(), requested.into()));
    let clear = background.opacity(0.);
    for (visible, y, from, to) in [
        (edges.top, bounds.top(), background, clear),
        (edges.bottom, bounds.bottom() - height, clear, background),
    ] {
        if visible {
            window.paint_quad(fill(
                Bounds::new(point(bounds.left(), y), size(bounds.size.width, height)),
                linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)),
            ));
        }
    }
}
