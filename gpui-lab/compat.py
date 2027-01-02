"""Prepare ABI-local source patches from Cargo.lock without editing Cargo's cache."""
import json
from pathlib import Path
from stat import S_IMODE
import shutil
import subprocess
import sys
from tempfile import mkdtemp


target = sys.argv[1]
packages = json.loads(subprocess.check_output([
    '../scripts/forge', 'metadata', '--locked', '--format-version', '1', '--filter-platform', target
]))['packages']
# Hand the original locked graph to the packaging step, not the patched graph.
if len(sys.argv) > 2:
    Path(sys.argv[2]).write_text(json.dumps({'target': target, 'packages': packages}))
# Keep a separate manifest so Cargo treats the adjusted packages as path
# dependencies. A global paths= override would also affect wgpu-hal 29.
out = Path('build') / target
out.mkdir(parents=True, exist_ok=True)
manifest = Path('Cargo.toml').read_text().replace('[lib]', '[lib]\npath = "../../src/lib.rs"')
manifest = manifest.replace('path = "../native"', 'path = "../../../native"')
manifest = manifest.replace('[package]', '[package]\nbuild = "../../build.rs"')
lock = Path('Cargo.lock').read_text()
patches = {}


def publish_changed(parent, files):
    staging = Path(mkdtemp(prefix=".metadata-", dir=parent))
    preserve = False
    try:
        previous = staging / "previous"
        previous.mkdir()
        changes = []
        for name, text in files:
            path = parent / name
            existing = path.exists()
            if existing and path.read_text() == text:
                continue
            staged = staging / name
            staged.write_text(text)
            backup = previous / name if existing or path.is_symlink() else None
            if backup is not None:
                shutil.copy2(path, backup, follow_symlinks=False)
            if existing:
                staged.chmod(S_IMODE(path.stat().st_mode))
            changes.append((staged, path, backup))
        # Stage both files first, and keep the previous coherent pair when
        # a later replacement fails under the ABI's normal build lock.
        applied = []
        try:
            for staged, path, backup in changes:
                staged.replace(path)
                applied.append((path, backup))
        except OSError:
            for path, backup in reversed(applied):
                try:
                    if backup is None:
                        path.unlink()
                    else:
                        backup.replace(path)
                except OSError as error:
                    preserve = True
                    raise RuntimeError(f"Previous overlay metadata preserved at {previous}") from error
            raise
    finally:
        if not preserve:
            shutil.rmtree(staging)


def refresh_source(source, dest, edited, identity):
    marker = dest.with_name(f'.{dest.name}.proteus-source')
    manifest = dest / 'Cargo.toml'
    # The marker and edited sources can survive a partially cleaned build.
    # Reuse a generation only if Cargo can still load its original manifest.
    if (marker.is_file() and marker.read_text() == identity
            and manifest.is_file() and manifest.read_bytes() == (source / manifest.name).read_bytes()
            and all((dest / path).is_file() and (dest / path).read_text() == code
                    for path, code in edited.items())):
        return
    # Complete every transform before retiring the old source generation.
    # An overlay would retain files deleted by a new upstream or patch set.
    temporary = Path(mkdtemp(prefix=f'.{dest.name}-', dir=dest.parent))
    staged = temporary / 'source'
    stamp = temporary / 'source-id'
    previous = temporary / 'previous'
    published = False
    try:
        # This is a Cargo path dependency: do not inherit old cache mtimes.
        shutil.copytree(source, staged, copy_function=shutil.copy,
                        ignore=shutil.ignore_patterns('.git', 'target'))
        for path, code in edited.items():
            (staged / path).write_text(code)
        stamp.write_text(identity)
        if dest.exists():
            if dest.is_symlink() or not dest.is_dir():
                raise ValueError(f'Expected an overlay directory: {dest}')
            dest.replace(previous)
        try:
            staged.replace(dest)
            try:
                stamp.replace(marker)
            except OSError:
                dest.replace(staged)
                raise
        except OSError:
            if previous.exists():
                try:
                    previous.replace(dest)
                except OSError as error:
                    raise RuntimeError(f'Previous overlay preserved at {previous}') from error
            raise
        published = True
    finally:
        # If the rollback itself failed, do not remove the last good copy.
        if published or not previous.exists():
            shutil.rmtree(temporary)


