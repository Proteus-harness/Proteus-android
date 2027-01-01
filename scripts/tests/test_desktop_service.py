"""Foreground service ownership and Android policy, without an emulator."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

LAB = Path(__file__).resolve().parents[2] / "gpui-lab"
ANDROID = "{http://schemas.android.com/apk/res/android}"


class DesktopServiceTests(unittest.TestCase):
    def test_manifest(self):
        manifest = ET.parse(LAB / "AndroidManifest.xml")
        service = manifest.find('application/service[@' + ANDROID + 'name=".DesktopService"]')
        self.assertIsNotNone(service)
        self.assertEqual(service.get(ANDROID + "foregroundServiceType"), "connectedDevice")
        self.assertEqual(service.get(ANDROID + "exported"), "false")
        self.assertEqual(service.get(ANDROID + "stopWithTask"), "true")
        permissions = {node.get(ANDROID + 'name') for node in manifest.findall('uses-permission')}
        for name in ("FOREGROUND_SERVICE", "FOREGROUND_SERVICE_CONNECTED_DEVICE",
                     "CHANGE_NETWORK_STATE", "POST_NOTIFICATIONS", "POST_PROMOTED_NOTIFICATIONS"):
            self.assertIn("android.permission." + name, permissions)
        self.assertNotIn("android.permission.WAKE_LOCK", permissions)

    @unittest.skipUnless(shutil.which("javac") and shutil.which("java"), "JDK 11+ required")
    def test_desktop_session(self):
        with tempfile.TemporaryDirectory() as out:
            subprocess.run(["javac", "-encoding", "UTF-8", "-d", out, LAB / "DesktopSession.java",
                            Path(__file__).with_name("DesktopSessionTest.java")], check=True)
            subprocess.run(["java", "-ea", "-cp", out, "dev.proteus.gpuilab.DesktopSessionTest"],
                           check=True)
