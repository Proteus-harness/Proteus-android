import ast
from pathlib import Path
import shutil
from stat import S_IMODE
from tempfile import TemporaryDirectory, mkdtemp
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "gpui-lab" / "compat.py"


def tested_compat(name="refresh_source"):
    # Test the production function without invoking Cargo metadata or mutating
    # a real dependency cache.
    parsed = ast.parse(SCRIPT.read_text(encoding="utf-8"))
    function, = [node for node in parsed.body
                 if isinstance(node, ast.FunctionDef) and node.name == name]
    scope = {"Path": Path,
             "mkdtemp": mkdtemp, "shutil": shutil, "S_IMODE": S_IMODE}
    exec(compile(ast.Module(body=[function], type_ignores=[]), str(SCRIPT), "exec"), scope)
    return scope[name]


class OverlayPromotion(unittest.TestCase):
    def run_case(self, failure):
        refresh = tested_compat()
        with TemporaryDirectory() as tmp:
            parent = Path(tmp)
            source = parent / "cache"
            source.mkdir()
            (source / "same.rs").write_text("fresh dependency")
            dest = parent / "overlay"
            dest.mkdir()
            (dest / "same.rs").write_text("known good")
            (dest / "retired.rs").write_text("old only")
            marker = dest.with_name(".overlay.proteus-source")
            marker.write_text("generation A")
            replace = Path.replace

            def promote(path, new_path):
                if ((failure == "source" and path.name == "source" and new_path == dest)
                        or (failure == "stamp" and path.name == "source-id" and new_path == marker)):
                    raise OSError("simulated filesystem write failure")
                return replace(path, new_path)

            with patch.object(Path, "replace", promote):
                if failure:
                    with self.assertRaisesRegex(OSError, "simulated filesystem"):
                        refresh(source, dest, {"same.rs": "edited dependency"}, "generation B")
                else:
                    refresh(source, dest, {"same.rs": "edited dependency"}, "generation B")

            if failure:
                self.assertEqual((dest / "same.rs").read_text(), "known good")
                self.assertEqual((dest / "retired.rs").read_text(), "old only")
                self.assertEqual(marker.read_text(), "generation A")
            else:
                self.assertEqual((dest / "same.rs").read_text(), "edited dependency")
                self.assertFalse((dest / "retired.rs").exists())
                self.assertEqual(marker.read_text(), "generation B")
            self.assertEqual(list(parent.glob(".overlay-*")), [])

    def test_missing_or_changed_manifest_repairs_overlay_without_dirtying_clean_build(self):
        refresh = tested_compat()
        edits = {"same.rs": "edited dependency"}
        identity = "same pinned dependency"
        with TemporaryDirectory() as tmp:
            parent = Path(tmp)
            source = parent / "cache"
            source.mkdir()
            manifest = b'[package]\nname = "dependency"\nversion = "0.1.0"\n'
            (source / "Cargo.toml").write_bytes(manifest)
            (source / "same.rs").write_text("unmodified source")
            dest = parent / "overlay"
            refresh(source, dest, edits, identity)
            copied = dest / "Cargo.toml"
            for altered in (None, b'[package]\nname = "stale"\n'):
                with self.subTest(altered=altered):
                    if altered is None:
                        copied.unlink(missing_ok=True)
                    else:
                        copied.write_bytes(altered)
                    refresh(source, dest, edits, identity)
                    self.assertTrue(copied.is_file(), "matching stamp hid a missing Cargo.toml")
                    self.assertEqual(copied.read_bytes(), manifest)
                    self.assertEqual((dest / "same.rs").read_text(), edits["same.rs"])
            with patch.object(shutil, "copytree", side_effect=AssertionError("healthy overlay copied")):
                refresh(source, dest, edits, identity)

    def test_successful_overlay_update_drops_retired_files(self):
        self.run_case(None)

    def test_failed_directory_promotion_keeps_last_overlay(self):
        self.run_case("source")

    def test_failed_stamp_promotion_rolls_back_directory(self):
        self.run_case("stamp")

    def test_failed_restore_leaves_backup_instead_of_deleting_it(self):
        refresh = tested_compat()
        with TemporaryDirectory() as tmp:
            parent = Path(tmp)
            source = parent / "cache"
            source.mkdir()
            (source / "same.rs").write_text("fresh")
            dest = parent / "overlay"
            dest.mkdir()
            (dest / "same.rs").write_text("known good")
            replace = Path.replace

            def refuse_promotion(path, new_path):
                if new_path == dest:
                    raise OSError("directory stays unavailable")
                return replace(path, new_path)

            with patch.object(Path, "replace", refuse_promotion):
                with self.assertRaisesRegex(RuntimeError, "Previous overlay preserved"):
                    refresh(source, dest, {"same.rs": "edited"}, "generation B")

            backup, = parent.glob(".overlay-*/previous/same.rs")
            self.assertEqual(backup.read_text(), "known good")


