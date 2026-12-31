//! Where an app keeps its files, and the person's own folders.

use std::env;
use std::path::{Path, PathBuf};

/// An app by the name its folders have. A development build has its own, so it leaves the installed copy alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct App {
    name: &'static str,
    production: bool,
}

impl App {
    /// `const APP: App = App::new("plaa", option_env!("PLAA_PRODUCTION").is_some());`
    pub const fn new(name: &'static str, production: bool) -> Self {
        Self { name, production }
    }

    pub const fn name(&self) -> &'static str {
        self.name
    }

    pub const fn is_production(&self) -> bool {
        self.production
    }

    /// `plaa`, or `plaa-dev` for a development build.
    pub fn folder(&self) -> String {
        if self.production {
            self.name.to_owned()
        } else {
            format!("{}-dev", self.name)
        }
    }

    /// `~/.config/plaa.toml`, `%APPDATA%\plaa\plaa.toml` or `~/Library/Application Support/plaa/plaa.toml`.
    pub fn config_file(&self) -> Option<PathBuf> {
        let name = format!("{}.toml", self.folder());
        if cfg!(any(windows, target_vendor = "apple")) {
            self.data_dir().map(|folder| folder.join(name))
        } else {
            xdg("XDG_CONFIG_HOME", ".config").map(|folder| folder.join(name))
        }
    }

    /// What the person made; on Windows it may follow them to another computer.
    pub fn data_dir(&self) -> Option<PathBuf> {
        self.inside(if cfg!(windows) {
            named("APPDATA")
        } else if cfg!(target_vendor = "apple") {
            home().map(|home| home.join("Library/Application Support"))
        } else {
            xdg("XDG_DATA_HOME", ".local/share")
        })
    }

    /// Data that stays on this computer, such as a download.
    pub fn local_data_dir(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            self.state_dir()
        } else {
            self.data_dir()
        }
    }

    /// Where things were left off, such as recent files and window sizes.
    pub fn state_dir(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            self.inside(named("LOCALAPPDATA"))
        } else if cfg!(target_vendor = "apple") {
            self.data_dir()
        } else {
            self.inside(xdg("XDG_STATE_HOME", ".local/state"))
        }
    }

    /// What can be made again, where other apps can read it.
    pub fn cache_dir(&self) -> Option<PathBuf> {
        if cfg!(windows) {
            let local = named("LOCALAPPDATA")?;
            let local = match crate::package::family_name() {
                Some(family) => crate::package::own_local(&local, &family),
                None => local,
            };
            self.inside(Some(local)).map(|folder| folder.join("cache"))
        } else if cfg!(target_vendor = "apple") {
            self.inside(home().map(|home| home.join("Library/Caches")))
        } else {
            self.inside(xdg("XDG_CACHE_HOME", ".cache"))
        }
    }

    /// For sockets. In the App Sandbox it is under the app's own home, as its helpers may have another `$TMPDIR`.
    pub fn runtime_dir(&self) -> Option<PathBuf> {
        if crate::sandbox::active() {
            return self.inside(home().map(|home| home.join("tmp")));
        }
        self.inside(named("XDG_RUNTIME_DIR").or_else(|| {
            cfg!(target_vendor = "apple")
                .then(|| named("TMPDIR"))
                .flatten()
        }))
    }

    fn inside(&self, folder: Option<PathBuf>) -> Option<PathBuf> {
        folder.map(|folder| folder.join(self.folder()))
    }
}

/// A folder an environment variable names whole.
fn named(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn xdg(variable: &str, under_home: &str) -> Option<PathBuf> {
    named(variable).or_else(|| home().map(|home| home.join(under_home)))
}

/// The home folder; in the App Sandbox the app's own, see [`user_home`].
pub fn home() -> Option<PathBuf> {
    let home = named(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    // An iPhone's is behind a link, which the paths of opened files have resolved.
    Some(if cfg!(target_os = "ios") {
        canonical(&home)
    } else {
        home
    })
}

/// The person's home folder, also in the App Sandbox.
pub fn user_home() -> Option<PathBuf> {
    home().map(|home| crate::sandbox::outside_container(&home).to_path_buf())
}

/// A folder of the person's, by what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::Downloads if cfg!(target_os = "android") => "Download",
            Self::Downloads => "Downloads",
            Self::Music => "Music",
            Self::Pictures => "Pictures",
            Self::Videos if cfg!(any(target_vendor = "apple", target_os = "android")) => "Movies",
            Self::Videos => "Videos",
        }
    }

    #[cfg(any(target_os = "linux", all(unix, test)))]
    fn variable(self) -> &'static str {
        match self {
            Self::Documents => "XDG_DOCUMENTS_DIR",
            Self::Downloads => "XDG_DOWNLOAD_DIR",
            Self::Music => "XDG_MUSIC_DIR",
            Self::Pictures => "XDG_PICTURES_DIR",
            Self::Videos => "XDG_VIDEOS_DIR",
        }
    }
}

