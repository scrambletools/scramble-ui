#!/bin/bash
# Tries the sample in an emulator: test.sh APK SHOTS
set -euo pipefail

apk=${1:?usage: test.sh APK SHOTS}
shots=${2:?usage: test.sh APK SHOTS}
image="system-images;android-${ANDROID_API:-35};google_apis;x86_64"
device=pixel_7
# Android 9's emulator can't be given a keyboard later. Android 15's has one built in too, as many people's do.
settings=()
case "${ANDROID_API:-35}" in 28 | 35) settings=(hw.keyboard=yes) ;; esac
. "$(dirname "$0")/emulator.sh"
# Android has an accent color from version 12.
colored() { [ "${ANDROID_API:-35}" -lt 31 ] || hears 'look .*accent: Some'; }
# How many colors there are where the clock is, and the darkest one. The insets don't tell of bars that are
# away, as they keep clear of a camera.
clock() {
    pixels | python3 -c '
import struct, sys
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
places = (start + 4 * (y * width + x) for y in range(10, 100) for x in range(40, 300))
colors = {data[at:at + 3] for at in places}
print(len(colors), min(map(sum, colors)))'
}
dark_clock() {
    local colors darkest
    read -r colors darkest <<<"$(clock)"
    if [ "$darkest" -lt 380 ]; then echo "ok: a dark clock $1"; else fail "the clock is white on the light page $1: $colors $darkest"; fi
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
    local spot before=""
    for _ in $(seq 15); do
        spot=$(spot_of "$1") || true
        # Android drops a tap while its window still moves in.
        if [ -n "$spot" ] && [ "$spot" = "$before" ]; then
            # shellcheck disable=SC2086
            "$adb" shell input swipe $spot $spot 60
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
    local id where="_display_name=\\'$1\\'"
    if [ "${ANDROID_API:-35}" -lt 29 ]; then
        # The scanner may know the file already, by another name.
        where="_data=\\'/storage/emulated/0/Download/$1\\'"
        "$adb" shell content insert --uri content://media/external/file \
            --bind "_data:s:/storage/emulated/0/Download/$1" --bind "_display_name:s:$1" \
            --bind "title:s:${1%.*}" --bind "mime_type:s:$2" --bind "_size:i:$3"
    fi
    for _ in 1 2 3 4 5; do
        id=$("$adb" shell content query --uri content://media/external/file --projection _id \
            --where "$where" | sed -n 's/.*_id=\([0-9]*\).*/\1/p' | head -1)
        [ "$id" ] && break
        sleep 2
    done
    # The scanner leaves out the name and type of a file that is no picture or sound.
    if [ "$id" ] && [ "${ANDROID_API:-35}" -lt 29 ]; then
        "$adb" shell content update --uri content://media/external/file \
            --bind "_display_name:s:$1" --bind "mime_type:s:$2" --where "_id=$id"
    fi
    echo "content://media/external/file/$id"
}
note=$(listed notes.txt text/plain 10)
picture=$(listed two.heic image/heic 425)
[ "${note##*/}" ] && [ "${picture##*/}" ] || fail "the test files are not in the phone's library"

echo "== a file starts the app"
listen
"$adb" shell am start -W -a android.intent.action.VIEW -t text/plain -d "$note" \
    --grant-read-uri-permission -n "$activity" >/dev/null
hears 'started, fonts [0-9]{2,}, certificates true'
hears 'look .*text_scale: 1.0, animations: Some\(true\)'
hears 'java true'
hears 'drawing: Ready: '
hears 'insets top [1-9]'
hears 'dark false'
colored
if [ "${ANDROID_API:-35}" -lt 31 ]; then hears 'accent at the start None'; else hears 'accent at the start Some'; fi
hears 'opened Some\("notes.txt"\) of 10 bytes as "notes'
sleep 2
shot start

echo "== touch, keyboard"
density=$("$adb" shell wm density | tr -d '\r' | sed 's/.*: //' | tail -1)
status_bar() {
    "$adb" shell dumpsys window | tr -d '\r' |
        sed -n 's/.*type=statusBars frame=\[0,0\]\[[0-9]*,\([0-9]*\)\].*/\1/p' | head -1
}
top=$(status_bar)
down() { echo $((${top:-100} + $1 * density / 160)); }
listen
"$adb" shell input tap 540 "$(down 60)"
hears 'gesture Tap'
"$adb" shell input swipe 540 "$(down 100)" 540 "$(down 30)" 200
hears 'gesture Scroll'
for _ in 1 2 3; do
    "$adb" shell input swipe 540 "$(down 60)" 540 "$(down 60)" 1000
    sleep 1
    if said | grep -q 'gesture HoldStart'; then break; fi
