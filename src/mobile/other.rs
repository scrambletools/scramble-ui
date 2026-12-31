use std::borrow::Cow;

use super::{Enter, Screen, Typing};

pub fn dress(_: Screen) -> bool {
    false
}

pub fn set_field(_: Typing, _: Enter) {}

/// The system's fonts, for the text the app's own lack. Give them to iced as it starts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    Vec::new()
}

/// What Back does where there is nothing left to close: the app goes on behind the home screen.
pub fn move_to_background() {}
