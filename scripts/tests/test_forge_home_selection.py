"""Exercise Android's Forge wrapper with isolated tool homes."""
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
import unittest


WRAPPER = Path(__file__).resolve().parents[1] / "forge"


class ForgeHomeTests(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        self.wrapper = root / "Proteus-android" / "scripts" / "forge"
        self.wrapper.parent.mkdir(parents=True)
        shutil.copy2(WRAPPER, self.wrapper)
        self.pilot = root / "Proteus-core" / ".local" / "forge-pilot" / "forge"
        self.home = root / "home"
        self.pilot_binary = self.binary(self.pilot, "pilot")
        self.custom_binary = self.binary(root / "custom", "explicit")
        self.binary(self.home / ".forge", "default")
        self.env = {
            **os.environ, "HOME": str(self.home), "FORGE_CARGO": "test-cargo",
            "FORGE_RUSTC": "test-rustc",
        }
        self.env.pop("FORGE_HOME", None)
        self.env.pop("PROTEUS_FORGE_BINARY", None)

    @staticmethod
    def binary(home, name):
        binary = home / "bin" / "forge"
        binary.parent.mkdir(parents=True)
        binary.write_text(
            '#!/bin/sh\nif [ "$1" = --forge-version ]; then\n'
            '  printf "forge v0.1.4 fixture\\n"\nelse\n'
            f'  printf "%s|%s\\n" {name} "$FORGE_HOME"\nfi\n'
        )
        binary.chmod(0o755)
        return binary

    def run_wrapper(self, **overrides):
        result = subprocess.run(
            [self.wrapper, "metadata"], env={**self.env, **overrides},
            check=True, text=True, capture_output=True,
        )
        selected, home = result.stdout.strip().split("|", 1)
        return selected, Path(home).resolve()

    def test_an_explicit_external_binary_does_not_inherit_core_pilot_home(self):
        self.assertEqual(
            self.run_wrapper(PROTEUS_FORGE_BINARY=str(self.custom_binary)),
            ("explicit", self.home / ".forge"),
        )

    def test_auto_and_explicit_pilot_keep_their_home(self):
        self.assertEqual(self.run_wrapper(), ("pilot", self.pilot))
        self.assertEqual(
            self.run_wrapper(PROTEUS_FORGE_BINARY=str(self.pilot_binary)),
            ("pilot", self.pilot),
        )

    def test_explicit_home_is_preserved(self):
        explicit = self.home / "configured"
        self.assertEqual(
            self.run_wrapper(PROTEUS_FORGE_BINARY=str(self.custom_binary), FORGE_HOME=str(explicit)),
            ("explicit", explicit),
        )


if __name__ == "__main__":
    unittest.main()
