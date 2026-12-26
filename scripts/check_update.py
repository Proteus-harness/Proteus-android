#!/usr/bin/env python3
"""Check the update identity of the GPUI Android client before publication."""
from pathlib import Path
import re
import subprocess
import sys
from zipfile import BadZipFile, ZipFile

# Public certificate fingerprint from the first locally distributed APK.
LAB_CERT = "b282e27bc8fbec7d8a8c6296d940d1c7244d0ae100d483e904d11c059296e14a"
APP = "dev.proteus.gpuilab"


def inspect(apk):
    output = subprocess.check_output(["apksigner", "verify", "--print-certs", apk], encoding="utf-8")
    certs = re.findall(r"^Signer #\d+ certificate SHA-256 digest: (\w+)$", output, re.M)
    if certs != [LAB_CERT]:
        raise SystemExit("Unexpected signer for Proteus")
    metadata = subprocess.check_output(["aapt2", "dump", "badging", apk], encoding="utf-8")
    match = re.search(r"^package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'", metadata, re.M)
    if not match or match[1] != APP:
        raise SystemExit("Expected dev.proteus.gpuilab")
    return int(match[2]), match[3], "application-debuggable" in metadata


def lab_abi(apk):
    """Return the ABI of the single native Android library in this split build."""
    try:
        with ZipFile(apk) as archive:
            hits = [match[1] for name in archive.namelist()
                    if (match := re.fullmatch(r"lib/([^/]+)/libproteus_lab\.so", name))]
    except (OSError, BadZipFile) as error:
        raise SystemExit(f"Cannot inspect APK ABI for {apk}: {error}") from error
    if len(hits) != 1 or hits[0] not in ("arm64-v8a", "x86_64"):
        raise SystemExit(f"Expected one supported Android ABI in {apk}")
    return hits[0]


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: check_update.py NEW.apk [PREVIOUS.apk]")
    code, version, debug = inspect(Path(sys.argv[1]))
    previous_apk = Path(sys.argv[2]) if len(sys.argv) == 3 else None
    previous = inspect(previous_apk)[0] if previous_apk is not None else 2
    if code <= previous or debug:
        raise SystemExit("An update requires a higher versionCode and a non-debuggable build")
    if previous_apk is not None and lab_abi(Path(sys.argv[1])) != lab_abi(previous_apk):
        raise SystemExit("The candidate APK ABI differs from the previous APK")
    sys.stdout.reconfigure(encoding="utf-8")
    print(f"Verified {APP} {version} · versionCode {previous} → {code}")
