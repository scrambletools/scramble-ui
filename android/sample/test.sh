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
# The middle of what has such a name.
spot_of() {
    "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null 2>&1 || true
    "$adb" shell cat /sdcard/window.xml | tr '>' '\n' | grep -iE "(text|content-desc)=\"$1" | head -1 |
        sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p' |
        awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2) }'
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
hears 'opened Some\("notes.txt"\) of 10 bytes as "notes'
sleep 2
shot start

echo "== another app shares a file and a link"
listen
"$adb" shell am start -W -a android.intent.action.SEND -t text/plain \
    --eu android.intent.extra.STREAM "$note" --grant-read-uri-permission -n "$activity" >/dev/null
hears 'opened Some\("notes.txt"\) of 10 bytes as "notes 2.txt"'
hears 'kept false'
"$adb" shell am start -W -a android.intent.action.VIEW -d https://example.com/a -n "$activity" >/dev/null
hears 'opened link https://example.com/a'
sleep 2
listen
"$adb" shell am start -W -a android.intent.action.VIEW \
    -d "file:///data/data/$app/shared_prefs/secrets.xml" -n "$activity" >/dev/null || true
sleep 3
if said | grep 'secrets.xml'; then fail "a file's own path was opened"; fi

"$adb" shell am start -W -a android.intent.action.VIEW -t image/heic -d "$picture" \
    --grant-read-uri-permission -n "$activity" >/dev/null
hears 'opened Some\("two.heic"\) of 425 bytes as "two.heic"'
hears 'picture 128 by 64 as "two.png"'

# Newer Androids name every file in the library with an extension.
if [ "${ANDROID_API:-35}" -lt 29 ]; then
    "$adb" shell am start -W -a android.intent.action.VIEW -t text/plain -d "$(listed plain text/plain 10)" \
        --grant-read-uri-permission -n "$activity" >/dev/null
    hears 'opened Some\("plain"\) of 10 bytes as "plain.txt"'
fi

echo "== touch, keyboard"
density=$("$adb" shell wm density | tr -d '\r' | sed 's/.*: //' | tail -1)
top=$("$adb" shell dumpsys window | tr -d '\r' |
    sed -n 's/.*type=statusBars frame=\[0,0\]\[[0-9]*,\([0-9]*\)\].*/\1/p' | head -1)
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
listen
"$adb" shell input tap 540 "$(down 60)"
hears 'insets top [0-9.]+ bottom [0-9]{1,2}(\.| |$)'

echo "== pickers"
act either
tap_on 'Files'
# The recent files these show first ignore a tap at times.
if [ "${ANDROID_API:-35}" -lt 31 ]; then
    tap_on 'Show roots'
    tap_on 'Downloads'
fi
for try in 1 2 3; do
    tap_on 'notes.txt'
    sleep 3
    if said | grep -q 'picked 1'; then break; fi
    echo "tap $try on the file did nothing"
    "$adb" logcat -d -t 400 | grep -iE 'documentsui|InputDispatcher|InputReader|InputManager' | tail -n 12 || true
    if [ "$try" = 1 ]; then tap_on 'List view'; fi
    if [ "$try" = 2 ]; then
        "$adb" shell input keyevent KEYCODE_DPAD_DOWN KEYCODE_DPAD_DOWN KEYCODE_ENTER
        sleep 3
        if said | grep -q 'picked 1'; then echo "the keys did it"; break; fi
    fi
done
hears 'picked 1'
hears 'opened Some\("notes.txt"\) of 10 bytes'
hears 'kept true'
act either
sleep 2
shot either
tap_on 'Cancel'
hears 'picked 0'
act photo
sleep 4
shot photo
"$adb" shell input keyevent KEYCODE_BACK
hears 'picked 0'
act save
sleep 3
shot save
tap_on 'SAVE'
hears 'saved Some\("sample.txt"\)'
[ "$("$adb" shell cat /sdcard/Download/sample.txt)" = "saved here" ] || fail "the saved file is not right"

echo "== permissions, secrets, links"
no='Don.t allow'
yes='While using the app'
if [ "${ANDROID_API:-35}" -lt 31 ]; then no='Deny"'; fi
if [ "${ANDROID_API:-35}" -lt 30 ]; then yes='Allow"'; fi
act ask
hears 'had camera NotAsked'
tap_on "$no"
hears 'camera false Refused'
act ask
hears 'had camera Refused'
tap_on "$yes"
hears 'camera true Allowed'
act secret
hears 'secrets good'

