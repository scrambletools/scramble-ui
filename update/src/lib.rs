//! Updates from an app's GitHub releases, when the user asks; see docs/UPDATES.md. scramble-ui draws the row in Settings; an app without iced shows the texts itself.

mod apply;
mod install;
mod manifest;
#[cfg(feature = "net")]
mod net;
mod text;
mod windows;

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use apply::{Finished, Restart, finished, run_helper, start};
pub use install::{Install, Kind, Notice, detect, from_store};
pub use manifest::{File, Manifest, Target};
pub use text::{reason, set_language, text};

/// What the app tells the updater about itself.
#[derive(Debug, Clone, Copy)]
pub struct App {
    /// Its name in its releases, its Homebrew cask and its Windows folder, such as "prev".
    pub name: &'static str,
    /// The GitHub repository its releases are published in, as "owner/repo", or the https address of a folder that holds `update.json` and the files it lists.
    pub repo: &'static str,
    pub version: &'static str,
    /// Dev builds never update, or they would install the release over themselves.
    pub production: bool,
    /// The Ed25519 public key its manifests are signed with, in hex.
    pub key: &'static str,
    /// What it ships on macOS.
    pub mac: MacFormat,
    /// The kinds of install it updates itself; the others get a notice.
    pub installs: &'static [Kind],
    /// The command that updates it from the AUR, when `yay -S PACKAGE` isn't it.
    pub arch: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacFormat {
    DiskImage,
    Package,
}

impl App {
    /// Whether it is released on GitHub rather than on its own website.
    pub fn on_github(&self) -> bool {
        !self.repo.starts_with("https://")
    }

    /// Where people download it: its latest release on GitHub, or its website's home page.
    pub fn page(&self) -> String {
        match self.repo.strip_prefix("https://") {
            None => format!("https://github.com/{}/releases/latest", self.repo),
            Some(rest) => format!("https://{}", rest.split('/').next().unwrap_or(rest)),
        }
    }

    fn latest(&self, file: &str) -> String {
        match self.on_github() {
            true => format!(
                "https://github.com/{}/releases/latest/download/{file}",
                self.repo
            ),
            false => format!("{}/{file}", self.repo.trim_end_matches('/')),
        }
    }

    fn file(&self, tag: &str, file: &str) -> String {
        match self.on_github() {
            true => format!(
                "https://github.com/{}/releases/download/{tag}/{file}",
                self.repo
            ),
            false => self.latest(file),
        }
    }
}

/// A version such as 1.2.3, or 1.2 or 1 for the same with zeros.
fn version(text: &str) -> Result<semver::Version, Error> {
    let end = text.find(['-', '+']).unwrap_or(text.len());
    let (numbers, rest) = text.split_at(end);
    let zeros = match numbers.split('.').count() {
        1 => ".0.0",
        2 => ".0",
        _ => "",
    };
    semver::Version::parse(&format!("{numbers}{zeros}{rest}")).map_err(|_| Error::Malformed)
}

/// A release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: semver::Version,
    /// The version as the app writes it, such as 1.0.
    pub shown: String,
    pub tag: String,
    /// The page with its notes, or nothing when there is none.
    pub notes: String,
    /// The files to install, or `None` when this install updates another way.
    pub target: Option<Target>,
    /// The signed manifest, which the helper checks again before installing.
    manifest: String,
    signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
    DevBuild,
    /// The latest release has no update manifest.
    NoManifest,
    Network(String),
    /// The manifest's signature is missing or wrong.
    Unsigned,
    /// The manifest is signed but made for another app, or unreadable.
    Malformed,
    /// A download doesn't match the size or hash the manifest gives.
    Damaged,
    /// The user dismissed the password prompt or the installer.
    Canceled,
    /// The password was wrong, or the account may not install software.
    Refused,
    /// Nothing on this desktop can ask for the password.
    NoPrompt,
    /// Another program is installing software.
    Busy,
    /// It would remove or conflict with this other package, which has to be updated first.
    Conflict(String),
    /// An installer or tool failed, with its last words.
    Install(String),
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::DevBuild => write!(formatter, "dev builds don't update"),
            Error::NoManifest => write!(formatter, "the latest release has no update manifest"),
            Error::Network(error) => write!(formatter, "network: {error}"),
            Error::Unsigned => write!(
                formatter,
                "the update manifest isn't signed with the app's key"
            ),
            Error::Malformed => write!(formatter, "the update manifest doesn't fit this app"),
            Error::Damaged => write!(formatter, "a download doesn't match the manifest"),
            Error::Canceled => write!(formatter, "the installation was canceled"),
            Error::Refused => write!(formatter, "the installation wasn't authorized"),
            Error::NoPrompt => write!(formatter, "no polkit agent is running"),
            Error::Busy => write!(formatter, "the package database is locked"),
            Error::Conflict(other) => write!(formatter, "it conflicts with the installed {other}"),
            Error::Install(error) | Error::Io(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error.to_string())
    }
}

