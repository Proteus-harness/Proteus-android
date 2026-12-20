#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
ndk=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/23.2.8568313}
case ${1:-} in
    arm64-v8a) target=aarch64-linux-android;;
    x86_64) target=x86_64-linux-android;;
    *) echo "Expected arm64-v8a or x86_64" >&2; exit 2;;
esac
bin=$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin
clang=$bin/${target}29-clang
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
metadata=()
if [[ $# -ge 2 ]]; then metadata+=("$2"); fi
python3 compat.py "$target" "${metadata[@]}"
env "CC_$key=$clang" "AR_$key=$bin/llvm-ar" "CXX_$key=$clang++" \
    "CARGO_TARGET_${key^^}_LINKER=$clang" \
    "CARGO_TARGET_${key^^}_RUSTFLAGS=$flags" \
    ../scripts/forge build --manifest-path "build/$target/Cargo.toml" --locked --release --target "$target"
mkdir -p "build/native/$1"
cp "$CARGO_TARGET_DIR/$target/release/libproteus_lab.so" "build/native/$1/"
