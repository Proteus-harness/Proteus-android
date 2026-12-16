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

android_targets() {
    awk -F '\t' -v column="$1" '
        NF != 2 || $1 !~ /^[a-z0-9_-]+$/ || $2 !~ /^[a-z0-9_-]+-linux-android(eabi)?$/ ||
            abis[$1]++ || targets[$2]++ { invalid = 1; exit }
        { rows[++count] = $column }
        END {
            if (invalid || !count) exit 2
            for (i = 1; i <= count; i++) print rows[i]
        }' android-targets.tsv || {
        echo "Invalid Android target list: native/android-targets.tsv" >&2
        return 2
    }
}

case $1 in
    android-abis) android_targets 1; exit ;;
    install-targets)
        targets=$(android_targets 2)
        IFS=' ' read -r -a target_args <<< "${targets//$'\n'/ }"
        exec rustup target add "${target_args[@]}"
        ;;
    android) matrix=$(android_targets 0) ;;
    *) exit 2 ;;
esac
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

while IFS=$'\t' read -r abi target; do
    build_abi "$abi" "$target"
done <<< "$matrix"
