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
# The Play Store would bring itself and others up to date meanwhile, and the emulator stalls.
for user in 0 current; do
    "$adb" shell su 0 pm disable-user --user $user com.android.vending || true
done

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
frame() {
    "$adb" shell dumpsys window windows | tr -d '\r' | sed -n '/Window #.*ScrambleActivity/,/Window #/p' |
        sed -n 's/.* frame=\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\].*/\1 \2 \3 \4/p' | head -1
}
read -r left up right down <<<"$(frame)"
echo "the window is at $left $up to $right $down"
# shellcheck disable=SC2046
point $(spot_of 'Keep a secret')
shot desktop-pointer
click 272
hears 'mouse ButtonPressed\(Left\)'
hears 'secrets good'
# shellcheck disable=SC2046
point $(spot_of 'Type here')
click 272
# Until the keyboard app has started, Android gives a key to both.
for _ in $(seq 60); do
    if "$adb" logcat -d | grep -q "ImeTracker: $app:.* onShown"; then break; fi
    sleep 1
done
sleep 10
chord 42 35
chord 23
hears 'typed ".*Hi"'
end_keyboard
# Until it has started again, each key is the app's own.
for _ in $(seq 30); do
    listen
    chord 30
    sleep 3
    if ! said | grep -q '^key '; then break; fi
done
chord 30
hears 'typed ".*a"'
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
picture desktop-typed

echo "== a screen of another density"
density=$((density * 3 / 2))
listen
"$adb" shell wm density "$density"
sleep 8
read -r left up right down <<<"$(frame)"
echo "the window is at $left $up to $right $down"
hears "window $(((right - left) * 160 / density)) by $(((down - up) * 160 / density))"
shot desktop-scaled
picture desktop-scaled
# shellcheck disable=SC2046
point $(spot_of 'Keep a secret')
click 272
hears 'secrets good'
"$adb" shell wm density reset

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
