//! Files written whole: a new one beside the old, through to the disk, then renamed over it.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static COUNT: AtomicU32 = AtomicU32::new(0);

/// Readers see the old file or the new one, never part of one. An existing file keeps its permissions.
pub fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    write_as(path, contents, None)
}

/// As [`write`], with the folder made where it is missing.
pub fn write_in_folder(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    write(path, contents)
}

/// As [`write`], for a file only this person may read.
pub fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    let permissions = Some(std::os::unix::fs::PermissionsExt::from_mode(0o600));
    #[cfg(not(unix))]
    let permissions = None;
    write_as(path, contents, permissions)
}

fn write_as(path: &Path, contents: &[u8], permissions: Option<fs::Permissions>) -> io::Result<()> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let permissions =
        permissions.or_else(|| fs::metadata(path).ok().map(|found| found.permissions()));
    let new = beside(path);
    let result = write_new(&new, contents, permissions.clone())
        .and_then(|()| replace(&new, path))
        .and_then(|()| sync_folder(folder));
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    #[cfg(target_os = "macos")]
    if let Err(error) = &result
        && error.kind() == io::ErrorKind::PermissionDenied
    {
        return replacement::write(path, contents, permissions);
    }
    result
}

fn write_new(path: &Path, contents: &[u8], permissions: Option<fs::Permissions>) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mode = permissions.as_ref().map_or(0o644, |kept| kept.mode());
        options.mode(mode & 0o777);
    }
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    file.sync_all()
}

/// The App Sandbox gives an app a file and not what is beside it, so the new one waits in a folder of macOS's.
#[cfg(target_os = "macos")]
mod replacement {
    use std::path::Path;
    use std::{fs, io};

    use objc2_foundation::{
        NSError, NSFileManager, NSFileManagerItemReplacementOptions, NSSearchPathDirectory,
        NSSearchPathDomainMask, NSURL,
    };

    fn failed(error: impl AsRef<NSError>) -> io::Error {
        io::Error::other(error.as_ref().localizedDescription().to_string())
    }

    pub fn write(
        path: &Path,
        contents: &[u8],
        permissions: Option<fs::Permissions>,
    ) -> io::Result<()> {
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let url = NSURL::from_file_path(path).ok_or_else(denied)?;
        let manager = NSFileManager::defaultManager();
        let folder = manager
            .URLForDirectory_inDomain_appropriateForURL_create_error(
                NSSearchPathDirectory::ItemReplacementDirectory,
                NSSearchPathDomainMask::UserDomainMask,
                Some(&url),
                true,
            )
            .map_err(failed)?;
        let folder = folder.to_file_path().ok_or_else(denied)?;
        let result = (|| {
            let new = folder.join(path.file_name().ok_or_else(denied)?);
            super::write_new(&new, contents, permissions)?;
            if fs::rename(&new, path).is_ok() {
                return Ok(());
            }
            let new = NSURL::from_file_path(&new).ok_or_else(denied)?;
            manager
                .replaceItemAtURL_withItemAtURL_backupItemName_options_resultingItemURL_error(
                    &url,
                    &new,
                    None,
                    NSFileManagerItemReplacementOptions::UsingNewMetadataOnly,
                    None,
                )
                .map_err(failed)
        })();
        let _ = fs::remove_dir_all(&folder);
        result
    }
}

#[cfg(not(windows))]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Windows refuses while another program has the file open, often only for a moment.
#[cfg(windows)]
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("{} is open in another program", to.display()),
                ));
            }
            result => return result,
        }
    }
}

#[cfg(unix)]
fn sync_folder(folder: &Path) -> io::Result<()> {
    match fs::File::open(folder) {
        Ok(folder) => folder.sync_all(),
        // macOS may let an app replace a file in a folder it may not open; the rename has happened by then.
        Err(error)
            if cfg!(target_os = "macos") && error.kind() == io::ErrorKind::PermissionDenied =>
        {
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(unix))]
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
}

fn beside(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!(".{name}.{}-{count}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.toml");
        write(&path, b"first").unwrap();
        write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_missing_folder_is_made_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("file.toml");
        assert!(write(&path, b"data").is_err());
        write_in_folder(&path, b"data").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"data");
    }

    #[cfg(unix)]
    #[test]
    fn permissions_are_kept_or_made_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.toml");
        let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        fs::write(&path, b"old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        write(&path, b"new").unwrap();
        assert_eq!(mode(), 0o640);
        write_private(&path, b"secret").unwrap();
        assert_eq!(mode(), 0o600);
        write(&path, b"newer").unwrap();
        assert_eq!(mode(), 0o600);
    }

    #[test]
    fn a_failure_leaves_what_was_there() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::create_dir(&target).unwrap();
        assert!(write(&target, b"data").is_err());
        assert!(target.is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
