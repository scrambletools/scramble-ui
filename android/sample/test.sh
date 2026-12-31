#!/bin/bash
# Tries the sample in an emulator: test.sh APK SHOTS
set -euo pipefail

apk=${1:?usage: test.sh APK SHOTS}
shots=${2:?usage: test.sh APK SHOTS}
mkdir -p "$shots"
image="system-images;android-${ANDROID_API:-35};google_apis;x86_64"
bin="$ANDROID_HOME/cmdline-tools/latest/bin"
adb="$(cd "$(dirname "$0")/.." && pwd)/adb.sh"
app=tools.scramble.sample
activity=$app/tools.scramble.ui.ScrambleActivity
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"
failed=0

printf 'y\n%.0s' {1..50} | "$bin/sdkmanager" --install emulator platform-tools "$image" >/dev/null
echo no | "$bin/avdmanager" create avd --force --name sample --package "$image" --device pixel_7
"$ANDROID_HOME/emulator/emulator" -avd sample -no-window -no-audio -no-snapshot \
    -no-boot-anim -gpu swiftshader_indirect >"$shots/emulator.txt" 2>&1 &
emulator=$!
finish() {
    timeout 20 "$adb" logcat -d >"$shots/log.txt" 2>/dev/null || true
    grep -E 'sample:|scramble-ui|RustStd|AndroidRuntime|DEBUG  ' "$shots/log.txt" | tail -n 150 || true
    kill "$emulator" 2>/dev/null || true
}
trap finish EXIT
ADB_WAIT=300 "$adb" wait-for-device
for _ in $(seq 150); do
    [ "$(ADB_WAIT=10 "$adb" shell getprop sys.boot_completed | tr -d '\r')" = 1 ] && break
    sleep 2
done
for _ in $(seq 60); do
    "$adb" shell 'mkdir -p /sdcard/Download' 2>/dev/null && break
    sleep 2
done
ADB_WAIT=180 "$adb" install "$apk"
"$adb" shell settings put secure show_ime_with_hard_keyboard 1
# Android's own first note on full screen would take the Back press.
"$adb" shell settings put secure immersive_mode_confirmations confirmed
# After a touch by two fingers, Google's keyboard opens a lesson on the stylus over the app.
for table in global secure; do
    "$adb" shell settings put $table stylus_handwriting_enabled 0
done

