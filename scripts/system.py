#!/usr/bin/env python3
"""Changes how a Mac or Windows looks and opens things there, and sees whether scramble-system does it right: system.py EXAMPLES"""
import os, subprocess, sys, tempfile, threading, time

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


said = []
look = subprocess.Popen([example("look")], stdout=subprocess.PIPE, text=True)
threading.Thread(target=lambda: said.extend(iter(look.stdout.readline, "")), daemon=True).start()


def sees(name, what, seconds=15):
    for _ in range(seconds * 5):
        if said and what(said[-1]):
            print(f"ok: {name}: {said[-1].strip()}", flush=True)
            return
        time.sleep(0.2)
    failed.append(name)
    print(f"failed: {name}: {said}", flush=True)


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
    list_windows = "(New-Object -ComObject Shell.Application).Windows() | ForEach-Object { $_.LocationURL; $_.Document.SelectedItems() | ForEach-Object Name }"
    shows("a folder", lambda: run("powershell", "-NoProfile", "-Command", list_windows))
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
    shows("a folder", lambda: run("osascript", "-e", 'tell app "Finder" to get POSIX path of (target of front window as alias)'))

print("first look:", first)
print("all looks:", *said, sep="\n  ")
look.kill()
if failed:
    sys.exit("failed: " + ", ".join(failed))
