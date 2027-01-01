# scramble-system

What an app asks of the system it runs on, with nothing drawn and no iced in it. An app names itself once:

```toml
scramble-system = { git = "https://github.com/scrambletools/scramble-ui", rev = "…", features = ["instance", "words"] }
```

```rust
pub const APP: scramble_system::App =
    scramble_system::App::new("sample", option_env!("SAMPLE_PRODUCTION").is_some());
```

A build that is not for release uses `sample-dev`, so it never touches the installed copy's files.

| Module | Feature | Gives |
| --- | --- | --- |
| `folders` | | The app's folders (`App::config_file`, `data_dir`, `local_data_dir`, `state_dir`, `cache_dir`, `runtime_dir`), the person's (`home`, `user_home`, `of_person`), and paths to show (`shown`, `expand_home`, `abbreviate_home`) |
| `atomic` | | `write`, `write_in_folder` and `write_private`: a file is written whole or not at all |
| `sandbox` | | Access to chosen files and folders after the app starts anew, which phones and the Mac App Store's sandbox take back |
| `package` | | The Microsoft Store's package |
| `instance` | `instance` | One running copy: `claim` makes this launch the running copy or hands it the files |
| `words` | `words` | Texts from Fluent files in the person's language, and a check of the translations |
| `look` | `look` | Light or dark, the accent color, the size of text and whether things move, now and at each change |
| `links` | `links` | Opens a link, a file or a folder in the app the person has for it, or shows a file in its folder |
| `files` | `files` | Asks for files, a folder or where to save, and hands over what other apps open with this one |
| `tray` | `tray` | An icon in the system tray or a Mac's menu bar, with a menu |
| `menu_bar` | `menu-bar` | A Mac's menu bar |
| `permissions` | `permissions` | Whether the app may use the camera, the microphone and notifications, and the system's question |
| `secrets` | `secrets` | Passwords and keys, encrypted in the system's own store |
| `awake` | `awake` | Keeps the screen or the computer from going to sleep |
| `settings` | `settings` | The app's settings in one TOML file that lists them all |
| `default_app` | `default-app` | Asks to be the app that opens its files, and tells how many it opens |
| `process` | `process` | The signals that end a program, and a Windows program's terminal |
| `android` | `java` | The way to Java, on Android only. The features that need it turn it on |

`scramble-ui` turns on `files`, `look`, `links` and `menu-bar`. An app that wants more names `scramble-system` itself, at the same commit, with the features it wants.

## Folders

| | Linux and Android | Windows | macOS and iOS |
| --- | --- | --- | --- |
| `config_file` | `~/.config/sample.toml` | `%APPDATA%\sample\sample.toml` | `~/Library/Application Support/sample/sample.toml` |
| `data_dir` | `~/.local/share/sample` | `%APPDATA%\sample` | `~/Library/Application Support/sample` |
| `local_data_dir` | as `data_dir` | `%LOCALAPPDATA%\sample` | as `data_dir` |
| `state_dir` | `~/.local/state/sample` | `%LOCALAPPDATA%\sample` | as `data_dir` |
| `cache_dir` | `~/.cache/sample` | `%LOCALAPPDATA%\sample\cache` | `~/Library/Caches/sample` |
| `runtime_dir` | `$XDG_RUNTIME_DIR/sample` | none | `$TMPDIR/sample` |

The `XDG_` variables move the Linux ones. In the App Sandbox `home` is the app's own and `user_home` the person's; settings that keep a `~` go on using the one they were written with.

## One running copy

```rust
match instance::claim(&APP, &items)? {
    Role::Passed => return Ok(()),
    Role::First(listener) => listener.listen(move |items| open(items))?,
}
```

Make each path whole with `std::path::absolute` first, as the running copy has another working folder. No items ask it to come forward. Where there is no folder for a socket, `claim` gives an error and the app opens on its own.

## Texts

The app keeps `i18n/<language>/sample.ftl`, each with a text `language-name`.

```rust
#[derive(RustEmbed)]
#[folder = "../../i18n/"]
struct Texts;

pub static WORDS: LazyLock<Words> = LazyLock::new(|| Words::new(&Texts, "sample", "en"));

let language = WORDS.show(&words::wanted("SAMPLE_LANG", settings.language.as_deref()));
```

`show` says whether the language is written from the right. `i18n_embed_fl::fl!(WORDS, "hello")` works as before. One test in the app keeps its translations whole:

```rust
#[test]
fn the_translations_fit() {
    assert_eq!(WORDS.problems(), Vec::<String>::new());
}
```

A library, whose texts must come along without the app's help, has them in `words::BuiltIn` in place of `Texts`.

## The system's look