/// Looks for a release newer than the running app; blocking, so run it off the UI thread.
#[cfg(feature = "net")]
pub fn check(app: &App, install: &Install) -> Result<Option<Release>, Error> {
    if !app.production {
        return Err(Error::DevBuild);
    }
    if matches!(install, Install::Store) {
        return Ok(None);
    }
    let [manifest, signature] = manifest_addresses(app);
    let manifest = net::get(&manifest, MANIFEST_LIMIT)?;
    let signature = net::get(&signature, SIGNATURE_LIMIT)?;
    read(app, install, &manifest, &signature)
}

/// Where `update.json` and its signature are, for an app that downloads them itself.
pub fn manifest_addresses(app: &App) -> [String; 2] {
    ["update.json", "update.json.sig"].map(|file| app.latest(file))
}

/// `check` for an app that downloaded `update.json` and its signature itself.
pub fn read(
    app: &App,
    install: &Install,
    manifest: &[u8],
    signature: &[u8],
) -> Result<Option<Release>, Error> {
    if !app.production {
        return Err(Error::DevBuild);
    }
    if matches!(install, Install::Store) {
        return Ok(None);
    }
    let verified = Manifest::verified(manifest, signature, app.key)?;
    Ok(newer(app, install, &verified)?.map(|release| Release {
        manifest: String::from_utf8_lossy(manifest).into_owned(),
        signature: String::from_utf8_lossy(signature).into_owned(),
        ..release
    }))
}

/// The release in a manifest already checked, if it is newer than the running app.
pub fn newer(app: &App, install: &Install, manifest: &Manifest) -> Result<Option<Release>, Error> {
    let version = version(&manifest.version)?;
    let running = self::version(app.version)?;
    if manifest.app != app.name {
        return Err(Error::Malformed);
    }
    if version <= running {
        return Ok(None);
    }
    let target = if app.installs.contains(&install.kind()) && install.updatable() {
        manifest
            .pick(&install.targets())
            .filter(|target| install.takes(target))
    } else {
        None
    };
    Ok(Some(Release {
        version,
        shown: manifest.version.clone(),
        tag: manifest.tag.clone(),
        notes: match &manifest.notes {
            Some(page) => page.clone(),
            None if app.on_github() => format!(
                "https://github.com/{}/releases/tag/{}",
                app.repo, manifest.tag
            ),
            None => String::new(),
        },
        target,
        manifest: String::new(),
        signature: String::new(),
    }))
}

/// A file of a release, and where `start` looks for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    pub path: PathBuf,
    pub size: u64,
}

/// Empties the folder for the release's files, and says what goes there. An app that downloads them itself saves each at
/// its path, and `start` refuses a file that isn't what the manifest lists.
pub fn downloads(app: &App, release: &Release) -> Result<Vec<Download>, Error> {
    let Some(target) = &release.target else {
        return Ok(Vec::new());
    };
    let folder = apply::downloads(app.name);
    let _ = std::fs::remove_dir_all(&folder);
    apply::make_private(&folder)?;
    let download = |file: &File| Download {
        url: app.file(&release.tag, &file.name),
        path: folder.join(&file.name),
        size: file.size,
    };
    Ok(target.files.iter().map(download).collect())
}

/// Downloads the release's files into a fresh folder, checking each against the manifest.
#[cfg(feature = "net")]
pub fn download(
    app: &App,
    release: &Release,
    mut progress: impl FnMut(u64, u64),
) -> Result<Vec<PathBuf>, Error> {
    let files = release.target.iter().flat_map(|target| &target.files);
    let total = files.clone().map(|file| file.size).sum();
    let mut done = 0;
    let mut paths = Vec::new();
    for (file, Download { url, path, .. }) in files.zip(downloads(app, release)?) {
        let (size, sha256) = net::save(&url, &path, file.size, |received| {
            progress(done + received, total)
        })?;
        if size != file.size || !sha256.eq_ignore_ascii_case(&file.sha256) {
            let _ = std::fs::remove_file(&path);
            return Err(Error::Damaged);
        }
        done += size;
        paths.push(path);
    }
    Ok(paths)
}

#[cfg(feature = "net")]
const MANIFEST_LIMIT: u64 = 1 << 20;
#[cfg(feature = "net")]
const SIGNATURE_LIMIT: u64 = 1 << 10;

#[cfg(test)]
mod tests;
