# Android

scramble-ui runs an iced app on Android 9 and later, on `arm64-v8a` and
`x86_64`. `scramble_ui::mobile` has what the system does for the app, and
`scramble_ui::touch` what fingers do. `android/sample` is a whole app that
uses all of it; copy from it.

There is no Java. Everything Android lets Rust do is Rust. Two short Kotlin
files in `android/kotlin` pass on what Android tells only to a class: the
activity and the keyboard's view. They do without Kotlin's own library, so
they add about 13 KB to an app.

## What is shared and what is the app's

| Shared here | Each app's own |
|---|---|
| `ScrambleActivity`: files from other apps, pickers, permissions, links, bars, accent color, keeping the screen on | The manifest: its name, icon, permissions and the file types it opens |
| Secrets in the system's keystore | The names they are kept under |
| Insets, fonts, certificates, the back gesture | Its screens |
| `android/app.gradle`, `android/cargo.sh` | Its version, signing and store listing |
| `Gestures` and `Fingertip` | What a gesture does |

Apps that play or record media also use scramble-media, whose
`android/ffmpeg.sh` builds FFmpeg for Android.

## Setting an app up

1. **Cargo.toml.** Take every patch line `android/sample/Cargo.toml` has,
   pointing at this repository and the same commit as `scramble-ui`:

   ```toml
   [patch.crates-io]
   iced_graphics = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   iced_wgpu = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   iced_widget = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   iced_winit = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   winit = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   android-activity = { git = "https://github.com/Santuzius/android-activity", tag = "iced_android-v0.1.2" }
   ```

   An app with its own copy of winit needs this copy's
   `src/platform_impl/android`, `src/platform_impl/ios`, `src/platform` and
   `Cargo.toml`, or it builds for neither Android nor iOS.

2. **The library.** Android loads the app as a `cdylib`. An app whose code
   is a program can build it as an example with
   `crate-type = ["cdylib"]` and `path = "src/main.rs"`.

   ```rust
   #[cfg(target_os = "android")]
   #[unsafe(no_mangle)]
   fn android_main(app: scramble_ui::mobile::AndroidApp) {
       scramble_ui::mobile::start(app);
       let _ = run();
   }
   ```

   `start` comes first: it sets `HOME`, `TMPDIR` and `SSL_CERT_FILE`.
   Add `mobile::fonts()` to the fonts iced starts with.

3. **Gradle.** Copy `android/sample`'s files. They take Kotlin's plugin.
   `app/build.gradle` sets `ext.cargoManifest` and applies this repository's
   `android/app.gradle`, which leaves Kotlin's library out. An app with
   Kotlin of its own that needs the library adds it as a dependency and
   clears that exclusion.
   An app that takes scramble-ui from git finds it with `cargo metadata`:

   ```groovy
   ext.cargoManifest = file('../../../Cargo.toml')
   def metadata = providers.exec {
       commandLine 'cargo', 'metadata', '--format-version', '1', '--locked', '--manifest-path', cargoManifest.toString()
   }.standardOutput.asText.get()
   def kit = new groovy.json.JsonSlurper().parseText(metadata).packages.find { it.name == 'scramble-ui' }
   apply from: new File(new File(kit.manifest_path).parentFile, 'android/app.gradle')
   ```

4. **The manifest.** Use `tools.scramble.ui.ScrambleActivity`, or a
   subclass, with the attributes the sample gives it, and the library's name
   in `android.app.lib_name`. `VIEW` and `SEND` filters say which files the
   app takes. A permission the app asks for must be listed.

5. **An older name.** A home screen's shortcuts keep the name of the activity
   an app had before. Give that name to an `activity-alias` whose
   `targetActivity` is `tools.scramble.ui.ScrambleActivity`, as the sample
   does:

   - Android reads `android.app.lib_name` from the name an app is started
     by, so the alias has its own `meta-data` with it.
   - An alias has its own intent filters and `android:exported="true"`. Put
     the launcher's filter and those for opening files only on the alias, or
     the app shows twice.
   - Icon, label, theme, launch mode and `configChanges` stay on the real
     activity.
   - Code that opens the app, such as a notification's, names the alias.
   - Before shipping, install the last version in an emulator, add a
     shortcut to the home screen and update. The shortcut, a file and the
     notification must each still open the app.

6. **Building.** `android/cargo.sh arm64-v8a build --release` runs cargo
   with the NDK's tools. The library goes in
   `app/src/main/jniLibs/arm64-v8a`. Use NDK r28 or later, for 16 KB pages.

## In the app

