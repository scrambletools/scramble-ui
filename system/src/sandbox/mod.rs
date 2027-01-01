//! Access to what the person chose, which a phone and the Mac App Store's sandbox take back as the app quits.

#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(all(target_os = "android", feature = "java"), path = "android.rs")]
#[cfg_attr(
    not(any(
        target_os = "ios",
        target_os = "macos",
        all(target_os = "android", feature = "java")
    )),
    path = "none.rs"
)]
#[allow(unsafe_code)]
mod platform;

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::{App, atomic};

/// Whether the app runs in the App Sandbox of a Mac.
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

/// Whether the app loses what the person chose as it quits.
fn access_ends() -> bool {
    cfg!(target_os = "ios") || active()
}

/// What gives the app a file or folder again after it quits. `None` on a computer outside the sandbox, where the path is enough, and for what a phone gives only for now.
///
/// Keep a new one each time the person opens the file, as it may have moved.
pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
    platform::bookmark(path)
}

/// Takes up the access [`bookmark`] keeps, until the app quits, and says where the file is now. It may wait for the disk.
pub fn regain(bookmark: &[u8]) -> Option<PathBuf> {
    platform::regain(bookmark)
}

/// Lets go of a file the app forgets. Android keeps access to a limited number, and drops the oldest.
pub fn let_go(bookmark: &[u8]) {
    platform::let_go(bookmark);
}

/// Keeps a folder the person just chose, under a name such as its setting's, in place of the one before.
pub fn keep_folder(app: &App, name: &str, folder: &Path) -> io::Result<()> {
    if !access_ends() {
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

/// Where the folder kept under `name` is now, as the person may have moved it.
pub fn kept_folder(app: &App, name: &str) -> Option<PathBuf> {
    regain(&fs::read(kept(app)?.join(file_name(name))).ok()?)
}

/// Takes up the folders kept; call it as the app starts, before it saves to one.
pub fn regain_folders(app: &App) {
    if !access_ends() {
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
        let_go(b"book");
        let app = App::new("scramble-system-test", false);
        keep_folder(&app, "recordings", Path::new("/tmp")).unwrap();
        assert!(!kept(&app).unwrap().exists());
        assert_eq!(kept_folder(&app, "recordings"), None);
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
        assert_eq!(kept_folder(&app, "recordings").unwrap(), folder);
        forget_folder(&app, "recordings").unwrap();
        forget_folder(&app, "recordings").unwrap();
        assert!(keep_folder(&app, "recordings", alone.parent().unwrap()).is_err());

        let (here, there) = (folder.join("here.txt"), folder.join("there.txt"));
        fs::write(&here, "moved").unwrap();
        let kept = bookmark(&here).unwrap();
        assert_eq!(regain(&kept).unwrap(), here);
        fs::rename(&here, &there).unwrap();
        assert_eq!(regain(&kept).unwrap(), there);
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
