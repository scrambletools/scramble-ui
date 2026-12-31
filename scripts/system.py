#!/usr/bin/env python3
"""Changes how a Mac or Windows looks and opens things there, and sees whether scramble-system does it right: system.py EXAMPLES"""
import os, plistlib, shutil, subprocess, sys, tempfile, threading, time

examples = os.path.abspath(sys.argv[1])
work = os.path.realpath(tempfile.mkdtemp(prefix="scramble"))
opened = os.path.join(work, "opened.txt")
windows = sys.platform == "win32"
failed = []


def run(*words):
    done = subprocess.run(words, capture_output=True, text=True, timeout=60)
    if done.returncode:
        print("failed:", words, done.stdout, done.stderr, flush=True)
    return done.stdout.strip()


def example(name):
    return os.path.join(examples, name + (".exe" if windows else ""))


def start(*words, program=None):
    """A running example, and the lines it says."""
    process = subprocess.Popen([program or example(words[0]), *words[1:]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    lines = []
    threading.Thread(target=lambda: lines.extend(iter(process.stdout.readline, "")), daemon=True).start()
    return process, lines


look, said = start("look")


def waits(name, what, seconds=15):
    """For `what` to give something true."""
    for _ in range(seconds * 5):
        found = what()
        if found:
            print(f"ok: {name}: {found}", flush=True)
            return found
        time.sleep(0.2)
    failed.append(name)
    print(f"failed: {name}: {found!r}", flush=True)


def sees(name, what, seconds=15):
    waits(name, lambda: said and what(said[-1]) and said[-1].strip(), seconds)
    if name in failed:
        print(said, flush=True)


def opens(name, how, what, expected):
    done = subprocess.run([example("open"), how, what], capture_output=True, text=True, timeout=60)
    for _ in range(50):
        told = open(opened, encoding="utf-8").read().strip() if os.path.exists(opened) else ""
        if told:
            break
        time.sleep(0.2)
    if os.path.exists(opened):
        os.remove(opened)
    if done.returncode or told != expected:
        failed.append(name)
        print(f"failed: {name}: {done.stderr} opened {told!r}, not {expected!r}", flush=True)
    else:
        print(f"ok: {name}: {told}", flush=True)


def refuses(what):
    done = subprocess.run([example("open"), "link", what], capture_output=True, text=True, timeout=60)
    if done.returncode == 0:
        failed.append(what)
    print(f"{'ok' if done.returncode else 'failed'}: refuses {what}: {done.stderr.strip()}", flush=True)


def accent(line):
    return line.split("accent: ")[1].split("]")[0]


def shows(name, folders):
    subprocess.run([example("open"), "show", os.path.join(work, "a b.txt")], check=True, timeout=60)
    for _ in range(50):
        shown = folders()
        if os.path.basename(work).lower() in shown.lower():
            print(f"ok: {name}: {shown}", flush=True)
            return
        time.sleep(0.5)
    failed.append(name)
    print(f"failed: {name}: {shown!r}", flush=True)


def chooses(name, words, keys, expected):
    """Answers a dialog with the keys that `keys` presses."""
    process = subprocess.Popen([example("choose"), *words], stdout=subprocess.PIPE, text=True)
    time.sleep(6)
    keys()
    try:
        told = process.communicate(timeout=20)[0].strip()
    except subprocess.TimeoutExpired:
        run("screencapture", os.path.join(shots, f"{name}.png")) if not windows else None
        process.kill()
        told = "nothing"
    told = told.replace('"/var/', '"/private/var/')
    if told != expected:
        failed.append(name)
    print(f"{'ok' if told == expected else 'failed'}: {name}: {told}, expected {expected}", flush=True)


def stays_on(ask):
    """`ask` is the command that lists what keeps the screen on."""
    process, told = start("awake")
    enter = lambda: (process.stdin.write("\n"), process.stdin.flush())
    waits("holds the screen", lambda: told == ["held true\n"])
    waits("the system knows it", lambda: "Testing the screen" in run(*ask))
    enter()
    waits("asks nobody", lambda: len(told) == 4 and "".join(told[1:]).replace("\n", ", "))
    waits("the hold is over", lambda: "Testing the screen" not in run(*ask))
    enter()


def becomes_default(program, answer, choose):
    """`choose` does what the person does to make it the default."""
    mine, shares = start(program=program)
    share = lambda ours: f"Some(Share {{ ours: {ours}, all: 1 }})\n"
    waits("asks to be the default", lambda: shares == [share(0), f"Ok({answer})\n"])
    choose()

    def is_default():
        mine.stdin.write("\n")
        mine.stdin.flush()
        time.sleep(0.5)
        return shares[-1] == share(1)

    waits("is the default", is_default)
    print(shares, flush=True)
    mine.kill()


shots = os.environ.get("SHOTS", work)
sees("the first look", lambda line: line.startswith("Look"))
first = said[-1] if said else ""
with open(os.path.join(work, "a b.txt"), "w") as file:
    file.write("a")

if windows:
    import ctypes, winreg

    user = ctypes.windll.user32
    user.SystemParametersInfoW.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p, ctypes.c_uint]

    def write(path, name, value):
        with winreg.CreateKey(winreg.HKEY_CURRENT_USER, path) as key:
            kind = winreg.REG_DWORD if isinstance(value, int) else winreg.REG_SZ
            winreg.SetValueEx(key, name, 0, kind, value)

    def tell(what):
        done = ctypes.c_size_t()
        user.SendMessageTimeoutW(0xFFFF, 0x1A, 0, what, 2, 1000, ctypes.byref(done))

    for light in [0, 1, 0]:
        write(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", light)
        tell("ImmersiveColorSet")
        sees("light" if light else "dark", lambda line: f"dark: Some({'false' if light else 'true'})" in line)
    for on in [1, 0, 1]:
        user.SystemParametersInfoW(0x103F, 0, 1, 3)
        user.SystemParametersInfoW(0x1043, 0, on, 3)
        sees(f"animations {on}", lambda line: f"animations: Some({'true' if on else 'false'})" in line)

    script = os.path.join(work, "told.py")
    with open(script, "w") as file:
        file.write(f"import os, sys\npart = {opened + '.part'!r}\nopen(part, 'w').write(sys.argv[1])\nos.replace(part, {opened!r})\n")
    command = f'"{sys.executable}" "{script}" "%1"'
    write(r"Software\Classes\scramble-test", "", "URL:Test")
    write(r"Software\Classes\scramble-test", "URL Protocol", "")
    write(r"Software\Classes\scramble-test\shell\open\command", "", command)
    write(r"Software\Classes\.scrambletest", "", "scramble-test-file")
    write(r"Software\Classes\scramble-test-file\shell\open\command", "", command)
    opens("a link", "link", "scramble-test:a?b=c&d=%20e", "scramble-test:a?b=c&d=%20e")
    note = os.path.join(work, "a b.scrambletest")
    open(note, "w").close()
    opens("a file", "path", note, note)
    refuses(r"C:\Windows\System32\calc.exe")
    refuses("file:///C:/Windows/System32/calc.exe")
    refuses("calc.exe")

    def keys(text):
        script = f"(New-Object -ComObject WScript.Shell).AppActivate('Choose for a test'); Start-Sleep 1; (New-Object -ComObject WScript.Shell).SendKeys('{text}')"
        print("keys:", run("powershell", "-NoProfile", "-Command", script), flush=True)

    told = lambda path: 'Ok(Some("' + path.replace("\\", "\\\\") + '"))'
    text = os.path.join(work, "a b.txt")
    chooses("choose a file", ["one", work], lambda: keys("a b.txt{ENTER}"), told(text))
    chooses("choose nothing", ["one", work], lambda: keys("{ESC}"), "Ok(None)")
    chooses("save a file", ["save", work, "new.txt"], lambda: keys("{ENTER}"), told(os.path.join(work, "new.txt")))
    class Known(ctypes.Structure):
        _fields_ = [("size", ctypes.c_ulong), ("window", ctypes.c_void_p), ("id", ctypes.c_uint), ("guid", ctypes.c_byte * 16)]

    tray, chosen = start("tray")
    waits("a tray icon starts", lambda: chosen[-1:] == ["shown\n"])
    user.FindWindowW.restype = user.SendMessageW.restype = ctypes.c_void_p
    user.PostMessageW.argtypes = user.SendMessageW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_void_p, ctypes.c_void_p]
    user.GetMenuStringW.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_wchar_p, ctypes.c_int, ctypes.c_uint]
    window = user.FindWindowW("tray_icon_app", None)
    TRAY, LEFT, RIGHT, KEY, MENU = 6002, 0x202, 0x205, 0x100, 0x1E1

    def place():
        rect = (ctypes.c_long * 4)()
        for number in range(1, 9):
            known = Known(ctypes.sizeof(Known), window, number)
            if ctypes.windll.shell32.Shell_NotifyIconGetRect(ctypes.byref(known), rect) == 0:
                return list(rect)
        return None

    def menu():
        """The words of the open menu."""
        shown = user.FindWindowW("#32768", None)
        handle = shown and user.SendMessageW(shown, MENU, None, None)
        texts = [ctypes.create_unicode_buffer(80) for _ in range(4)]
        for place_, text in enumerate(texts):
            user.GetMenuStringW(handle, place_, text, 80, 0x400) if handle else None
        return [text.value for text in texts] if handle else []

    def press(*presses):
        user.PostMessageW(window, TRAY, None, RIGHT)
        waits("the icon's menu", lambda: menu() == ["Change && go on", "Off", "", "End"])
        for one in presses:
            user.PostMessageW(window, KEY, one, None)

    DOWN, UP, ENTER = 0x28, 0x26, 0x0D
    waits("a tray icon has a place", place)
    user.PostMessageW(window, TRAY, None, LEFT)
    waits("a click on the icon", lambda: chosen[1:] == ["Icon\n"])
    press(DOWN, ENTER)
    waits("its first item", lambda: chosen[2:] == ['Item("change")\n'])
    press(UP, ENTER)
    waits("its last item", lambda: chosen[3:] == ['Item("end")\n'])
    waits("the icon goes", lambda: tray.poll() is None and not place(), 5)
    waits("its app ends", lambda: tray.poll() is not None)
    print(chosen, flush=True)
    stays_on(["powercfg", "/requests"])

    def may(what):
        done = subprocess.run([example("awake")], input="\n\n", capture_output=True, text=True, timeout=60)
        return dict(line.split() for line in done.stdout.splitlines()).get(what)

    for what, name in [("Camera", "webcam"), ("Microphone", "microphone")]:
        store = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore" + "\\" + name
        print(what, may(what), flush=True)
        for place_ in [store, store + r"\NonPackaged"]:
            write(store, "Value", "Allow")
            write(store + r"\NonPackaged", "Value", "Allow")
            waits(f"{what} may be used", lambda: may(what) == "Allowed")
            write(place_, "Value", "Deny")
            waits(f"{what} may not be used after {place_[len(store):]} Deny", lambda: may(what) == "Refused")
            write(place_, "Value", "Allow")

    list_windows = "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL; $_.Document.SelectedItems() | ForEach-Object Name }"
    shows("a folder", lambda: run("powershell", "-NoProfile", "-Command", list_windows))
    mine = example("default_app")
    becomes_default(mine, "OpenedSettings", lambda: write(r"Software\Classes\scramble-test-file\shell\open\command", "", f'"{mine}" "%1"'))
