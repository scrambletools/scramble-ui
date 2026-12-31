use std::io;
use std::path::{Path, PathBuf};

/// A file the person chose or another app handed over, or a link.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct File {
    /// `content://` on Android, which only [`File::open`] and scramble-media can read.
    pub address: String,
    pub name: Option<String>,
    /// In bytes. The app the file comes from may not know it, or be wrong.
    pub size: Option<u64>,
}

impl File {
    /// The address as scramble-media takes it.
    pub fn path(&self) -> PathBuf {
        PathBuf::from(&self.address)
    }

    pub fn is_link(&self) -> bool {
        ["http://", "https://"]
            .iter()
            .any(|scheme| self.address.starts_with(scheme))
    }

    pub fn open(&self) -> io::Result<std::fs::File> {
        super::platform::open(&self.address, false)
    }

    /// Opens a file from [`create_file`](super::create_file) to write it anew.
    pub fn write(&self) -> io::Result<std::fs::File> {
        super::platform::open(&self.address, true)
    }

    /// Copies the file into `folder` under its own name, for code that needs a path. It can take long: call it off the interface's thread.
    pub fn copy_to(&self, folder: &Path) -> io::Result<PathBuf> {
        let mut from = self.open()?;
        std::fs::create_dir_all(folder)?;
        let name = safe_name(self.name.as_deref().unwrap_or_default());
        let (path, mut to) = create_unused(folder, &name)?;
        if let Err(error) = io::copy(&mut from, &mut to) {
            drop(to);
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    }

    /// Writes a picture into `folder` as a PNG, for code without a decoder for its kind. Android has them for HEIC and AVIF. It can take long, as [`File::copy_to`] does.
    pub fn save_png(&self, folder: &Path) -> io::Result<PathBuf> {
        std::fs::create_dir_all(folder)?;
        let name = safe_name(self.name.as_deref().unwrap_or_default());
        let stem = name.rsplit_once('.').map_or(&*name, |(stem, _)| stem);
        let (path, _) = create_unused(folder, &format!("{stem}.png"))?;
        super::platform::save_png(&self.address, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&path);
        })?;
        Ok(path)
    }
}

/// Another app gives the name, so it must not lead out of the folder.
fn safe_name(name: &str) -> String {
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

fn create_unused(folder: &Path, name: &str) -> io::Result<(PathBuf, std::fs::File)> {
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
    fn copies_never_replace_each_other() {
        let folder = tempfile::tempdir().unwrap();
        let from = folder.path().join("from.txt");
        std::fs::write(&from, "text").unwrap();
        let file = File {
            address: from.to_str().unwrap().to_owned(),
            name: Some("../notes.txt".into()),
            size: Some(4),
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
            address: address.into(),
            name: None,
            size: None,
        };
        assert!(named("https://scramble.tools/a.mp4").is_link());
        assert!(!named("content://media/1").is_link());
    }
}
