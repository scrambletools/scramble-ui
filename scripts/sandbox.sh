#!/bin/sh
# Runs scramble-system's App Sandbox test in a real sandbox, on a Mac.
set -eu
test=$(cargo test -p scramble-system --all-features --lib --no-run --message-format=json 2>/dev/null \
  | jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable) | .executable' | tail -1)
work=$(mktemp -d)
work=$(cd "$work" && pwd -P)
app="$work/Sample.app"
mkdir -p "$app/Contents/MacOS" "$work/kept"
cp "$test" "$app/Contents/MacOS/sample"
echo old > "$work/alone.txt"
plist() { printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>%s</dict></plist>' "$1"; }
plist '<key>CFBundleIdentifier</key><string>tools.scramble.sandbox-test</string><key>CFBundleExecutable</key><string>sample</string><key>CFBundlePackageType</key><string>APPL</string>' > "$app/Contents/Info.plist"
plist "<key>com.apple.security.app-sandbox</key><true/><key>com.apple.security.files.bookmarks.app-scope</key><true/><key>com.apple.security.temporary-exception.files.absolute-path.read-write</key><array><string>$work/kept/</string><string>$work/alone.txt</string></array>" > "$work/rights.plist"
codesign --force --sign - --entitlements "$work/rights.plist" "$app"
SAMPLE_FOLDER="$work/kept" SAMPLE_FILE="$work/alone.txt" "$app/Contents/MacOS/sample" --ignored --nocapture the_sandbox
"$app/Contents/MacOS/sample" instance
rm -rf "$work"