- Listen to `mobile::events()` in one place. Files that started the app
  wait there. Pad the view by `Event::Insets`, and when its bottom grows, as
  the keyboard opens, return `mobile::scroll_to_focused()`. Save on
  `Event::Leaving`: Android may end the app without another word.
- `system::files::Dialog` asks for files, see SYSTEM.md. A chosen file's path
  is a `content://` address. `File::open` reads it, and scramble-media plays
  `File::path`. For code that needs a path,
  `File::copy_to` makes a copy; call it off the interface's thread and
  remove the copy later. Some apps give a name without an extension; the copy
  gets the one of `File::media_type`. `File::size` tells a file that is too
  large before anything reads it. `File::save_png` reads a HEIC or AVIF picture with
  Android's own decoders and writes it as a PNG; Android 11 and older leave
  out a crop that the file asks for.
- Files chosen when nobody waits any more come as `Event::Opened`: Android
  may end an app behind its picker and start it again with the answer.
- `mobile::Field` around a text field tells the keyboard what it is for:
  `Field::new(input).enter(Enter::Search)` shows Search on its Enter key, and
  `typing(Typing::Email)` has @ at hand. Elsewhere it changes nothing.
  On iced's `text_editor` the key starts a new line and looks so without
  being told. One where Enter does something else says what, as with
  `Enter::Send`, and a field of the app's own with many lines says
  `Enter::Line`.
- iced's `text_input` and `text_editor` tell the keyboard their text and open
  Android's menu for it. A text field of the app's own does so itself, as
  `android/sample/src/own.rs` does:
  - While it has the focus, it calls `mobile::tell_keyboard(Edited { … })` at
    each `RedrawRequested`, before `shell.request_input_method`. Without it
    the keyboard goes by the text of the field before. A field for secrets
    tells as many dots.
  - The keyboard's changes come as `Commit`, Enter, Backspace, Delete, the
    left and right arrows, and Shift with the right one. An arrow moves by a
    grapheme. `whole_graphemes` says if Backspace and Delete do too.
  - The keyboard reads the text again when a finger leaves the screen and after
    the menu, and not when the app changes the text by itself.
  - After a long press it selects a word and calls
    `mobile::show_edit_menu(place, selected)` as the finger leaves. Cut, Copy,
    Paste and Select all come as key presses, Ctrl with X, C, V or A.
  - `mobile::Field` works around it too.
- Back comes as the key `BrowserBack`, once for each press. Where there is
  nothing left to close, call `mobile::move_to_background()`. On Android 16
  it needs the manifest to leave `enableOnBackInvokedCallback` on.
- A keyboard, a mouse and a touchpad work as on a computer. Each key comes
  with its modifiers. A mouse's pointer, buttons and wheel are iced's mouse
  events, and the pointer has the shape of the `mouse::Interaction`. Two
  fingers on a touchpad scroll, pinch and turn. Fingers on the screen stay
  touches, so nothing may be reached by hovering or a right click alone.
- Call `mobile::dress` after each update. Only changes reach the system.
- `system::permissions`, `system::awake` and, with that feature of
  scramble-system on, `system::secrets` work here as elsewhere, see SYSTEM.md.
- `desktop::looks`, `accent_color`, `accent_changes`, `animations_enabled`
  and `open_uri` work here as elsewhere. `looks` also tells how large the
  person wants text.
- `Gestures` also has the pinches of a trackpad. `scramble_ui::pinch::area`
  is for a page that otherwise works as usual. Both tell how far two fingers
  resize, turn and move in one step.
- A scrollable goes on after a finger leaves it, and `Gestures` does the same
  for what it holds. It keeps the fingers it follows to itself, so the two
  never add up. A list needs no `Gestures` only to go on.
- With scramble-media, after `start`:

  ```rust
  if let Some((vm, context)) = scramble_ui::mobile::java::pointers() {
      // SAFETY: both live as long as the process.
      unsafe { scramble_media::android::set_java(vm, context) };
  }
  ```

  Give each file's name to `scramble_media::android::set_name`, and each
  `Event::Turned` to `set_display_rotation`.
- `mobile::java` helps an app call Android, or classes of its own. It is
  `scramble_system::android`, for code without iced.

All of this compiles on every system. `mobile` does the same on an iPhone, see
IPHONE.md, and nothing on a desktop.

## Testing

`android/sample/build.sh x86_64` makes the sample's APK, and
`android/sample/test.sh APK SHOTS` tries it in an emulator. GitHub runs both
on Android 9, 11, 14, 15 and 16.