def patch(name, version, files):
    global lock
    pkg, = [p for p in packages if p['name'] == name and p['version'] == version]
    source = Path(pkg['manifest_path']).parent
    dest = out / name
    source_id = pkg['source']
    registry = 'crates-io' if source_id.startswith('registry+') else source_id.split('?')[0].removeprefix('git+')
    # The only lockfile change permitted is the source of each patched crate.
    start = lock.index(f'[[package]]\nname = "{name}"\nversion = "{version}"\n')
    end = lock.index('\n[[package]]', start)
    lines = lock[start:end].splitlines(keepends=True)
    if f'source = "{source_id}"\n' not in lines:
        raise ValueError(f'Unexpected source of {name}')
    identity_fields = ('name =', 'version =', 'source =', 'checksum =')
    identity = ''.join(line for line in lines if line.startswith(identity_fields))
    identity += json.dumps(sorted(files)) + '\n'
    edited = {path: transform((source / path).read_text()) for path, transform in files.items()}
    refresh_source(source, dest, edited, identity)
    patches.setdefault(registry, []).append(name)
    lock = lock[:start] + ''.join(line for line in lines if not line.startswith(('source =', 'checksum ='))) + lock[end:]


def replace_once(text, needle, replacement):
    if text.count(needle) != 1:
        raise ValueError('Dependency no longer matches patch: ' + needle[:60])
    return text.replace(needle, replacement)


def file_fonts(text):
    # Only touch the glyph raster step, not shaping, line measurement or
    # atlas caching. The callback lets the app supply the pinned Desktop
    # renderer without changing the dependency graph of the patched crate.
    text = replace_once(text, 'impl CosmicTextSystem {', '''pub type ColorGlyphRenderer = fn(
    &cosmic_text::Font, &cosmic_text::fontdb::Database, &RenderGlyphParams,
) -> Option<swash::scale::image::Image>;
pub static ANDROID_COLR_V1: std::sync::OnceLock<ColorGlyphRenderer> = std::sync::OnceLock::new();

impl CosmicTextSystem {''')
    text = replace_once(text, 'postscript_name == "NotoColorEmoji"',
                        'postscript_name.contains("Emoji")')
    needle = '        let mut scaler = self\n            .swash_scale_context'
    text = replace_once(text, needle, '''        if params.is_emoji
            && let Some(render) = ANDROID_COLR_V1.get()
            && let Some(image) = render(&loaded_font.font, self.font_system.db(), params)
        {
            return Ok(image);
        }

''' + needle)
    # A plain outline in a color face still needs four bytes per atlas texel.
    needle = '            swash::scale::image::Content::Mask => {'
    text = replace_once(text, needle, needle + '''
                if params.is_emoji {
                    let rgba = image.data.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                    return Ok((bitmap_size, rgba));
                }''')
    needle = '    pub fn new_without_system_fonts('
    return replace_once(text, needle, '''    // Proteus: Android's read-only system fonts can be mapped on demand.
    // Only called at platform startup, before any family lookups.
    #[cfg(target_os = "android")]
    pub fn register_android_fonts(&self, paths: &[&str]) {
        use std::os::unix::fs::MetadataExt;
        let mut state = self.0.write();
        let db = state.font_system.db_mut();
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            let std::result::Result::Ok(file) = std::fs::metadata(path) else { continue };
            if seen.insert((file.dev(), file.ino())) {
                if let Err(error) = db.load_font_file(path) {
                    log::warn!("cannot map system font {path}: {error}");
                }
            }
        }
    }

''' + needle)


