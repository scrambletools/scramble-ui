//! Asks the person for files, with the system's own dialogs and pickers, and reads what they chose.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "linux",
        target_os = "macos",
        windows
    )),
    path = "none.rs"
)]
#[allow(unsafe_code)]
mod platform;

mod file;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub use file::File;
#[cfg(target_os = "android")]
pub use platform::activity;
#[cfg(target_os = "ios")]
pub use platform::scene;

type Result<T> = std::result::Result<T, String>;

/// Any file, as an extension of [`Dialog::kind`].
pub const ANY: &str = "*";

/// What the photo library shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Photos {
    Pictures,
    Videos,
    Both,
}

/// The words in the choice between a phone's photos and its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub photos: String,
    pub files: String,
    pub cancel: String,
}

/// A drop-down below the files, which only Linux has room for. Elsewhere `chosen` stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub id: String,
    pub label: String,
    /// The ID and the label of each option.
    pub options: Vec<(String, String)>,
    pub chosen: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub file: File,
    /// The ID of each [`Menu`] and of what was chosen in it.
    pub menus: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Kind {
    name: String,
    extensions: Vec<String>,
    media_types: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Library {
    Only(Photos),
    Or(Photos, Choice),
}

/// Nothing chosen is no error. Each answer may take as long as the person does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[must_use]
#[cfg_attr(
    any(target_os = "android", target_os = "ios", target_family = "wasm"),
    allow(dead_code)
)]
pub struct Dialog {
    title: String,
    kinds: Vec<Kind>,
    folder: Option<PathBuf>,
    menus: Vec<Menu>,
    library: Option<Library>,
    dark: Option<bool>,
}

impl Dialog {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }

    /// Offers files of a kind, and the first kind first. Extensions are in lower case. Media types, such as `image/*`, are for Linux and phones, which know them better.
    pub fn kind(
        mut self,
        name: impl Into<String>,
        extensions: &[&str],
        media_types: &[&str],
    ) -> Self {
        let owned = |texts: &[&str]| texts.iter().map(|&text| text.to_owned()).collect();
        self.kinds.push(Kind {
            name: name.into(),
            extensions: owned(extensions),
            media_types: owned(media_types),
        });
        self
    }

    /// Where it begins. Without one, it begins where the last one ended.
    pub fn folder(mut self, folder: Option<PathBuf>) -> Self {
        self.folder = folder;
        self
    }

    pub fn menus(mut self, menus: Vec<Menu>) -> Self {
        self.menus = menus;
        self
    }

    /// On a phone, shows the photo library in place of the files.
    pub fn photos(mut self, photos: Photos) -> Self {
        self.library = Some(Library::Only(photos));
        self
    }

    /// On a phone, asks first whether to choose from the photo library or the files.
    pub fn photos_or_files(mut self, photos: Photos, choice: Choice) -> Self {
        self.library = Some(Library::Or(photos, choice));
        self
    }

    /// Whether the app is dark, for a phone's choice between photos and files.
    pub fn dark(mut self, dark: bool) -> Self {
        self.dark = Some(dark);
        self
    }

    pub async fn one(self) -> Result<Option<File>> {
        Ok(platform::files(self, false).await?.into_iter().next())
    }

    pub async fn several(self) -> Result<Vec<File>> {
        platform::files(self, true).await
    }

    /// Asks for a folder. Android has none that an app could use by its path.
    pub async fn whole_folder(self) -> Result<Option<PathBuf>> {
        platform::folder(self).await
    }

    /// Asks where to save a file, offering `name`, for [`File::write`]. An iPhone asks nothing: the file goes to the folder of the dialog, or the app's documents, under a name that is free.
    pub async fn save(self, name: &str) -> Result<Option<Saved>> {
        let name = name.to_owned();
        platform::save(self, name).await
    }

    /// The menus as they were before the dialog.
    #[allow(dead_code)]
    fn unchanged(menus: Vec<Menu>) -> Vec<(String, String)> {
        let kept = menus.into_iter().map(|menu| (menu.id, menu.chosen));
        kept.collect()
    }
}

/// Where an iPhone's copies of chosen photos are. An app may empty it as it starts.
pub fn copies() -> PathBuf {
    std::env::temp_dir().join("chosen")
}

struct Handed {
    tell: Option<Box<dyn FnMut(Vec<File>) + Send>>,
    early: Vec<Vec<File>>,
}

static HANDED: Mutex<Handed> = Mutex::new(Handed {
    tell: None,
    early: Vec::new(),
});

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells of the files and links that other apps hand over on a phone, also of those that started this app.
pub fn on_opened(mut tell: impl FnMut(Vec<File>) + Send + 'static) {
    let mut handed = lock(&HANDED);
    for files in std::mem::take(&mut handed.early) {
        tell(files);
    }
    handed.tell = Some(Box::new(tell));
}

#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
fn hand_over(files: Vec<File>) {
    let mut handed = lock(&HANDED);
    match &mut handed.tell {
        Some(tell) => tell(files),
        None => handed.early.push(files),
    }
}

/// The path of a `file:` address, as a desktop's portal and a drop from another app give it.
pub fn path_of(address: &str) -> Option<PathBuf> {
    let rest = address.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let mut plain = Vec::with_capacity(path.len());
    let mut input = path.bytes();
    while let Some(byte) = input.next() {
        plain.push(match byte {
            b'%' => {
                let mut digit = || (input.next()? as char).to_digit(16);
                (digit()? * 16 + digit()?) as u8
            }
            byte => byte,
        });
    }
    path_from(plain)
}

#[cfg(unix)]
fn path_from(bytes: Vec<u8>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into())
}

/// `/C:/a` is `C:/a`.
#[cfg(not(unix))]
fn path_from(bytes: Vec<u8>) -> Option<PathBuf> {
    let path = String::from_utf8(bytes).ok()?;
    let path = match path.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() => &path[1..],
        _ => &path,
    };
    Some(path.into())
}

/// A file on a disk, whose size is looked up.
#[allow(dead_code)]
fn on_disk(path: PathBuf) -> File {
    File {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        size: size(&path),
        path,
        media_type: None,
    }
}

fn size(path: &Path) -> Option<u64> {
    let about = std::fs::metadata(path).ok()?;
    about.is_file().then_some(about.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_gives_its_path() {
        for (address, path) in [
            ("file:///home/me/a%20b", Some("/home/me/a b")),
            ("file://localhost/tmp/x", Some("/tmp/x")),
            ("file:///tmp/%C3%A9t%C3%A9", Some("/tmp/été")),
            ("file:///a/%25%23", Some("/a/%#")),
            ("file://server/share/x", None),
            ("https://example.com/x", None),
            ("file:///bad%zz", None),
            ("file:///bad%4", None),
        ] {
            assert_eq!(path_of(address), path.map(PathBuf::from), "{address}");
        }
        #[cfg(windows)]
        assert_eq!(path_of("file:///C:/a%20b"), Some("C:/a b".into()));
    }

    #[test]
    fn files_that_come_early_are_kept() {
        let file = |name: &str| vec![on_disk(name.into())];
        hand_over(file("a"));
        hand_over(file("b"));
        let (sender, told) = std::sync::mpsc::channel();
        on_opened(move |files| sender.send(files).unwrap());
        hand_over(file("c"));
        let told: Vec<_> = told.try_iter().collect();
        assert_eq!(told, ["a", "b", "c"].map(file));
    }
}
