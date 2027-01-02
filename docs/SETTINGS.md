# Settings and the theme

`scramble_ui::settings` draws an app's settings, and `scramble_ui::following` makes its theme from them and from the system. The app keeps its own words, tabs and messages.

## The theme

```rust
use scramble_ui::following::{self, Accent, Change, System, Wanted};

let wanted = Wanted { appearance, system_accent: true, accent: OWN_COLOR, animations: true };
let mut system = System::new();
self.theme = system.apply("sample", &wanted);

following::changes().map(Message::System)

Message::System(change) => {
    self.system.update(change);
    self.theme = self.system.apply("sample", &self.wanted());
}
```

`changes` tells light or dark, the accent color, the size of text and whether things move, soon after the app starts and each time one of them changes, and on Linux also the Omarchy theme. It takes the place of `iced::system::theme`, `iced::system::theme_changes`, `omarchy::watch` and the functions of `desktop` for each. `apply` also turns the kit's own animations on or off. Call it after each change in the settings too.

`system.accent(&wanted)` tells where the color comes from, for the note under the switch, and `is_picked()` whether to show the colors. Show the switch only where `system.has_accent()`: a Mac, Windows, Android 12 and later and many Linux desktops have an accent color, an iPhone, an iPad and older Androids don't.

## The dialog

```rust
use scramble_ui::settings::{Amount, Dialog, accent_row, appearance_row, dialog, footnote, slider_row, switch_row};

stack![
    page,
    dialog(Dialog {
        title: fl!("settings-title"),
        tabs,
        content: column![
            appearance_row(settings.appearance, words, Message::Appearance),
            switch_row(fl!("settings-animations"), note, settings.animations, Message::Animations),
            accent_row(&[OWN_COLOR], wanted.accent, Message::Accent),
        ].spacing(12).into(),
        footer: footnote(version),
        on_close: Message::CloseSettings,
        size: Size::new(520.0, 720.0),
        scroll: None,
    }),
]
```

| Part | Is |
| --- | --- |
| `dialog` | A card over the dimmed window, with a title, tabs and a close button that stay while the rest scrolls. It fits a small window |
| `switch_row`, `switch_row_maybe` | A title and a note with a switch |
| `slider_row` | A title and a note with a value and a slider, which goes below them on a phone |
| `field_row` | A title and a note over a field |
| `appearance_row` | System, light or dark, as icons where the words don't fit |
| `accent_row` | The app's own colors and the shared ones to pick from, without a shared one that looks like one of the app's |
| `titled`, `note`, `error`, `footnote` | The texts by themselves |

Each control is called what its title says by a screen reader.
