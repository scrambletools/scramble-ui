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
"$adb" shell settings put global hidden_api_policy 1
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
    "$adb" logcat -d | grep -aE 'TouchExpl|Reader  : sample: (event|hov|foc|mark|now)|Sample  :' | tail -n 60 | cut -c1-260 | sed 's/^/## /' || true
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
    if [ "${ANDROID_API:-35}" -lt 29 ]; then
        "$adb" shell content update --uri content://media/external/file \
            --bind "_display_name:s:$1" --bind "mime_type:s:$2" --where "_id=$id"
    fi
    echo "content://media/external/file/$id"
}
note=$(listed notes.txt text/plain 10)
picture=$(listed two.heic image/heic 425)
[ "${note##*/}" ] && [ "${picture##*/}" ] || fail "the test files are not in the phone's library"


if [ "$TRY" -lt 6 ]; then
item="Keep a secret"
open() { "$adb" shell am start -W -n "$activity"; }
[ "$TRY" != 9 ] || { item="Apps & notifications"; open() { "$adb" shell am start -W -a android.settings.SETTINGS; }; }
open; sleep 6
case $TRY in
1) "$adb" shell uiautomator dump >/dev/null; sleep 2 ;;
2) for night in yes no; do "$adb" shell cmd uimode night $night; sleep 4; done ;;
3) "$adb" shell settings put system accelerometer_rotation 0; for way in 1 0; do "$adb" shell settings put system user_rotation $way; sleep 4; done ;;
esac
"$adb" shell settings put secure enabled_accessibility_services $app/$app.Reader
"$adb" shell settings put secure accessibility_enabled 1
sleep 4
if [ "$TRY" = 4 ]; then "$adb" shell am broadcast -a tools.scramble.sample.READ --es name "'$item'" --ez press true >/dev/null; sleep 2; fi
"$adb" shell am broadcast -a tools.scramble.sample.READ >/dev/null; sleep 4
for _ in 1 2; do "$adb" shell am broadcast -a tools.scramble.sample.READ --es name "'$item'" >/dev/null; sleep 5; done
spot=$("$adb" logcat -d | sed -n "s/.*found $item //p" | tr -d '\r' | tail -1)
echo "## spot $spot"
now() { "$adb" shell log -t Sample "'sample: ## $1'"; "$adb" shell am broadcast -a tools.scramble.sample.READ --ez focus true >/dev/null; sleep 1; }
down() { "$adb" emu event mouse $spot 0 1 >/dev/null; }
up() { "$adb" emu event mouse $spot 0 0 >/dev/null; }
now start
down; sleep 1; now held; up; now released; sleep 2; now later
for round in 1 2 3; do
"$adb" shell log -t Sample "'sample: ## double $round'"
down; up; sleep 0.06; down; up; sleep 3
now "after double $round"
down; sleep 1; up; sleep 1
done
"$adb" shell am broadcast -a tools.scramble.sample.READ --ez focus true --ez press true >/dev/null; sleep 2
"$adb" shell dumpsys accessibility | cut -c1-400 | head -80 || true
"$adb" logcat -d | grep -aE "sample: |TouchExpl|panicked|FATAL|Caused" | grep -av "reads\|Skipping inv\|drawing:\|WINDOW_CONTENT" | cut -c1-420 | tail -170 | sed 's/^/## /'
exit 0
fi
probe() {
    "$adb" shell settings put secure enabled_accessibility_services $app/$app.Reader
    "$adb" shell settings put secure accessibility_enabled 1
    sleep 4
    for _ in 1 2; do "$adb" shell am broadcast -a tools.scramble.sample.READ --es name "'Keep a secret'" >/dev/null; sleep 2; done
    local at
    at=$("$adb" logcat -d | sed -n "s/.*found Keep a secret //p" | tr -d '\r' | tail -1)
    "$adb" shell log -t Sample "'sample: ## probe $1 at $at'"
    "$adb" emu event mouse $at 0 1 >/dev/null; sleep 1; "$adb" emu event mouse $at 0 0 >/dev/null; sleep 2
    "$adb" shell am broadcast -a tools.scramble.sample.READ --ez focus true >/dev/null; sleep 1
    "$adb" emu event mouse $at 0 1 >/dev/null; "$adb" emu event mouse $at 0 0 >/dev/null; sleep 0.06; "$adb" emu event mouse $at 0 1 >/dev/null; "$adb" emu event mouse $at 0 0 >/dev/null; sleep 2
    "$adb" shell settings delete secure enabled_accessibility_services >/dev/null
    "$adb" shell settings put secure accessibility_enabled 0
    sleep 2
    echo "## probe $1: $("$adb" logcat -d | grep -aE "probe $1 at|VIEW_CLICKED|now active|FOCUS_CLEARED|ACTION_CLICK failed" | sed -n "/probe $1 at/,\$p" | sed 's/.*sample: //; s/.*TouchExplorer: //' | tr -d '\r' | cut -c1-330 | tr '\n' ';')"
}
echo "== a file starts the app"
listen
"$adb" shell am start -W -a android.intent.action.VIEW -t text/plain -d "$note" \
    --grant-read-uri-permission -n "$activity" >/dev/null