```rust
let look = look::read().await;
let following = look::follow(|look| changed(look));
```

`follow` tells the look now and at each change until `following` is dropped, from a thread of its own. An app with scramble-ui has it as `desktop::looks()`, a stream for iced, and needs no line for this crate.

| | `dark` | `accent` | `text_scale` | `animations` |
| --- | --- | --- | --- | --- |
| Linux | the portal | the portal | GNOME's setting, through the portal | the portal and GNOME's setting |
| Windows | yes | yes | yes | yes |
| macOS | yes | yes | macOS has none | Reduce Motion |
| Android | yes | from Android 12 on | yes | yes |
| iPhone | yes | an iPhone has none | yes | Reduce Motion |

A Mac says that something changed only while the app's main thread runs its loop, as any app with a window does. An iPhone says it when the app comes back to the front.

## Links, files and folders

```rust
links::open("https://example.com/".into()).await?;
links::open_path(file).await?;
links::show(file).await?;
```

`open` takes any address with a scheme, also `mailto:` and `ms-settings:`, and refuses a file, so a link in a page or a message starts no program. `open_path` does open one, so give it only what the person chose. On Linux both go through the portal, and without one through `xdg-open`. Phones open links only. An app with scramble-ui has `open` as `desktop::open_uri`.

## Files

One dialog serves every system. What a system has no use for changes nothing there.

```rust
let dialog = Dialog::new(title)
    .kind(pictures, &["png", "jpg"], &["image/*"])
    .kind(all_files, &[files::ANY], &[])
    .folder(folder)
    .photos_or_files(Photos::Pictures, Choice { photos, files, cancel });
let chosen: Vec<File> = dialog.several().await?;
```

`one`, `several`, `whole_folder` and `save` ask. Nothing chosen is `None` or empty, and an error means that the dialog did not open.

| | Shows |
| --- | --- |
| Linux | The portal's dialog, also with `menus` below the files |
| Windows and macOS | The system's dialog. It begins where the last one ended, or in Documents |
| Android | The file picker, or with `photos` the photo picker. `whole_folder` is an error |
| iPhone | The same two. `save` asks nothing and gives a free name in `folder` or the app's documents |

`File::path` is a path everywhere but on Android, where it is a `content://` address. `File::open`, `write` and `copy_to` work with both. Chosen photos are copied to `files::copies()`, which an app may empty as it starts.

`files::on_opened` hands over the files and links that other apps open with this one on Android and on an iPhone, where `files::scene::start` comes first in `main` and `Info.plist` names `ScrambleScene`, see IPHONE.md. An app with scramble-ui gets them as `mobile::Event::Opened`. `files::path_of` gives the path of a `file:` address, such as a dropped file's.

### After the app starts anew

Phones and the Mac App Store's sandbox lend a chosen file or folder only until the app quits. `sandbox` keeps it for later.

```rust
// As the person opens a file:
let kept: Option<Vec<u8>> = sandbox::bookmark(&file.path);
// At a later start:
let path: Option<PathBuf> = sandbox::regain(&kept);
```

- `bookmark` gives bytes for the app to store. `None` on a computer means that the path is enough, and on a phone that the system gives the file only for now, as with most files that another Android app shares.
- `regain` says where the file is now, as it may have moved. `None` means that the access is gone. On Android the file itself may still be gone: see if `File::open` works.
- `let_go` is for a file that the app forgets. Android 10 and older keep 128 files for an app and newer ones 512, and then drop the oldest.
- `keep_folder` stores the access to a chosen folder under a name, such as its setting's. Call `regain_folders` as the app starts, before it saves to one. `kept_folder` says where it is now. Android has no chosen folders, and there they do nothing.

## The tray

```rust
let icon = Icon {
    id: "run.sample".into(),
    title: "Sample".into(),
    pictures: vec![small, large],
    menu: vec![Item::new("open", "Open"), Item::Line, Item::new("quit", "Quit")],
    ..Icon::default()
};
let mut tray = Tray::show(icon, |chosen| match chosen {
    Chosen::Icon => open(),
    Chosen::Item(id) => choose(&id),
})?;
```

`tray.change(icon)` shows another picture or menu, and the icon goes when `tray` is dropped. On Linux it shows once a panel that has a tray runs, and some desktops have none: `tray::available()` tells. Linux takes `theme_icon` over the pictures, and a Mac `symbol`. A click on the icon is `Chosen::Icon`, but a Mac opens the menu instead if there is one. The app needs no window, though on a Mac its main thread must run a loop, as iced's does.

## A Mac's menu bar

