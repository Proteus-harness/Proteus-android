// Shared from Proteus Desktop: src/ui/motion/disclosure.rs (scripts/sync_desktop.py)
fn preview_with_progress<P: IntoElement, E: IntoElement>(
    key: SharedString,
    open: bool,
    progress: Option<f32>,
    preview: impl FnOnce() -> P,
    content: impl FnOnce() -> E,
) -> AnyElement {
    // Both endpoints are needed while moving, including a closing or reversed
    // transition. At rest, neither hidden branch needs to be constructed.
    // Consume the builders now; Reveal retains only the resulting elements.
    let preview = (!open || progress.is_some()).then(|| {
        div()
            .id("preview")
            .w_full()
            .child(preview())
            .into_any_element()
    });
    let content = (open || progress.is_some()).then(content);
    let content = div()
        .id("content")
        .w_full()
        .children(content)
        .into_any_element();
    let id = ElementId::Name(key);
    match preview {
        Some(preview) => Reveal::preview(id, progress, open, preview, content),
        None => Reveal::new(id, None, content),
    }
    .into_any_element()
}
