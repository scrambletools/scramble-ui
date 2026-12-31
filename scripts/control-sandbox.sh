#!/bin/sh
# Runs scramble-control's MCP test with a server and an app in a real App Sandbox, on a Mac.
set -eu
test=$(cargo test -p scramble-control --all-features --test mcp --no-run --message-format=json 2>/dev/null \
  | jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable) | .executable' | tail -1)
work=$(mktemp -d)
work=$(cd "$work" && pwd -P)
app="$work/Sample.app"
mkdir -p "$app/Contents/MacOS"
cp "$test" "$app/Contents/MacOS/sample"
plist() { printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>%s</dict></plist>' "$1"; }
plist '<key>CFBundleIdentifier</key><string>tools.scramble.control-test</string><key>CFBundleExecutable</key><string>sample</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/>' > "$app/Contents/Info.plist"
plist '<key>com.apple.security.app-sandbox</key><true/>' > "$work/rights.plist"
codesign --force --sign - --entitlements "$work/rights.plist" "$app"
SAMPLE_PROGRAM="$app/Contents/MacOS/sample" "$test"
rm -rf "$work"
