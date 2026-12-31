#!/usr/bin/env python3
"""Checks examples/pinch.rs with a made up trackpad on a real X.Org server: pinch.py pinch"""
import os, socket, struct, subprocess, sys, tempfile, time

work = tempfile.mkdtemp()
devices = "".join(
    f'''Section "InputDevice"
  Identifier "{name}"
  Driver "inputtest"
  Option "DeviceType" "{kind}"
  Option "SocketPath" "{work}/{name}"
EndSection
'''
    for name, kind in [("mouse", "PointerAbsolute"), ("trackpad", "PointerGesture")]
)
with open(f"{work}/conf", "w") as conf:
    conf.write(devices + '''Section "Device"
  Identifier "screen"
  Driver "dummy"
EndSection
Section "Screen"
  Identifier "screen"
  Device "screen"
  DefaultDepth 24
EndSection
Section "ServerLayout"
  Identifier "all"
  Screen "screen"
  InputDevice "mouse" "CorePointer"
  InputDevice "trackpad" "SendCoreEvents"
EndSection
Section "ServerFlags"
  Option "AutoAddDevices" "false"
EndSection
''')


def device(name):
    """Speaks the protocol of X.Org's xf86-input-inputtest-protocol.h."""
    for _ in range(50):
        if os.path.exists(f"{work}/{name}"):
            break
        time.sleep(0.2)
    to = socket.socket(socket.AF_UNIX)
    to.connect(f"{work}/{name}")
    to.sendall(struct.pack("=IIHH", 12, 0, 1, 1))
    to.recv(64)
    return to


def move(x, y):
    axes = [x * 65535 / width, y * 65535 / height] + [0.0] * 126
    mouse.sendall(struct.pack("=IIIIIB7x4x128d", 1056, 2, 1, 0, 0, 3, *axes))
    time.sleep(0.2)


def pinch(steps, fingers=2):
    for kind, scale, turn in [(27, 1, 0), *((28, *step) for step in steps), (29, 1, 0)]:
        trackpad.sendall(struct.pack("=IIHHI6d", 64, 7, kind, fingers, 0, 0, 0, 0, 0, scale, turn))
        time.sleep(0.03)
    time.sleep(0.5)


server = subprocess.Popen(
    ["Xorg", ":87", "-config", f"{work}/conf", "-logfile", f"{work}/log", "-noreset", "-novtswitch", "-sharevts", "-ac"],
    stderr=subprocess.DEVNULL,
)
app = None
try:
    mouse, trackpad = device("mouse"), device("trackpad")
    where = dict(os.environ, DISPLAY=":87", ICED_BACKEND="tiny-skia")
    where.pop("WAYLAND_DISPLAY", None)
    size = subprocess.run(["xdpyinfo"], env=where, capture_output=True, text=True, check=True).stdout
    width, height = map(int, size.split("dimensions:")[1].split()[0].split("x"))
    app = subprocess.Popen([sys.argv[1]], env=where, stdout=subprocess.PIPE, text=True)
    time.sleep(3)
    move(150, 150)
    move(151, 150)
    pinch([(1 + step / 10, 3) for step in range(1, 11)])
    pinch([(1 - step / 10, -4) for step in range(1, 6)])
    pinch([(3, 20)], fingers=3)
finally:
    if app:
        app.terminate()
    server.terminate()
said = app.communicate()[0].split("\n")[:-1]
print("\n".join(said))
if said != ["size 2.00 turned 30", "size 1.00 turned 10"]:
    sys.exit("FAILED")
