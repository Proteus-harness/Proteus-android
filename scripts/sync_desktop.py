#!/usr/bin/env python3
"""Refresh or verify the pinned Desktop resources and shared chat sources needed by a standalone Android checkout."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "branding"
LOCK = OUTPUT / "desktop.json"
SOURCES = ("assets/icon.png", "src/ui/theme/proteus.json",
           "src/ui/shared.rs", "src/turn_caption.rs", "crates/remote/src/wire.rs")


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
        OUTPUT.mkdir(exist_ok=True)
        for name, blob in blobs.items():
            (OUTPUT / Path(name).name).write_bytes(blob)
        manifest = {
            "repository": "https://github.com/Proteus-harness/Proteus-desktop",
            "commit": commit,
            "sha256": {name: hashlib.sha256(blob).hexdigest() for name, blob in blobs.items()},
        }
        LOCK.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    pinned = json.loads(LOCK.read_text(encoding="utf-8"))
    for name in SOURCES:
        actual = hashlib.sha256((OUTPUT / Path(name).name).read_bytes()).hexdigest()
        if actual != pinned["sha256"][name]:
            raise SystemExit(f"Desktop snapshot differs for {name}")
    print("Verified Desktop artwork and themes", pinned["commit"])


if __name__ == "__main__":
    main()