def android_fonts(text):
    # Android 10+ can tell us the actual font files, including OEM or
    # updated faces. Some builds store country flags in a separate face.
    # Avoid upstream's CBDT-only filter and NativeActivity-only asset path.
    helpers = text.index('/// Check whether a TrueType/OpenType font file contains CBDT')
    text = text[:helpers] + text[text.index('impl AndroidPlatform {', helpers):]
    flags = text.index('                // Emoji fonts —')
    text = text[:flags] + text[text.index('                // Serif (fallback)', flags):]
    start = text.index('            let mut font_data:')
    end = text.index('        }\n\n        let displays = if headless', start)
    return text[:start] + '''            let mut matcher = ndk::font::FontMatcher::new();
            let emoji = matcher.match_font(c"sans-serif", &"😀".encode_utf16().collect::<Vec<_>>(), None);
            let flags = matcher.match_font(c"sans-serif", &"🇯🇵".encode_utf16().collect::<Vec<_>>(), None);
            let mut paths = font_paths.to_vec();
            paths.push(emoji.path().to_str().unwrap_or("/system/fonts/NotoColorEmoji.ttf"));
            paths.push(flags.path().to_str().unwrap_or("/system/fonts/NotoColorEmojiFlags.ttf"));
            text_system.register_android_fonts(&paths);
''' + text[end:]


def goldfish(text):
    # Goldfish gfxstream's on_vkQueueSubmit reads pWaitSemaphoreValues even
    # when only the signals use timeline semaphores. Vulkan ignores the values
    # of binary semaphores. Supply aligned dummy entries on both sides.
    needle = '        let mut uses_timeline = false;'
    return replace_once(text, needle, '''        // Proteus: avoid a null value array on Android Goldfish.
        if !wait_semaphores.values.is_empty() || !signal_semaphores.values.is_empty() {
            wait_semaphores.pad_values();
            signal_semaphores.pad_values();
        }
''' + needle)


def grid_template(text):
    # Desktop's fractional track keeps animated height, paint and hit tests
    # in the same layout pass. Keep the upstream 1fr default on other grids.
    start = text.index('/// A simplified representation of the grid-template-* value')
    end = text.index('/// The CSS styling', start)
    return text[:start] + Path('../branding/grid_template.rs').read_text() + '\n' + text[end:]


def grid_defaults(text):
    marker = '            min_size: GridTemplateMinSize::'
    if text.count(marker) != 6:
        raise ValueError('Review gpui grid helpers')
    return text.replace(marker, '            fraction: 1.,\n' + marker)


def flexible_rows(text):
    for minimum in ('length(0.0_f32)', 'min_content()'):
        text = replace_once(text, f'minmax({minimum}, fr(1.0_f32))',
                            f'minmax({minimum}, fr(template.fraction.max(0.)))')
    return text


def text_layout_engine(text):
    # Keep the Taffy context private; only replay the original text measurement.
    needle = 'impl TaffyLayoutEngine {'
    return replace_once(flexible_rows(text), needle, needle + '''
    pub(crate) fn remeasure_text(
        &mut self,
        node: LayoutId,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(context) = self.taffy.get_node_context_mut(node.into()) {
            (context.measure)(
                size.map(Some),
                size.map(AvailableSpace::Definite),
                window,
                cx,
            );
        }
    }
''')


def pending_tap(text):
    # Use GPUI's actual recognizer. A second contact, pan, claimed drag,
    # interrupted fling or cancelled tap must not create a second press.
    needle = '    pub(crate) fn has_momentum(&self) -> bool {'
    return replace_once(text, needle, """    pub(crate) fn pending_tap(&self) -> bool {
        matches!(self.state, TouchGestureState::Pending { .. })
    }

""" + needle)