class MetadataPromotion(unittest.TestCase):
    def test_failed_lockfile_replacement_rolls_back_the_manifest(self):
        publish = tested_compat("publish_changed")
        for existing in (False, True):
            with self.subTest(existing=existing), TemporaryDirectory() as tmp:
                parent = Path(tmp)
                manifest = parent / "Cargo.toml"
                lock = parent / "Cargo.lock"
                if existing:
                    manifest.write_text("last manifest")
                    lock.write_text("last lock")
                replace = Path.replace

                def refuse_lock(path, destination):
                    if destination == lock:
                        raise OSError("failed lockfile promotion")
                    return replace(path, destination)

                with patch.object(Path, "replace", refuse_lock):
                    with self.assertRaisesRegex(OSError, "failed lockfile promotion"):
                        publish(parent, [("Cargo.toml", "next manifest"), ("Cargo.lock", "next lock")])
                if existing:
                    self.assertEqual(manifest.read_text(), "last manifest")
                    self.assertEqual(lock.read_text(), "last lock")
                else:
                    self.assertFalse(manifest.exists())
                    self.assertFalse(lock.exists())
                self.assertEqual(list(parent.glob(".metadata-*")), [])

    def test_metadata_backup_is_retained_if_the_manifest_cannot_be_restored(self):
        publish = tested_compat("publish_changed")
        with TemporaryDirectory() as tmp:
            parent = Path(tmp)
            manifest = parent / "Cargo.toml"
            lock = parent / "Cargo.lock"
            manifest.write_text("last manifest")
            lock.write_text("last lock")
            replace = Path.replace

            def refuse_replacement(path, destination):
                if destination == lock or path.parent.name == "previous":
                    raise OSError("rename unavailable")
                return replace(path, destination)

            with patch.object(Path, "replace", refuse_replacement):
                with self.assertRaisesRegex(RuntimeError, "Previous overlay metadata preserved"):
                    publish(parent, [("Cargo.toml", "next manifest"), ("Cargo.lock", "next lock")])
            backup, = parent.glob(".metadata-*/previous")
            self.assertEqual((backup / "Cargo.toml").read_text(), "last manifest")
            self.assertEqual((backup / "Cargo.lock").read_text(), "last lock")

    def test_successful_metadata_update_does_not_replace_an_unchanged_file(self):
        publish = tested_compat("publish_changed")
        with TemporaryDirectory() as tmp:
            parent = Path(tmp)
            manifest = parent / "Cargo.toml"
            lock = parent / "Cargo.lock"
            manifest.write_text("last manifest")
            lock.write_text("same lock")
            lock_inode = lock.stat().st_ino
            publish(parent, [("Cargo.toml", "next manifest"), ("Cargo.lock", "same lock")])
            self.assertEqual(manifest.read_text(), "next manifest")
            self.assertEqual(lock.stat().st_ino, lock_inode)
            self.assertEqual(list(parent.glob(".metadata-*")), [])


if __name__ == "__main__":
    unittest.main()