echo "== screen"
held() { "$adb" shell dumpsys window windows | grep -A 30 "Window{.*$activity" | grep -c KEEP_SCREEN_ON || true; }
dark_clock 'at first'
act awake
sleep 2
[ "$(held)" -gt 0 ] || fail "the screen may go off"
dark_clock 'while the screen stays on'
act awake
sleep 2
[ "$(held)" = 0 ] || fail "the screen still stays on"
dark_clock 'after it did'
act full
if [ "${ANDROID_API:-35}" -lt 31 ]; then
    hears 'insets top 0'
else
    sleep 3
    read -r colors _ <<<"$(clock)"
    [ "$colors" -le 2 ] || fail "the clock is still there"
fi
shot full
listen
"$adb" shell input keyevent KEYCODE_BACK
hears 'back to the whole'
hears 'insets top [1-9]'
sleep 2
front=$("$adb" shell dumpsys activity activities | grep ResumedActivity || true)
grep -q "$app" <<<"$front" || fail "one press of Back counts twice"
act sideways
hears 'event Turned\([13]\)'
hears 'window [6-9][0-9]{2} by [34][0-9]{2}'
sleep 1
draws sideways 2400
shot sideways
"$adb" shell input keyevent KEYCODE_BACK
hears 'event Turned\(0\)'
hears 'window [34][0-9]{2} by [6-9][0-9]{2}'
sleep 1
draws upright

echo "== the system's look"
if [ "${ANDROID_API:-35}" -ge 29 ]; then
    listen
    "$adb" shell cmd uimode night yes
    hears 'dark true'
    hears 'look .*dark: Some\(true\)'
    shot dark
    "$adb" shell cmd uimode night no
    hears 'dark false'
    hears 'look .*dark: Some\(false\)'
    "$adb" shell settings put secure theme_customization_overlay_packages \
        "'{\"android.theme.customization.system_palette\":\"00B050\",\"android.theme.customization.accent_color\":\"00B050\",\"android.theme.customization.color_source\":\"preset\",\"android.theme.customization.theme_style\":\"VIBRANT\"}'"
    colored
fi

listen
"$adb" shell settings put system font_scale 1.3
hears 'look .*text_scale: 1.3'
listen
"$adb" shell settings put system font_scale 1.0
hears 'look .*text_scale: 1.0'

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

echo "== a keyboard, a mouse and a touchpad"
unzip -p "$apk" lib/x86_64/libhand.so >"$shots/hand"
"$adb" push "$shots/hand" /data/local/tmp/hand >/dev/null
rm "$shots/hand"
# Android 9's emulator can't be given a mouse, but it has a keyboard.
keys=
if ! "$adb" shell su 0 ls /dev/uinput | grep -q '^/dev/uinput'; then
    keys=$("$adb" shell su 0 getevent -p | tr -d '\r' | grep -B1 'name: *"qwerty2"' | sed -n 's/^add device.*: //p')
    echo "the keyboard is ${keys:?not there}"
fi
"$adb" shell "su 0 sh -c 'cd /data/local/tmp && chmod 755 hand && rm -f lines && mkfifo lines && (./hand lines $keys >hand.txt 2>&1 &)'"
# What hand.rs does, a line for each step.
hand() { printf '%s\n' "$@" | "$adb" shell "su 0 sh -c 'cat >/data/local/tmp/lines'"; }
chord() {
    local code lines=()
    for code in "$@"; do lines+=("keys 1 $code 1" "wait 30"); done
    for code in "$@"; do lines+=("keys 1 $code 0"); done
    hand "${lines[@]}" "wait 60"
}
click() { hand "mouse 1 $1 1" "wait 60" "mouse 1 $1 0" "wait 60"; }
# The mouse to a place on the screen. After a rest Android moves it a fixed percentage of what it is asked.
percent=100
point() {
    local x=0 y=0 from
    hand "mouse 2 0 -9000 2 1 -9000"
    for _ in 1 2 3 4 5 6 7 8; do
        from=$y
        hand "wait 700" "mouse 2 0 $((($1 - x) * 100 / percent)) 2 1 $((($2 - y) * 100 / percent))" "wait 100"
        sleep 1
        read -r x y <<<"$(said | sed -n 's/^pointer //p' | tail -1)"
        x=$((${x:-0} * density / 160)) y=$((${y:-0} * density / 160))
        if [ $((($1 - x) ** 2 + ($2 - y) ** 2)) -lt 200 ]; then echo "ok: the pointer is there"; return; fi
        if [ $((($2 - from) ** 2)) -gt 10000 ] && [ "$y" -gt "$from" ]; then percent=$(((y - from) * percent / ($2 - from))); fi
        echo "the pointer is at $x $y and goes $percent percent"
    done
    fail "the pointer is $(($1 - x)) and $(($2 - y)) away"
}
no_finger() { if said | grep -qx finger; then fail "$1 counts as a finger"; fi; }
sleep 4
"$adb" shell "su 0 cat /data/local/tmp/hand.txt"
listen
if [ -n "$keys" ]; then
    "$adb" shell input tap 540 "$(down 150)"
