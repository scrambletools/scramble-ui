#!/bin/bash
# real.sh DEVICE SAID SHOTS: the simulator's own window with a Mac's mouse and keyboard
device=$1 said=$2 shots=$3
swiftc -o "$shots/hand" "$(dirname "$0")/hand.swift" || exit 1
ask() { osascript -e "$1" 2>&1 | head -c 3000; }
count() { wc -l <"$said" 2>/dev/null || echo 0; }
# what it says since $1, short
since() { tail -n "+$(($1 + 1))" "$said" | sort | uniq -c | sort -rn | head -14 | cut -c1-160 | sed "s/^/real   /"; }
look() { screencapture -x "$shots/mac-$1.png" || echo "real no picture"; }
xcrun simctl terminate "$device" tools.scramble.sample 2>/dev/null
open -a "$(xcode-select -p)/Applications/Simulator.app" --args -CurrentDeviceUDID "$device"
sleep 20
xcrun simctl launch "$device" tools.scramble.sample
sleep 8
ask 'tell application "Simulator" to activate'
ask 'tell application "System Events" to tell process "Simulator" to get name of menu items of menu 1 of menu bar item "I/O" of menu bar 1' | sed 's/^/real io: /'
ask 'tell application "System Events" to tell process "Simulator" to get name of menu items of menu 1 of menu item "Input" of menu 1 of menu bar item "I/O" of menu bar 1' | sed 's/^/real input: /'
ask 'tell application "System Events" to tell process "Simulator" to get name of menu items of menu 1 of menu item "Keyboard" of menu 1 of menu bar item "I/O" of menu bar 1' | sed 's/^/real keyboard: /'
place=$(ask 'tell application "System Events" to tell process "Simulator" to get {position, size} of window 1')
echo "real window $place"
look start
read -r x y w h <<<"$(tr -d ',' <<<"$place")"
[[ $x =~ ^-?[0-9]+$ ]] || { x=0 y=0 w=800 h=700; }
middle_x=$((x + w / 2)) middle_y=$((y + h / 2))
tried() {
    local before=$(count) name=$1
    shift
    "$@" >/dev/null 2>&1
    sleep 2
    echo "real $name:"
    since "$before"
}
hands() {
    tried "$1 move in" "$shots/hand" move $middle_x $((middle_y + 60))
    tried "$1 move on" "$shots/hand" move $((middle_x + 40)) $((middle_y - 40))
    tried "$1 click" "$shots/hand" click $((middle_x + 40)) $((middle_y - 40))
    tried "$1 move after the click" "$shots/hand" move $middle_x $middle_y
    tried "$1 right click" "$shots/hand" right $middle_x $middle_y
    tried "$1 scroll" "$shots/hand" scroll $middle_x $middle_y
    look "$1"
}
hands plain
for item in "Send Pointer to Device" "Send Keyboard to Device" "Send Keyboard Input to Device"; do
    ask "tell application \"System Events\" to tell process \"Simulator\" to click menu item \"$item\" of menu 1 of menu item \"Input\" of menu 1 of menu bar item \"I/O\" of menu bar 1" | sed "s/^/real $item: /"
done
sleep 2
hands sent
tried "key delete" ask 'tell application "System Events" to key code 51'
tried "key h" ask 'tell application "System Events" to keystroke "h"'
xcrun simctl spawn "$device" launchctl list >/dev/null
