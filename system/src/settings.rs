//! An app's settings in one TOML file that lists them all.

use std::io::{Error, ErrorKind};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Each with the words of the system or of TOML, for the app to put in its own.
#[derive(Debug)]
pub enum Failure {
    Io(Error),
    Invalid(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Invalid(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for Failure {}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Io(error)
    }
}

/// The defaults where there is no file yet.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> Result<T, Failure> {
    let text = match std::fs::read_to_string(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(T::default()),
        text => text?,
    };
    parsed(&text)
}

/// As [`load`], and writes the file where it is new or lacks a setting. A new file takes over what `older` has.
/// The error beside the settings tells why the file was not written: the settings hold all the same.
pub fn load_or_create<T: DeserializeOwned + Serialize + Default>(
    path: &Path,
    older: Option<&Path>,
) -> Result<(T, Option<Error>), Failure> {
    load_changed(path, older, |_, _| ())
}

/// As [`load_or_create`], with `change` for settings from before others existed. It is told which names the file had.
pub fn load_changed<T: DeserializeOwned + Serialize + Default>(
    path: &Path,
    older: Option<&Path>,
    change: impl FnOnce(&mut T, &dyn Fn(&str) -> bool),
) -> Result<(T, Option<Error>), Failure> {
    let from = older.filter(|_| !path.exists()).unwrap_or(path);
    let mut settings: T = load(from)?;
    let present: toml::Table = load(from)?;
    change(&mut settings, &|name| present.contains_key(name));
    let whole = from == path
        && path.exists()
        && toml::Table::try_from(&settings)
            .is_ok_and(|all| all.keys().all(|key| present.contains_key(key)));
    let unsaved = if whole {
        None
    } else {
        save(path, &settings).err()
    };
    Ok((settings, unsaved))
}

pub fn save(path: &Path, settings: &impl Serialize) -> std::io::Result<()> {
    let text = toml::to_string(settings).map_err(Error::other)?;
    crate::atomic::write_in_folder(path, text.as_bytes())
}

/// Keeps a file that could not be read as `name.toml.invalid`, before a new one is saved over it.
pub fn set_aside(path: &Path) -> std::io::Result<()> {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".invalid");
    match std::fs::rename(path, aside) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn parsed<T: DeserializeOwned>(text: &str) -> Result<T, Failure> {
    toml::from_str(text).map_err(|error| Failure::Invalid(error.to_string()))
}

macro_rules! under {
    ($name:ident, $home:ident, $words:literal) => {
        #[doc = $words]
        pub mod $name {
            use std::path::{Path, PathBuf};

            use serde::{Deserialize, Deserializer, Serializer};

            use crate::folders::{abbreviate_home, expand_home, $home};

            pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
                let shown = abbreviate_home(path, $home().as_deref());
                serializer.serialize_str(&shown.to_string_lossy())
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(
                deserializer: D,
            ) -> Result<PathBuf, D::Error> {
                let path = PathBuf::deserialize(deserializer)?;
                Ok(expand_home(&path, $home().as_deref()))
            }
        }
    };
}

under!(
    home_path,
    home,
    "`#[serde(with = \"home_path\")]` writes a path with `~` for [`home`](crate::folders::home)."
);
under!(
    user_home_path,
    user_home,
    "As [`home_path`], for [`user_home`](crate::folders::user_home), the person's also in a Mac's sandbox."
);

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(default, rename_all = "kebab-case")]
    struct Sample {
        dark: bool,
        accent_color: Option<String>,
        #[serde(with = "home_path")]
        folder: PathBuf,
        #[serde(with = "user_home_path")]
        sounds: PathBuf,
    }

    impl Default for Sample {
        fn default() -> Self {
            Self {
                dark: false,
                accent_color: None,
                folder: "/folder".into(),
                sounds: "/sounds".into(),
            }
        }
    }

    #[test]
    fn a_new_file_lists_every_setting_and_takes_over_the_older_one() {
        let folder = tempfile::tempdir().unwrap();
        let (path, older) = (folder.path().join("new/a.toml"), folder.path().join("old"));
        fs::write(&older, "dark = true\nfuture = 3\n").unwrap();
        let (loaded, unsaved): (Sample, _) = load_or_create(&path, Some(&older)).unwrap();
        assert!(unsaved.is_none());
        assert!(loaded.dark);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "dark = true\nfolder = \"/folder\"\nsounds = \"/sounds\"\n"
        );
        fs::write(&older, "dark = false\n").unwrap();
        let (loaded, unsaved): (Sample, _) = load_or_create(&path, Some(&older)).unwrap();
        assert!(unsaved.is_none());
        assert!(loaded.dark);
        assert_eq!(load::<Sample>(&path).unwrap(), loaded);
    }

    #[test]
    fn a_file_that_lists_all_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.toml");
        let text = "# Mine\ndark = true\nfolder = \"/a\"\nsounds = \"/b\"\n";
        fs::write(&path, text).unwrap();
        assert!(load_or_create::<Sample>(&path, None).unwrap().0.dark);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn settings_hold_where_the_file_can_not_be_written() {
        let folder = tempfile::tempdir().unwrap();
        let older = folder.path().join("old");
        fs::write(&older, "dark = true\n").unwrap();
        let path = older.join("a.toml");
        let (loaded, unsaved) = load_or_create::<Sample>(&path, Some(&older)).unwrap();
        assert!(loaded.dark);
        assert!(unsaved.is_some());
    }

    #[test]
    fn older_settings_give_newer_ones_their_first_value() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.toml");
        fs::write(&path, "folder = \"/a\"\n").unwrap();
        let split = |settings: &mut Sample, had: &dyn Fn(&str) -> bool| {
            if had("folder") && !had("sounds") {
                settings.sounds = settings.folder.clone();
            }
        };
        let (loaded, _) = load_changed(&path, None, split).unwrap();
        assert_eq!(loaded.sounds, Path::new("/a"));
        assert_eq!(load::<Sample>(&path).unwrap(), loaded);
    }

    #[test]
    fn a_file_with_a_mistake_is_an_error_and_can_be_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.toml");
        assert_eq!(load::<Sample>(&path).unwrap(), Sample::default());
        set_aside(&path).unwrap();
        fs::write(&path, "dark = \"yes\"\n").unwrap();
        let mistake = load_or_create::<Sample>(&path, None);
        assert!(matches!(mistake, Err(Failure::Invalid(why)) if why.contains("dark")));
        set_aside(&path).unwrap();
        assert!(!path.exists());
        assert!(folder.path().join("a.toml.invalid").exists());
    }

    #[test]
    fn paths_under_home_use_a_tilde() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.toml");
        let home = crate::folders::home().unwrap();
        let settings = Sample {
            folder: home.join("Pictures").join("a"),
            sounds: home.join("Music"),
            ..Sample::default()
        };
        save(&path, &settings).unwrap();
        let written: toml::Table = load(&path).unwrap();
        let shown = Path::new("~").join("Pictures").join("a");
        assert_eq!(written["folder"].as_str(), shown.to_str());
        assert_eq!(load::<Sample>(&path).unwrap(), settings);
    }
}
