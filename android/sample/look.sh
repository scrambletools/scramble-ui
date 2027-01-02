#!/bin/bash
set -euo pipefail
apk=$1 shots=$2
image="system-images;android-${ANDROID_API:-35};google_apis;x86_64"
device=pixel_7
settings=()
. "$(dirname "$0")/emulator.sh"
"$adb" shell am start -W -n "$activity"
hears 'insets top [1-9]'
sleep 3
"$adb" shell am start -W -a android.intent.action.VIEW -d "sample:own" -n "$activity" >/dev/null
hears 'own true'
sleep 3
spot=
for _ in $(seq 8); do spot=$(spot_of 'Ask about this') || true; [ -z "$spot" ] || break; sleep 2; done
echo "the message box is at $spot"
listen
# shellcheck disable=SC2086
"$adb" shell input tap $spot
hears 'insets top [0-9.]+ bottom [1-9][0-9]{2}'
sleep 2
"$adb" shell dumpsys input_method | tr -d '\r' | grep -E 'inputType=0x' | head -4
"$adb" shell dumpsys input_method | tr -d '\r' | grep -qE 'imeOptions=0x[0-9a-f]*4 ' || fail "the keyboard has no Send key"
"$adb" exec-out screencap -p >"$shots/panel.png"
python3 -c 'from PIL import Image' 2>/dev/null || pip install -q pillow
python3 - "$shots/panel.png" <<'PYTHON'
import base64, io, sys
from PIL import Image
picture = Image.open(sys.argv[1]).convert("RGB").resize((432, 960))
out = io.BytesIO()
picture.save(out, "JPEG", quality=60)
print("shot", base64.b64encode(out.getvalue()).decode())
PYTHON
exit "$failed"
