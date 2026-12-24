"""Exercise native-only Android builds without an SDK download or a Rust compile."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

LAB = Path(__file__).resolve().parents[2] / "gpui-lab"


@unittest.skipUnless(sys.platform == "linux", "Native Android script requires Linux")
class NativeNdkSelection(unittest.TestCase):
    def build_fixture(self, standalone, missing=None, *, abi="x86_64"):
        target = {"arm64-v8a": "aarch64-linux-android", "x86_64": "x86_64-linux-android"}[abi]
        key = target.replace("-", "_")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lab, scripts = root / "lab", root / "scripts"
            lab.mkdir()
            scripts.mkdir()
            shutil.copyfile(LAB / "native.sh", lab / "native.sh")
            (scripts / "sync_desktop.py").write_text("# Fixture has no Desktop artifacts.\n")
            (lab / "compat.py").write_text(
                'from pathlib import Path\nPath("overlay-started").touch()\n'
            )
            forge = scripts / "forge"
            forge.write_text(
                "#!/bin/bash\nset -eu\n"
                f'test "$CC_{key}" = "$EXPECTED_CLANG"\n'
                f'test "$CARGO_TARGET_{key.upper()}_LINKER" = "$EXPECTED_CLANG"\n'
                f'test "$*" = "build --manifest-path build/{target}/Cargo.toml --locked --release --target {target}"\n'
                f'mkdir -p -- "$CARGO_TARGET_DIR/{target}/release"\n'
                f'printf "native fixture" > "$CARGO_TARGET_DIR/{target}/release/libproteus_lab.so"\n'
            )
            forge.chmod(0o755)
            sdk = root / "Android SDK"
            ndk = root / "Standalone NDK" if standalone else sdk / "ndk" / "23.2.8568313"
            bin_dir = ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin"
            bin_dir.mkdir(parents=True)
            clang = bin_dir / f"{target}29-clang"
            for name in (clang.name, clang.name + "++", "llvm-ar"):
                if name != missing:
                    tool = bin_dir / name
                    tool.write_text("#!/bin/bash\nexit 0\n")
                    tool.chmod(0o755)
            env = {"PATH": os.environ["PATH"], "EXPECTED_CLANG": str(clang)}
            if standalone:
                env["ANDROID_NDK_HOME"] = str(ndk)
            else:
                env["ANDROID_HOME"] = str(sdk)
            result = subprocess.run(
                ["bash", str(lab / "native.sh"), abi],
                env=env, text=True, capture_output=True, timeout=10,
            )
            library = lab / f"build/native/{abi}/libproteus_lab.so"
            return (result, (lab / "overlay-started").exists(),
                    library.read_bytes() if library.exists() else None)

    def test_standalone_ndk_and_sdk_fallback(self):
        for standalone in (True, False):
            with self.subTest(standalone=standalone):
                result, overlay, library = self.build_fixture(standalone)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertTrue(overlay)
                self.assertEqual(library, b"native fixture")

    def test_missing_cross_tool_fails_before_touching_the_overlay(self):
        for abi, missing in [
            ("arm64-v8a", "aarch64-linux-android29-clang"),
            ("x86_64", "x86_64-linux-android29-clang++"),
            ("x86_64", "llvm-ar"),
        ]:
            with self.subTest(abi=abi, missing=missing):
                result, overlay, library = self.build_fixture(True, missing, abi=abi)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(f"Android NDK tool for {abi} is missing or not executable", result.stderr)
                self.assertIn(missing, result.stderr)
                self.assertFalse(overlay)
                self.assertIsNone(library)
