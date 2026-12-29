"""Exercise APK prerequisites without building or signing an APK."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

LAB = Path(__file__).resolve().parents[2] / "gpui-lab"


@unittest.skipUnless(sys.platform == "linux", "APK script requires Linux")
class JavaPreflightTests(unittest.TestCase):
    def build(self, abi, javac_present):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            lab = root / "lab"
            lab.mkdir()
            for name in (
                "apk.sh", "Cargo.toml", "Cargo.lock", "LabActivity.java", "ImeInput.java",
                "DesktopService.java", "DesktopSession.java", "Platform.java", "QrRaster.java", "AndroidManifest.xml",
            ):
                shutil.copyfile(LAB / name, lab / name)
            sdk = root / "android SDK"
            tools = sdk / "build-tools" / "36.1.0"
            tools.mkdir(parents=True)
            for name in ("d8", "aapt2", "zipalign", "apksigner"):
                (tools / name).symlink_to(shutil.which("false"))
            platform = sdk / "platforms" / "android-36"
            platform.mkdir(parents=True)
            (platform / "android.jar").touch()
            path = root / "path"
            path.mkdir()
            for name in ("dirname", "sha256sum", "mkdir", "mktemp", "rm"):
                (path / name).symlink_to(shutil.which(name))
            if javac_present:
                (path / "javac").symlink_to(shutil.which("false"))
            result = subprocess.run(
                [shutil.which("bash"), str(lab / "apk.sh"), abi],
                env={"PATH": str(path), "ANDROID_HOME": str(sdk), "CARGO_NET_OFFLINE": "true"},
                text=True, capture_output=True, timeout=10,
            )
            return result, (lab / "build").exists()

    def test_missing_javac_fails_before_build_preparation(self):
        for abi in ("arm64-v8a", "x86_64"):
            with self.subTest(abi=abi):
                result, build = self.build(abi, False)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Java compiler (javac) not found", result.stderr)
                self.assertFalse(build)

    def test_present_javac_reaches_dependency_preflight(self):
        result, build = self.build("arm64-v8a", True)
        self.assertIn("ZXing cache missing or invalid in offline mode", result.stderr)
        self.assertTrue(build)
