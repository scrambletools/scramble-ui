#!/bin/bash
# build.sh ABI...; ANDROID_HOME is the SDK, ANDROID_NDK_HOME the NDK.
set -euo pipefail

cd "$(dirname "$0")"
libraries=app/src/main/jniLibs
rm -rf "$libraries"
for abi in "$@"; do
    ../cargo.sh "$abi" build --release
    case $abi in
        arm64-v8a) target=aarch64-linux-android ;;
        x86_64) target=x86_64-linux-android ;;
    esac
    mkdir -p "$libraries/$abi"
    cp "${CARGO_TARGET_DIR:-target}/$target/release/libscramble_sample.so" "$libraries/$abi/"
    # Gradle takes only names like this; test.sh runs it from the app's file.
    cp "${CARGO_TARGET_DIR:-target}/$target/release/hand" "$libraries/$abi/libhand.so"
done
gradle --no-daemon --quiet assembleDebug lintDebug
if unzip -p app/build/outputs/apk/debug/*.apk 'classes*.dex' | grep -aoE 'Lkotlin/jvm/[A-Za-z/]+;'; then
    echo "the kit's Kotlin needs Kotlin's library, which apps leave out" >&2
    exit 1
fi
ls app/build/outputs/apk/debug/*.apk
