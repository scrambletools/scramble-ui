use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};

const UNKNOWN: &str = "application/octet-stream";

/// A file the person chose or another app handed over, or a link.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct File {
    /// Android gives a `content://` address in place of a path, which only [`File::open`] and scramble-media can read.
    pub path: PathBuf,
    pub name: Option<String>,
    /// In bytes. The app the file comes from may not know it, or be wrong.
    pub size: Option<u64>,
    /// Such as `image/heic`, as the app the file comes from has it.
    pub media_type: Option<String>,
}

impl File {
    /// The path as text, such as a link.
    pub fn address(&self) -> Cow<'_, str> {
        self.path.to_string_lossy()
    }

    pub fn is_link(&self) -> bool {
        ["http://", "https://"]
            .iter()
            .any(|scheme| self.address().starts_with(scheme))
    }

    pub fn open(&self) -> io::Result<std::fs::File> {
        #[cfg(target_os = "android")]
        if self.address().starts_with("content://") {
            return super::platform::open(&self.address(), false);
        }
        std::fs::File::open(&self.path)
    }

    /// Opens a file from [`Dialog::save`](super::Dialog::save) to write it anew.
    pub fn write(&self) -> io::Result<std::fs::File> {
        #[cfg(target_os = "android")]
        if self.address().starts_with("content://") {
            return super::platform::open(&self.address(), true);
        }
        std::fs::File::create(&self.path)
    }

    /// Copies the file into `folder` under its own name, for code that needs a path. It can take long: call it off the interface's thread.
    pub fn copy_to(&self, folder: &Path) -> io::Result<PathBuf> {
        let mut from = self.open()?;
        std::fs::create_dir_all(folder)?;
        let (path, mut to) = create_unused(folder, &self.whole_name(extension))?;
        if let Err(error) = io::copy(&mut from, &mut to) {
            drop(to);
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    }

    /// Writes a picture into `folder` as a PNG, for code without a decoder for its kind. Phones have them for HEIC and AVIF, and elsewhere this is an error. It can take long, as [`File::copy_to`] does.
    pub fn save_png(&self, folder: &Path) -> io::Result<PathBuf> {
        std::fs::create_dir_all(folder)?;
        let name = safe_name(self.name.as_deref().unwrap_or_default());
        let stem = parts(&name).0;
        let (path, _) = create_unused(folder, &format!("{stem}.png"))?;
        save_png(self, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })?;
        Ok(path)
    }

    /// Some apps name a file without its extension, which its type then tells.
    fn whole_name(&self, extension: impl FnOnce(&str) -> Option<String>) -> String {
        let name = safe_name(self.name.as_deref().unwrap_or_default());
        if parts(&name).1.is_some() {
            return name;
        }
        let known = self.media_type.as_deref().filter(|kind| *kind != UNKNOWN);
        match known.and_then(extension) {
            Some(extension) => format!("{name}.{extension}"),
            None => name,
        }
    }
}

#[cfg(target_os = "android")]
use super::platform::extension;
#[cfg(any(target_os = "android", target_os = "ios"))]
use super::platform::save_png;

#[cfg(not(target_os = "android"))]
fn extension(_: &str) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn save_png(_: &File, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The name and its extension; the end of "Minutes 3.12" is none.
fn parts(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && (1..=16).contains(&extension.len())
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && !extension.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            (stem, Some(extension))
        }
        _ => (name, None),
    }
}

/// Another app gives the name, so it must not lead out of the folder.
pub(super) fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect();
    match clean.trim() {
        "" | "." | ".." => "file".to_owned(),
        name => shortened(name),
    }
}

/// File systems take names of up to 255 bytes; this leaves room for a number.
fn shortened(name: &str) -> String {
    const MOST: usize = 200;
    if name.len() <= MOST {
        return name.to_owned();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if extension.len() <= 16 => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let mut end = (MOST - extension.len()).min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &stem[..end])
}

pub(super) fn create_unused(folder: &Path, name: &str) -> io::Result<(PathBuf, std::fs::File)> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    let mut number = 1;
    loop {
        let path = if number == 1 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} {number}{extension}"))
        };
        match std::fs::File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_the_folder() {
        for (name, safe) in [
            ("report.pdf", "report.pdf"),
            ("../../shared_prefs/keys.xml", "keys.xml"),
            ("a\\b.txt", "b.txt"),
            ("..", "file"),
            ("folder/", "file"),
            ("", "file"),
            ("a\0\n.png", "a.png"),
        ] {
            assert_eq!(safe_name(name), safe, "{name:?}");
        }
        let long = safe_name(&format!("{}.pdf", "é".repeat(300)));
        assert!(long.len() <= 200 && long.ends_with("é.pdf"), "{long}");
    }

    #[test]
    fn a_name_without_an_extension_gets_that_of_its_type() {
        for (name, media_type, whole) in [
            (Some("notes"), Some("text/plain"), "notes.txt"),
            (Some("Minutes 3.12"), Some("text/plain"), "Minutes 3.12.txt"),
            (Some("notes.md"), Some("text/plain"), "notes.md"),
            (Some("song.mp3"), Some("text/plain"), "song.mp3"),
            (Some("notes"), Some("application/odd"), "notes"),
            (Some("notes"), Some(UNKNOWN), "notes"),
            (Some("notes"), None, "notes"),
            (None, Some("text/plain"), "file.txt"),
        ] {
            let file = File {
                path: "content://a".into(),
                name: name.map(str::to_owned),
                size: None,
                media_type: media_type.map(str::to_owned),
            };
            let extension = |kind: &str| match kind {
                "text/plain" => Some("txt".to_owned()),
                UNKNOWN => Some("bin".to_owned()),
                _ => None,
            };
            assert_eq!(file.whole_name(extension), whole);
        }
    }

    #[test]
    fn copies_never_replace_each_other() {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("from.txt");
        std::fs::write(&from, "text").unwrap();
        let file = File {
            path: from.clone(),
            name: Some("../notes.txt".into()),
            size: Some(4),
            media_type: None,
        };
        let into = folder.path().join("into");
        assert_eq!(file.copy_to(&into).unwrap(), into.join("notes.txt"));
        assert_eq!(file.copy_to(&into).unwrap(), into.join("notes 2.txt"));
        assert_eq!(std::fs::read(into.join("notes 2.txt")).unwrap(), b"text");
        assert!(!folder.path().join("notes.txt").exists());
    }

    #[test]
    fn links_are_told_from_files() {
        let named = |address: &str| File {
            media_type: None,
            path: address.into(),
            name: None,
            size: None,
        };
        assert!(named("https://scramble.tools/a.mp4").is_link());
        assert!(!named("content://media/1").is_link());
    }
}
