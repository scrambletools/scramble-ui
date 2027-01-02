# Vendored dependencies

## iced_graphics 0.14.0 and iced_widget 0.14.2

Copied from crates.io. Cargo applies `[patch.crates-io]` only in the top
level workspace, so this crate's `Cargo.toml` and every app using it carry
the same patch section pointing here. License: MIT (see each crate's `LICENSE`).

**Why:** iced's text input and pick list assume left to right text. In
right to left text the cursor was drawn at the wrong character, a
selection was not drawn at all, the arrow keys moved the cursor against
the way they point, and a click or drag started left of the text began
at its start instead of its end. Pick lists kept their text on the left
in right to left interfaces. Right to left text drawn right aligned or
centred in unbounded width, as a canvas draws it, put its glyphs at
infinity, which overflowed the glyph cache. And a tooltip on a drop-down
covered the drop-down's open menu. A scrollable just scrolled kept the
wheel to itself for up to a second and a half, so Ctrl and the wheel
over a zoomable view scrolled instead of zooming. A text editor drew its
selection only while focused, so a match selected from a search field
did not show. Its caret, selection and clicks also went as if every
line ran left to right: in a right to left line the caret showed away
from the text, and a click beside a word in the other direction landed
on that word's far side. iced's Markdown parser kept no record of where
its text came from in the Markdown, so an app could not edit a document
where it is drawn. It also gave an empty table cell or list item nothing
to type into, took the text before a picture in a paragraph as the
picture's description, so it did not show, and drew tables with no
border or header row tint.

**Changes:**

- `iced_graphics/src/text.rs`: `align` keeps the relayout right to left
  text needs when it clears a single line's alignment, so the line is
  laid out in its own width rather than the unbounded one, where
  cosmic-text starts right to left lines at the right edge. Italic text
  in a family with no italic or oblique face, such as the bundled Roboto
  Flex, has its upright glyphs slanted, where it showed upright before.

- `iced_graphics/src/text/paragraph.rs`: `grapheme_position` finds the
  grapheme's glyph by its byte offset (glyphs are in visual order) and
  measures a right to left glyph from its right edge; past the end of the
  text it uses the logically last glyph.
- `iced_graphics/src/text/editor.rs`: the text editor's caret is placed
  by the glyphs' own positions, on the side of a change in direction it
  leans to, and a selection is drawn over the selected characters where
  they show. A click goes to the nearer side of the character under the
  pointer. A drag selects what it goes over; where the text changes
  direction it also takes in the rest of the stretch it started in, so
  the selection shows as one block. Left and Right, alone or a word at a
  time, move the way they point through text of either direction and go
  on in reading order past a line's edge; with a selection, Left on a
  right to left line goes to its end. A letter typed beside a word in
  the other direction goes where the caret shows. A selection that goes
  on past a line's end reaches the edge that line ends at, and an empty
  line in it is highlighted across, so a selection over several lines
  shows as one block.
- `iced_widget/src/text_input.rs`: a selection is drawn from its leftmost
  to its rightmost edge, since in right to left text its logical start is
  on the right; in text that starts right to left, Left and Right are
  swapped so the cursor moves the way the arrow points; a press left of
  such text puts the cursor at its end, which is on the left; and the
  cursor of an empty field goes by the value, not the placeholder, so in
  a right aligned field it sits at the right edge.
- `iced_widget/src/text_input.rs` also takes a `placeholder_align`, so
  a search box's placeholder can sit on the interface's side while an
  empty field's cursor follows the language typed in.
- `iced_widget/src/pick_list.rs` and `src/overlay/menu.rs`: a
  `right_to_left` option puts a pick list's text and its menu's options
  on the right and the handle on the left. The text is measured and
  drawn from its left edge, since right aligned text laid out wider than
  itself is misplaced.
- `iced_widget/src/tooltip.rs`: a tooltip is not shown while its content
  shows an overlay of its own, so a tooltip on a drop-down no longer
  covers the drop-down's open menu; and operations reach a shown
  tooltip's content, so tests can find its text.

- `iced_widget/src/scrollable.rs`: a change of modifier keys ends the
  scroll transaction, in which a scrollable just scrolled keeps wheel
  events from its content, so Ctrl and the wheel reach a view that zooms
  with them.

- `iced_widget/src/text_editor.rs`: a text editor draws its selection
  whether or not it is focused; the caret still shows only while it is.
- `iced_widget/src/text_editor.rs` also takes an `align_x`, as a text
  input does, for every line and the placeholder; without it each line
  starts on the side its text reads from, as before. iced's `Editor`
  trait has no alignment, so the widget sets it with `Editor::align` in
  `iced_graphics/src/text/editor.rs`. There the caret of an empty line is
  where its text will go, and in aligned text Up and Down keep to the
  caret's place across the line, not to its count of characters.
- `iced_widget/src/text_editor.rs` takes four more things an app can ask
  for, and is as before without them. `compose_in_place` shows text an
  input method is still composing where it goes in the text, in the
  text's font and underlined, and not in iced's box over the line; the
  app's `Content` has it only once it is done. `underline` picks the
  highlights to underline, as iced's `Format` has no underline: 0.1 of
  the text's size below the line the letters stand on, 0.05 thick.
  `grow_width` makes the editor as wide as its text, up to where it
  wraps, and `tab_width` sets how many spaces wide a tab is.

- `iced_widget/src/markdown.rs`: each piece of parsed text keeps the
  bytes of the Markdown it came from, and each line of a code block
  keeps its own when the code is written as it shows. `Text::sources`
  lists the pieces with their styles and links, `Text::range` gives the
  bytes a paragraph covers, and `Row::cells` gives a table row's cells,
  so prev can map a caret in the drawn text to the Markdown and back.
  An empty cell or list item gets an empty paragraph where its text
  would go. Text before a picture in a paragraph or heading shows above
  it, and text after it starts a new paragraph. Link text is underlined
  as well as colored.
- `iced_widget/src/table.rs`: a table's `Style` can give its header row
  a background and the whole table a border, which `Table::style` sets.
  `shrink_columns` keeps every column as wide as its widest cell, the
  first one too, and a cell that fills takes its column's width. The
  Markdown tables use them, as a first column that fills would be
  endless in a horizontal scrollable.

The full diffs are `iced_graphics-rtl.patch`, `iced_widget-rtl.patch`,
`iced_widget-tooltip.patch`, `iced_widget-scrollable.patch`,
`iced_widget-selection.patch`, `iced_widget-markdown.patch`,
`iced_widget-table.patch` and, on top of those, `text_editor.patch`
(`diff -ruN` of `src/` against the crates.io releases). Tests in
`src/font.rs` check the cursor positions and that right to left text
stays within its width however it is aligned, and `tests/text_editor.rs`
checks the text editor.

**Updating:** when iced updates, re-apply the patches to the new versions,
or drop the vendored copies once iced does all of this itself.


## iced_wgpu 0.14.0

Copied from crates.io. License: MIT (see the crate's `Cargo.toml`).

**Why:** iced draws on the CPU instead when the GPU compositor cannot be
made, but a GPU whose device is made and whose window surface then
cannot be set up made wgpu panic on the first frame instead ("Invalid
surface"). It did so on Windows on ARM with no usable GPU, and the same
could happen with any driver that offers a device it cannot present
with.

Also, a window wider or taller than 2048 pixels made wgpu panic on a
Raspberry Pi 5 ("`Surface` width and height must be within the maximum
supported texture size"). iced asks for wgpu's default limits, whose
textures go to 8192 pixels; the Pi 5's GPU goes to 7680, so the device
fell back to wgpu's lowest limits, whose textures stop at 2048.

Also, on Wayland the surface presented in FIFO mode, so a frame drawn at
a size the compositor had just given waited for its next refresh, and a
window being resized on Hyprland showed its last frame against the moved
edge in the meantime (see winit below).

Also, every app crashed at start on RISC-V, and on PCs from before about
2012, when Mesa's software Vulkan driver drew it: the shader that reads a
gradient's colors used `unpack2x16float`, which wgpu refuses there
without half floats in hardware.

**Changes:**

- `src/window/compositor.rs`: once the device is made, the compositor
  sets up the window's surface once, with the format, present mode and
  alpha mode it chose, and on an error returns `IncompatibleSurface`, so
  iced falls back to drawing on the CPU.
- `src/window/compositor.rs`: the device asks for the largest textures
  the GPU has, with either set of limits. A window larger than even
  those gets a surface of that size, and is drawn as far as its frame
  reaches, instead of panicking.
- `src/window/compositor.rs`: on Android the device also asks for the limits
  of OpenGL ES 3.0. Neither other set fits a GPU that can't compute, so iced
  drew on the CPU there, in Android 11's emulator for one, and showed no
  video. The log tells which driver is ready, or why none is.
- `src/window/compositor.rs`: on Android Vulkan is left out when it has no
  usable driver. It took the window all the same, so OpenGL could not have it
  and iced drew on the CPU.
- `src/window/compositor.rs`: a driver that refuses one of iced's shaders
  leaves the drawing to the CPU, where it ended the app.
- `src/shader/blit.wgsl`: it works out its corners as the other shaders do.
  The emulator's OpenGL refused the struct of one field it had, and drew
  nothing from its table of corners.
- `src/triangle.rs`: canvas shapes are resolved whole. OpenGL copied only
  what the last clip let through, so a shape that moved left pieces behind.
- `Cargo.toml`: text is drawn by the copy of cryoglyph below.
- `src/window/compositor.rs`: on Wayland, unless `ICED_PRESENT_MODE`
  says otherwise, the surface presents in mailbox mode when it can. The
  compositor's frame callbacks still pace drawing, so this only lets a
  frame drawn out of turn, such as one at a new size, show at once.
- `src/shader/color.wgsl`: gradients' half floats are read with integer
  arithmetic, which gives the same value for every finite half float.

Not changed: `Renderer::screenshot` still makes a texture as large as
the whole window, so iced's `window::screenshot` of a window larger than
the GPU's largest texture would still panic. prev, plaa and triib do not
call it.

The full diff is `iced_wgpu.patch`.

**Tested:** `libGLESv2.so` of the Android emulator's `gles_swiftshader` also
runs on Linux, where it shows what Android 11's emulator draws.

**Updating:** re-apply it to the new version, or drop the copy once iced
falls back on a surface it cannot set up, asks for the GPU's texture
size and reads gradients without `unpack2x16float`.


## cosmic-text 0.15.0

Copied from crates.io, without its fonts, tests and benches. License: MIT or
Apache-2.0. An app needs its line only for what is below.

**Why:** where a line wraps after several spaces, cosmic-text leaves out one
of them and counts the others, so a centered or right-aligned line sat
further left than in a PDF or a browser.

- `src/shape.rs`: the spaces a wrapped line ends in hang over its edge. Where
  lines wrap, how wide they say they are and text on its own side are as
  before.

The full diff is `cosmic-text.patch`.

**Updating:** re-apply it. 0.19 has the same code.


## cryoglyph 0.1.0

Copied from crates.io. License: MIT, Apache-2.0 or Zlib. `iced_wgpu` takes
this copy by its path, so an app needs no line for it.

**Why:** the Android emulator's OpenGL reads `0xff000000` in a shader as
`0x7fffffff`, so text showed at half its strength. And the OpenGL of an
Android desktop, ANGLE, refused the text's fragment shader for an
`invariant` position, so an app showed an empty window and stopped.

- `src/shader.wgsl`: the color's highest byte is read without that number.
- `src/shader.wgsl`: the fragment shader takes only what it reads, without
  the position.

The full diff is `cryoglyph.patch`.

**Updating:** re-apply it, or drop the copy once iced has its own fix.


## winit 0.30.13

From crates.io with changes from prev, plaa and this repository. License:
Apache-2.0 (see `winit/LICENSE`).

**Why:** X11 and Wayland tell every client which of the keymap's layouts
is active, but winit keeps it to itself. `src/input.rs` reads it to set
the side an empty text field starts on.

**Changes used here:**

- `src/platform_impl/linux/common/xkb/state.rs`: the XKB state keeps the
  keymap it was made from, and whenever the active layout changes (and
  when the state is made) it looks up what that layout types on the
  three letter rows.
- `src/platform/keyboard_layout.rs` (new): `letters()` returns those
  letters; `src/input.rs` tells the layout's direction from their script,
  so it needs no list of layout names.
- `src/platform_impl/linux/wayland/window/mod.rs` and
  `event_loop/mod.rs`: when `request_inner_size` changes a floating
  window's size at once, the event loop sends `Resized` with the new size
  before the window's next redraw, as it does after the compositor
  configures the window. iced throws away the size `request_inner_size`
  returns and draws at the size `Resized` gave it, so a window an app
  resized itself showed its old frame stretched to the new size (seen
  under labwc on Raspberry Pi OS).
- `src/platform_impl/linux/wayland/event_loop/mod.rs`: a window the
  compositor has just resized redraws at once, without waiting for the
  callback of its last frame. Hyprland moves an edge being dragged at
  once and shows the window's last frame against it until a frame at the
  new size comes, so whatever sits at the far side jumped back and forth;
  the wait held that frame back by up to a refresh. iced_wgpu's mailbox
  mode above keeps the driver from holding it back instead.
- `src/platform_impl/macos/window_delegate.rs` and `ffi.rs`: `set_blur`
  does nothing. It called `CGSSetWindowBackgroundBlurRadius` and
  `CGSMainConnectionID`, private functions that Apple's guidelines (2.5.1)
  don't allow in the Mac App Store. An app that asks for a blurred
  window gets one without the blur.
- `src/platform_impl/ios/scene.rs` (new), called from `event_loop.rs` and
  `window.rs`: windows go to UIKit's scene as it connects, as they show
  only there in an app with `UIApplicationSceneManifest` in its
  Info.plist. iOS 27 does not launch an app built with its SDK without
  that life cycle.
- `src/platform_impl/ios/view.rs`: a window sends its size again when the
  safe area changes, so an app lays itself out anew.
- `src/platform_impl/ios/window.rs`, `event_loop.rs` and `view.rs`: apps
  learn whether iOS is light or dark, also as it changes. winit gave no
  theme there.
- `src/platform_impl/ios/view.rs` and `window.rs`: an app sets the kind of
  keyboard and what its Enter key says, a password field keeps what is typed
  from the keyboard, and Cut, Copy, Paste and Select all, from iOS's menu or a
  keyboard's Command, come as the shortcuts iced's fields know. winit's view
  had none of it.
- `src/platform_impl/ios/keys.rs` and `pointer.rs` (new), called from
  `view.rs`, `view_controller.rs`, `window.rs` and `event_loop.rs`: an iPad's
  keyboard, mouse and trackpad. winit had only the letters typed in a text
  field, and a mouse was a finger. Where no field has the focus the view
  controller takes the keys, as it brings up no keyboard. UIKit types the
  letters in a field, for the accents and languages it knows.
- `src/platform_impl/ios/composing.rs` (new), `view.rs`, `window.rs` and
  `keys.rs`: text that a keyboard composes, such as Japanese, comes as
  `Ime::Preedit` while it is written. winit's view took only finished
  letters, so nothing showed before. The view is a `UITextInput`, and
  autocorrect, smart quotes and suggestions in the text are off.
- `src/platform_impl/ios/view_controller.rs`: the status bar goes on an
  iPhone on its side, as UIKit has it, and an app can set the bars and the
  ways up through the window's view controller, as iced keeps winit's
  window to itself.
- `src/platform_impl/android/mod.rs`: what an app sends its event loop
  reaches it while another app shows too, so a player that plays on there
  hears its notification's buttons. winit kept it until the app was back.
- `src/platform_impl/android/mod.rs` and `src/platform/android.rs`: the
  window's size is what the activity's `surfaceChanged` gives to
  `set_surface_size`. Up to Android 11 the native window can keep the size
  from before a turn of the phone, and the picture stayed stretched until
  the next touch. Two more pictures follow each new size, as OpenGL can
  still draw the first one at the old size.
- `src/platform_impl/android/mod.rs` and `src/platform/android.rs`: the
  screen's density is what the activity's configuration gives to
  `set_density`. android-activity keeps to the one the activity began with,
  so an app kept its old size when the person changed Android's display size
  while it ran, and winit told of a new scale only when there was none.
- `src/platform_impl/android/mod.rs`: a window is drawn from the activity's
  start to its stop, rather than only while it is resumed. In picture in
  picture, and beside another app, it is paused and still seen.
- `src/platform_impl/android/pointer.rs` (new), `keycodes.rs` and `mod.rs`: a
  key comes with the modifiers held, and a mouse and a touchpad are no
  fingers. Android shows a touchpad's scroll and pinch as fingers on the
  screen, and ends the hovering just before a press. Ctrl with a letter, the
  number pad without its lock, and a letter that takes no such accent typed
  nothing or the wrong thing.
- `src/platform/mod.rs`: Android and iOS tell a key without its modifiers, as
  the others do.
- `Cargo.toml`, `src/platform_impl/macos/view.rs` and `cursor.rs`: the
  feature `macos-public-api`, off by default, leaves out undocumented
  AppKit methods. Without `_wantsKeyDownForEvent:`, winit may not see
  Ctrl-Tab and Ctrl-Esc. The zoom and diagonal resize cursors are macOS
  15's public ones, and the arrow before it; the help, busy, move and
  cell cursors are the arrow.

- `src/platform_impl/linux/wayland/seat/pointer/gestures.rs` and
  `src/platform_impl/linux/x11/gestures.rs` (new): two fingers on a trackpad
  pinch and turn on Linux, on X11 from XInput 2.4 (X.Org server 21.1).
- `src/platform_impl/windows/event_loop.rs`: a trackpad's pinch, which
  Windows sends as a wheel with a Ctrl that no key holds, is a pinch and no
  longer a scroll. Windows does not tell apps on the desktop of a turn.
- `src/platform_impl/macos/view.rs`: a pinch's steps are each against the
  step before, as on the others. AppKit's add up over the pinch, so out and
  back in did not end at the size it began at.
- `src/platform_impl/ios/frame_clock.rs` (new): redraws come in step with the
  screen at the rate it has, up to 120 a second, and iced's layer has three
  drawables, so a frame seldom waits for the one before.

The copy also has prev's macOS changes, described in prev's
`vendor/PATCHES.md`. Files to open and drags act only when an app sets
their hooks; the menu bar, cursor and appearance fixes apply to every
iced app on macOS. The full diff is `winit.patch`.

## Screen readers: iced_winit, iced_widget, winit and accesskit_android

**Why:** iced tells screen readers nothing.

- `iced_winit/src/reader.rs` (new), called from `lib.rs`: each window tells
  AccessKit what it last drew, found by `scramble-spoken`'s `Listener`, and
  does what a screen reader's user asks. On Android it follows the app to a
  new activity, as Android starts one when the phone's colors change.
- `iced_widget`: `operate` of the button, checkbox, toggler, radio, sliders,
  progress bar, pick list, menu, text input, text editor, rich text and
  tooltip says what each is with `scramble_spoken::tell`. Other operations see
  no difference.
- `winit/src/platform_impl/android/mod.rs`: a finger exploring for a screen
  reader goes on to the window's view, where AccessKit answers it.

- `accesskit_android/src/inject.rs`: before Android 10 its class, loaded from
  memory with no parent loader, found none of Android's own classes, which
  ended the app; the parent is now Android's loader. A view can't be asked for
  its delegate there either. `iced_winit` takes this copy by its path, so an
  app needs no line for it.
- `accesskit_android/src/node.rs`, `inject.rs` and `util.rs`: places are those
  of the window, as on a desktop the view starts below the title bar.

**Updating:** put the same calls in the new version, or drop them once iced
has its own accessibility support.

## Pinching

iced has no event for a pinch, so `src/pinch.rs` sends each step as a scroll
by next to nothing. Down it is the factor and to the side the turn, in
radians, each times 2 to the power of -100, in pixels.

- `iced_winit/src/conversion.rs`: winit's `PinchGesture` and
  `RotationGesture`, from a trackpad, become such scrolls.
- `iced_widget/src/scrollable.rs`: a scrollable gives it to its content also
  while it keeps other scrolls to itself, and does not scroll by it.
- `iced_winit/src/lib.rs`: of several fingers' events that come at once, each
  comes with the cursor where its own finger is. All of them had the last
  one's place.

## Scrolling

`iced_winit/src/conversion.rs`: a trackpad's scroll is in the units of widgets,
as the cursor's place is. In the screen's pixels it went twice as far as the
fingers on a screen with a scale of 2.

## smithay-clipboard 0.7.3

prev's copy, from crates.io. License: MIT (see `smithay-clipboard/LICENSE`).
Without it an app has no files dropped on it, and starts no drags, on Wayland.

- `src/dnd.rs` (new) and `src/state.rs`: drags both ways, reported to the
  handler set with `smithay_clipboard::dnd::set_drag_handler`. winit 0.30 has
  none on Wayland, and Hyprland tells only the first `wl_data_device` a client
  makes, which is this one.
- `src/lib.rs`: all the clipboards of a display share one worker, which
  `smithay_clipboard::shutdown` stops, to be called just before an app exits.
  iced makes one per window, and an offer in flight as a window's went away
  ended the connection, and the app.

The full diff is `smithay-clipboard-dnd.patch`.

## Android: iced_winit 0.14.1 and iced_widget

`iced_winit` is a copy of the crates.io release with its `src/` from
[Santuzius/iced](https://github.com/Santuzius/iced/tree/android-0.14),
branch `android-0.14`, commit e8c6543c, which runs iced's winit shell on
Android: the window comes and goes with the app, touches and the soft
keyboard work, and the default fonts load with the first compositor. The
same branch's changes to `iced_widget` are applied to the copy here:
swipes scroll on past the finger and over buttons, a long press selects a
word or opens a tooltip, and a pick list opens as the finger lifts. Back
counts once for each press, also on Android 16, which tells of it twice.
Everything is MIT, as iced is.

`src/mobile/android` has parts of the same author's
[iced_android](https://github.com/Santuzius/iced_android) v0.1.2, MIT,
written anew in Rust where that has Java: the keyboard, clipboard, insets,
system theme and fonts. Its license is beside them. Apps still take the
author's fork of `android-activity`, which lets an app outlive its activity.

On both, `src/conversion.rs` says when a finger or a mouse's button goes down
or up, for the app's menu and the keyboard, and on Android `src/window.rs`
passes on the pointer's shape.

On iOS, `iced_winit/src/conversion.rs` names Enter, Tab and Space, which
the keyboard on the screen types as characters. It also asks for no size, as
winit makes a window of the size asked for in a corner of the screen. `src/clipboard.rs` uses
iOS's clipboard, which `window_clipboard` leaves out, and `src/window.rs` shows
the keyboard again as on Android. `iced_widget/src/ime_context.rs` tells when a
field with the focus was drawn, for the kind of keyboard. Its `set` and
`show_menu` are public, for the text fields of an app's own. `src/lib.rs` sets
the time of the next redraw as a window draws: UIKit draws after winit's
`AboutToWait`, so iced set it only once something else woke the app.
