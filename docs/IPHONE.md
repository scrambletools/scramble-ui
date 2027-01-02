# iPhone and iPad

scramble-ui runs an iced app on iOS 17 and later. `scramble_ui::mobile` has
the same calls as on Android, so an app writes its phone side once.
`ios/sample` is a whole app for an iPhone and an iPad. Its code is that of
`android/sample`.

## What is shared and what is the app's

| Shared here | Each app's own |
|---|---|
| Files and links from other apps, pickers, permissions, links, bars, keeping the screen on | `Info.plist`: its name, permissions and the file types it opens |
| Secrets in the keychain | The names they are kept under |
| Insets, the keyboard and its keys, Cut, Copy and Paste, fonts | Its screens |
| `Gestures` and `Fingertip` | What a gesture does |

## Setting an app up

1. **Cargo.toml.** Take every patch line `ios/sample/Cargo.toml` has, as on
   Android.

2. **The start.** `start` comes first in `main`, before the window.

   ```rust
   fn main() -> iced::Result {
       #[cfg(target_os = "ios")]
       scramble_ui::mobile::start();
       run()
   }
   ```

   Add `mobile::fonts()` to the fonts iced starts with, as on Android.

3. **`Info.plist`.** Copy `UIApplicationSceneManifest` from `ios/sample`.
   `UISceneDelegateClassName` is `ScrambleScene`, which `start` makes known:
   without it no file or link of another app arrives. `CFBundleURLTypes` says
   which links the app takes and `CFBundleDocumentTypes` which files. Links
   of the web come the same way, for the domains in the entitlement
   `com.apple.developer.associated-domains` whose site names the app.

   `UIApplicationSupportsIndirectInputEvents` makes a mouse and a trackpad
   more than a finger.

4. **Chinese.** iOS has it only in a format iced can't draw. An app that
   wants it puts `NotoSansSC-Regular.otf` and `NotoSansTC-Regular.otf` in a
   folder `fonts` beside its program.

5. **Building.** `ios/sample/build.sh iphonesimulator` and `iphoneos` show
   how a program becomes an app.

## In the app

- Everything ANDROID.md says of `mobile::events()`, `Event::Insets`,
  `mobile::scroll_to_focused`, `mobile::dress`, `mobile::Field` and a text
  field of the app's own holds here. Its menu also sends Ctrl, not Command.
  An iPhone has no Back, and `mobile::move_to_background` does nothing.
- `mobile::prefer_languages` says whose way of writing is shown for the
  letters Chinese and Japanese share: call it as the app starts and when its
  language changes.
- `Typing::Number` and `Typing::Phone` bring up pads that have no Enter key.
- A long press in a text field opens iOS's own menu.
- Text that a keyboard composes, such as Japanese, shows in a field while it is
  written. iOS corrects no words by itself there.
- A keyboard's keys come with their modifiers, also where no text field has
  the focus. Command comes as Ctrl, so `modifiers.command()` is true for it,
  and Control as `logo`. In a text field Option with an arrow goes by words,
  and Command with an arrow to the ends.
- A mouse and a trackpad come as iced's mouse events, as on a computer. iOS
  gives the pointer its shape.
- `Screen::sideways` turns an iPhone. An iPad turns only as it is held.
- Call `std::process::exit` to end an app. `iced::exit` can't leave iOS's loop.

## Testing

On a Mac with Xcode and `xcodegen`, `ios/sample/build.sh iphonesimulator`
makes the sample, and `ios/sample/test.sh APP SHOTS iPhone`, or `iPad`,
tries it in a simulator. It finds the buttons by what VoiceOver is told.
GitHub runs both. A new simulator's file picker hands no app the first files
that are picked, so the test picks up to six.