# Android at times gives no picture at first.
pixels() {
    for _ in 1 2 3 4 5; do
        "$adb" exec-out screencap >"$shots/pixels" || true
        [ "$(wc -c <"$shots/pixels")" -gt 1000 ] && break
        sleep 1
    done
    cat "$shots/pixels"
    rm "$shots/pixels"
}
fail() {
    echo "FAILED: $1" >&2
    failed=1
    timeout 60 "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null 2>&1 || true
    "$adb" shell cat /sdcard/window.xml 2>/dev/null | tr '>' '\n' |
        grep -oE ' (text|content-desc)="[^"]+"|enabled="false"|selected="true"|bounds="[^"]*"' | grep -B1 -A3 -E '^ (text|content)' |
        grep -v '^--' | head -90 | tr '\n' ' ' >&2 || true
    echo >&2
    pixels | python3 -c '
import base64, struct, sys, zlib
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
rows = b"".join(b"\0" + b"".join(data[start + 4 * (y * width + x):start + 4 * (y * width + x) + 3] for x in range(0, width, 4)) for y in range(0, height, 4))
part = lambda name, body: struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name + body))
size = struct.pack(">IIBBBBB", len(range(0, width, 4)), len(range(0, height, 4)), 8, 2, 0, 0, 0)
print("picture", base64.b64encode(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", size) + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b"")).decode())' || true
    "$adb" shell dumpsys input | grep -A 25 -E 'TouchStates|FocusedWindows|FocusRequests' | cut -c1-200 | head -60 || true
    "$adb" logcat -d | grep -aA 6 'panicked at' | tail -n 30 | cut -c1-500 || true
    "$adb" logcat -d | grep -avE 'AndroidRuntime|chatty|Finsky|GoogleApi|Gms' | tail -n 70 | cut -c1-220 || true
}
shot() { "$adb" exec-out screencap -p >"$shots/$1.png"; }
# What the sample said since the last `listen`; clearing the log can fail without a word.
marks=0
listen() {
    marks=$((marks + 1))
    "$adb" shell log -t Sample "sample: mark $marks"
}
said() {
    "$adb" logcat -d | sed -n 's/.* sample: //p' | tr -d '\r' |
        awk -v mark="mark $marks" '$0 == mark { kept = ""; next } { kept = kept $0 "\n" } END { printf "%s", kept }'
}
# Waits until the sample says something that matches.
hears() {
    for _ in $(seq 20); do
        if said | grep -qE "$1"; then
            echo "ok: $1"
            return
        fi
        sleep 1
    done
    shot "missing-$(tr -c 'a-z0-9\n' - <<<"$1")"
    fail "the sample did not say: $1"
    echo "it said:" >&2
    said | tail -8 >&2
}
# Android has an accent color from version 12.
colored() { [ "${ANDROID_API:-35}" -lt 31 ] || hears 'accent Some'; }
# The insets keep clear of a camera also where the bars are away, so look at where the clock was.
clock_colors() {
    pixels | python3 -c '
import struct, sys
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
places = (start + 4 * (y * width + x) for y in range(40, 100) for x in range(40, 300))
print(len({data[at:at + 3] for at in places}))'
}
# A tap on the page shows as another picture, below the status bar.
draws() {
    local before after
    before=$(middle)
    "$adb" shell input tap $((${2:-1080} / 2)) "$(down 60)"
    for _ in 1 2 3 4 5; do
        sleep 1
        after=$(middle)
        if [ "$before" != "$after" ]; then echo "ok: drawn $1"; return; fi
    done
    fail "nothing is drawn $1"
}
middle() {
    pixels | python3 -c '
import struct, sys, zlib
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
print(zlib.crc32(data[start + width * (height // 6) * 4:start + width * (height * 4 // 5) * 4]))'
}
darkest() {
    pixels | python3 -c '
import struct, sys
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
part = data[start + width * (height // 6) * 4:start + width * (height * 4 // 5) * 4]
print(min(map(sum, zip(part[::4], part[1::4], part[2::4]))))'
}
act() {
    listen
    "$adb" shell am start -W -a android.intent.action.VIEW -d "sample:$1" -n "$activity" >/dev/null
}
# Two fingers that move apart at a height, as only the screen's own events have them.
two_fingers() {
    local device most width height y
    read -r device most <<<"$("$adb" shell su 0 getevent -p | tr -d '\r' | awk '
        /^add device/ { device = $NF }
        /^ +name:/ { first = /multi_touch_1"/ }
        /0035 +: value/ && (first || !most) { sub(/.*max /, ""); sub(/,.*/, ""); most = device " " $0 }
        END { print most }')"
    IFS=x read -r width height <<<"$("$adb" shell wm size | tr -d '\r' | sed 's/.*: //' | tail -1)"
    echo "two fingers on $device of $most over ${width}x$height"
    y=$(($1 * most / height))
    x() { echo $(($1 * most / width)); }
    {
        echo "e() { sendevent $device \$1 \$2 \$3; }"
        echo "e 3 47 0; e 3 57 100; e 3 58 512; e 3 53 $(x 500); e 3 54 $y; e 1 330 1; e 0 0 0"
        echo "e 3 47 1; e 3 57 101; e 3 58 512; e 3 53 $(x 600); e 3 54 $y; e 0 0 0"
        for by in 40 80 120 160 200; do
            echo "sleep 0.05; e 3 47 1; e 3 53 $(x $((600 + by))); e 3 54 $((y + by * most / height)); e 0 0 0"
        done
        echo "e 3 47 0; e 3 57 4294967295; e 3 47 1; e 3 57 4294967295; e 1 330 0; e 0 0 0"
    } | "$adb" shell su 0 sh
}
tap_on() {
    local spot left top right bottom before=""
    for _ in $(seq 15); do
        "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null 2>&1 || true
        spot=$("$adb" shell cat /sdcard/window.xml | tr '>' '\n' | grep -iE "(text|content-desc)=\"$1" | head -1 |
            sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p') || true
        # Android drops a tap while its window still moves in.
        if [ -n "$spot" ] && [ "$spot" = "$before" ]; then
            read -r left top right bottom <<<"$spot"
            set -- $(((left + right) / 2)) $(((top + bottom) / 2))
            "$adb" shell input swipe "$1" "$2" "$1" "$2" 60
            return
        fi
        before=$spot
        sleep 1
    done
    shot "no-$(tr -c 'A-Za-z0-9\n' - <<<"$1")"
    fail "$1 is not on the screen"
}

"$adb" shell 'echo -n "ten bytes." >/sdcard/Download/notes.txt'
"$adb" shell 'cp /sdcard/Download/notes.txt /sdcard/Download/plain'
"$adb" push "$(dirname "$0")/two.heic" /sdcard/Download/two.heic >/dev/null
if [ "${ANDROID_API:-35}" -ge 29 ]; then
    "$adb" shell content call --uri content://media --method scan_volume --arg external_primary >/dev/null
fi
# The address of a file in Download, by its name, media type and size.
listed() {
    local id
    if [ "${ANDROID_API:-35}" -lt 29 ]; then
        "$adb" shell content insert --uri content://media/external/file \
            --bind "_data:s:/storage/emulated/0/Download/$1" --bind "_display_name:s:$1" \
            --bind "title:s:${1%.*}" --bind "mime_type:s:$2" --bind "_size:i:$3"
    fi
    for _ in 1 2 3 4 5; do
        id=$("$adb" shell content query --uri content://media/external/file --projection _id \
            --where "_display_name=\\'$1\\'" | sed -n 's/.*_id=\([0-9]*\).*/\1/p' | head -1)
        [ "$id" ] && break
        sleep 2
    done
    echo "content://media/external/file/$id"
}
note=$(listed notes.txt text/plain 10)
picture=$(listed two.heic image/heic 425)
[ "${note##*/}" ] && [ "${picture##*/}" ] || fail "the test files are not in the phone's library"


start_reader() {
    "$adb" shell settings put secure enabled_accessibility_services $app/$app.Reader
    "$adb" shell settings put secure accessibility_enabled 1
    sleep 4
}
stop_reader() {
    "$adb" shell settings delete secure enabled_accessibility_services
    "$adb" shell settings put secure accessibility_enabled 0
    sleep 2
}
ask() { "$adb" shell am broadcast -a tools.scramble.sample.READ; sleep 7; echo "## $1"; "$adb" logcat -d | grep -aE "Reader  |panicked|sample: " | tail -n 25 | cut -c1-400; "$adb" shell dumpsys accessibility | head -60 | cut -c1-300; "$adb" logcat -c || true; }
"$adb" shell content query --uri content://media/external/file --projection _id:_data:_display_name:title | grep -a Download || true
"$adb" shell am start -W -n "$activity"; sleep 6
start_reader; ask "fresh"; ask "fresh again"
"$adb" shell input tap 540 300; sleep 2; ask "after a tap"
"$adb" shell input keyevent KEYCODE_HOME; sleep 2; "$adb" shell am start -W -n "$activity"; sleep 3; ask "after home"
stop_reader
timeout 60 "$adb" shell uiautomator dump /sdcard/window.xml; "$adb" shell cat /sdcard/window.xml | head -c 3000; echo
start_reader; ask "after uiautomator"
echo picture $(convert <("$adb" exec-out screencap -p) -resize 400x png:- 2>/dev/null | base64 -w 0)
exit 0
