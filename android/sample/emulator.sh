# Starts an emulator of `$image` and `$device` with `$apk` in it, for test.sh and desktop.sh, and has what both need.
# shellcheck shell=bash disable=SC2154

mkdir -p "$shots"
bin="$ANDROID_HOME/cmdline-tools/latest/bin"
adb="$(cd "$(dirname "$0")/.." && pwd)/adb.sh"
app=tools.scramble.sample
activity=$app/tools.scramble.ui.ScrambleActivity
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"
failed=0

printf 'y\n%.0s' {1..50} | "$bin/sdkmanager" --install emulator platform-tools >/dev/null
printf 'y\n%.0s' {1..50} | "$bin/sdkmanager" --channel="${channel:-0}" --install "$image" >/dev/null
echo no | "$bin/avdmanager" create avd --force --name sample --package "$image" --device "$device"
for setting in "${settings[@]}"; do
    sed -i "/^${setting%%=*}=/d" "$ANDROID_AVD_HOME/sample.avd/config.ini"
    echo "$setting" >>"$ANDROID_AVD_HOME/sample.avd/config.ini"
done
"$ANDROID_HOME/emulator/emulator" -avd sample -no-window -no-audio -no-snapshot \
    -no-boot-anim -gpu "${gpu:-swiftshader_indirect}" ${features:+-feature "$features"} >"$shots/emulator.txt" 2>&1 &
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
picture() {
    echo "picture of $1"
    pixels | python3 -c '
import base64, struct, sys, zlib
data = sys.stdin.buffer.read()
width, height = struct.unpack("<II", data[:8])
start = len(data) - width * height * 4
rows = b"".join(b"\0" + b"".join(data[start + 4 * (y * width + x):start + 4 * (y * width + x) + 3] for x in range(0, width, 4)) for y in range(0, height, 4))
part = lambda name, body: struct.pack(">I", len(body)) + name + body + struct.pack(">I", zlib.crc32(name + body))
size = struct.pack(">IIBBBBB", len(range(0, width, 4)), len(range(0, height, 4)), 8, 2, 0, 0, 0)
print("picture", base64.b64encode(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", size) + part(b"IDAT", zlib.compress(rows, 9)) + part(b"IEND", b"")).decode())' || true
}
fail() {
    echo "FAILED: $1" >&2
    failed=1
    timeout 60 "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null 2>&1 || true
    "$adb" shell cat /sdcard/window.xml 2>/dev/null | tr '>' '\n' |
        grep -oE ' (text|content-desc)="[^"]+"|enabled="false"|selected="true"|bounds="[^"]*"' | grep -B1 -A3 -E '^ (text|content)' |
        grep -v '^--' | head -90 | tr '\n' ' ' >&2 || true
    echo >&2
    picture failed
    "$adb" shell dumpsys input | grep -A 25 -E 'TouchStates|FocusedWindows|FocusRequests' | cut -c1-200 | head -60 || true
    "$adb" logcat -d | grep -aA 6 -E 'panicked at|FATAL EXCEPTION' | tail -n 30 | cut -c1-500 || true
    "$adb" logcat -d | grep -avE 'AndroidRuntime|chatty|Finsky|GoogleApi|Gms' | tail -n 70 | cut -c1-220 || true
}
shot() { "$adb" exec-out screencap -p >"$shots/$1.png"; }
# The keyboard app ends, as when Android needs its memory, and starts again.
end_keyboard() {
    local input
    input=$("$adb" shell settings get secure default_input_method | tr -d '\r')
    # shellcheck disable=SC2046
    "$adb" shell su 0 kill -9 $("$adb" shell pidof "${input%%/*}" | tr -d '\r')
}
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
# The middle of what has such a name.
spot_of() {
    "$adb" shell uiautomator dump /sdcard/window.xml >/dev/null 2>&1 || true
    "$adb" shell cat /sdcard/window.xml | tr '>' '\n' | grep -iE "(text|content-desc)=\"$1" | head -1 |
        sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p' |
        awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2) }'
}
