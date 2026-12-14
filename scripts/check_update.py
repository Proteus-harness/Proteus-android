#!/usr/bin/env python3
"""Check the update identity of the Proteus phone beta before publication."""
from pathlib import Path
import re
import subprocess
import sys

# Public certificate fingerprint from the first locally distributed APK.
BETA_CERT = "442a9ed77bc8dc8351bff5ffe60f91265c447ef8a5d27de83fa340de5ed1d740"
APP = "dev.proteus.remote"


def inspect(apk):
    output = subprocess.check_output(["apksigner", "verify", "--print-certs", apk], text=True)
    certs = re.findall(r"^Signer #\d+ certificate SHA-256 digest: (\w+)$", output, re.M)
    if certs != [BETA_CERT]:
        raise SystemExit("Unexpected signer for the installed phone beta")
    metadata = subprocess.check_output(["aapt2", "dump", "badging", apk], text=True)
    match = re.search(r"^package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'", metadata, re.M)
    if not match or match[1] != APP:
        raise SystemExit("Expected the main Android application, not a CI variant")
    return int(match[2]), match[3], "application-debuggable" in metadata


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: check_update.py NEW.apk [PREVIOUS.apk]")
    code, version, debug = inspect(Path(sys.argv[1]))
    previous = inspect(Path(sys.argv[2]))[0] if len(sys.argv) == 3 else 2
    if code <= previous or debug:
        raise SystemExit("An update requires a higher versionCode and a non-debuggable build")
    print(f"Verified {APP} {version} · versionCode {previous} → {code}")
