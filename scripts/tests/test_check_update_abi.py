"""Pair the update verifier's ABI check with deterministic SDK reports."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile

CHECKER = Path(__file__).resolve().parents[1] / "check_update.py"

class CheckUpdateAbiTests(unittest.TestCase):
    def test_previous_and_new_apks_have_matching_lab_abi(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            env = dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"],
                       PYTHONIOENCODING="utf-8")
            commands = {
                "apksigner": "print('Signer #1 certificate SHA-256 digest: "
                "b282e27bc8fbec7d8a8c6296d940d1c7244d0ae100d483e904d11c059296e14a')",
                "aapt2": "code = 3 if sys.argv[-1].endswith('new.apk') else 2\n"
                "print(f\"package: name='dev.proteus.gpuilab' versionCode='{code}' versionName='0.3'\")",
            }
            for command, body in commands.items():
                tool = root / command
                tool.write_text(f"#!{sys.executable}\nimport sys\n{body}\n", encoding="utf-8")
                tool.chmod(0o755)
            previous = root / "old.apk"
            candidate = root / "new.apk"
            for old, new, expected in [
                (["arm64-v8a"], ["arm64-v8a"], True),
                (["x86_64"], ["x86_64"], True),
                (["arm64-v8a"], ["x86_64"], False),
                (["arm64-v8a"], [], False),
                (["arm64-v8a"], ["arm64-v8a", "x86_64"], False),
            ]:
                with self.subTest(old=old, new=new):
                    for apk, abis in [(previous, old), (candidate, new)]:
                        with ZipFile(apk, "w") as z:
                            for abi in abis:
                                z.writestr(f"lib/{abi}/libproteus_lab.so", "fixture")
                    run = subprocess.run([sys.executable, str(CHECKER), candidate, previous],
                                         env=env, capture_output=True, timeout=10)
                    self.assertEqual(run.returncode == 0, expected, (run.stdout, run.stderr))
                    if not expected:
                        self.assertIn(b"ABI", run.stderr)
