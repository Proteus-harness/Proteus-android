import ast
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


class DesktopSnapshotSync(unittest.TestCase):
    def test_only_changed_resources_are_replaced_and_new_revision_is_recorded(self):
        script = ROOT / "scripts" / "sync_desktop.py"
        constants = {
            node.targets[0].id: ast.literal_eval(node.value)
            for node in ast.parse(script.read_text(encoding="utf-8")).body
            if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
            and node.targets[0].id in ("SOURCES", "PARTS")
        }
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            checkout = root / "desktop"
            checkout.mkdir()

            def git(*args):
                return subprocess.check_output(["git", "-C", checkout, *args], text=True).strip()

            args = ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid"]
            git("init", "-q")
            for name in constants["SOURCES"]:
                path = checkout / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(name, encoding="utf-8")
            for name, segments in constants["PARTS"].values():
                path = checkout / name
                path.parent.mkdir(parents=True, exist_ok=True)
                with path.open("a", encoding="utf-8") as out:
                    for start, end in segments:
                        out.write(f"{start}\nexample\n{end}\n")
            git("add", ".")
            git(*args, "commit", "-qm", "initial fixture")

            copied = root / "phone" / "scripts" / script.name
            copied.parent.mkdir(parents=True)
            shutil.copy2(script, copied)

            def refresh():
                subprocess.run([sys.executable, copied, "--from-desktop", checkout],
                               check=True, capture_output=True, timeout=15)

            def snapshot(folder):
                return {
                    path.name: (path.stat().st_ino, path.stat().st_mtime_ns)
                    for path in folder.iterdir()
                }

            refresh()
            branding = copied.parents[1] / "branding"
            for path in branding.iterdir():
                os.utime(path, (100, 100))
            original = snapshot(branding)
            refresh()
            self.assertEqual(snapshot(branding), original)

            (checkout / "ordinary-change.txt").write_text("unrelated", encoding="utf-8")
            git("add", ".")
            git(*args, "commit", "-qm", "unrelated update")
            refresh()
            new = snapshot(branding)
            self.assertEqual(
                {name for name in original if original[name] != new[name]},
                {"desktop.json"},
            )
            manifest = branding / "desktop.json"
            self.assertEqual(json.loads(manifest.read_text())["commit"], git("rev-parse", "HEAD"))

            (checkout / "assets" / "icon.png").write_bytes(b"new icon")
            git("add", ".")
            git(*args, "commit", "-qm", "change icon")
            refresh()
            latest = snapshot(branding)
            self.assertEqual({name for name in new if new[name] != latest[name]},
                             {"desktop.json", "icon.png"})
            self.assertEqual((branding / "icon.png").read_bytes(), b"new icon")
            self.assertEqual(json.loads(manifest.read_text())["commit"], git("rev-parse", "HEAD"))

            # Refuse a destination collision before updating another resource.
            (branding / "icon.png").unlink()
            (branding / "icon.png").mkdir()
            (checkout / "src" / "turn_caption.rs").write_text("new caption", encoding="utf-8")
            git("add", ".")
            git(*args, "commit", "-qm", "change shared source")
            with self.assertRaises(subprocess.CalledProcessError):
                refresh()
            self.assertEqual((branding / "turn_caption.rs").read_text(), "src/turn_caption.rs")


if __name__ == "__main__":
    unittest.main()