def touch_feedback(text):
    # GPUI dispatches the mouse down/up pair together after recognizing a
    # tap. Ask for paint on the edges only; never synthesize click, focus
    # or IME events and never invalidate on every scroll/move sample.
    needle = '    fn dispatch_touch_event(&mut self, event: &TouchEvent, cx: &mut App) {'
    text = replace_once(text, needle, """    pub(crate) fn pressing_touch(&self) -> bool {
        self.last_input_was_touch() && self.touch_gestures.pending_tap() && self.is_window_active()
    }

""" + needle + """
        let was_pending = self.touch_gestures.pending_tap();""")
    needle = '        // The platform\'s touch-release handler may inspect the input handler'
    text = replace_once(text, needle, """        if was_pending != self.touch_gestures.pending_tap() {
            self.refresh();
        }
""" + needle)
    # A long press can take over from a timer with no raw move event.
    needle = '                    self.touch_gestures.resolve_long_press(claimed);'
    return replace_once(text, needle, needle + """
                    if claimed { self.refresh(); }""")


def pressed_paint(text):
    # Reuse the existing, occlusion-aware hit test and the same styles as
    # mouse input. This is deliberately paint-only: no clicked state to
    # leak into a reused list slot, and no changes to layout or gestures.
    needle = '                let style = self.compute_style_internal(hitbox, element_state.as_mut(), window, cx);'
    return replace_once(text, needle, """                let mut style = self.compute_style_internal(hitbox, element_state.as_mut(), window, cx);
                if (self.active_style.is_some() || self.group_active_style.is_some())
                    && window.pressing_touch()
                {
                    if let Some(group) = &self.group_active_style
                        && GroupHitboxes::get(&group.group, cx).is_some_and(|id| id.is_hovered(window))
                    {
                        style.refine(&group.style);
                    }
                    if let Some(active) = &self.active_style
                        && hitbox.is_some_and(|h| h.is_hovered(window))
                    {
                        style.refine(active);
                    }
                }""")


def window_layout_engine(text):
    text = touch_feedback(text)
    # Size rem-based type independently of the layout grid. Resolve once,
    # after inheritance. Chat messages and code use explicit px sizes.
    text = replace_once(text, '    rem_size_override_stack: SmallVec<[Pixels; 8]>,',
                        '    rem_size_override_stack: SmallVec<[Pixels; 8]>,\n    interface_text: Pixels,')
    text = replace_once(text, '            rem_size: px(16.),',
                        '            rem_size: px(16.),\n            interface_text: px(16.),')
    text = replace_once(text, """            style.refine(refinement);
        }
        style
    }""", """            style.refine(refinement);
        }
        if let crate::AbsoluteLength::Rems(size) = style.font_size {
            style.font_size = size.to_pixels(self.interface_text).into();
        }
        style
    }

    /// Text scale for rem-sized UI labels. Fixed geometry uses rem_size.
    pub fn interface_text(&self) -> Pixels {
        self.interface_text
    }

    /// Change interface typography without resizing rem-based controls.
    pub fn set_interface_text(&mut self, size: Pixels) {
        self.interface_text = size;
    }""")
    # Use the exact Desktop sprite mask. Glyphs are shaped and rasterized
    # once. Only glyphs crossing the final em need extra clipped spans.
    source = Path('../branding/text_edge_fade.rs').read_text()
    text = replace_once(text, '    text_rendering_mode: Rc<Cell<TextRenderingMode>>,',
                        '    text_edge_fade: Option<text_edge_fade::TextEdgeFade>,\n'
                        '    text_rendering_mode: Rc<Cell<TextRenderingMode>>,')
    text = replace_once(text, '            text_rendering_mode: cx.text_rendering_mode.clone(),',
                        '            text_edge_fade: None,\n'
                        '            text_rendering_mode: cx.text_rendering_mode.clone(),')
    # Only intercept text; in particular do not change the sprites used by
    # SVG icons or image previews, even though they share the same atlas.
    for kind, count in [('MonochromeSprite {', 2), ('SubpixelSprite {', 1),
                        ('PolychromeSprite {', 2), ('Underline {', 2), ('underline);', 3)]:
        call = 'self.next_frame.scene.insert_primitive(' + kind
        if text.count(call) != count or text.index(call) > text.index('    pub fn paint_svg('):
            raise ValueError(f'Review GPUI text primitive: {kind}')
        # The first instance of each sprite is the text path, followed by
        # SVG and image variants. Underline primitives are always text.
        text = text.replace(call, 'self.paint_text_primitive(' + kind,
                            1 if 'Sprite' in kind else count)
    text += '\nmod text_edge_fade {\n' + source + '\n}\n'
    return replace_once(text, '    layout_engine: Option<TaffyLayoutEngine>,',
                        '    pub(crate) layout_engine: Option<TaffyLayoutEngine>,')


