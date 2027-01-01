#!/bin/bash
# Tries the sample in Google's emulator of a desktop computer, whose OpenGL is stricter: desktop.sh APK SHOTS
set -euo pipefail

apk=${1:?usage: desktop.sh APK SHOTS}
shots=${2:?usage: desktop.sh APK SHOTS}
image='system-images;android-37.1;android-desktop;x86_64'
device=desktop_medium channel=3 gpu=software settings=(hw.screen=no-touch hw.keyboard=yes)
# Without these the emulator can't draw a mouse's pointer, and Android 17 stops.
features=GLDirectMem,HasSharedSlotsHostMemoryAllocator,Vulkan
. "$(dirname "$0")/emulator.sh"

listen
"$adb" shell am start -W -n "$activity"
hears 'drawing: Ready: '
hears 'window [0-9]+ by [0-9]+'
sleep 5
shot desktop
# The first look finds nothing, as the app answers a screen reader only once it is asked.
for _ in 1 2 3 4 5; do
    "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null || true
    line=$("$adb" shell cat /sdcard/window.xml | tr '>' '\n' | grep -E 'content-desc="(window|insets) ' | grep -oE 'bounds="[^"]*"' | tr -c '0-9\n' ' ') && break
    sleep 2
done
pixels >"$shots/desktop.pixels"
# shellcheck disable=SC2086
python3 - "$shots/desktop.pixels" $line <<'PYTHON' || fail "no text is drawn"
import struct, sys
data = open(sys.argv[1], "rb").read()
left, top, right, bottom = map(int, sys.argv[2:6])
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
ink = sum(sum(data[start + 4 * (y * width + x):][:3]) < 300 for y in range(top, bottom) for x in range(left, right))
print("ink of a line:", ink)
sys.exit(ink < 100)
PYTHON
rm "$shots/desktop.pixels"

"$adb" shell dumpsys package permission android.permission.REPOSITION_SELF_WINDOWS | head -20
"$adb" shell dumpsys package tools.scramble.sample | grep -A3 REPOSITION
bounds() { "$adb" shell dumpsys window windows | tr -d '\r' | sed -n '/Window #.*ScrambleActivity/,/Window #/p' | grep -E ' frame=|mBounds|mWindowingMode' | head -4; }
bounds
"$adb" shell am start -n "$activity" -a android.intent.action.VIEW -d sample:large
hears 'window 900 by 600'
bounds
sleep 2
fail "a picture, large"
shot desktop-large
"$adb" shell am start -n "$activity" -a android.intent.action.VIEW -d sample:small
hears 'window 480 by 560'
bounds
sleep 2
fail "a picture, small"
shot desktop-small

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
