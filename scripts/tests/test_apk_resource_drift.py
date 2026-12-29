import hashlib
import re
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


class ApkResourceDrift(unittest.TestCase):
    def package(self, change, finish_packaging=False):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp) / "gpui-lab"
            work.mkdir()
            icon = work.parent / "branding" / "icon.png"
            icon.parent.mkdir()
            icon.write_bytes(b"launcher")
            for name in ("apk.sh", "Cargo.toml", "Cargo.lock", "LabActivity.java", "ImeInput.java",
                         "DesktopService.java", "DesktopSession.java", "Platform.java", "QrRaster.java", "AndroidManifest.xml"):
                shutil.copy2(ROOT / "gpui-lab" / name, work / name)
            resources = work / "res" / "drawable"
            resources.mkdir(parents=True)
            (resources / "icon.xml").write_text("old")
            sdk = work / "sdk"
            tools = sdk / "build-tools" / "36.1.0"
            tools.mkdir(parents=True)
            platform = sdk / "platforms" / "android-36"
            platform.mkdir(parents=True)
            (platform / "android.jar").touch()
            bin_dir = work / "bin"
            bin_dir.mkdir()

            def script(path, code):
                path.write_text("#!/bin/bash\n" + code + "\n")
                path.chmod(0o755)

            for name in ("aapt2", "d8", "zipalign", "apksigner"):
                script(tools / name, "exit 91")
            script(bin_dir / "javac", 'echo reached-javac >&2; exit 42')
            real_sha = shutil.which("sha256sum")
            script(bin_dir / "sha256sum", f'''
if [[ $# == 0 ]]; then
    cat >/dev/null
    echo "71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13  -"
else
    exec "{real_sha}" "$@"
fi''')
            mutation = {
                "unchanged": ":",
                "ime": 'echo changed >>ImeInput.java',
                "upstream-ime": 'echo changed >>src/android/java/dev/gpui/mobile/GpuiInputActivity.java',
                "launcher": 'printf changed >../branding/icon.png',
                "modified": 'printf new >res/drawable/icon.xml',
                "added": 'printf new >"res/drawable/extra file.xml"',
                "removed": 'rm res/drawable/icon.xml',
                "new-notices-helper": (
                    'echo \'raise SystemExit("checkout-new-notices executed")\' >notices.py'
                ),
            }[change]
            script(work / "native.sh", mutation)
            (work / "notices.py").write_text('print(".")\n')
            java = work / "src" / "android" / "java" / "dev" / "gpui" / "mobile"
            java.mkdir(parents=True)
            # Stand in for the pinned crate offline. Pin these bytes only in
            # the temporary package script, so a changed bridge still fails.
            proxy = b"""extends NativeActivity
    private InputProxy input;
            if (input == null) {}
            int type = 0;
    private final class InputProxy {}
    private static native void nativeIme();
"""
            (java / "GpuiInputActivity.java").write_bytes(proxy)
            script_path = work / "apk.sh"
            script_text, replaced = re.subn(
                r"(?<=sha256\(raw\)\.hexdigest\(\) != ')[0-9a-f]{64}",
                hashlib.sha256(proxy).hexdigest(), script_path.read_text(),
            )
            self.assertEqual(replaced, 1)
            script_path.write_text(script_text)
            if finish_packaging:
                # Stage a previous APK and sidecar. Stub the SDK stages but
                # run the real script through ZIP assembly and publication.
                build = work / "build"
                build.mkdir()
                old_apk = build / "Proteus-arm64-v8a.apk"
                old_apk.write_bytes(b"previous APK")
                sidecar = old_apk.with_suffix(".apk.idsig")
                sidecar.write_bytes(b"previous sidecar")
                (build / "lab-debug.keystore").touch()
                script(work / "native.sh", 'touch "$2" "$3"')
                (work / "notices.py").write_text(
                    'from pathlib import Path\nimport sys\nPath(sys.argv[2]).touch()\nprint(".")\n')
                script(bin_dir / "javac", ':')
                script(tools / "d8", '''
while [[ $1 != --output ]]; do shift; done
touch "$2/classes.dex"
''')
                script(tools / "aapt2", '''
action=$1
while [[ $1 != -o ]]; do shift; done
if [[ $action == compile ]]; then touch "$2"; fi
''')
                script(tools / "zipalign", '''
if [[ $1 == -c ]]; then
    REPLACE_AT_FINAL_CHECK
    exit 0
fi
cp "${@: -2:1}" "${@: -1}"
'''.replace("REPLACE_AT_FINAL_CHECK", mutation))
                script(tools / "apksigner", '''
if [[ $1 == verify ]]; then exit 0; fi
input=${@: -1}
while [[ $1 != --out ]]; do shift; done
cp "$input" "$2"
''')
            jar = work / "zxing.jar"
            jar.touch()
            result = subprocess.run(
                [str(work / "apk.sh")],
                env={**os.environ, "PATH": str(bin_dir) + os.pathsep + os.environ["PATH"],
                     "ANDROID_HOME": str(sdk), "ZXING_JAR": str(jar)},
                text=True, capture_output=True, timeout=15,
            )

            if finish_packaging:
                return result, old_apk.read_bytes(), sidecar.exists()
            return result

    def test_changed_ime_adapter_rejects_stale_apk(self):
        result = self.package("upstream-ime")
        self.assertIn("Review the gpui-mobile IME adapter", result.stderr)
        self.assertNotIn("reached-javac", result.stderr)
        result, artifact, sidecar = self.package("ime", finish_packaging=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Activity or manifest inputs changed", result.stderr)
        self.assertEqual(artifact, b"previous APK")
        self.assertTrue(sidecar)

    def test_late_resource_change_cannot_publish_or_remove_previous_sidecar(self):
        result, artifact, has_sidecar = self.package("modified", finish_packaging=True)
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("Resource inputs changed", result.stderr)
        self.assertEqual(artifact, b"previous APK")
        self.assertTrue(has_sidecar)

    def test_unchanged_signed_apk_can_replace_previous_output(self):
        result, artifact, has_sidecar = self.package("unchanged", finish_packaging=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(artifact.startswith(b"PK"))
        self.assertFalse(has_sidecar)

    def test_resource_changes_abort_before_android_packaging(self):
        for change in ("modified", "added", "removed", "launcher"):
            with self.subTest(change=change):
                result = self.package(change)
                self.assertEqual(result.returncode, 1)
                self.assertIn("Resource inputs changed", result.stderr)
                self.assertNotIn("reached-javac", result.stderr)

    def test_checkout_change_cannot_run_new_notice_helper_after_native_build(self):
        result = self.package("new-notices-helper")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("APK helper inputs changed", result.stderr)
        self.assertNotIn("checkout-new-notices executed", result.stderr)

    def test_unchanged_resources_reach_packaging(self):
        result = self.package("unchanged")
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn("reached-javac", result.stderr)


if __name__ == "__main__":
    unittest.main()
