#!/bin/bash
# Runs cargo for an Android ABI: cargo.sh arm64-v8a build --release -p app
# ANDROID_NDK_HOME is NDK r28 or later, for 16 KB pages.
set -euo pipefail

usage="usage: cargo.sh arm64-v8a|x86_64 COMMAND [OPTIONS]"
abi=${1:?$usage}
command=${2:?$usage}
shift 2
api=30
case $abi in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "$usage" >&2; exit 2 ;;
esac
tools=$(echo "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"/toolchains/llvm/prebuilt/*/bin)
under=${target//-/_}
upper=$(tr 'a-z-' 'A-Z_' <<<"$target")
exec env \
    "CARGO_TARGET_${upper}_LINKER=$tools/$target$api-clang" \
    "CC_$under=$tools/$target$api-clang" \
    "CXX_$under=$tools/$target$api-clang++" \
    "AR_$under=$tools/llvm-ar" \
    "BINDGEN_EXTRA_CLANG_ARGS_$under=--target=$target$api --sysroot=$(dirname "$tools")/sysroot" \
    cargo "$command" --target "$target" "$@"
