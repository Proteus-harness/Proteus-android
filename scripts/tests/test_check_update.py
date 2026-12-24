"""Run the update verifier with deterministic Android SDK command fixtures."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

CHECKER = Path(__file__).resolve().parents[1] / "check_update.py"
CERT = "b282e27bc8fbec7d8a8c6296d940d1c7244d0ae100d483e904d11c059296e14a"


class CheckUpdateTests(unittest.TestCase):
    def invoke(self, code, *, debug=False, cert=CERT):
        with tempfile.TemporaryDirectory() as tmp:
            env = dict(os.environ, LC_ALL="C", PYTHONUTF8="0",
                       PYTHONCOERCECLOCALE="0", PYTHONIOENCODING="ascii",
                       PATH=tmp + os.pathsep + os.environ["PATH"])
            badging = ("package: name='dev.proteus.gpuilab' "
                       f"versionCode='{code}' versionName='0.3'\n"
                       "application-label:'Проверка'\n")
            if debug:
                badging += "application-debuggable\n"
            fixtures = {"apksigner": f"Signer #1 certificate SHA-256 digest: {cert}\n",
                        "aapt2": badging}
            for command, output in fixtures.items():
                path = Path(tmp) / command
                path.write_text(f"#!{sys.executable}\nimport sys\n"
                                f"sys.stdout.buffer.write({output.encode('utf-8')!r})\n",
                                encoding="ascii")
                path.chmod(0o755)
            return subprocess.run([sys.executable, str(CHECKER), "fixture.apk"],
                                  env=env, capture_output=True, timeout=10)

    def test_valid_update_succeeds_in_ascii_locale(self):
        result = self.invoke(3)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("versionCode 2 → 3", result.stdout.decode("utf-8"))

    def test_invalid_updates_still_fail(self):
        for result, message in [
            (self.invoke(2), b"higher versionCode"),
            (self.invoke(3, debug=True), b"non-debuggable"),
            (self.invoke(3, cert="0" * 64), b"Unexpected signer"),
        ]:
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()
