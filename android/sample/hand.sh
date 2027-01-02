# A mouse, a touchpad and a keyboard for the emulator, after emulator.sh.
# shellcheck shell=bash disable=SC2154

density=$("$adb" shell wm density | tr -d '\r' | sed 's/.*: //' | tail -1)
unzip -p "$apk" lib/x86_64/libhand.so >"$shots/hand"
"$adb" push "$shots/hand" /data/local/tmp/hand >/dev/null
rm "$shots/hand"
# Android 9's emulator has only its own keyboard.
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
# The keyboard app ends under a field, as when Android needs its memory, and starts again.
restarts_keyboard() {
    local input silent=0
    input=$("$adb" shell settings get secure default_input_method | tr -d '\r')
    # shellcheck disable=SC2046
    "$adb" shell su 0 kill -9 $("$adb" shell pidof "${input%%/*}" | tr -d '\r')
    for _ in $(seq 60); do
        listen
        chord 30
        for _ in 1 2 3 4 5; do
            sleep 1
            if said | grep -q '^typed '; then break; fi
        done
        sleep 1
        # Without a keyboard app each key is the app's own.
        if ! said | grep -q '^typed '; then
            silent=$((silent + 1))
            if [ $silent = 4 ]; then break; fi
        elif ! said | grep -q '^key '; then
            echo "ok: the keyboard app types again"
            return
        fi
    done
    fail "the keyboard app types nothing after it started again"
}
click() { hand "mouse 1 $1 1" "wait 60" "mouse 1 $1 0" "wait 60"; }
# The mouse to a place on the screen. After a rest Android moves it a fixed percentage of what it is asked.
percent=100
point() {
    local x y from way heard last before second
    for way in "$percent" 100 200; do
        percent=$way x=0 y=0 heard=
        listen
        hand "mouse 2 0 -9000 2 1 -9000"
        for _ in 1 2 3 4 5 6 7 8; do
            from=$y
            hand "wait 700" "mouse 2 0 $((($1 - x) * 100 / percent)) 2 1 $((($2 - y) * 100 / percent))" "wait 100"
            before=$heard last=
            for second in 1 2 3 4 5 6 7 8; do
                sleep 1
                heard=$(said | sed -n 's/^pointer //p' | tail -1)
                if [ -n "$heard" ] && [ "$heard" = "$last" ] && { [ "$heard" != "$before" ] || [ "$second" -gt 4 ]; }; then break; fi
                last=$heard
            done
            read -r x y <<<"$heard"
            if [ -z "$y" ]; then break; fi
            x=$((x * density / 160 + ${left:-0})) y=$((y * density / 160 + ${up:-0}))
            if [ $((($1 - x) ** 2 + ($2 - y) ** 2)) -lt 200 ]; then echo "ok: the pointer is there"; return; fi
            if [ $((($2 - from) ** 2)) -gt 10000 ] && [ "$y" -gt "$from" ]; then percent=$(((y - from) * percent / ($2 - from))); fi
            echo "the pointer is at $x $y and goes $percent percent"
        done
    done
    fail "the pointer is at $x $y, not at $1 $2"
}
no_finger() { if said | grep -qx finger; then fail "$1 counts as a finger"; fi; }
sleep 4
"$adb" shell "su 0 cat /data/local/tmp/hand.txt"
