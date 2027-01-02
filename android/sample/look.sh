#!/bin/bash
set -euo pipefail
apk=$1 shots=$2
image="system-images;android-${ANDROID_API:-35};google_apis;x86_64"
device=pixel_7
settings=()
case "${ANDROID_API:-35}" in 28 | 35) settings=(hw.keyboard=yes) ;; esac
. "$(dirname "$0")/emulator.sh"
density=$("$adb" shell wm density | tr -d '\r' | sed 's/.*: //' | tail -1)
"$adb" shell am start -W -n "$activity"
hears 'insets top [1-9]'
top=$("$adb" shell dumpsys window | tr -d '\r' | sed -n 's/.*type=statusBars frame=\[0,0\]\[[0-9]*,\([0-9]*\)\].*/\1/p' | head -1)
down() { echo $((${top:-100} + $1 * density / 160)); }
. "$(dirname "$0")/hand.sh"
state() {
    "$adb" shell ps -A -o PID,STAT,NAME | grep -i inputmethod || true
    "$adb" shell dumpsys input_method | tr -d '\r' | grep -E 'mCur|mBound|mHave|mServed|mShow|mInputShown|mIsInput|mActive|inputStarted|InputView|mStart|mVisible|Connection|mInputBinding|session|Session' | cut -c1-200 | head -90 || true
}
"$adb" shell input tap 540 "$(down 150)"
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
chord 42 35
chord 23
hears 'typed ".*Hi"'
state
input=$("$adb" shell settings get secure default_input_method | tr -d '\r')
echo "the keyboard app is $input, $("$adb" shell pidof "${input%%/*}")"
# shellcheck disable=SC2046
"$adb" shell su 0 kill -9 $("$adb" shell pidof "${input%%/*}" | tr -d '\r')
for i in $(seq 45); do
    listen
    chord 30
    sleep 1.5
    echo "$i: $("$adb" shell pidof "${input%%/*}" | tr -d '\r') said $(said | tr '\n' '|' | cut -c1-600)"
    if [ "$i" = 20 ]; then state; shot twenty; fi
done
state
echo "== a tap on the field"
listen
"$adb" shell input tap 540 "$(down 60)"
sleep 2
"$adb" shell input tap 540 "$(down 150)"
sleep 2
for i in 1 2 3; do chord 30; sleep 1.5; done
"$adb" shell input text more
sleep 3
said
echo "== the keyboard app's log"
"$adb" logcat -d | tr -d '\r' | grep -iE 'inputmethod|latin|GoogleInput|InputBinding|IME|ActivityManager.*(crash|restart|died)|freez' | grep -v AiAi | cut -c1-240 | tail -n 260
