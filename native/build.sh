#!/usr/bin/env bash
# Called from Gradle. Keep Cargo's output independent of the desktop workspace
# and any CARGO_TARGET_DIR inherited from an interop test.
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_INCREMENTAL=0
args=(build --locked --release --jobs "${CARGO_BUILD_JOBS:-1}")
if [[ $1 == jvm ]]; then
    exec cargo "${args[@]}" --features jvm-fixture
fi

[[ $1 == android ]] || exit 2
ndk=$2
out=$3
case $(uname -s) in
    Linux) host=linux-x86_64 ;;
    Darwin) host=darwin-x86_64 ;;
    *) echo "Build the Android library on Linux or macOS." >&2; exit 2 ;;
esac
bin="$ndk/toolchains/llvm/prebuilt/$host/bin"

build_abi() {
    local abi=$1 target=$2 key clang
    key=$(echo "$target" | tr '[:lower:]-' '[:upper:]_')
    clang="$bin/${target}29-clang"
    [[ -x "$clang" ]] || { echo "Missing NDK compiler $clang" >&2; exit 2; }
    env "CARGO_TARGET_${key}_LINKER=$clang" \
        "CARGO_TARGET_${key}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384" \
        "CC_${target//-/_}=$clang" "AR_${target//-/_}=$bin/llvm-ar" \
        cargo "${args[@]}" --target "$target"
    mkdir -p "$out/$abi"
    cp "$CARGO_TARGET_DIR/$target/release/libproteus_phone.so" "$out/$abi/"
}

build_abi arm64-v8a aarch64-linux-android
build_abi x86_64 x86_64-linux-android
