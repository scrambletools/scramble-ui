#!/usr/bin/env python3
"""Chooses from the sample's menus on a Mac, and sees whether its field and window do it: title_bar.py EXAMPLE"""
import subprocess, sys, threading, time

app = subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, text=True)
said = []
threading.Thread(target=lambda: said.extend(line.strip() for line in app.stdout), daemon=True).start()
failed = []


def waits(name, what):
    for _ in range(75):
        found = what()
        if found:
            break
        time.sleep(0.2)
    else:
        failed.append(name)
    print("ok" if found else "failed", name, found, flush=True)


def tells(*lines):
    script = "\n".join([f'tell app "System Events" to tell (first process whose unix id is {app.pid})', *lines, "end tell"])
    done = subprocess.run(["osascript", "-e", script], capture_output=True, text=True, timeout=30)
    if done.returncode:
        print(done.stderr.strip(), flush=True)
    return done.stdout.strip()


def choose(menu, item):
    """Menu 2 is the app's own, which a program that is no app has under its file's name. macOS puts Enter or Exit before Full Screen."""
    where = f"menu 1 of menu bar item {menu} of menu bar 1"
    tells("set frontmost to true", "delay 0.5", f'click (first menu item of {where} whose name ends with "{item}")')


def last(word):
    return next((line for line in reversed(said) if line.startswith(word + " ")), "")


waits("height", lambda: 20 <= float((last("height") or "height 0").split()[1]) <= 60 and last("height"))
waits("menus", lambda: tells("return name of menu bar items of menu bar 1").endswith(", Edit, Window"))
subprocess.run(["pbcopy"], input="some words", text=True)
choose(3, "Paste")
waits("paste", lambda: last("text") == "text some words")
choose(3, "Select All")
choose(3, "Copy")
choose(3, "Paste")
choose(3, "Paste")
waits("select all", lambda: last("text") == "text some wordssome words")
choose(3, "Select All")
tells('keystroke "x" using command down')
waits("a key", lambda: subprocess.run(["pbpaste"], capture_output=True, text=True).stdout == "some wordssome words")
size = last("size")
choose(4, "Double Click")
waits("double click", lambda: last("size") != size and last("size"))
choose(4, "Full Screen")
waits("full screen", lambda: last("height") == "height 0")
choose(4, "Full Screen")
waits("out of full screen", lambda: last("height") != "height 0" and last("height"))
choose(2, "Quit")
waits("end", lambda: app.poll() == 0)
app.kill()
if failed:
    sys.exit("\n".join(["failed: " + ", ".join(failed), *said]))