done
hears 'gesture HoldStart'
two_fingers "$(down 60)"
hears 'gesture Pinch . factor: 1.*turned: Radians\(0\.[0-9]*[1-9]'
hears 'gesture Pinched'
"$adb" shell input tap 540 "$(down 150)"
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
"$adb" shell input text hello
hears 'typed "hello"'
"$adb" shell dumpsys input_method | grep -m1 'imeOptions=0x[0-9a-f]*3 ' || fail "the keyboard has no Search key"
shot keyboard
height=$("$adb" shell wm size | tr -d '\r' | sed -n 's/^Physical size: [0-9]*x//p')
closes_keyboard() {
    listen
    "$adb" shell input tap 540 "$(down 60)"
    hears 'insets top [0-9.]+ bottom [0-9]{1,2}(\.| |$)'
}
closes_keyboard
listen
end_keyboard
"$adb" shell input tap 540 "$(down 150)"
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
sleep 2
shot keyboard-again
# A letter in the middle of the keyboard.
"$adb" shell input tap 540 $((height - 170 * density / 160))
hears 'typed "hello.+"'
closes_keyboard

echo "== another display size"
usual=$density
scaled() {
    density=$1
    listen
    "$adb" shell wm density "$density"
    hears "window $((1080 * 160 / density)) by $((2400 * 160 / density))"
    sleep 4
    top=$(status_bar)
    if [ "$top" ]; then hears "insets top $((top * 160 / density))[. ]"; fi
    shot "scaled-$density"
    picture "scaled-$density"
}
types() {
    "$adb" shell input tap 540 "$(down 150)"
    hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
    "$adb" shell input text "$1"
    hears "typed \".*$1\""
}
scaled 320
tap_on 'Keep a secret'
hears 'secrets good'
types smaller
scaled 480
types larger
closes_keyboard
tap_on 'Keep a secret'
hears 'secrets good'
scaled "$usual"
"$adb" shell wm density reset
tap_on 'Keep a secret'
hears 'secrets good'

echo "== a screen reader"
ask_reader() { "$adb" shell "am broadcast -a tools.scramble.sample.READ $1" >/dev/null; }
touches() { [ "$#" = 3 ] || { fail "there is no spot to touch"; return; }; "$adb" emu event mouse "$1" "$2" 0 1 >/dev/null; sleep "$3"; "$adb" emu event mouse "$1" "$2" 0 0 >/dev/null; }
start_reader() {
    listen
    "$adb" shell settings put secure enabled_accessibility_services $app/$app.Reader
    "$adb" shell settings put secure accessibility_enabled 1
    hears 'reader ready'
    ask_reader ""
    sleep 2
    listen
    ask_reader ""
}
stop_reader() {
    "$adb" shell settings delete secure enabled_accessibility_services
    "$adb" shell settings put secure accessibility_enabled 0
}
start_reader
hears 'reads Type here, android.widget.EditText.* editable'
hears 'reads Keep a secret, android.widget.Button clickable'
listen
ask_reader "--es name 'Keep a secret' --ez press true"
hears 'pressed Keep a secret true'
hears 'secrets good'
spot=$(said | sed -n 's/^found Keep a secret //p' | head -1)
listen
# shellcheck disable=SC2086
touches $spot 1
hears 'hovers Keep a secret'
sleep 1
# Android 9 doesn't take two touches less than 40 ms apart for a double tap.
# shellcheck disable=SC2086
{ touches $spot 0; sleep 0.06; touches $spot 0; }
hears 'secrets good'
shot reader

echo "== a text field of an app's own"
# What the keyboard was told of the text, from its start to its caret or selection.
knows() {
    for _ in $(seq 10); do
        if "$adb" shell dumpsys input_method | grep -q "initialSelStart=$1 initialSelEnd=$2 "; then
            echo "ok: the keyboard knows $1 to $2"
            return
        fi
        sleep 1
    done
    "$adb" shell dumpsys input_method | grep initialSel >&2 || true
    fail "the keyboard does not know $1 to $2"
}
scaled 320
act own
hears 'own true'
"$adb" shell input tap 540 "$(down 150)"
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
"$adb" shell input text hello
hears 'edited "hello"'
"$adb" shell input tap 540 "$(down 150)"
knows 5 5
"$adb" shell dumpsys input_method | grep -m1 'imeOptions=0x[0-9a-f]*3 ' || fail "the keyboard has no Search key"
listen
"$adb" shell input keyevent KEYCODE_DEL
hears 'edited "hell"'
menu() {
    local try
    listen
    # A slow emulator can make a tap of a long press.
    for try in $(seq 9); do
        if [ $((try % 3)) = 1 ]; then
            "$adb" shell input swipe 540 "$(down 150)" 540 "$(down 150)" 1000
            sleep 2
            shot "menu-$1"
        fi
        ask_reader "--es name '$1' --ez press true"
        sleep 1
        if said | grep -q "pressed $1 true"; then break; fi
    done
    hears "pressed $1 true"
}
"$adb" shell input swipe 540 "$(down 150)" 540 "$(down 150)" 1000
sleep 3
picture menu
"$adb" shell dumpsys window windows | tr -d '\r' | grep -A 40 'PopupWindow\|Floating' | grep -E 'Window #|frame=' | head || true
menu Cut
hears 'edited ""'
knows 0 0
menu Paste
hears 'edited "hell"'
menu 'Select all'
knows 0 4
menu Copy
"$adb" shell input keyevent KEYCODE_A
hears 'edited "a"'
stop_reader
act own
hears 'own false'

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