hears 'started, fonts [0-9]{2,}, certificates true, animations Some\(true\)'
hears 'java true'
hears 'drawing: Ready: '
hears 'insets top [1-9]'
hears 'dark false'
colored
hears 'opened Some\("notes.txt"\) of 10 bytes as "notes'
sleep 2
shot start

probe file
echo "== another app shares a file and a link"
listen
"$adb" shell am start -W -a android.intent.action.SEND -t text/plain \
    --eu android.intent.extra.STREAM "$note" --grant-read-uri-permission -n "$activity" >/dev/null
hears 'opened Some\("notes.txt"\) of 10 bytes as "notes 2.txt"'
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

probe share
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
hears 'insets top [0-9.]+ bottom [0-9]{1,2}(\.|$)'

probe keyboard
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
probe files
act either
sleep 2
shot either
tap_on 'Cancel'
hears 'picked 0'
probe dialog
act photo
sleep 4
shot photo
"$adb" shell input keyevent KEYCODE_BACK
hears 'picked 0'
probe photo
act save
sleep 3
shot save
tap_on 'SAVE'
hears 'saved Some\("sample.txt"\)'
[ "$("$adb" shell cat /sdcard/Download/sample.txt)" = "saved here" ] || fail "the saved file is not right"

probe pickers
"$adb" shell am kill-all; [ "$TRY" != 7 ] || exit 0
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

probe permissions
echo "== screen"
held() { "$adb" shell dumpsys window windows | grep -A 30 "Window{.*$activity" | grep -c KEEP_SCREEN_ON || true; }
act awake
sleep 2
[ "$(held)" -gt 0 ] || fail "the screen may go off"
act awake
sleep 2
[ "$(held)" = 0 ] || fail "the screen still stays on"
probe awake
act full
if [ "${ANDROID_API:-35}" -lt 31 ]; then
    hears 'insets top 0'
else
    sleep 3
    [ "$(clock_colors)" -le 2 ] || fail "the clock is still there"
fi
shot full
listen
"$adb" shell input keyevent KEYCODE_BACK
hears 'back to the whole'
hears 'insets top [1-9]'
probe full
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

probe sideways
echo "== the system's look"
if [ "${ANDROID_API:-35}" -ge 29 ]; then
    listen
    "$adb" shell cmd uimode night yes
    hears 'dark true'
    shot dark
    "$adb" shell cmd uimode night no
    hears 'dark false'
    probe night
    "$adb" shell settings put secure theme_customization_overlay_packages \
        "'{\"android.theme.customization.system_palette\":\"00B050\",\"android.theme.customization.accent_color\":\"00B050\",\"android.theme.customization.color_source\":\"preset\",\"android.theme.customization.theme_style\":\"VIBRANT\"}'"
    colored
fi

probe colors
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
"$adb" shell am broadcast -a tools.scramble.sample.READ --ez focus true >/dev/null; sleep 1
# Android 9 doesn't take two touches less than 40 ms apart for a double tap.
# shellcheck disable=SC2086
{ touches $spot 0; sleep 0.06; touches $spot 0; }
hears 'secrets good'
shot reader
stop_reader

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
