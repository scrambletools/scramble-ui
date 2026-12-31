use std::borrow::Cow;
use std::future::{Future, ready};

use super::{Enter, Permission, Screen, Typing};

const NOT_HERE: &str = "only Android has this";

pub fn dress(_: Screen) -> bool {
    false
}

pub fn keep_screen_on() {}

pub fn set_field(_: Typing, _: Enter) {}

/// The system's fonts, for the text the app's own lack. Give them to iced as it starts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    Vec::new()
}

/// What Back does where there is nothing left to close: the app goes on behind the home screen.
pub fn move_to_background() {}

/// Whether the app has all of `permissions`, such as [`CAMERA`](super::CAMERA).
pub fn allowed(_permissions: &[&str]) -> bool {
    true
}

pub fn permission(_permissions: &[&str]) -> Permission {
    Permission::Allowed
}

/// Asks the person for `permissions`, and says whether the app has them all.
pub fn ask(_permissions: &[&str]) -> impl Future<Output = bool> + Send + use<> {
    ready(true)
}

pub mod secrets {
    use super::NOT_HERE;
    use crate::mobile::Secrets;

    pub fn set(_: &Secrets, _: &str, _: &str) -> Result<(), String> {
        Err(NOT_HERE.to_owned())
    }

    pub fn get(_: &Secrets, _: &str) -> Result<Option<String>, String> {
        Err(NOT_HERE.to_owned())
    }

    pub fn delete(_: &Secrets, _: &str) -> Result<(), String> {
        Err(NOT_HERE.to_owned())
    }
}
