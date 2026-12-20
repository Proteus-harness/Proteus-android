#!/usr/bin/env bash
# Linux + Android SDK. The UI and remote client are rendered by GPUI.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME}"
abi=${1:-arm64-v8a}
tools=$ANDROID_HOME/build-tools/36.1.0
android=$ANDROID_HOME/platforms/android-36/android.jar
out=$PWD/build
mkdir -p -- "$out"
work=$(mktemp -d "$out/apk.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
./native.sh "$abi" "$work/metadata.json"
# Use the IME and clipboard bridges from the exact Cargo.lock checkout.
gp=$(python3 notices.py "$abi" "$work/NOTICES.txt" "$work/metadata.json")
mkdir -p "$work/classes" "$work/dex"
# Pin the QR decoder independently of any local build tool caches.
sha=71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13
jar=${ZXING_JAR:-$out/core-3.5.4.jar}
if [[ ! -f $jar ]]; then
    [[ -z ${ZXING_JAR:-} ]] || { echo "Missing ZXING_JAR: $jar" >&2; exit 1; }
    curl --fail --silent --show-error https://repo.maven.apache.org/maven2/com/google/zxing/core/3.5.4/core-3.5.4.jar -o "$work/zxing.jar"
    echo "$sha  $work/zxing.jar" | sha256sum --check --status
    mv "$work/zxing.jar" "$jar"
fi
echo "$sha  $jar" | sha256sum --check --status
# Keep the locked IME bridge, but use gpui-mobile's process-lived host. A
# NativeActivity would spawn a second GPUI app on a different native thread.
python3 - "$gp/src/android/java/dev/gpui/mobile/GpuiInputActivity.java" "$work/GpuiInputActivity.java" <<'PYTHON'
from pathlib import Path
import sys
src = Path(sys.argv[1]).read_text()
if src.count('extends NativeActivity') != 1:
    raise SystemExit('Check gpui-mobile Activity superclass before updating')
Path(sys.argv[2]).write_text('// Proteus: attach the IME to a host-owned surface.\n' +
    src.replace('extends NativeActivity', 'extends android.app.Activity'))
PYTHON
javac -encoding UTF-8 --release 11 -classpath "$android:$jar" -d "$work/classes" \
    "$work/GpuiInputActivity.java" \
    "$gp/src/android/java/dev/gpui/mobile/GpuiPlatformView.java" \
    "$gp/src/packages/clipboard/java/dev/gpui/mobile/GpuiClipboard.java" LabActivity.java Platform.java
"$tools/d8" --lib "$android" --min-api 29 --release --output "$work/dex" "$jar" "$work"/classes/dev/gpui/mobile/*.class "$work"/classes/dev/proteus/gpuilab/*.class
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
# CI may supply the Lab signing key. Never silently replace a missing release key.
apk=$out/Proteus-GPUI-Lab-$abi.apk
if [[ -n ${PROTEUS_LAB_KEYSTORE:-} ]]; then
    "$tools/apksigner" sign --ks "$PROTEUS_LAB_KEYSTORE" --ks-key-alias "${KEY_ALIAS:?}" \
        --ks-pass env:STORE_PASSWORD --key-pass env:KEY_PASSWORD --out "$apk" "$work/aligned.apk"
else
    key=$out/lab-debug.keystore
    if [[ ! -e $key ]]; then
        keytool -genkeypair -alias lab -keystore "$key" -storepass android -keypass android \
            -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=Proteus Lab Debug'
    fi
    "$tools/apksigner" sign --ks "$key" --ks-pass pass:android --out "$apk" "$work/aligned.apk"
fi
"$tools/apksigner" verify "$apk"
"$tools/zipalign" -c -P 16 4 "$apk"
sha256sum "$apk"
