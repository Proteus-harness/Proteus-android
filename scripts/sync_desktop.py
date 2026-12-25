#!/usr/bin/env python3
"""Refresh or verify the pinned Desktop resources and shared chat sources needed by a standalone Android checkout."""
import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import stat
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "branding"
LOCK = OUTPUT / "desktop.json"
SOURCES = ("assets/icon.png", "src/ui/theme/proteus.json",
           "src/ui/shared.rs", "src/turn_caption.rs", "crates/remote/src/wire.rs",
           "src/ui/motion/reveal.rs", "src/ui/motion/transition.rs",
           "src/ui/chat/spacing.rs", "src/ui/wheel/fades/geometry.rs",
           "vendor/gpui-component/src/theme/contrast.rs")

# Extract only the GPUI-only portions of files whose other items require
# Desktop's window manager or gpui-component. Keep the original text and
# record the exact revision and hash, just as for whole shared files.
PARTS = {
    "metric_count.rs": ("src/ui/extensions/declarative/badge/metric.rs", [
        ("/// Keep the narrow rail label", "#[derive(Clone, Copy, Debug,")]),
    "scroll_fades.rs": ("src/ui/wheel/fades.rs", [
        ("pub(in crate::ui) const PANEL", "/// Preserve the child's own layout ID.")]),
    "bottom_fade.rs": ("src/ui/fade.rs", [
        ("/// A cut multi-line preview", "/// A label clipped at its right edge")]),
    "preview_reveal.rs": ("src/ui/motion/disclosure.rs", [
        ("fn preview_with_progress<", "/// Whether `toggled` is animating")]),
    "tool_format.rs": ("src/ui/format.rs", [
        ("/// The first lines of `text`", "const PREVIEW_LINES:"),
        ("/// Russian noun form.", "pub(super) fn plural(")]),
    "tool_preview.rs": ("src/ui/chat/tool_row.rs", [
        ("/// Lines of a long block", "/// Expanded output needs"),
        ("fn more_label(hidden:", "pub(super) fn full_reveal_key")]),
    "grid_template.rs": ("vendor/gpui-fast/src/style.rs", [
        ("/// A simplified representation of the grid-template-* value", "/// The CSS styling")]),
    "strength.rs": ("src/ui/motion/shimmer.rs", [
        ("pub(in crate::ui) fn strength(", "    pub(in crate::ui) fn new(")]),
    "caption_runs.rs": ("src/ui/motion/shimmer.rs", [
        ("fn caption_runs(", "#[cfg(test)]")]),
    "stepper.rs": ("src/ui/extensions/declarative/steps.rs", [
        ("/// Height of the track.", "impl Stepper {"),
        ("#[derive(Clone, Copy)]\nstruct Colors", "impl Colors {"),
        ("/// Where the thumb is drawn:", "#[cfg(test)]")]),
    "timing.rs": ("src/ui/motion/mod.rs", [
        ("/// Hover-sized changes:", "/// A held pointer"),
        ("/// A transition started at a moment;", "/// Keys that changed")]),
    "presence.rs": ("src/ui/motion/popup.rs", [
        ("fn destination(open: bool)", "pub(in crate::ui) struct Popup<T>")]),
}


def excerpt(path, source, sections):
    text = source.decode()
    result = f"// Shared from Proteus Desktop: {path} (scripts/sync_desktop.py)\n"
    for start, end in sections:
        if text.count(start) != 1:
            raise ValueError(f"Review {path}: expected one {start}")
        at = text.index(start)
        result += text[at:text.index(end, at)].rstrip() + "\n"
    return result.encode()


def read_blobs(checkout, commit, paths):
    requests = "".join(f"{commit}:{path}\n" for path in paths).encode("utf-8")
    response = BytesIO(subprocess.check_output(
        ["git", "-C", checkout, "cat-file", "--batch"], input=requests
    ))
    blobs = {}
    for path in paths:
        header = response.readline().split()
        if len(header) != 3 or header[1] != b"blob" or not header[2].isdigit():
            raise ValueError(f"Desktop revision has no readable blob for {path}")
        size = int(header[2])
        data = response.read(size)
        if len(data) != size or response.read(1) != b"\n":
            raise ValueError(f"Incomplete Desktop blob for {path}")
        blobs[path] = data
    if response.read(1):
        raise ValueError("Unexpected trailing data in Desktop blob response")
    return blobs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--from-desktop", type=Path, metavar="PATH", help="update from the specified local Desktop checkout")
    parser.add_argument("--revision", help="Desktop ref when importing (default: HEAD), or exact commit when verifying")
    args = parser.parse_args()
    if args.from_desktop:
        def git(*argv):
            return subprocess.check_output(["git", "-C", args.from_desktop, *argv])

        commit = git("rev-parse", "--verify", (args.revision if args.revision is not None else "HEAD") + "^{commit}").decode().strip()
        paths = tuple(dict.fromkeys((*SOURCES, *(path for path, _ in PARTS.values()))))
        source_blobs = read_blobs(args.from_desktop, commit, paths)
        blobs = {name: source_blobs[name] for name in SOURCES}
        for name, (path, sections) in PARTS.items():
            blobs[name] = excerpt(path, source_blobs[path], sections)
        OUTPUT.mkdir(exist_ok=True)
        manifest = {
            "repository": "https://github.com/Proteus-harness/Proteus-desktop",
            "commit": commit,
            "sha256": {name: hashlib.sha256(blob).hexdigest() for name, blob in blobs.items()},
        }
        files = {Path(name).name: blob for name, blob in blobs.items()}
        files[LOCK.name] = (json.dumps(manifest, indent=2) + "\n").encode("utf-8")
        changed = {}
        for name, blob in files.items():
            destination = OUTPUT / name
            try:
                mode = destination.lstat().st_mode
            except FileNotFoundError:
                changed[name] = (blob, None)
                continue
            if stat.S_ISDIR(mode):
                raise IsADirectoryError(f"Desktop snapshot destination is a directory: {destination}")
            # Preserve source mtimes for Cargo when a refresh changes only
            # the pinned Desktop revision or is a complete no-op.
            if stat.S_ISREG(mode) and destination.read_bytes() == blob:
                continue
            try:
                mode = destination.stat().st_mode
            except FileNotFoundError:
                mode = None
            changed[name] = (blob, mode)
        if changed:
            # Finish every staged write before promoting files. The manifest
            # stays last, so an interrupted promotion still fails closed.
            with TemporaryDirectory(prefix=".desktop.", dir=OUTPUT) as directory:
                staging = Path(directory)
                for name, (blob, mode) in changed.items():
                    path = staging / name
                    path.write_bytes(blob)
                    if mode is not None:
                        path.chmod(stat.S_IMODE(mode))
                for name in changed:
                    (staging / name).replace(OUTPUT / name)
    pinned = json.loads(LOCK.read_text(encoding="utf-8"))
    if not args.from_desktop and args.revision is not None and pinned["commit"] != args.revision:
        raise SystemExit(f"Desktop snapshot revision differs: expected {args.revision}, found {pinned['commit']}")
    for name in (*SOURCES, *PARTS):
        actual = hashlib.sha256((OUTPUT / Path(name).name).read_bytes()).hexdigest()
        if actual != pinned["sha256"][name]:
            raise SystemExit(f"Desktop snapshot differs for {name}")
    print("Verified Desktop resources and shared sources", pinned["commit"])


if __name__ == "__main__":
    main()
