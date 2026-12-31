# Screen readers

An app that takes `iced_winit` and `iced_widget` from this repository works
with VoiceOver on macOS and iOS, Narrator and NVDA on Windows, Orca on Linux
and TalkBack on Android. It needs no code for that: each window tells what it
last drew, and presses, scrolls and moves sliders when asked to. While no
screen reader or other accessibility service runs, it does nothing.

```toml
[patch.crates-io]
iced_widget = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
iced_winit = { git = "https://github.com/scrambletools/scramble-ui", rev = "…" }
```

Take both from the same commit as `scramble-ui`.

## What is told

- Text, and what the toolkit's and this crate's buttons, checkboxes, switches,
  sliders, fields, drop-downs, menus and progress bars are and how they are set.
- A button that shows only an icon is called what its tooltip says.
- A field is called what its label or placeholder says. What a secure field
  holds is never told.
- A section's name and a dialog's headline are headings, a snackbar is said as
  it appears, and an open dialog is all there is.

## What an app adds

`scramble_ui::spoken` says what the widgets can't:

```rust
use scramble_ui::spoken::{Meaning, Role, heading, spoken};

spoken(Meaning::new(Role::Slider).label("Volume"), slider(0..=10, volume, Message::Volume));
heading(text("Recent files"));
icon_button(Icon::Close).named("Close");
```

- Name each slider, and each icon button without a tooltip.
- Put `spoken(Meaning::button("…"), …)` around a `mouse_area` that works as a
  button.
- Say what a canvas shows with `Meaning::new(Role::Picture).label("…")`. A
  widget an app draws by itself calls `spoken::tell` in its `operate`.
- Put `spoken(Meaning::covering(), …)` around anything that covers the window
  as a dialog does. `component::dialog` has it.
- Give what went wrong the role `Alert`.

A screen reader reads a field as a whole; it does not yet follow the caret or a
selection through the text.

## Trying it

`cargo run --example spoken` has one of each. `scripts/spoken.py` works it as a
screen reader does on Linux, `scripts/spoken.ps1` on Windows and
`scripts/spoken.swift` on macOS; `android/sample/test.sh` does so on Android
with the sample's own small screen reader.
