#!/bin/sh
# Runs scramble-tls's tests in a real App Sandbox, on a Mac.
set -eu
work=$(mktemp -d)
work=$(cd "$work" && pwd -P)
plist() { printf '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>%s</dict></plist>' "$1"; }
plist '<key>com.apple.security.app-sandbox</key><true/><key>com.apple.security.network.client</key><true/><key>com.apple.security.network.server</key><true/>' > "$work/rights.plist"
for name in client server; do
  test=$(cargo test -p scramble-tls --all-features --test $name --no-run --message-format=json 2>/dev/null \
    | jq -r 'select(.reason == "compiler-artifact" and .profile.test and .executable) | .executable' | tail -1)
  app="$work/$name.app"
  mkdir -p "$app/Contents/MacOS"
  cp "$test" "$app/Contents/MacOS/sample"
  plist "<key>CFBundleIdentifier</key><string>tools.scramble.tls-$name</string><key>CFBundleExecutable</key><string>sample</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/>" > "$app/Contents/Info.plist"
  codesign --force --sign - --entitlements "$work/rights.plist" "$app"
  "$app/Contents/MacOS/sample"
  [ -d "$HOME/Library/Containers/tools.scramble.tls-$name" ] || { echo "$name ran outside the sandbox" >&2; exit 1; }
done
rm -rf "$work"