def text_reflow(text):
    # Desktop gpui-fast/src/fast/text.rs: a wrapped measurement cannot answer
    # an intrinsic width probe. Keep both upstream truncation guards.
    text = replace_once(text, '// 2. wrap_width matches (or both are None)',
                        '// 2. wrap widths match or the same unwrapped lines fit')
    text = replace_once(text, '&& (wrap_width.is_none() || wrap_width == text_layout.wrap_width)',
                        '''&& (wrap_width == text_layout.wrap_width
                        || (wrap_width.is_none()
                            && text_layout
                                .lines
                                .iter()
                                .all(|line| line.wrap_boundaries.is_empty()))
                        || (text_layout.wrap_width.is_none()
                            && wrap_width.is_some_and(|wrap_width| size.width <= wrap_width)))''')

    # Retain the node on the requesting layout, not in its shared measurement.
    text = replace_once(text, 'pub struct TextLayout(Rc<RefCell<Option<TextLayoutInner>>>);',
                        'pub struct TextLayout(Rc<RefCell<Option<TextLayoutInner>>>, Cell<Option<LayoutId>>);')
    needle = 'window.request_measured_layout(Default::default(), {'
    text = replace_once(text, needle, 'let node = ' + needle)
    for layout, arg in (('text_layout', 'self'), ('text_layout', 'self.as_ref()'),
                        ('self.layout', '&self.text')):
        call = f'{layout}.prepaint(bounds, {arg})'
        text = replace_once(text, call, f'{layout}.prepaint(bounds, {arg}, _window, _cx)')
    return replace_once(text, '''        })
    }

    fn prepaint(&self, bounds: Bounds<Pixels>, text: &str) {''', '''        });
        self.1.set(Some(node));
        node
    }

    fn prepaint(&self, bounds: Bounds<Pixels>, text: &str, window: &mut Window, cx: &mut App) {
        // Flex can place text at a different width without measuring it again.
        // Replay with the original style and runs before recording the bounds.
        let width = bounds.size.width;
        let needs_wrap = width > Pixels::ZERO
            && self.0.borrow().as_ref().is_some_and(|inner| {
                inner.truncate_width.is_none()
                    && inner.wrap_width != Some(width)
                    && (inner.size.is_some_and(|size| size.width > width.ceil())
                        || inner
                            .lines
                            .iter()
                            .any(|line| !line.wrap_boundaries.is_empty()))
                    && (inner.wrap_width.is_some()
                        || window.text_style().white_space == WhiteSpace::Normal)
            });
        if needs_wrap
            && let Some(node) = self.1.get()
            && let Some(mut engine) = window.layout_engine.take()
        {
            engine.remeasure_text(node, bounds.size, window, cx);
            window.layout_engine = Some(engine);
        }''')


