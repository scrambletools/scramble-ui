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
