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
python3 compat.py "$target"
env "CC_$key=$clang" "AR_$key=$bin/llvm-ar" "CXX_$key=$clang++" \
    "CARGO_TARGET_${key^^}_LINKER=$clang" \
    "CARGO_TARGET_${key^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384" \
    cargo build --manifest-path "build/$target/Cargo.toml" --locked --release --jobs "${CARGO_BUILD_JOBS:-3}" --target "$target"
mkdir -p "build/native/$1"
cp "$CARGO_TARGET_DIR/$target/release/libproteus_lab.so" "build/native/$1/"
