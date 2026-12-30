"""Offline receipt coverage for the notice step run by apk.sh."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "gpui-lab" / "notices.py"


class NoticeReceiptTests(unittest.TestCase):
    def render_receipt(self, declared):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            lab = root / "gpui-lab"
            (lab / "assets").mkdir(parents=True)
            (lab / "assets" / "OpenCode-Mobile-MIT.txt").write_text("MIT fallback")
            (root / "vendor" / "proteus-ui").mkdir(parents=True)
            (root / "vendor" / "proteus-ui" / "LICENSE-LUCIDE").write_text("Lucide text")
            (root / "LICENSE-APACHE").write_text("Apache fallback")
            mobile = root / "gpui-mobile"
            (mobile / "legal").mkdir(parents=True)
            (mobile / "legal" / "terms.txt").write_text("Declared package terms")
            (mobile / "NOTICE").write_text("Conventional package notice")
            (root / "workspace-license.txt").write_text("Outside package")
            receipt = root / "metadata.json"
            receipt.write_text(json.dumps({
                "target": "aarch64-linux-android",
                "packages": [{
                    "name": "gpui-mobile", "version": "1.0.0",
                    "license": None, "license_file": declared,
                    "manifest_path": str(mobile / "Cargo.toml"),
                }],
            }))
            output = root / "NOTICES.txt"
            run = subprocess.run(
                [sys.executable, "-X", "utf8", SCRIPT, "arm64-v8a", output, receipt],
                cwd=lab, capture_output=True, text=True,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertEqual(run.stdout.strip(), str(mobile))
            return output.read_text(encoding="utf-8")

    def test_declared_license_filename_is_included_once(self):
        text = self.render_receipt("legal/terms.txt")
        self.assertEqual(text.count("Declared package terms"), 1)
        self.assertIn("gpui-fast-wgpu 0.1.24 (colr_v1.rs)", text)
        self.assertEqual(text.count("Conventional package notice"), 1)

    def test_nonlocal_or_missing_declared_license_keeps_conventional_notice(self):
        for declared in ("../workspace-license.txt", "missing.txt", "NOTICE"):
            with self.subTest(declared=declared):
                text = self.render_receipt(declared)
                self.assertEqual(text.count("Conventional package notice"), 1)
                self.assertNotIn("Outside package", text)


if __name__ == "__main__":
    unittest.main()
