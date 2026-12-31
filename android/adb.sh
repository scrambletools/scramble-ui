#!/bin/bash
# adb that gives up and asks again: Android 9's emulator at times never answers.
real="$ANDROID_HOME/platform-tools/adb"
timeout "${ADB_WAIT:-60}" "$real" "$@"
code=$?
[ $code = 124 ] || exit $code
echo "adb gave no answer: $*" | cut -c1-120 >&2
timeout 20 "$real" reconnect >&2
timeout 60 "$real" wait-for-device
timeout "${ADB_WAIT:-60}" "$real" "$@"
