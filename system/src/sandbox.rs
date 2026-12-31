//! The App Sandbox, asked for as the app runs. Outside it, and on other systems, all of this does nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::{fs, io};

use crate::{App, atomic};

pub fn active() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
}

/// The person's own home folder for `home`, which is inside `~/Library/Containers` in the sandbox.
pub fn outside_container(home: &Path) -> &Path {
    home.ancestors()
        .find(|folder| folder.ends_with("Library/Containers"))
        .and_then(|containers| containers.parent()?.parent())
        .unwrap_or(home)
}

/// What gives the app `path` again after it quits; `None` where nothing is needed or the app has no access itself.
pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
    active().then(|| platform::bookmark(path)).flatten()
}

/// Takes up the access [`bookmark`] keeps, until the app quits, and says where the file is now.
pub fn regain(bookmark: &[u8]) -> Option<PathBuf> {
    // Each one taken up holds on to something of the system's, so once is enough.
    static TAKEN: Mutex<BTreeMap<Vec<u8>, PathBuf>> = Mutex::new(BTreeMap::new());
    if !active() {
        return None;
    }
    let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(path) = taken.get(bookmark) {
        return Some(path.clone());
    }
    let path = platform::regain(bookmark)?;
    taken.insert(bookmark.to_vec(), path.clone());
    Some(path)
}

/// Keeps a folder the person just chose, under a name such as its setting's, in place of the one before.
pub fn keep_folder(app: &App, name: &str, folder: &Path) -> io::Result<()> {
    if !active() {
        return Ok(());
    }
    let bookmark =
        bookmark(folder).ok_or_else(|| io::Error::from(io::ErrorKind::PermissionDenied))?;
    let kept = kept(app).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    atomic::write_in_folder(&kept.join(file_name(name)), &bookmark)
}

pub fn forget_folder(app: &App, name: &str) -> io::Result<()> {
    match kept(app).map(|kept| fs::remove_file(kept.join(file_name(name)))) {
        Some(Err(error)) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Takes up the folders kept; call it as the app starts, before it saves to one.
pub fn regain_folders(app: &App) {
    if !active() {
        return;
    }
    let Some(files) = kept(app).and_then(|kept| fs::read_dir(kept).ok()) else {
        return;
    };
    for file in files.flatten() {
        if fs::read(file.path())
            .ok()
            .and_then(|kept| regain(&kept))
            .is_none()
        {
            eprintln!(
                "{}: could not open the folder kept as {}",
                app.name(),
                file.file_name().to_string_lossy()
            );
        }
    }
}

fn kept(app: &App) -> Option<PathBuf> {
    app.state_dir().map(|folder| folder.join("folders"))
}

/// A plain name as it is, and any other, such as a path, as a number that stays the same.
fn file_name(name: &str) -> String {
    let plain = |character: char| character.is_ascii_alphanumeric() || "-_".contains(character);
    if !name.is_empty() && name.len() <= 100 && name.chars().all(plain) {
        return name.to_owned();
    }
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod platform {
    use std::path::{Path, PathBuf};

    use objc2_foundation::{
        NSData, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
    };

    pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
        NSURL::from_file_path(path)?
            .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                NSURLBookmarkCreationOptions::WithSecurityScope,
                None,
                None,
            )
            .ok()
            .map(|data| data.to_vec())
    }

    pub fn regain(bookmark: &[u8]) -> Option<PathBuf> {
        // SAFETY: no pointer is given for whether the bookmark is stale.
        let url = unsafe {
            NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                &NSData::with_bytes(bookmark),
                NSURLBookmarkResolutionOptions::WithSecurityScope
                    | NSURLBookmarkResolutionOptions::WithoutUI,
                None,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        // SAFETY: the address has a security scope, held until the app quits.
        if !unsafe { url.startAccessingSecurityScopedResource() } {
            return None;
        }
        url.to_file_path()
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use std::path::{Path, PathBuf};

    pub fn bookmark(_path: &Path) -> Option<Vec<u8>> {
        None
    }

    pub fn regain(_bookmark: &[u8]) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_persons_home_is_outside_the_container() {
        for home in ["/Users/me/Library/Containers/run.sample/Data", "/Users/me"] {
            assert_eq!(outside_container(Path::new(home)), Path::new("/Users/me"));
        }
    }

    #[test]
    fn nothing_is_kept_outside_the_sandbox() {
        assert!(!active());
        assert_eq!(bookmark(Path::new("/tmp")), None);
        assert_eq!(regain(b"book"), None);
        let app = App::new("scramble-system-test", false);
        keep_folder(&app, "recordings", Path::new("/tmp")).unwrap();
        assert!(!kept(&app).unwrap().exists());
    }

    /// Runs from `scripts/sandbox.sh`, signed with access to `SAMPLE_FOLDER` and to one file outside it.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "needs the App Sandbox"]
    fn the_sandbox_gives_back_what_was_kept() {
        assert!(active());
        let own = crate::folders::home().unwrap();
        let person = crate::folders::user_home().unwrap();
        assert!(own.starts_with(person.join("Library/Containers")));
        let app = App::new("sample", true);
        assert_eq!(app.runtime_dir().unwrap(), own.join("tmp/sample"));

        let alone = PathBuf::from(std::env::var_os("SAMPLE_FILE").unwrap());
        assert!(fs::write(alone.with_extension("other"), "no").is_err());
        atomic::write(&alone, b"new").unwrap();
        assert_eq!(fs::read(&alone).unwrap(), b"new");

        let folder = PathBuf::from(std::env::var_os("SAMPLE_FOLDER").unwrap());
        keep_folder(&app, "recordings", &folder).unwrap();
        let kept = fs::read(kept(&app).unwrap().join("recordings")).unwrap();
        assert_eq!(regain(&kept).unwrap(), folder);
        regain_folders(&app);
        forget_folder(&app, "recordings").unwrap();
        forget_folder(&app, "recordings").unwrap();
        assert!(keep_folder(&app, "recordings", alone.parent().unwrap()).is_err());
    }

    #[test]
    fn a_kept_folder_has_a_file_name_that_stays() {
        assert_eq!(file_name("recordings"), "recordings");
        assert_eq!(file_name("/Users/me/Notes"), file_name("/Users/me/Notes"));
        assert_ne!(file_name("/Users/me/Notes"), file_name("/Users/me/notes"));
        assert_eq!(file_name(""), "cbf29ce484222325");
        assert_eq!(file_name("../up").len(), 16);
    }
}