else:
    def post(name):
        script = f'''ObjC.import("Foundation");
$.NSDistributedNotificationCenter.defaultCenter.postNotificationNameObjectUserInfoDeliverImmediately("{name}", $(), $(), true)'''
        run("osascript", "-l", "JavaScript", "-e", script)

    def dark(on):
        run("osascript", "-e", f'tell app "System Events" to tell appearance preferences to set dark mode to {on}')

    for on in ["true", "false", "true"]:
        dark(on)
        sees(f"dark {on}", lambda line: f"dark: Some({on})" in line)
    for number in [1, 3]:
        before = accent(said[-1])
        run("defaults", "write", "-g", "AppleAccentColor", "-int", str(number))
        time.sleep(1)
        post("AppleColorPreferencesChangedNotification")
        post("AppleAquaColorVariantChanged")
        sees(f"accent color {number}", lambda line: accent(line) != before, 5)
    dark("false")
    sees("dark again", lambda line: "dark: Some(false)" in line)

    apps = os.path.expanduser("~/Applications")
    os.makedirs(apps, exist_ok=True)
    app = os.path.join(apps, "ScrambleTold.app")
    part = opened + ".part"
    script = f'''on tell_it(what)
  set file_ to open for access POSIX file "{part}" with write permission
  write what to file_
  close access file_
  do shell script "mv {part} {opened}"
end tell_it
on open location what
  tell_it(what)
end open location
on open files_
  tell_it(POSIX path of item 1 of files_)
end open'''
    run("osacompile", "-o", app, "-e", script)
    about = os.path.join(app, "Contents/Info.plist")
    for words in [
        ["-insert", "CFBundleURLTypes", "-json", '[{"CFBundleURLName":"test","CFBundleURLSchemes":["scramble-test"]}]'],
        ["-replace", "CFBundleDocumentTypes", "-json", '[{"CFBundleTypeExtensions":["scrambletest"],"CFBundleTypeRole":"Editor","LSHandlerRank":"Owner"}]'],
        ["-replace", "CFBundleIdentifier", "-string", "tools.scramble.told"],
    ]:
        run("plutil", *words, about)
    run("codesign", "--force", "--sign", "-", app)
    run("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister", "-f", app)
    time.sleep(5)
    opens("a link", "link", "scramble-test:a?b=c&d=%20e", "scramble-test:a?b=c&d=%20e")
    note = os.path.join(work, "a b.scrambletest")
    open(note, "w").close()
    opens("a file", "path", note, note)
    refuses("file:///System/Applications/Calculator.app")
    refuses("/System/Applications/Calculator.app")
    refuses("scramble-nobody:a")

    def keys(*presses):
        lines = "\n".join(f"keystroke {press}\ndelay 1" for press in presses)
        run("osascript", "-e", f'tell app "System Events"\nset frontmost of first process whose name is "choose" to true\ndelay 1\n{lines}\nend tell')

    text = os.path.join(work, "a b.txt")
    go = 'return'
    chooses("choose a file", ["one", work], lambda: keys('"G" using {command down, shift down}', f'"{text}"', go, go), f'Ok(Some("{text}"))')
    chooses("choose nothing", ["one", work], lambda: keys('"." using command down'), "Ok(None)")
    chooses("save a file", ["save", work, "new.txt"], lambda: keys(go), f'Ok(Some("{work}/new.txt"))')
    chooses("save over a window", ["over", "save", work, "new.txt"], lambda: keys(go), f'Ok(Some("{work}/new.txt"))')
    chooses("choose nothing over a window", ["over", "one", work], lambda: keys('"." using command down'), "Ok(None)")
    chooses("choose a folder", ["folder", work], lambda: keys(go), f'Ok(Some("{work}"))')
    def bar(tray, do):
        """Something done with the menu bar's item of the example."""
        lines = f'''tell app "System Events" to tell (first process whose unix id is {tray.pid})
set found to menu bar item 1 of menu bar (count of menu bars)
{do}
end tell'''
        done = subprocess.run(["osascript", "-e", lines], capture_output=True, text=True, timeout=30)
        return done.stdout.strip() or (print(done.stderr.strip(), flush=True) if done.returncode else "done")

    def pinks(tray):
        """Whether the menu bar shows the example's picture."""
        place = bar(tray, "return position of found & size of found")
        if not place or place == "done":
            return None
        picture = os.path.join(work, "bar")
        run("screencapture", "-x", "-R" + place.replace(" ", ""), picture + ".png")
        run("sips", "-s", "format", "bmp", picture + ".png", "--out", picture + ".bmp")
        with open(picture + ".bmp", "rb") as file:
            data = file.read()
        start_, bits = int.from_bytes(data[10:14], "little"), int.from_bytes(data[28:30], "little")
        step = bits // 8
        colors = [tuple(data[at : at + 3][::-1]) for at in range(start_, len(data) - 3, step)]
        near = sum(all(abs(part - wanted) < 45 for part, wanted in zip(color, (200, 40, 120))) for color in colors)
        return f"{place}: {near} of {len(colors)}" if near > len(colors) / 10 else print(place, near, len(colors), colors[len(colors) // 2])

    for symbol in [["phone.fill"], []]:
        tray, chosen = start("tray", *symbol)
        waits("an item in the menu bar", lambda: bar(tray, "return help of found") == "Scramble one here")
        print(bar(tray, "return {name, description, title} of found"), flush=True)
        if not symbol:
            waits("its picture", lambda: pinks(tray), 5)
        words = bar(tray, "click found\ndelay 1\nreturn name of menu items of menu 1 of found")
        print("ok" if words and words.startswith("Change & go on, Off, ") else failed.append("its menu") or "failed", "its menu:", words, flush=True)
        bar(tray, 'click menu item "Change & go on" of menu 1 of found')
        waits("its first item", lambda: chosen[1:] == ['Item("change")\n'])
        waits("another icon", lambda: bar(tray, "return help of found") == "Scramble two here")
        bar(tray, 'click found\ndelay 1\nclick menu item "End" of menu 1 of found')
        waits("its last item", lambda: chosen[2:] == ['Item("end")\n'])
        waits("its app ends", lambda: tray.poll() is not None)
        tray.kill()

    menus, chosen = start("menu_bar")

    def main_menu(do):
        lines = f'''tell app "System Events" to tell (first process whose unix id is {menus.pid})
set frontmost to true
tell menu bar 1
{do}
end tell
end tell'''
        done = subprocess.run(["osascript", "-e", lines], capture_output=True, text=True, timeout=30)
        return done.stdout.strip() or (print(done.stderr.strip(), flush=True) if done.returncode else "done")

    def said_of(menu, item):
        what = f'menu item "{item}" of menu 1 of menu bar item "{menu}"'
        parts = ", ".join(f'(value of attribute "AXMenuItem{part}" of {what}) as text' for part in ("CmdChar", "CmdModifiers", "MarkChar"))
        return main_menu(f"return {{enabled of {what}, {parts}}}")

    waits("the menus", lambda: (main_menu("return name of menu bar items") or "").endswith(", File, View, Window, Help"))
    waits("an item's key", lambda: said_of("File", "Open") == "true, O, 1, missing value")
    waits("an item that is off", lambda: (said_of("File", "Off") or "").startswith("false, "))
    waits("the system's item", lambda: said_of("Window", "Minimize") and main_menu('return name of menu items of menu 1 of menu bar item "Window"'))
    waits("only its own items in View", lambda: main_menu('return name of menu items of menu 1 of menu bar item "View"') == "Log")
    run("osascript", "-e", f'tell app "System Events"\nset frontmost of (first process whose unix id is {menus.pid}) to true\ndelay 1\nkeystroke "o" using {{command down, shift down}}\nend tell')
    waits("a key chooses its item", lambda: chosen[1:] == ["open\n"])
    waits("other words", lambda: (main_menu("return name of menu bar items") or "").endswith(", Files, View, Window, Help"))
    waits("an item that is on now", lambda: (said_of("Files", "Off") or "").startswith("true, "))
    waits("a check mark", lambda: (said_of("Files", "Checked") or "").endswith("✓"))
    waits("another file", lambda: main_menu('return name of menu items of menu 1 of menu item "Recent" of menu 1 of menu bar item "Files"') == "a & b, c")
    main_menu('click menu item "c" of menu 1 of menu item "Recent" of menu 1 of menu bar item "Files"')
    waits("a file", lambda: chosen[2:] == ["recent:/c\n"])
    main_menu('click menu item "About Sample" of menu 1 of menu bar item 2')
    about = f'tell app "System Events" to tell (first process whose unix id is {menus.pid}) to return value of static texts of window 1'
    waits("about the app", lambda: "4.5.6" in (text := run("osascript", "-e", about)) and text)
    run("osascript", "-e", f'tell app "System Events"\nset frontmost of (first process whose unix id is {menus.pid}) to true\ndelay 1\nkeystroke "q" using command down\nend tell')
    waits("the app's own item to quit", lambda: menus.poll() == 0 and chosen[-1] == "end\n")
    menus.kill()

    stays_on(["pmset", "-g", "assertions"])
    shows("a folder", lambda: run("osascript", "-e", 'tell app "Finder" to get POSIX path of (target of front window as alias)'))

    def opener(name, rank):
        """An app that opens the example's own kind of file."""
        app = os.path.join(apps, f"Scramble{name}.app")
        os.makedirs(os.path.join(app, "Contents/MacOS"), exist_ok=True)
        program = os.path.join(app, "Contents/MacOS/default_app")
        shutil.copy(example("default_app"), program)
        kind = "tools.scramble.test.kind"
        with open(os.path.join(app, "Contents/Info.plist"), "wb") as file:
            plistlib.dump({
                "CFBundleIdentifier": f"tools.scramble.test.{name}",
                "CFBundleName": f"Scramble{name}",
                "CFBundleExecutable": "default_app",
                "CFBundlePackageType": "APPL",
                "CFBundleDocumentTypes": [{"CFBundleTypeName": "Test", "CFBundleTypeRole": "Editor", "LSHandlerRank": rank, "LSItemContentTypes": [kind]}],
                "UTExportedTypeDeclarations": [{"UTTypeIdentifier": kind, "UTTypeDescription": "Test", "UTTypeConformsTo": ["public.data"], "UTTypeTagSpecification": {"public.filename-extension": ["scramblekind"]}}],
            }, file)
        run("codesign", "--force", "--sign", "-", app)
        run("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister", "-f", app)
        return program

    def confirm():
        time.sleep(3)
        script = '''tell app "System Events" to tell process "CoreServicesUIAgent"
set shown to name of buttons of window 1
click (first button of window 1 whose name starts with "Use")
return shown
end tell'''
        print("asked:", run("osascript", "-e", script), flush=True)

    opener("First", "Owner")
    second = opener("Second", "Alternate")
    time.sleep(3)
    becomes_default(second, "Asked", confirm)

print("first look:", first)
print("all looks:", *said, sep="\n  ")
look.kill()
if failed:
    sys.exit("failed: " + ", ".join(failed))