/// The person's folder of a kind, or their home folder where there is none.
pub fn of_person(kind: Kind) -> PathBuf {
    #[cfg(target_os = "android")]
    return shared_storage().join(kind.name());
    #[cfg(not(target_os = "android"))]
    {
        let home = home().unwrap_or_else(|| PathBuf::from("."));
        #[cfg(target_os = "linux")]
        if let Some(folder) = user_dir(&home, kind) {
            return folder;
        }
        // Files on an iPhone shows only this one of the app's folders.
        let name = if cfg!(target_os = "ios") {
            "Documents"
        } else {
            kind.name()
        };
        let folder = home.join(name);
        if folder.is_dir() { folder } else { home }
    }
}

#[cfg(target_os = "android")]
fn shared_storage() -> PathBuf {
    named("EXTERNAL_STORAGE").unwrap_or_else(|| "/sdcard".into())
}

#[cfg(target_os = "linux")]
fn user_dir(home: &Path, kind: Kind) -> Option<PathBuf> {
    let file = xdg("XDG_CONFIG_HOME", ".config")?.join("user-dirs.dirs");
    let text = std::fs::read_to_string(file).ok()?;
    parse_user_dirs(&text, home, kind).filter(|folder| folder.is_dir())
}

#[cfg(any(target_os = "linux", all(unix, test)))]
fn parse_user_dirs(text: &str, home: &Path, kind: Kind) -> Option<PathBuf> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(kind.variable())?.trim_start();
        let value = value.strip_prefix('=')?.trim().trim_matches('"');
        Some(match value.strip_prefix("$HOME") {
            Some(rest) => home.join(rest.trim_start_matches('/')),
            None => PathBuf::from(value),
        })
    })
}

/// Replaces a leading `~` with `home`: the app's own [`home`], or [`user_home`], which differ in the App Sandbox.
pub fn expand_home(path: &Path, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

/// Writes a path under `home` with `~`.
pub fn abbreviate_home(path: &Path, home: Option<&Path>) -> PathBuf {
    match home.map(|home| (home, path.strip_prefix(home))) {
        Some((home, Ok(rest))) if home != Path::new("/") => Path::new("~").join(rest),
        _ => path.to_path_buf(),
    }
}

/// `path` as the person knows it, to show and not to open.
pub fn shown(app: &App, path: &Path) -> PathBuf {
    #[cfg(target_os = "android")]
    if let Ok(inside) = path.strip_prefix(shared_storage()) {
        return inside.to_path_buf();
    }
    if cfg!(target_os = "ios")
        && let Some(home) = home()
        && let Ok(inside) = path.strip_prefix(home.join("Documents"))
    {
        return Path::new(app.name).join(inside);
    }
    shown_from(home().as_deref(), path)
}

fn shown_from(home: Option<&Path>, path: &Path) -> PathBuf {
    let own = abbreviate_home(path, home);
    if own != path {
        return own;
    }
    abbreviate_home(path, home.map(crate::sandbox::outside_container))
}

/// `path` whole and with links resolved, without the `\\?\` Windows puts before it, or as it was.
pub fn canonical(path: &Path) -> PathBuf {
    simplify(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()))
}

