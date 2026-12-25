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
    # Keep upstream's full fallback list and separate CBDT emoji detection.
    start = text.index('            for path in font_paths {')
    end = text.index('            // ── Emoji font:', start)
    text = text[:start] + '            text_system.register_android_fonts(font_paths);\n\n' + text[end:]
    return replace_once(text, 'log::warn!("no system fonts found in /system/fonts/");',
                        'log::debug!("no additional in-memory fonts");')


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


def window_layout_engine(text):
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


def resume_window(text):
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
                             'src/elements/text.rs': text_reflow})
patch('gpui-pre-wgpu', '0.3.12', {'src/cosmic_text_system.rs': file_fonts})
patch('gpui-mobile', '0.1.0', {'src/android/platform.rs': android_fonts,
                               'src/android/window.rs': resume_window})
if target == 'x86_64-linux-android':
    patch('wgpu-hal', '30.0.2', {'src/vulkan/semaphore_list.rs': goldfish})
for registry, names in patches.items():
    manifest += f'\n[patch."{registry}"]\n'
    for name in names:
        manifest += f'{name} = {{ path = "{name}" }}\n'
publish_changed(out, [('Cargo.toml', manifest), ('Cargo.lock', lock)])
