#!/bin/bash
# Tries the sample in a simulator: test.sh APP SHOTS iPhone|iPad; needs xcodegen.
set -euo pipefail

kind=${3:?usage: test.sh APP SHOTS iPhone|iPad}
app=$(cd "$1" && pwd)
mkdir -p "$2"
shots=$(cd "$2" && pwd)
cd "$(dirname "$0")"
work=$(mktemp -d)
id=tools.scramble.sample
cp -R ui "$work/ui"
xcodegen generate --quiet --spec "$work/ui/project.yml"
xcodebuild build-for-testing -quiet -project "$work/ui/Touch.xcodeproj" -scheme Touch \
    -destination "generic/platform=iOS Simulator" -derivedDataPath "$work/touch"

# An Xcode can have two systems of one version, one of them for a single iPhone.
model=$(xcrun simctl list runtimes -j | python3 -c '
import json, re, sys
name = re.compile(r"iPhone (\d+) Pro$" if sys.argv[1] == "iPhone" else r"iPad Pro 13-inch \(M(\d+)\)")
found = [r for r in json.load(sys.stdin)["runtimes"] if r["isAvailable"] and r["platform"] == "iOS"]
found.sort(key=lambda r: [int(n) for n in r["version"].split(".")])
models = [[(int(name.match(t["name"])[1]), t["identifier"]) for t in r["supportedDeviceTypes"] if name.match(t["name"])] for r in found]
print(max([m for m in models if m][-1])[1])' "$kind")

python3 - "$work/photo.png" <<'END'
import struct, sys, zlib
part = lambda name, body: struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name + body))
rows = b"".join(b"\0" + bytes([200, y, 90]) * 200 for y in range(200))
with open(sys.argv[1], "wb") as file:
    file.write(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", 200, 200, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows)) + part(b"IEND", b""))
END

# A device with these keyboards, the first of which shows, and the sample.
prepare() {
    device=$(xcrun simctl create "sample-$kind" "$model")
    local settings="$HOME/Library/Developer/CoreSimulator/Devices/$device/data/Library/Preferences"
    mkdir -p "$settings"
    # Only a start reads the keyboards.
    python3 - "$settings/.GlobalPreferences.plist" "$@" <<'END'
import os, plistlib, sys
path, *keyboards = sys.argv[1:]
there = plistlib.load(open(path, "rb")) if os.path.exists(path) else {}
there.update(AppleKeyboards=keyboards, AppleKeyboardsExpanded=1)
plistlib.dump(there, open(path, "wb"), fmt=plistlib.FMT_BINARY)
END
    xcrun simctl bootstatus "$device" -b >/dev/null
    # The simulator would show no keyboard while it takes the Mac's.
    xcrun simctl spawn "$device" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true
    xcrun simctl install "$device" "$app"
    data=$(xcrun simctl get_app_container "$device" "$id" data)
    mkdir -p "$data/Documents"
}

# try LOG ARGUMENTS
try() {
    local log=$shots/$1.log done=
    shift
    TEST_RUNNER_KIND=$kind TEST_RUNNER_SHOTS=$shots TEST_RUNNER_SAID="$data/Documents/said.txt" \
        xcodebuild test-without-building -project "$work/ui/Touch.xcodeproj" -scheme Touch "$@" \
        -destination "id=$device" -derivedDataPath "$work/touch" >"$log" 2>&1 && done=1
    grep -E "error:|Test Case.*(passed|failed)" "$log" | cut -c1-6000 || true
    [ "$done" ]
}

english="en_US@sw=QWERTY;hw=Automatic"
japanese="ja_JP-Romaji@sw=QWERTY-Japanese;hw=Automatic"
composing=Touch/Touch/testComposing
passed=1
if [ "$kind" = iPad ]; then
    # An iPad's keyboard has no key for the next one.
    prepare "$japanese" "$english"
    try "$kind-composing" -only-testing:$composing || passed=
    xcrun simctl shutdown "$device"
fi
prepare "$english" "$japanese"
echo "== $model, iOS $(xcrun simctl getenv "$device" SIMULATOR_RUNTIME_VERSION)"
xcrun simctl addmedia "$device" "$work/photo.png"
try "$kind" -skip-testing:$composing || passed=
# An iPhone keeps the keyboard that was chosen last.
[ "$kind" = iPad ] || try "$kind-composing" -only-testing:$composing || passed=
cp "$data/Documents/said.txt" "$shots/$kind-said.txt" || true
[ -z "${CI:-}" ] || [ "$kind" = iPad ] || ./links.sh "$device" "$app" || passed=
[ "$passed" ] || xcrun simctl spawn "$device" log show --last 20m --style compact \
    --predicate 'eventMessage CONTAINS "tools.scramble.sample" AND eventMessage MATCHES ".*(exited|xited due|signal|jetsam|termination reason).*"' \
    | cut -c1-400 | tail -n 40 || true
xcrun simctl shutdown "$device"
sleep 3
cp "$HOME"/Library/Logs/DiagnosticReports/Sample* "$shots/" 2>/dev/null || true
[ "$passed" ]
