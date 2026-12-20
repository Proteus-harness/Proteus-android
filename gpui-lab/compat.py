"""Prepare ABI-local source patches from Cargo.lock without editing Cargo's cache."""
import json
from pathlib import Path
import shutil
import subprocess
import sys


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


def write_changed(path, text):
    if not path.exists() or path.read_text() != text:
        path.write_text(text)


def patch(name, version, files):
    global lock
    pkg, = [p for p in packages if p['name'] == name and p['version'] == version]
    source = Path(pkg['manifest_path']).parent
    dest = out / name
    edited = {path: transform((source / path).read_text()) for path, transform in files.items()}
    if any(not (dest / p).is_file() or (dest / p).read_text() != code for p, code in edited.items()):
        shutil.copytree(source, dest, dirs_exist_ok=True, ignore=shutil.ignore_patterns('.git', 'target'))
        for path, code in edited.items():
            (dest / path).write_text(code)
    source_id = pkg['source']
    registry = 'crates-io' if source_id.startswith('registry+') else source_id.split('?')[0].removeprefix('git+')
    patches.setdefault(registry, []).append(name)
    # The only lockfile change permitted is the source of each patched crate.
    start = lock.index(f'[[package]]\nname = "{name}"\nversion = "{version}"\n')
    end = lock.index('\n[[package]]', start)
    lines = lock[start:end].splitlines(keepends=True)
    if f'source = "{source_id}"\n' not in lines:
        raise ValueError(f'Unexpected source of {name}')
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


patch('gpui-pre', '0.3.12', {'src/style.rs': grid_template,
                             'src/styled.rs': grid_defaults, 'src/taffy.rs': flexible_rows})
patch('gpui-pre-wgpu', '0.3.12', {'src/cosmic_text_system.rs': file_fonts})
patch('gpui-mobile', '0.1.0', {'src/android/platform.rs': android_fonts})
if target == 'x86_64-linux-android':
    patch('wgpu-hal', '30.0.2', {'src/vulkan/semaphore_list.rs': goldfish})
for registry, names in patches.items():
    manifest += f'\n[patch."{registry}"]\n'
    for name in names:
        manifest += f'{name} = {{ path = "{name}" }}\n'
write_changed(out / 'Cargo.toml', manifest)
write_changed(out / 'Cargo.lock', lock)
