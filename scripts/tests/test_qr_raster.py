"""Check bitmap strip traversal and the exact ZXing RGB weights on the host JDK."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


@unittest.skipUnless(shutil.which("javac") and shutil.which("java"), "JDK 11+ required")
class QrRasterTests(unittest.TestCase):
    def test_bounded_strips_preserve_luminance(self):
        with tempfile.TemporaryDirectory() as out:
            subprocess.run(["javac", "-encoding", "UTF-8", "-d", out,
                            ROOT / "gpui-lab/QrRaster.java", ROOT / "scripts/tests/QrRasterTest.java"],
                           check=True)
            subprocess.run(["java", "-cp", out, "dev.proteus.gpuilab.QrRasterTest"], check=True)
