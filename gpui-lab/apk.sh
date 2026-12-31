#!/usr/bin/env bash
# Linux + Android SDK. The UI and remote client are rendered by GPUI.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME}"
abi=${1:-arm64-v8a}
case $abi in
    arm64-v8a|x86_64) ;;
    *) echo "Expected arm64-v8a or x86_64" >&2; exit 2;;
esac
# A checkout update must not mix this native build with newer APK inputs.
cargo_inputs=$(sha256sum -- Cargo.toml Cargo.lock)
apk_sources=(LabActivity.java DesktopService.java DesktopSession.java ImeInput.java Platform.java QrRaster.java AndroidManifest.xml)
apk_inputs=$(sha256sum -- "${apk_sources[@]}")
resource_inputs() {
    sha256sum -- ../branding/icon.png || return 1
    find res -type f -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum --
}
verify_apk_helpers() {
    local helpers
    if ! helpers=$(sha256sum -- native.sh notices.py) || [[ $helpers != "$apk_helpers" ]]; then
        echo "APK helper inputs changed or became unreadable during Android packaging; rerun the build" >&2
        exit 1
    fi
}
verify_apk_inputs() {
    verify_apk_helpers
    if [[ $(sha256sum -- Cargo.toml Cargo.lock) != "$cargo_inputs" ]]; then
        echo "Cargo inputs changed during Android packaging; rerun the build" >&2
        exit 1
    fi
    if [[ $(sha256sum -- "${apk_sources[@]}") != "$apk_inputs" ]]; then
        echo "Activity or manifest inputs changed during Android packaging; rerun the build" >&2
        exit 1
    fi
    local resources
    if ! resources=$(resource_inputs) || [[ $resources != "$apk_resources" ]]; then
        echo "Resource inputs changed or became unreadable during Android packaging; rerun the build" >&2
        exit 1
    fi
}
tools=$ANDROID_HOME/build-tools/36.1.0
android=$ANDROID_HOME/platforms/android-36/android.jar
# Diagnose a partial SDK install before spending time in the native build.
if [[ ! -f $android || ! -r $android ]]; then
    echo "Android SDK Platform 36 is missing or unreadable: $android" >&2
    exit 1
fi
for tool in d8 aapt2 zipalign apksigner; do
    if [[ ! -f $tools/$tool || ! -x $tools/$tool ]]; then
        echo "Android SDK Build-Tools 36.1.0 is incomplete: $tools/$tool" >&2
        exit 1
    fi
done
# Java sources are compiled after the native build. Check the compiler now
# so a JRE-only setup fails before fetching dependencies or compiling Rust.
if ! command -v javac >/dev/null 2>&1; then
    echo "Java compiler (javac) not found; install a JDK and add it to PATH" >&2
    exit 1
fi
out=$PWD/build
mkdir -p -- "$out"
work=$(mktemp -d "$out/apk.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
# Pin the QR decoder independently of any local build tool caches.
sha=71de5d89341b5fcf5dd89da7f44e84d825d0e084cdf3ec77c9abe26b0f0ceb13
jar=${ZXING_JAR:-$out/core-3.5.4.jar}
valid_zxing() {
    local sum
    [[ -f $1 ]] || return 1
    sum=$(sha256sum < "$1") || return 1
    [[ ${sum%% *} == "$sha" ]]
}
if ! valid_zxing "$jar"; then
    if [[ -n ${ZXING_JAR:-} ]]; then
        echo "ZXING_JAR is missing or has the wrong checksum: $jar" >&2
        exit 1
    fi
    offline=${CARGO_NET_OFFLINE:-}
    case ${offline,,} in
        1|true|yes|on)
            printf 'ZXing cache missing or invalid in offline mode: %s. Supply ZXING_JAR.\n' "$jar" >&2
            exit 1;;
    esac
    # Repair only the managed cache, and only after verifying the complete download.
    # A stalled dependency transfer must not leave a local build waiting forever.
    curl --fail --silent --show-error --connect-timeout 15 --max-time 60 \
        https://repo.maven.apache.org/maven2/com/google/zxing/core/3.5.4/core-3.5.4.jar -o "$work/zxing.jar"
    valid_zxing "$work/zxing.jar" || { echo "Downloaded ZXing jar has the wrong checksum" >&2; exit 1; }
    mv -fT -- "$work/zxing.jar" "$jar"
fi
apk_resources=$(resource_inputs)
apk_helpers=$(sha256sum -- native.sh notices.py)
./native.sh "$abi" "$work/metadata.json" "$work/libproteus_lab.so"
# A checkout update during the native build must not run a newer helper
# against the earlier Cargo metadata and native library.
verify_apk_helpers
# Use the IME and clipboard bridges from the exact Cargo.lock checkout.
gp=$(python3 -X utf8 notices.py "$abi" "$work/NOTICES.txt" "$work/metadata.json")
verify_apk_inputs
mkdir -p "$work/classes" "$work/dex"
# Keep the locked IME bridge, but use gpui-mobile's process-lived host. A
# NativeActivity would spawn a second GPUI app on a different native thread.
python3 -X utf8 - "$gp/src/android/java/dev/gpui/mobile/GpuiInputActivity.java" "$work/GpuiInputActivity.java" <<'PYTHON'
from hashlib import sha256
from pathlib import Path
import sys
raw = Path(sys.argv[1]).read_bytes()
if sha256(raw).hexdigest() != 'e0bdb84c376ec0585336ce49792aef15978c7086d8d125a4fc91516a857dace4':
    raise SystemExit('Review the gpui-mobile IME adapter before updating')
