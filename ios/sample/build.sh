#!/bin/bash
# build.sh iphoneos|iphonesimulator: the sample's app, a device's unsigned.
set -euo pipefail

sdk=${1:?usage: build.sh iphoneos|iphonesimulator}
cd "$(dirname "$0")"
case $sdk in
    iphoneos) target=aarch64-apple-ios; platform=iPhoneOS ;;
    iphonesimulator) target=aarch64-apple-ios-sim; platform=iPhoneSimulator ;;
    *) echo "build.sh: no SDK called $sdk" >&2; exit 2 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET=17.0
flags=
if [ "$sdk" = iphonesimulator ]; then
    # The simulator reads an app's rights, which its keychain asks for, from the program itself.
    flags="-Clink-arg=-Wl,-sectcreate,__TEXT,__entitlements,$PWD/rights.plist"
    rights=$(mktemp)
    derq query -f xml -i rights.plist -o "$rights" --raw
    flags+=" -Clink-arg=-Wl,-sectcreate,__TEXT,__ents_der,$rights"
fi
RUSTFLAGS="$flags" cargo build --release --target "$target"

app="${CARGO_TARGET_DIR:-target}/$sdk/Sample.app"
rm -rf "$app"
mkdir -p "$app"
cp "${CARGO_TARGET_DIR:-target}/$target/release/scramble-sample-ios" "$app/Sample"
cp Info.plist "$app/"
plutil -replace CFBundleSupportedPlatforms -json "[\"$platform\"]" "$app/Info.plist"
if [ "$sdk" = iphonesimulator ]; then
    codesign --force --sign - "$app"
fi
echo "$PWD/$app"