def anchored_list(text):
    # Port gpui-fast's backward fill to the pinned mobile list. Only the
    # transcript supplies a frame step. Other lists keep GPUI's own listener.
    text = replace_once(text, '    sizing_behavior: ListSizingBehavior,',
                        '    frame_step: Option<Pixels>,\n    sizing_behavior: ListSizingBehavior,')
    text = replace_once(text, '        sizing_behavior: ListSizingBehavior::default(),',
                        '        frame_step: None,\n        sizing_behavior: ListSizingBehavior::default(),')
    text = replace_once(text, 'impl List {', '''impl List {
    /// Let the host queue input. Apply this content displacement once,
    /// at final width, relative to the anchor *after* any intervening splice.
    pub fn with_frame_step(mut self, dy: Pixels) -> Self {
        self.frame_step = Some(dy);
        self
    }
''')
    text = replace_once(text, 'if phase == DispatchPhase::Bubble && hitbox_id.should_handle_scroll(window) {',
                        'if !external && phase == DispatchPhase::Bubble && hitbox_id.should_handle_scroll(window) {')
    text = replace_once(text, '        let scroll_top = prepaint.layout.scroll_top;',
                        '        let external = self.frame_step.is_some();\n        let scroll_top = prepaint.layout.scroll_top;')
    for fn in ('layout_items', 'prepaint_items'):
        head = f'    fn {fn}(\n        &mut self,\n'
        text = replace_once(text, head, head + '        step: Option<Pixels>,\n')
    text = replace_once(text, 'state.layout_items(\n', 'state.layout_items(\n                        None,\n')
    text = replace_once(text, 'self.layout_items(\n', 'self.layout_items(\n                step,\n')
    text = replace_once(text, 'match state.prepaint_items(\n',
                        'match state.prepaint_items(\n                self.frame_step.as_mut().map(std::mem::take),\n')
    # Pending remeasurements must resolve before the gesture. Retain the old
    # row as the origin: new rows have zero height in the sum tree until layout.
    text = replace_once(text, '        let mut rendered_height = padding.top;', '''        let mut backward = px(0.);
        let mut rendered_height = padding.top;''')
    needle = '                if visible_height < available_height {'
    text = replace_once(text, needle, '''                if ix == 0 && let Some(dy) = step {
                    let offset = scroll_top.offset_in_item - dy;
                    backward = (-offset).max(px(0.));
                    scroll_top.offset_in_item = offset.max(px(0.));
                }
''' + needle)
    text = replace_once(text, '        if !provisional && rendered_height - scroll_top.offset_in_item < available_height {', '''        let reached_end = scroll_top.item_ix + item_layouts.len() == old_items.summary().count;
        let mut backfill = available_height - rendered_height;
        if backward > px(0.) {
            backfill = backfill.max(backward);
        }
        if !provisional && backfill > -scroll_top.offset_in_item {''')
    text = replace_once(text, '            while rendered_height < available_height {',
                        '            while backfill > px(0.) {')
    text = replace_once(text, '                    rendered_height += element_size.height;',
                        '                    backfill -= element_size.height;')
    # Top-aligned lists only. Keep the upstream bottom-alignment branch.
    text = replace_once(text, '                    offset_in_item: rendered_height - available_height,\n                };',
                        '                    offset_in_item: -backfill,\n                };')
    text = replace_once(text, '                            offset_in_item: rendered_height - available_height,',
                        '                            offset_in_item: -backfill,')
    needle = '        // Measure items in the leading overdraw'
    text = replace_once(text, needle, '''        if step.is_some() && preserve_anchor && !provisional {
            // Moving down can also cross several short rows. Retain their
            // measurements in the tree, but don't paint them off screen.
            while item_layouts.len() > 1 && scroll_top.offset_in_item >= item_layouts[0].size.height {
                scroll_top.offset_in_item -= item_layouts.pop_front().unwrap().size.height;
                scroll_top.item_ix += 1;
            }
            self.set_scroll_anchor(Some(scroll_top));
        }

''' + needle)
    # A newly appended zero-height suffix isn't proof of reaching the tail.
    return replace_once(text, 'if !provisional && self.follow_state.has_stopped_following() {',
                        'if (step.is_none() || reached_end) && !provisional && self.follow_state.has_stopped_following() {')


