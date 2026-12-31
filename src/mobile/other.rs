use std::borrow::Cow;
use std::future::{Future, ready};

use super::{Choice, Enter, File, Permission, Photos, Screen, Typing};

const NOT_HERE: &str = "only Android has this";

pub fn dress(_: Screen) -> bool {
    false
}

pub fn keep_screen_on() {}

pub fn set_field(_: Typing, _: Enter) {}

pub fn open(address: &str, write: bool) -> std::io::Result<std::fs::File> {
    if write {
        std::fs::File::create(address)
    } else {
        std::fs::File::open(address)
    }
}

pub fn save_png(_address: &str, _to: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        NOT_HERE,
    ))
}

pub fn extension(_media_type: &str) -> Option<String> {
    None
}

/// The system's fonts, for the text the app's own lack. Give them to iced as it starts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    Vec::new()
}

pub fn accent_color() -> Option<(u8, u8, u8)> {
    None
}

pub fn animations_enabled() -> Option<bool> {
    None
}

pub fn open_link(_: &str) -> Result<(), String> {
    Err(NOT_HERE.to_owned())
}

/// What Back does where there is nothing left to close: the app goes on behind the home screen.
pub fn move_to_background() {}

/// `types` are media types such as `application/pdf` and `image/*`. No files mean that the person chose none.
pub fn pick_files(
    _types: &[&str],
    _several: bool,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    ready(Err(NOT_HERE.to_owned()))
}

pub fn pick_photos(
    _photos: Photos,
    _several: bool,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    ready(Err(NOT_HERE.to_owned()))
}

/// Asks first whether to choose from the photos or the files.
pub fn pick_photos_or_files(
    _photos: Photos,
    _types: &[&str],
    _several: bool,
    _choice: Choice<'_>,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    ready(Err(NOT_HERE.to_owned()))
}

/// Asks where to save, for [`File::write`]. `None` means that the person chose nowhere.
pub fn create_file(
    _name: &str,
    _media_type: &str,
) -> impl Future<Output = Result<Option<File>, String>> + Send + use<> {
    ready(Err(NOT_HERE.to_owned()))
}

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
