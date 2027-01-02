//! What soft keyboards and touch text editing need from text fields beyond iced's input method request (Android support of this fork, not part of upstream iced).
//!
//! - Text around the cursor: keyboards predict, autocorrect and capitalise from it. iced's input method request carries only the cursor rectangle, so `text_input` and `text_editor` record their text here while focused, and the Android glue hands it to the keyboard.
//! - Text menu: a long press in a text field selects a word and asks the platform for its Cut/Copy/Paste menu through [`set_menu_handler`].
#![cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "only Android records the text context")
)]

use crate::core::Point;

use std::sync::{Mutex, OnceLock};

/// At most this many characters on each side; keyboards only look at the last few words, and large logs stay cheap.
const LIMIT: usize = 500;

/// Larger selections are not passed on: their text would be copied for every frame. Keyboards then see no context.
const SELECTION_LIMIT: usize = 10_000;

static CONTEXT: Mutex<Option<Context>> = Mutex::new(None);

/// Text around the cursor or selection of the focused field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Context {
    /// Text before the cursor or selection.
    pub before: String,
    /// The selected text; empty without a selection.
    pub selected: String,
    /// Text after the cursor or selection.
    pub after: String,
    /// Whether Backspace and Delete remove a whole grapheme, e.g. 👍🏽, as in `text_input`, or a single character (Unicode scalar value), as in `text_editor`. Arrow keys always move by graphemes.
    pub deletes_graphemes: bool,
    /// Whether Enter starts a new line, as in `text_editor`.
    pub breaks_lines: bool,
    /// The keyboard's input type for the field, and the action of its Enter key, in the system's own numbers; 0 for the usual ones.
    pub keys: (i32, i32),
}

static RECORDED: OnceLock<fn()> = OnceLock::new();

/// Calls it each time a focused text field recorded its context, which is before [`set_keys`].
pub fn on_recorded(told: fn()) {
    let _ = RECORDED.set(told);
}

/// The last context recorded by a focused text field, if any. Password fields record their masked text.
pub fn get() -> Option<Context> {
    CONTEXT.lock().ok()?.clone()
}

/// For a text field of an app's own too: what the keyboard may know of its text, each time it requests the input method.
pub fn set(
    before: &str,
    selected: &str,
    after: &str,
    deletes_graphemes: bool,
) {
    record(before, selected, after, deletes_graphemes, false);
}

/// As [`set`], for a `text_editor`.
pub(crate) fn set_lines(before: &str, selected: &str, after: &str) {
    record(before, selected, after, false, true);
}

fn record(
    before: &str,
    selected: &str,
    after: &str,
    deletes_graphemes: bool,
    breaks_lines: bool,
) {
    if selected.len() > SELECTION_LIMIT {
        clear();
        return;
    }

    let skip = before.chars().count().saturating_sub(LIMIT);
    let context = Context {
        before: before.chars().skip(skip).collect(),
        selected: selected.to_owned(),
        after: after.chars().take(LIMIT).collect(),
        deletes_graphemes,
        breaks_lines,
        keys: (0, 0),
    };

    if let Ok(mut current) = CONTEXT.lock() {
        *current = Some(context);
    }

    if let Some(told) = RECORDED.get() {
        told();
    }
}

/// Sets [`Context::keys`] of the field that just recorded its text.
pub fn set_keys(input_type: i32, action: i32) {
    if let Ok(mut current) = CONTEXT.lock() {
        current.get_or_insert_default().keys = (input_type, action);
    }
}

pub(crate) fn clear() {
    if let Ok(mut current) = CONTEXT.lock() {
        *current = None;
    }
}

/// Shows the platform's text menu (Cut, Copy, Paste, Select all) at a position in the window, in logical pixels. The second argument tells whether text is selected.
pub type MenuHandler = fn(Point, bool);

static MENU: OnceLock<MenuHandler> = OnceLock::new();

/// Registers the platform's text menu; without one, a long press only selects.
pub fn set_menu_handler(handler: MenuHandler) {
    let _ = MENU.set(handler);
}

/// For a text field of an app's own too: opens the menu set with [`set_menu_handler`].
pub fn show_menu(position: Point, has_selection: bool) {
    if let Some(handler) = MENU.get() {
        handler(position, has_selection);
    }
}

/// How long a finger has to rest on a text field before it selects a word.
pub(crate) const LONG_PRESS: std::time::Duration =
    std::time::Duration::from_millis(500);

/// How far, in logical pixels, a finger may move and still count as resting.
pub(crate) const TOUCH_SLOP: f32 = 8.0;
