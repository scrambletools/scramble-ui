# Where shared code lives

An app keeps what only it does. Whatever a second app needs moves into one of these crates, and both apps use it from there.

| Crate | Repository | Holds |
| --- | --- | --- |
| `scramble-ui` | scramble-ui | Everything drawn: theme, widgets, settings rows, the assistant panel, touch gestures, and what a screen reader says and presses. It also holds the patched iced, winit, cryoglyph, smithay-clipboard and accesskit_android. |
| `scramble-system` | scramble-ui, `system/` | What an app asks of the system, with no iced in it. The list is below. |
| `scramble-control` | scramble-ui, `control/` | The control channel, `--mcp`, asking the person before another program acts, and talking to language models. It draws nothing: the prompts and the panel are in `scramble-ui`. |
| `scramble-update` | scramble-ui, `update/` | Updates. |
| `scramble-media` | scramble-media | Cameras, screens, sound, decoding, recording, joining, export, calls, and the FFmpeg builds for phones. |
| `scramble-media-clips` | scramble-media, `clips/` | Recording the camera, the microphone or an app's own pictures into a short clip, joining clips and playing them, with the system's own codecs, for an app that leaves FFmpeg out. |
| `scramble-media-view` | scramble-media, `view/` | The iced widget that draws a `scramble-media` picture. |

`scramble-system` has folders, whole-file writes, the App Sandbox, one running copy, languages, the system's look, links and file dialogs so far, see SYSTEM.md. CONTROL.md is about `scramble-control`. Until `scramble-system` has them, the phone parts are in `scramble_ui::mobile`, and `scramble_ui::mobile` stays as another name for them.

## What `scramble-system` holds

- File dialogs, pickers, `content://` files, opening links, and folders the App Sandbox lets an app keep
- Permissions, with a refusal told apart from a question not asked yet, and secrets in the system's own store
- Light or dark, accent color, text size and animations, in plain values that `scramble-ui` turns into colors
- Choosing and loading languages; the texts stay in the app
- Keeping the screen on, insets, and the app being opened, turned or left
- One running copy, files handed to it, signals, the tray, starting at login, being the default app
- The app's folders, whole-file writes, one-file settings

It never draws and never names an iced type, so an app with a Kotlin or Swift shell uses the same crate from its Rust core. Each of these is a Cargo feature that is off until an app asks for it.

## Android

There is no Java, neither here nor in the apps. What Android lets Rust do is Rust. The rest is a little Kotlin that every app shares, in scramble-ui's `android/kotlin`. It runs from Android 9 on.

## What stays in an app

Its screens, menus, words, icons, manifests, signing, store listings and file formats, and system features no other app uses.

## Rules

1. Before writing something that is not particular to one app, look here first.
2. If it is missing or wrong, change it here. Do not copy it into the app or work around it.
3. Something only one app uses stays there. When a second app needs it, it moves here before the second app ships it.
4. When a part moves here, each app deletes its own copy in the change that takes up the shared one.
5. Names, folders and keys an app already uses are given by the app, so nobody loses settings or saved keys.
6. Apps pin a commit of `main`. Every platform a part supports is tested here before it reaches `main`.
7. `scramble-ui` keeps building for `wasm32-wasip2`, without `scramble-system`.
8. The app gives its name, IDs and version, and says whether it is a release. The shared code never reads these from its own build.