fn simplify(path: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return path;
    }
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{share}"))
    } else if let Some(local) = text.strip_prefix(r"\\?\") {
        PathBuf::from(local)
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTALLED: App = App::new("sample", true);
    const DEVELOPMENT: App = App::new("sample", false);

    #[test]
    fn a_development_build_has_its_own_folders() {
        assert_eq!(INSTALLED.folder(), "sample");
        assert_eq!(DEVELOPMENT.folder(), "sample-dev");
        let installed = INSTALLED.config_file().unwrap();
        let development = DEVELOPMENT.config_file().unwrap();
        assert!(installed.ends_with("sample.toml"));
        assert!(development.ends_with("sample-dev.toml"));
        assert_ne!(INSTALLED.state_dir(), DEVELOPMENT.state_dir());
    }

    #[test]
    fn the_folders_are_where_each_system_wants_them() {
        let ends = |folder: Option<PathBuf>, wanted: &str| {
            let folder = folder.unwrap();
            assert!(folder.ends_with(wanted), "{}", folder.display());
        };
        if cfg!(target_os = "macos") {
            ends(
                INSTALLED.config_file(),
                "Library/Application Support/sample/sample.toml",
            );
            ends(INSTALLED.state_dir(), "Library/Application Support/sample");
            ends(INSTALLED.cache_dir(), "Library/Caches/sample");
        } else if cfg!(windows) {
            ends(INSTALLED.config_file(), r"Roaming\sample\sample.toml");
            ends(INSTALLED.local_data_dir(), r"Local\sample");
            ends(INSTALLED.cache_dir(), r"Local\sample\cache");
        } else {
            for (variable, folder, wanted) in [
                (
                    "XDG_CONFIG_HOME",
                    INSTALLED.config_file(),
                    ".config/sample.toml",
                ),
                ("XDG_DATA_HOME", INSTALLED.data_dir(), ".local/share/sample"),
                (
                    "XDG_STATE_HOME",
                    INSTALLED.state_dir(),
                    ".local/state/sample",
                ),
                ("XDG_CACHE_HOME", INSTALLED.cache_dir(), ".cache/sample"),
            ] {
                if named(variable).is_none() {
                    assert_eq!(folder, home().map(|home| home.join(wanted)));
                }
            }
            assert_eq!(INSTALLED.data_dir(), INSTALLED.local_data_dir());
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_sandbox_shows_the_persons_folders() {
        let sandbox = "/Users/ada/Library/Containers/run.sample/Data";
        for (home, path, wanted) in [
            (sandbox, "/Users/ada/Movies/a.mp4", "~/Movies/a.mp4"),
            (
                sandbox,
                "/Users/ada/Library/Containers/run.sample/Data/Movies",
                "~/Movies",
            ),
            (sandbox, "/Volumes/Films/a.mp4", "/Volumes/Films/a.mp4"),
            ("/Users/ada", "/Users/ada/Movies", "~/Movies"),
            ("/", "/Movies", "/Movies"),
        ] {
            assert_eq!(
                shown_from(Some(Path::new(home)), Path::new(path)),
                Path::new(wanted)
            );
        }
    }

    #[test]
    fn home_is_written_as_a_tilde_and_read_back() {
        for home in [home(), user_home()].map(Option::unwrap) {
            let inside = home.join("Videos").join("a.mkv");
            let short = abbreviate_home(&inside, Some(&home));
            assert_eq!(short, Path::new("~").join("Videos").join("a.mkv"));
            assert_eq!(expand_home(&short, Some(&home)), inside);
        }
    }

    #[cfg(unix)]
    #[test]
    fn user_dirs_are_read_relative_to_home() {
        let text = "# comment\nXDG_VIDEOS_DIR=\"$HOME/Vidéos\"\nXDG_PICTURES_DIR=\"/srv/pics\"\n";
        let read = |kind| parse_user_dirs(text, Path::new("/home/someone"), kind);
        assert_eq!(
            read(Kind::Videos),
            Some(PathBuf::from("/home/someone/Vidéos"))
        );
        assert_eq!(read(Kind::Pictures), Some(PathBuf::from("/srv/pics")));
        assert_eq!(read(Kind::Music), None);
    }

    #[cfg(windows)]
    #[test]
    fn canonical_paths_drop_the_verbatim_prefix() {
        for (path, wanted) in [
            (r"\\?\UNC\server\share\a.mkv", r"\\server\share\a.mkv"),
            (r"\\?\C:\Users\me\a.mkv", r"C:\Users\me\a.mkv"),
            (r"C:\a.mkv", r"C:\a.mkv"),
        ] {
            assert_eq!(simplify(PathBuf::from(path)), PathBuf::from(wanted));
        }
    }
}