def android_host_scale(text):
    # Both inputs belong to gpui-main. Never bake the preference into a
    # surface command on the Java thread: it may be stale by dispatch time.
    needle = 'static SCALE_BITS: AtomicU32 = AtomicU32::new(0);'
    text = replace_once(text, needle, needle + '''

thread_local! {
    static DENSITY: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
    static UI_PERCENT: std::cell::Cell<u8> = const { std::cell::Cell::new(100) };
}

/// Request a scale change from GPUI. Do not re-enter App from an input callback.
pub fn set_ui_scale_percent(percent: u8) {
    if UI_PERCENT.replace(percent) != percent {
        super::frame_source::schedule_frame();
    }
}

/// Commit before drawing, so intervening touches still use the displayed layout.
/// During launch the caller owns the GPUI window and updates its bounds directly.
pub fn apply_ui_scale() -> bool {
    let scale = DENSITY.get() * (f32::from(UI_PERCENT.get()) / 100.);
    if SCALE_BITS.load(Ordering::Relaxed) == scale.to_bits() {
        return false;
    }
    let Some(win) = super::jni::platform().and_then(|p| p.primary_window()) else {
        return false;
    };
    win.set_host_scale(scale);
    SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
    true
}
''')
    text = replace_once(text, '    SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);\n    post(',
                        '    post(')
    needle = '    SURFACE_RELEASED.store(false, Ordering::SeqCst);'
    text = replace_once(text, needle, needle + '''
    if DENSITY.replace(scale) != scale {
        super::frame_source::schedule_frame();
    }''')
    needle = '            win.set_active(true);\n            log::info!("gpui-main: first window opened");'
    text = replace_once(text, needle, '            SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);\n' + needle)
    return replace_once(text, '                win.request_frame();', '''                if apply_ui_scale() {
                    win.notify_resize();
                }
                win.request_frame();''')


def resume_window(text):
    # Logical resize only. handle_resize() ignores unchanged physical sizes;
    # forcing a drawable resize would unnecessarily wait for the GPU.
    needle = "    /// Fire GPUI's resize callback with the dimensions currently stored for this"
    text = replace_once(text, needle, '''    pub(super) fn set_host_scale(&self, scale: f32) {
        self.state.lock().scale_factor = scale;
    }

''' + needle)
    text = replace_once(text, '    fn notify_resize(&self) {', '    pub(super) fn notify_resize(&self) {')
    # gpui-pre-wgpu 0.3.12 drops the surface in unconfigure_surface(), not
    # merely its swapchain. A recycled ANativeWindow address is no longer a
    # live attachment. Let replace_surface reuse the pipelines and glyph atlas.
    text = replace_once(text, '            renderer.unconfigure_surface();',
                        '            renderer.unconfigure_surface();\n            state.surface_window_addr = 0;')
    # host.rs calls set_active(true) immediately after init_window(). Do
    # not pre-set its atomic, which suppresses GPUI activation observers.
    return replace_once(text, '''        state.is_active = true;
        self.active
            .store(true, std::sync::atomic::Ordering::Relaxed);
        // The swapchain''', '''        // The swapchain''')


patch('gpui-pre', '0.3.12', {'src/style.rs': grid_template, 'src/styled.rs': grid_defaults,
                             'src/taffy.rs': text_layout_engine, 'src/window.rs': window_layout_engine,
                             'src/gestures.rs': pending_tap, 'src/elements/div.rs': pressed_paint,
                             'src/elements/text.rs': text_reflow, 'src/elements/list.rs': anchored_list})
patch('gpui-pre-wgpu', '0.3.12', {'src/cosmic_text_system.rs': file_fonts})
patch('gpui-mobile', '0.1.0', {'src/android/platform.rs': android_fonts,
                               'src/android/host.rs': android_host_scale,
                               'src/android/window.rs': resume_window})
if target == 'x86_64-linux-android':
    patch('wgpu-hal', '30.0.2', {'src/vulkan/semaphore_list.rs': goldfish})
for registry, names in patches.items():
    manifest += f'\n[patch."{registry}"]\n'
    for name in names:
        manifest += f'{name} = {{ path = "{name}" }}\n'
publish_changed(out, [('Cargo.toml', manifest), ('Cargo.lock', lock)])