src = raw.decode()
# Keep the locked Activity lifecycle, keyboard and JNI session queue. Replace
# only the transient composing buffer with the lab's mirrored editor.
a = src.index('    private final class InputProxy')
b = src.index('    private static native void nativeIme', a)
src = src[:a] + """
    public void gpuiSyncEditor(long token, String text, int anchor, int head, int start, int end, boolean picker) {
        runOnUiThread(() -> {
            if (!isDestroyed()) proxy().sync(token, text, anchor, head, start, end, picker);
        });
    }

    private ImeInput proxy() {
        if (input == null) {
            input = new ImeInput(this);
            input.setAlpha(0f);
            input.setPadding(0, 0, 0, 0);
            addContentView(input, new ViewGroup.LayoutParams(1, 1));
        }
        return input;
    }
""" + src[b:]
a = src.index('            if (input == null) {')
b = src.index('            int type =', a)
src = src[:a] + '            proxy().activate(session);\n' + src[b:]
src = src.replace('input.reset(session);', 'input.deactivate(session);', 1)
src = src.replace('input.reset(session);', 'input.resetComposition(session);')
src = src.replace('private InputProxy input;', 'private ImeInput input;')
src = src.replace('private static native void nativeIme', 'static native void nativeIme')
Path(sys.argv[2]).write_text(src.replace('extends NativeActivity', 'extends android.app.Activity'))
PYTHON
javac -encoding UTF-8 --release 11 -classpath "$android:$jar" -d "$work/classes" \
    "$work/GpuiInputActivity.java" ImeInput.java \
    "$gp/src/android/java/dev/gpui/mobile/GpuiPlatformView.java" \
    "$gp/src/packages/clipboard/java/dev/gpui/mobile/GpuiClipboard.java" LabActivity.java DesktopService.java DesktopSession.java Platform.java QrRaster.java
"$tools/d8" --lib "$android" --min-api 29 --release --output "$work/dex" "$jar" "$work"/classes/dev/gpui/mobile/*.class "$work"/classes/dev/proteus/gpuilab/*.class
# One source for both launcher shapes: the original transparent Desktop PNG.
cp -R res "$work/res"
mkdir -p "$work/res/drawable-nodpi"
cp ../branding/icon.png "$work/res/drawable-nodpi/ic_proteus.png"
"$tools/aapt2" compile --dir "$work/res" -o "$work/res.zip"
"$tools/aapt2" link -I "$android" --manifest AndroidManifest.xml -o "$work/base.apk" "$work/res.zip"
python3 -X utf8 - "$work" "$abi" <<'PY'
from pathlib import Path
import sys,zipfile
from re import fullmatch
work, abi = sys.argv[1:]
p = Path(work)
with zipfile.ZipFile(p/'base.apk','a',zipfile.ZIP_DEFLATED) as z:
    dex = p/'dex'
    z.write(dex/'classes.dex', 'classes.dex')
    # D8 can split the application into multiple dex files. Android 29+
    # loads these by their canonical classesN.dex entry names.
    for path in sorted(dex.glob('classes*.dex')):
        if fullmatch(r'classes(?:[2-9]|[1-9][0-9]+)\.dex', path.name):
            z.write(path, path.name)
    z.write(p/'libproteus_lab.so',f'lib/{abi}/libproteus_lab.so')
    z.write(p/'NOTICES.txt','assets/licenses/NOTICES.txt')
PY
verify_apk_inputs
"$tools/zipalign" -f -P 16 4 "$work/base.apk" "$work/aligned.apk"
# CI may supply the signing key. Never silently replace a missing release key.
apk=$out/Proteus-$abi.apk
signed=$work/${apk##*/}
if [[ -n ${PROTEUS_LAB_KEYSTORE:-} ]]; then
    "$tools/apksigner" sign --ks "$PROTEUS_LAB_KEYSTORE" --ks-key-alias "${KEY_ALIAS:?}" \
        --ks-pass env:STORE_PASSWORD --key-pass env:KEY_PASSWORD --out "$signed" "$work/aligned.apk"
else
    key=$out/lab-debug.keystore
    if [[ ! -e $key ]]; then
        candidate=$work/lab-debug.keystore
        keytool -genkeypair -alias lab -keystore "$candidate" -storepass android -keypass android \
            -keyalg RSA -keysize 2048 -validity 3650 -dname 'CN=Proteus Debug'
        # Both ABI builds must use the first complete store, never replace it.
        if ! ln -T -- "$candidate" "$key" 2>"$work/key-link.err" && [[ ! -f $key ]]; then
            cat "$work/key-link.err" >&2
            exit 1
        fi
    fi
    "$tools/apksigner" sign --ks "$key" --ks-pass pass:android --out "$signed" "$work/aligned.apk"
fi
"$tools/apksigner" verify "$signed"
"$tools/zipalign" -c -P 16 4 "$signed"
# Serialize final publication for cooperating builds of the same APK.
exec 8>>"$apk.publish.lock"
flock -x 8
# Signing or waiting for the publication lock can outlive a checkout update.
verify_apk_inputs

# Keep the last usable APK until both checks pass. The optional v4 sidecar
# must never be paired with a different APK, even briefly during promotion.
if [[ -d $apk || -d $apk.idsig ]]; then
    printf 'Build output is a directory: %s or %s.idsig\n' "$apk" "$apk" >&2
    exit 1
fi
previous_idsig=$work/previous.idsig
if [[ -e $apk.idsig || -L $apk.idsig ]]; then
    mv -fT -- "$apk.idsig" "$previous_idsig"
fi
if ! mv -fT -- "$signed" "$apk"; then
    if [[ -e $previous_idsig || -L $previous_idsig ]]; then
        mv -fT -- "$previous_idsig" "$apk.idsig"
    fi
    exit 1
fi
if [[ -f $signed.idsig ]]; then
    mv -fT -- "$signed.idsig" "$apk.idsig"
fi
sha256sum "$apk"
