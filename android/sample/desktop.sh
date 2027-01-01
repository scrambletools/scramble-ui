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

for graphics in gl vulkan; do
    echo "== $graphics"
    "$adb" shell am force-stop "$app"
    "$adb" shell setprop debug.sample.graphics $graphics
    listen
    "$adb" shell am start -W -n "$activity"
    hears "graphics $graphics"
    hears 'drawing: Ready: '
    sleep 8
    shot $graphics
    fail "look at $graphics"
done

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
