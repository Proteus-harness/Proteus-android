#!/usr/bin/env bash
# Linux + Android SDK. No Gradle/Compose; a platform-only IME inset bridge.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME}"
abi=${1:-arm64-v8a}
./native.sh "$abi"
tools=$ANDROID_HOME/build-tools/36.1.0
android=$ANDROID_HOME/platforms/android-36/android.jar
out=$PWD/build
work=$(mktemp -d "$out/apk.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
# Use the IME and clipboard bridges from the exact Cargo.lock checkout.
gp=$(python3 notices.py "$abi" "$work/NOTICES.txt")
mkdir -p "$work/classes" "$work/dex"
javac -encoding UTF-8 --release 11 -classpath "$android" -d "$work/classes" \
    "$gp/src/android/java/dev/gpui/mobile/GpuiInputActivity.java" \
    "$gp/src/android/java/dev/gpui/mobile/GpuiPlatformView.java" \
    "$gp/src/packages/clipboard/java/dev/gpui/mobile/GpuiClipboard.java" LabActivity.java
"$tools/d8" --lib "$android" --min-api 29 --release --output "$work/dex" "$work"/classes/dev/gpui/mobile/*.class "$work"/classes/dev/proteus/gpuilab/*.class
"$tools/aapt2" compile --dir res -o "$work/res.zip"
"$tools/aapt2" link -I "$android" --manifest AndroidManifest.xml -o "$work/base.apk" "$work/res.zip"
python3 - "$work" "$abi" <<'PY'
from pathlib import Path
import sys,zipfile
work, abi = sys.argv[1:]
p = Path(work)
with zipfile.ZipFile(p/'base.apk','a',zipfile.ZIP_DEFLATED) as z:
    z.write(p/'dex/classes.dex','classes.dex')
    z.write(f'build/native/{abi}/libproteus_lab.so',f'lib/{abi}/libproteus_lab.so')
    z.write(p/'NOTICES.txt','assets/licenses/NOTICES.txt')
PY
"$tools/zipalign" -f -P 16 4 "$work/base.apk" "$work/aligned.apk"
# Standalone experiment, not signed with the Proteus Remote release key.
key=$out/lab-debug.keystore
if [[ ! -e $key ]]; then
    keytool -genkeypair -alias lab -keystore "$key" -storepass android -keypass android \
        -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=Proteus Lab Debug'
fi
apk=$out/Proteus-GPUI-Lab-$abi.apk
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --out "$apk" "$work/aligned.apk"
"$tools/apksigner" verify "$apk"
sha256sum "$apk"
