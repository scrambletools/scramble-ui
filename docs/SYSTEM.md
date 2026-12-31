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
| `sandbox` | | The Mac App Store's sandbox: `keep_folder` and `regain_folders` for a folder the person chose, `bookmark` and `regain` for one file |
| `package` | | The Microsoft Store's package |
| `instance` | `instance` | One running copy: `claim` makes this launch the running copy or hands it the files |
| `words` | `words` | Texts from Fluent files in the person's language, and a check of the translations |
| `look` | `look` | Light or dark, the accent color, the size of text and whether things move, now and at each change |
| `links` | `links` | Opens a link, a file or a folder in the app the person has for it, or shows a file in its folder |
| `android` | `java` | The way to Java, on Android only. `look` and `links` turn it on |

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

## An activity of the app's own

`ScrambleActivity` in scramble-ui does this by itself. Another activity calls, from its `onCreate` and `onDestroy`, functions of the app's that pass on to `android::created` and `android::gone`, and calls `look::changed` in `onConfigurationChanged` and `onResume`. `android::on_main` runs Rust on Android's own thread from then on.
