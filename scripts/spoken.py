#!/usr/bin/env python3
"""Checks what a Linux screen reader hears from examples/spoken.rs, and that it can work the controls.

Needs at-spi2-core, python3-gi and gir1.2-atspi-2.0. Run it with
  dbus-run-session -- xvfb-run python3 scripts/spoken.py target/debug/examples/spoken
"""

import os
import subprocess
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402


def wait(what, check, seconds=20):
    until = time.time() + seconds
    while True:
        try:
            found = check()
        except Exception as error:
            found, what = None, f"{what} ({error})"
        if found:
            return found
        if time.time() > until:
            show()
            sys.exit(f"FAILED: {what}")
        time.sleep(0.1)


def window():
    desktop = Atspi.get_desktop(0)
    for index in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(index)
        if app and app.get_process_id() == process.pid and app.get_child_count():
            return app.get_child_at_index(0)


def things():
    shown = window()
    if not shown:
        return []
    return [shown.get_child_at_index(index) for index in range(shown.get_child_count())]


def words(thing):
    if thing.get_name():
        return thing.get_name()
    text = thing.get_text_iface()
    return Atspi.Text.get_text(text, 0, -1) if text else ""


def find(role, name):
    for thing in things():
        if thing and thing.get_role_name() == role and words(thing) == name:
            return thing


def states(thing):
    return {state.value_nick for state in thing.get_state_set().get_states()}


def press(thing):
    thing.get_action_iface().do_action(0)


def show():
    for thing in things():
        at = thing.get_component_iface().get_extents(Atspi.CoordType.WINDOW)
        print(
            f"  {thing.get_role_name():16} {words(thing)!r:28} "
            f"{at.x},{at.y} {at.width}x{at.height} {' '.join(sorted(states(thing)))}"
        )


def has(role, name):
    return wait(f"a {role} called {name!r}", lambda: find(role, name))


subprocess.run(
    "gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus "
    "--method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled".split()
    + ["<true>"],
    check=True,
    stdout=subprocess.DEVNULL,
)
process = subprocess.Popen([sys.argv[1]])
try:
    has("heading", "Controls")
    show()
    names = [words(thing) for thing in things()]
    assert names.index("Controls") < names.index("Add one") < names.index("Ask")
    assert "enabled" not in states(has("push button", "Remove one"))

    press(has("push button", "Add one"))
    has("label", "Pressed 1 times")
    press(has("push button", "Add one"))
    has("label", "Pressed 2 times")

    press(has("check box", "Wi-Fi"))
    wait("Wi-Fi is on", lambda: "checked" in states(find("check box", "Wi-Fi")))
    on = [thing for thing in things() if words(thing) == "Sound"][0]
    press(on)
    wait(
        "Sound is on",
        lambda: {"checked", "pressed"}
        & states([thing for thing in things() if words(thing) == "Sound"][0]),
    )

    volume = has("slider", "Volume").get_value_iface()
    assert (volume.get_minimum_value(), volume.get_maximum_value()) == (0, 10)

    press(has("push button", "Row 30"))
    wait("Row 30 is chosen", lambda: {"checked", "pressed"} & states(
        [thing for thing in things() if words(thing) == "Row 30"][0]
    ))

    press(has("push button", "Ask"))
    has("heading", "Start over?")
    assert not find("push button", "Add one"), "the dialog covers the rest"
    press(has("push button", "Cancel"))
    has("push button", "Add one")
    show()
    print("ok")
finally:
    process.terminate()