```rust
use scramble_ui::menu_bar::{self, Choice, Item, Key, Kind, Menu, System};

menu_bar::show(&[
    Menu::new("sample", vec![
        Item::About("About sample".into(), about),
        Choice::new("quit", "Quit sample").key(Key::command('q')).into(),
    ]),
    Menu::new("Edit", vec![Item::System(System::Copy, "Copy".into())]),
    Menu::new("Window", vec![Item::System(System::Minimize, "Minimize".into())]).kind(Kind::Window),
]);
```

Call `show` with all the menus before the app's loop starts, and again after anything in them may have changed: a check mark, an item that is off, the language, a list of files. Only what differs reaches the system, so it can follow each update. `scramble_ui::menu_bar::chosen()` is the subscription that tells the ID of what the person chooses, and `menu_bar::key` turns a key of iced's into an item's. An app without iced uses `scramble_system::menu_bar::on_chosen`.

An item's key never reaches the window. Give an item no key without Command that also types or moves in a text field. `System`'s Cut, Copy, Paste and Select All act on the field with the focus. The calls do nothing on other systems.

`scramble_ui::title_bar` is for a window that draws behind a transparent title bar: `height` says how much of it the bar covers, and `double_clicked` does what the person has a double click do.

## Permissions

```rust
match permissions::state(&[Permission::Camera]) {
    State::Allowed => record(),
    State::NotAsked => if permissions::ask(&[Permission::Camera]).await { record() },
    State::Refused => say_where_to_change_it(),
}
```

An iPhone and a Mac ask only once, and Android twice. On Windows, `Refused` is what its privacy settings say of the camera and the microphone, and `NotAsked` means that it asks once the app uses them, so `ask` says that the app may go on. On Linux, a camera is refused if this account may open none of those there are. All else is always allowed on both. `Permission::Android` names any other of Android's, and `Permission::named` finds one by a name that isn't in the code. The app's manifest lists them all, and its `Info.plist` has `NSCameraUsageDescription` and `NSMicrophoneUsageDescription`. Before Android 13, notifications are only a switch in Android's settings.

## Secrets

```rust
const SECRETS: Secrets = Secrets { service: "run.sample", key: "sample", file: "secrets" };

SECRETS.set("password", &password)?;
```

They are in the keychain of a Mac or iPhone, the Credential Manager of Windows, the Secret Service of Linux, such as GNOME's or KDE's wallet, and on Android in the preferences `file`, sealed by the key `key` in its keystore. An app that changes a name loses what it kept. The system may ask the person to unlock its store, so call it off the interface's thread.

## Staying awake

```rust
let hold = awake::hold(Awake::Screen, "run.sample", "Playing a video")?;
```

It lasts until `hold` is dropped or the app ends. `Awake::Computer` lets the screen go off, for sound or a long job, and is an error on a phone.

## Being the default app

```rust
let opener = Opener {
    entry: "run.sample",
    registered: "Sample",
    mime_types: vec!["image/png"],
    content_types: vec!["public.png"],
    extensions: vec!["png"],
};
match opener.ask().await {
    Ok(Done::Set) => say("Sample opens your pictures now"),
    Ok(Done::Asked | Done::OpenedSettings) => {}
    Err(error) => say_why(error),
}
```

Linux changes it at once, a Mac asks the person about each type, and Windows shows its page for it. `opener.share()` tells how many types open with the app now. `opener.take_over("com.old.name")` keeps what the person chose for the app under an older name.

## Settings

```rust
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Settings { dark: bool, #[serde(with = "settings::home_path")] pictures: PathBuf }

let (chosen, unsaved): (Settings, _) = settings::load_or_create(&APP.config_file()?, None)?;
settings::save(&path, &chosen)?;
```

A file that lacks a setting is written again with all of them, and one that lists them all is left as it is. Where it can't be written, `unsaved` tells why, and the settings hold all the same. `load_changed` gives a new setting its value from older ones. `set_aside` keeps a file that can't be read before a new one is saved over it.

## The program

`process::on_end` tells when the program is to end, as at logout or by Ctrl-C, so that it can end as its Quit does. `process::join_terminal` comes first in `main` of a Windows app that prints, as with `--help`.

## An activity of the app's own

`ScrambleActivity` in scramble-ui does this by itself. Another activity calls, from its `onCreate` and `onDestroy`, functions of the app's that pass on to `android::created` and `android::gone`, and calls `look::changed` in `onConfigurationChanged` and `onResume`. For `permissions` it passes on `onRequestPermissionsResult` to `permissions::activity`, and for `awake` it calls `awake::activity::created` in `onCreate`. For `files` it also passes on `onNewIntent`, `onActivityResult` and a click in the choice between photos and files, to `files::activity`. `android::on_main` runs Rust on Android's own thread from then on.
