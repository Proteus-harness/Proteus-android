"""Build a compact, offline-readable set of notices from the locked packages."""
from collections import defaultdict
from pathlib import Path
import json
import subprocess
import sys


# These MIT-only archives omit the text. Taffy, tree-sitter-bash and HarfRust
# attributions come from LICENSE at their .cargo_vcs_info.json revisions; SeaHash
# lists its authors in Cargo.toml. The permission notice is shared below.
MIT = {
    'dlopen2-0.8.2': 'Copyright (c) Szymon Wieloch and dlopen2 contributors',
    'harfrust-0.5.2': 'Copyright (c) HarfBuzz developers\nCopyright (c) 2020 Yevhenii Reizner',
    'tree-sitter-bash-0.23.3': 'Copyright (c) 2017 Max Brunsfeld',
    'taffy-0.15.1': 'Copyright (c) 2018 Visly Inc.\nCopyright (c) 2026 Taffy Authors',
    'seahash-4.1.0': 'Copyright (c) ticki, Tom Almeida and SeaHash contributors',
}


def main():
    target = {'arm64-v8a': 'aarch64-linux-android', 'x86_64': 'x86_64-linux-android'}[sys.argv[1]]
    if len(sys.argv) > 3:
        receipt = json.loads(Path(sys.argv[3]).read_text())
        if receipt['target'] != target:
            raise ValueError('Cargo metadata target does not match this APK')
        packages = receipt['packages']
    else:
        packages = json.loads(subprocess.check_output([
            '../scripts/forge', 'metadata', '--locked', '--format-version', '1', '--filter-platform', target
        ]))['packages']
    mobile, = [pkg for pkg in packages if pkg['name'] == 'gpui-mobile']
    print(Path(mobile['manifest_path']).parent)
    terms = defaultdict(list)
    mit = Path('assets/OpenCode-Mobile-MIT.txt').read_text()
    terms[Path("../vendor/proteus-ui/LICENSE-LUCIDE").read_text()].append("Lucide icons via gpui-kit-assets 0.13.0")
    terms[Path('../LICENSE-APACHE').read_text()].append('ZXing core 3.5.4, ZXing authors')
    terms[mit].append('OpenCode Mobile (visual reference)')
    terms[Path('../LICENSE-APACHE').read_text()].append(
        'gpui-fast-wgpu 0.1.24 (colr_v1.rs), Copyright 2022 - 2025 Zed Industries, Inc., Copyright 2026 Longbridge.')
    for pkg in packages:
        ident = pkg['name'] + '-' + pkg['version']
        folder = Path(pkg['manifest_path']).parent
        license = pkg["license"]
        declared = pkg.get("license_file")
        license_label = license or ("license file" if declared else "unspecified license")
        name = f"{ident} ({license_label})"
        notices = sorted(f for f in folder.iterdir() if f.is_file() and f != Path(__file__).resolve() and
                         f.name.lower().startswith(('license', 'licence', 'copying', 'notice')))
        # Cargo's license-file can have any name and can coexist with a
        # conventional NOTICE. Keep it inside its package directory.
        if declared:
            explicit = (folder / declared).resolve()
            if (explicit.is_relative_to(folder.resolve()) and explicit.is_file()
                    and not any(path.resolve() == explicit for path in notices)):
                notices.append(explicit)
        if notices:
            for path in notices:
                terms[path.read_text()].append(name + ' / ' + path.name)
        elif ident in MIT:
            terms[mit.replace('Copyright (c) 2026 Anomaly', MIT[ident])].append(name)
        elif license and 'Apache-2.0' in license:
            terms[Path('../LICENSE-APACHE').read_text()].append(name)
        elif pkg['name'] == 'proteus-gpui-lab':
            terms[Path('../LICENSE-GPL').read_text()].append(name)
        else:
            raise ValueError(f'Missing notice for {name}')
    with Path(sys.argv[2]).open('w', encoding='utf-8') as out:
        print('Proteus — dependencies, including build tools and alternative licenses.', file=out)
        print('Modified gpui-pre: Desktop fractional grid tracks, text reflow and anchored list scrolling (compat.py).', file=out)
        print('Modified gpui-mobile and gpui-pre-wgpu: file-backed Android fonts (compat.py).', file=out)
        print('Modified gpui-mobile: attach GpuiInputActivity to a host-owned surface (apk.sh).', file=out)
        if target.startswith('x86_64'):
            print('Modified wgpu-hal 30.0.2: semaphore padding for Goldfish (compat.py).', file=out)
        for text, names in terms.items():
            print('\n---\n' + '\n'.join(names) + '\n\n' + text, file=out)


if __name__ == '__main__':
    main()
