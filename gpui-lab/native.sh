#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
ndk=${ANDROID_NDK_HOME:-${ANDROID_HOME:?Set ANDROID_NDK_HOME or ANDROID_HOME for a native build}/ndk/23.2.8568313}
case ${1:-} in
    arm64-v8a) target=aarch64-linux-android;;
    x86_64) target=x86_64-linux-android;;
    *) echo "Expected arm64-v8a or x86_64" >&2; exit 2;;
esac
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
clang=$bin/${target}29-clang
# Fail before preparing Cargo metadata and copied crates if the selected
# SDK is incomplete, or if it belongs to a different host platform.
for tool in "$clang" "$clang++" "$bin/llvm-ar"; do
    if [[ ! -f $tool || ! -x $tool ]]; then
        printf 'Android NDK tool for %s is missing or not executable: %s\n' "$1" "$tool" >&2
        exit 1
    fi
done
# Verify the Desktop wire/schema and theme pin before compiling a local APK.
python3 -X utf8 ../scripts/sync_desktop.py
key=${target//-/_}
export RUST_FONTCONFIG_DLOPEN=on CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/build/rust}
# Forge uses the NDK assembler for inline assembly. NDK 23 cannot
# assemble portable-atomic's optional LSE128/RCpc3 runtime dispatch paths.
# Retain its baseline ARMv8 atomics on old assemblers only.
flags='-C link-arg=-Wl,-z,max-page-size=16384'
if [[ $target == aarch64-linux-android ]] && ! printf '.arch_extension lse128\n.arch_extension rcpc3\n' | \
    "$clang" -x assembler -c -o /dev/null - 2>/dev/null; then
    flags+=' --cfg portable_atomic_no_outline_atomics'
fi
# Keep each ABI's mutable Cargo overlay stable until its build is published.
mkdir -p -- build
exec 9>>"build/.$target.native.lock"
flock -x 9
metadata=()
if [[ $# -ge 2 ]]; then metadata+=("$2"); fi
python3 -X utf8 compat.py "$target" "${metadata[@]}" 9>&-
env "CC_$key=$clang" "AR_$key=$bin/llvm-ar" "CXX_$key=$clang++" \
    "CARGO_TARGET_${key^^}_LINKER=$clang" \
    "CARGO_TARGET_${key^^}_RUSTFLAGS=$flags" \
    ../scripts/forge build --manifest-path "build/$target/Cargo.toml" --locked --release --target "$target" 9>&-
native="build/native/$1"
mkdir -p -- "$native"
# Keep the previous complete library if the copy runs out of disk space.
staging=$(mktemp -d -- "$native/.native.XXXXXX")
trap 'rm -rf -- "$staging"' EXIT
cp -- "$CARGO_TARGET_DIR/$target/release/libproteus_lab.so" "$staging/libproteus_lab.so"
# An APK caller owns a private staging directory. Copy its library
# while the ABI lock still protects this exact build's generation.
if [[ -n ${3:-} ]]; then
    cp -- "$staging/libproteus_lab.so" "$3"
fi
mv -fT -- "$staging/libproteus_lab.so" "$native/libproteus_lab.so"
