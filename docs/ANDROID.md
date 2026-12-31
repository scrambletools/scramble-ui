# Android

scramble-ui runs an iced app on Android 9 and later, on `arm64-v8a` and
`x86_64`. `scramble_ui::mobile` has what the system does for the app, and
`scramble_ui::touch` what fingers do. `android/sample` is a whole app that
uses all of it; copy from it.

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

   [patch."https://github.com/Santuzius/iced"]
   iced_core = "0.14"
   iced_futures = "0.14"
   iced_runtime = "0.14"
   iced_widget = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   iced_winit = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
   ```

   An app with its own copy of winit needs this copy's change to
   `src/platform_impl/android/mod.rs` if it does anything while another
   app shows.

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

3. **Gradle.** Copy `android/sample`'s files. `app/build.gradle` sets
   `ext.cargoManifest` and applies this repository's `android/app.gradle`.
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

5. **Building.** `android/cargo.sh arm64-v8a build --release` runs cargo
   with the NDK's tools. The library goes in
   `app/src/main/jniLibs/arm64-v8a`. Use NDK r28 or later, for 16 KB pages.

## In the app

- Listen to `mobile::events()` in one place. Files that started the app
  wait there. Pad the view by `Event::Insets`, and when its bottom grows, as
  the keyboard opens, return `mobile::scroll_to_focused()`. Save on
  `Event::Leaving`: Android may end the app without another word.
- A file's address is `content://`, not a path. `File::open` reads it, and
  scramble-media plays `File::path()`. For code that needs a path,
  `File::copy_to` makes a copy; call it off the interface's thread and
  remove the copy later.
- Files chosen when nobody waits any more come as `Event::Opened`: Android
  may end an app behind its picker and start it again with the answer.
- Back comes as the key `BrowserBack`. Where there is nothing left to
  close, call `mobile::move_to_background()`.
- Call `mobile::dress` after each update. Only changes reach the system.
- `mobile::permission` tells a refusal from a question not asked yet. Say why
  the app needs it before asking again.
- `Secrets` names a key and a preferences file. An app that changes either
  loses what it kept.
- `desktop::accent_color`, `accent_changes`, `animations_enabled` and
  `open_uri` work here as elsewhere.
- With scramble-media, after `start`:

  ```rust
  if let Some((vm, context)) = scramble_ui::mobile::java::pointers() {
      // SAFETY: both live as long as the process.
      unsafe { scramble_media::android::set_java(vm, context) };
  }
  ```

  Give each file's name to `scramble_media::android::set_name`, and each
  `Event::Turned` to `set_display_rotation`.
- `mobile::java` also helps an app call Java classes of its own.

Off Android all of this compiles. Pickers and secrets return an error, and
the rest does nothing.

## Testing

`android/sample/build.sh x86_64` makes the sample's APK, and
`android/sample/test.sh APK SHOTS` tries it in an emulator. GitHub runs both
on Android 9, 11 and 15.
