#!/bin/bash
# real.sh DEVICE SHOTS: clicks in the simulator's own window
device=$1 shots=$2
swiftc -o "$shots/hand" "$(dirname "$0")/hand.swift" || exit 1
ask() { osascript -e "$1" 2>&1 | head -c 3000; }
look() { xcrun simctl io "$device" screenshot "$shots/real-$1.png" >/dev/null 2>&1; }
open -a "$(xcode-select -p)/Applications/Simulator.app" --args -CurrentDeviceUDID "$device"
sleep 25
ask 'tell application "Simulator" to activate'
ask 'tell application "System Events" to tell process "Simulator" to get {role, subrole, position, size} of UI elements of window 1' | sed 's/^/real parts: /'
echo
place=$(ask 'tell application "System Events" to tell process "Simulator" to get {position, size} of (first UI element of window 1 whose subrole is "iOSContentGroup")')
echo "real screen $place"
read -r x y w h <<<"$(tr -d ',' <<<"$place")"
screencapture -x "$shots/mac-start.png"
if ! [[ $x =~ ^-?[0-9]+$ ]]; then
    ask 'tell application "System Events" to tell process "Simulator" to click menu item "Point Accurate" of menu "Window" of menu bar 1'
    sleep 3
    place=$(ask 'tell application "System Events" to tell process "Simulator" to get {position, size} of window 1')
    echo "real window $place"
    read -r x y w h <<<"$(tr -d ',' <<<"$place")"
    [[ $x =~ ^-?[0-9]+$ ]] || exit 0
    x=$((x + (w - 402) / 2)) y=$((y + 52 + (h - 874 - 52) / 2)) w=402 h=874
fi
look start
read -r wide high <<<"$(python3 -c 'import struct,sys; print(*[n // 3 for n in struct.unpack(">II", open(sys.argv[1],"rb").read(24)[16:])])' "$shots/real-start.png")"
echo "real points $wide $high"
click() {
    local to_x=$(python3 -c "print($x + $1 / $wide * $w)") to_y=$(python3 -c "print($y + $2 / $high * $h)")
    "$shots/hand" move "$to_x" "$to_y" >/dev/null
    "$shots/hand" click "$to_x" "$to_y"
}
xcrun simctl terminate "$device" tools.scramble.plain
xcrun simctl launch "$device" tools.scramble.plain now
sleep 8
look plain-before
click 71 243
sleep 5
look plain-after
screencapture -x "$shots/mac-plain.png"
xcrun simctl terminate "$device" tools.scramble.plain
xcrun simctl launch "$device" tools.scramble.sample
sleep 8
click 50 285
sleep 8
look sample-before
click 71 243
sleep 5
look sample-after
