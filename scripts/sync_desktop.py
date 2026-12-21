#!/usr/bin/env python3
"""Refresh or verify the pinned Desktop resources and shared chat sources needed by a standalone Android checkout."""
import argparse
import hashlib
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
           "vendor/gpui-component/src/theme/contrast.rs")

# Extract only the GPUI-only portions of files whose other items require
# Desktop's window manager or gpui-component. Keep the original text and
# record the exact revision and hash, just as for whole shared files.
PARTS = {
    "grid_template.rs": ("vendor/gpui-fast/src/style.rs", [
        ("/// A simplified representation of the grid-template-* value", "/// The CSS styling")]),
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--from-desktop", type=Path, metavar="PATH", help="update from the specified local Desktop checkout")
    parser.add_argument("--revision", default="HEAD")
    args = parser.parse_args()
    if args.from_desktop:
        def git(*argv):
            return subprocess.check_output(["git", "-C", args.from_desktop, *argv])

        commit = git("rev-parse", "--verify", args.revision + "^{commit}").decode().strip()
        blobs = {name: git("show", f"{commit}:{name}") for name in SOURCES}
        for name, (path, sections) in PARTS.items():
            blobs[name] = excerpt(path, git("show", f"{commit}:{path}"), sections)
        OUTPUT.mkdir(exist_ok=True)
        manifest = {
            "repository": "https://github.com/Proteus-harness/Proteus-desktop",
            "commit": commit,
            "sha256": {name: hashlib.sha256(blob).hexdigest() for name, blob in blobs.items()},
        }
        # Finish all writes before changing the working snapshot. Publish the
        # new manifest last, so an interrupted promotion still fails closed.
        with TemporaryDirectory(prefix=".desktop.", dir=OUTPUT) as directory:
            staging = Path(directory)
            files = {Path(name).name: blob for name, blob in blobs.items()}
            files[LOCK.name] = (json.dumps(manifest, indent=2) + "\n").encode("utf-8")
            for name, blob in files.items():
                path = staging / name
                path.write_bytes(blob)
                try:
                    mode = (OUTPUT / name).stat().st_mode
                except FileNotFoundError:
                    continue
                path.chmod(stat.S_IMODE(mode))
            # A directory cannot be replaced by a staged regular file.
            # Refuse known collisions before publishing any part of the snapshot.
            for name in files:
                destination = OUTPUT / name
                try:
                    if stat.S_ISDIR(destination.lstat().st_mode):
                        raise IsADirectoryError(f"Desktop snapshot destination is a directory: {destination}")
                except FileNotFoundError:
                    pass
            for name in files:
                (staging / name).replace(OUTPUT / name)
    pinned = json.loads(LOCK.read_text(encoding="utf-8"))
    for name in (*SOURCES, *PARTS):
        actual = hashlib.sha256((OUTPUT / Path(name).name).read_bytes()).hexdigest()
        if actual != pinned["sha256"][name]:
            raise SystemExit(f"Desktop snapshot differs for {name}")
    print("Verified Desktop resources and shared sources", pinned["commit"])


if __name__ == "__main__":
    main()