else
    point 540 "$(down 150)"
    hears 'mouse CursorEntered'
    shot pointer-text
    click 272
    hears 'mouse ButtonPressed\(Left\)'
    hears 'mouse ButtonReleased\(Left\)'
    no_finger "a mouse"
fi
# From 16 on the keyboard on the screen stays small beside a real one.
if [ "${ANDROID_API:-35}" -lt 36 ]; then hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'; fi
chord 42 35
chord 23
hears 'typed ".*Hi"'
chord 29 30
hears 'key Character\("a"\) Character\("a"\) None Modifiers\(CTRL\)'
chord 29 45
hears 'typed ""'
chord 29 44
hears 'key Character\("z"\) .* None Modifiers\(CTRL\)'
chord 42 29 44
hears 'key Character\("z"\) .* None Modifiers\(SHIFT . CTRL\)'
chord 56 105
hears 'key Named\(ArrowLeft\) .* Modifiers\(ALT\)'
chord 28
hears 'key Named\(Enter\) .* Modifiers\(0x0\)'
for code in 35 18 38 38 24; do chord $code; done
hears 'typed "hello"'
chord 15
hears 'key Named\(Tab\)'
# The keyboard on the screen takes the first one to close itself.
chord 1
sleep 1
chord 1
hears 'key Named\(Escape\)'
# One or two fingers on the touchpad, each as where it starts and how far it goes at each step.
pad() {
    local i line fingers=1 lines=() id=$RANDOM
    if [ $# -gt 4 ]; then fingers=2; fi
    for i in $(seq 0 40); do
        line="pad 3 47 0 3 53 $(($1 + i * $3)) 3 54 $(($2 + i * $4))"
        if [ $i = 0 ]; then line+=" 3 57 $id 3 58 60 3 48 12"; fi
        if [ $fingers = 2 ]; then line+=" 3 47 1 3 53 $(($5 + i * $7)) 3 54 $(($6 + i * $8))"; fi
        if [ $i = 0 ]; then
            if [ $fingers = 2 ]; then line+=" 3 57 $((id + 1)) 3 58 60 3 48 12"; fi
            line+=" 1 330 1 1 $((fingers == 2 ? 333 : 325)) 1"
        fi
        lines+=("$line 3 0 $(($1 + i * $3)) 3 1 $(($2 + i * $4))" "wait 10")
    done
    line="pad 3 47 0 3 57 -1"
    if [ $fingers = 2 ]; then line+=" 3 47 1 3 57 -1"; fi
    hand "${lines[@]}" "$line 1 330 0 1 325 0 1 333 0" "wait 300"
}
if [ -z "$keys" ]; then
    listen
    click 273
    hears 'mouse ButtonPressed\(Right\)'
    hand "mouse 2 8 -1" "wait 50" "mouse 2 6 1"
    hears 'mouse WheelScrolled . delta: Lines . x: -?0.0, y: -1.0'
    hears 'mouse WheelScrolled . delta: Lines . x: -1.0, y: -?0.0'
    "$adb" shell input tap 540 "$(down 60)"
    hears 'finger'
    sleep 2
    spot=$(spot_of 'Keep a secret')
    listen
    # shellcheck disable=SC2086
    point $spot
    shot pointer-button
    click 272
    hears 'secrets good'
    no_finger "a mouse on a button"
    hand "mouse 2 1 -9000"
    hears 'mouse CursorLeft'
    # shellcheck disable=SC2086
    point $spot
    listen
    pad 900 500 2 2
    hears 'pointer '
    pad 800 800 0 -8 1100 800 0 -8
    hears 'mouse WheelScrolled . delta: Pixels . x: -?[0-9.]+, y: -[1-9]'
    pad 900 600 -8 0 1100 600 8 0
    hears 'pinched 1\.[0-9]*[1-9]'
    no_finger "a touchpad"
    shot pad
fi
"$adb" shell su 0 pkill -f ./hand
sleep 2

echo "== leaving"
act link
hears 'link Ok'
hears 'event Leaving'
sleep 2
front=$("$adb" shell dumpsys activity activities | grep -m1 ResumedActivity || true)
echo "$front"
if grep -q "$app" <<<"$front"; then fail "the link opened nothing"; fi
"$adb" shell am start -W -n "$activity" >/dev/null
sleep 2
draws 'after another app'
shot again
process=$("$adb" shell pidof "$app")
"$adb" shell input keyevent KEYCODE_BACK
sleep 2
[ "$("$adb" shell pidof "$app")" = "$process" ] || fail "Back ended the app"

echo "== a new activity in the same process"
listen
"$adb" shell am start -W --activity-clear-task -a android.intent.action.VIEW -d sample:secret \
    -n "$activity" >/dev/null
hears 'secrets good'
hears 'insets top [1-9]'
sleep 2
[ "$("$adb" shell pidof "$app")" = "$process" ] || fail "the process is another"
listen
"$adb" shell input tap 540 "$(down 150)"
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
"$adb" shell input text more
hears 'typed "hello.*more"'
shot anew
start_reader
hears 'reads Keep a secret, android.widget.Button clickable'
stop_reader

echo "== the file picked, after the app ended"
"$adb" shell am force-stop "$app"
act reopen
hears 'reopened .* of 10 bytes'
act forget
hears 'forgot the file'
"$adb" shell am force-stop "$app"
act reopen
hears 'reopened nothing'

echo "== a phone turned by hand"
"$adb" shell settings put system accelerometer_rotation 0
darkness=()
for graphics in vulkan gl; do
    "$adb" shell am force-stop "$app"
    # The link opened it, and its welcome can come late, over the sample.
    "$adb" shell am force-stop com.android.chrome
    "$adb" shell setprop debug.sample.graphics $graphics
    listen
    "$adb" shell am start -W -n "$activity" >/dev/null
    hears "graphics $graphics"
    # Before Android 12 the emulator's Vulkan is one that wgpu refuses.
    if [ $graphics = gl ] || [ "${ANDROID_API:-35}" -gt 31 ]; then
        hears 'drawing: Ready: '
    fi
    hears 'insets top [1-9]'
    sleep 2
    for way in 1 0; do
        listen
        "$adb" shell settings put system user_rotation $way
        if [ $way = 1 ]; then
            hears 'window [6-9][0-9]{2} by [34][0-9]{2}'
        else
            hears 'window [34][0-9]{2} by [6-9][0-9]{2}'
        fi
        sleep 3
        shot "turned-$graphics-$way"
        turned=$(middle)
        act again
        sleep 2
        if [ "$turned" = "$(middle)" ]; then
            echo "ok: whole after a turn with $graphics"
        else
            fail "the picture after a turn with $graphics is not the last one"
        fi
    done
    darkness+=("$(darkest)")
done
if [ "${darkness[1]}" -le $((darkness[0] + 60)) ]; then
    echo "ok: text as dark with both"
else
    fail "text is not as dark with gl: ${darkness[*]}"
fi
"$adb" shell setprop debug.sample.graphics '""'

echo "== the name a version before used"
"$adb" shell am force-stop "$app"
listen
"$adb" shell am start -W -a android.intent.action.VIEW -t text/plain -d "$note" \
    --grant-read-uri-permission -n "$app/$app.OldActivity" >/dev/null
hears 'started'
hears 'opened Some\("notes.txt"\) of 10 bytes'
hears 'insets top [1-9]'

if "$adb" logcat -d | grep -E 'a call to Java|sample: failed|panicked'; then failed=1; fi
if [ "$failed" = 0 ]; then echo "everything works"; fi
exit "$failed"
