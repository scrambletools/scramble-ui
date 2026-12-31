use std::borrow::Cow;

use iced::Subscription;

use super::{Enter, Event, Screen, Typing};

pub fn dress(_: Screen) -> bool {
    false
}

pub fn set_field(_: Typing, _: Enter) {}

/// The system's fonts, for the text the app's own lack. Give them to iced as it starts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    Vec::new()
}

/// Which way of writing the letters that Chinese and Japanese share is shown, on an iPhone.
pub fn prefer_languages(_: &[String]) {}

pub fn window() -> Subscription<Event> {
    Subscription::none()
}

/// What Back does where there is nothing left to close: the app goes on behind the home screen.
pub fn move_to_background() {}
