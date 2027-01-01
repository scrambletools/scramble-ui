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

. "$(dirname "$0")/hand.sh"
read -r left up <<<"$("$adb" shell dumpsys window windows | tr -d '\r' | sed -n '/Window #.*ScrambleActivity/,/Window #/p' |
    sed -n 's/.* frame=\[\([0-9]*\),\([0-9]*\)\].*/\1 \2/p' | head -1)"
echo "the window is at $left $up"
# shellcheck disable=SC2046
point $(spot_of 'Keep a secret')
shot desktop-pointer
click 272
hears 'mouse ButtonPressed\(Left\)'
hears 'secrets good'
# shellcheck disable=SC2046
point $(spot_of 'Type here')
click 272
# Where the keyboard app takes seconds to start, Android gives a key to both.
sleep 10
for word in Abc Def Ghi Jkl Mno Pqr; do "$adb" emu event text $word >/dev/null; sleep 6; done
"$adb" logcat -d -v time | grep -E 'sample: (typed|key)' | sed 's/^/trial /'
"$adb" logcat -d -v time | grep -iE 'inputmethodmanager|timeout waiting for IME' | tail -40 | cut -c1-200 | sed 's/^/trial /'
chord 42 35
chord 23
hears 'typed ".*Hi"'
chord 29 30
chord 29 45
hears 'typed ""'
chord 42 29 44
hears 'key Character\("z"\) .* None Modifiers\(SHIFT . CTRL\)'
chord 1
hears 'key Named\(Escape\)'
click 273
hears 'mouse ButtonPressed\(Right\)'
hand "mouse 2 8 -1"
hears 'mouse WheelScrolled . delta: Lines . x: -?0.0, y: -1.0'
no_finger "a mouse"
shot desktop-typed

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
