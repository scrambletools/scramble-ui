use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use super::windows::{Origin, Packaged};
use super::{App, MacFormat, Target, text};

/// How the running app was installed, which decides how it updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Install {
    WindowsMsi {
        exe: PathBuf,
        /// Whether it's in Program Files, where installing takes an administrator.
        everyone: bool,
    },
    WindowsZip {
        exe: PathBuf,
        writable: bool,
    },
    /// An MSIX package from outside the Microsoft Store.
    Msix {
        /// What starts the app, as `FAMILY!ID`.
        id: String,
        winget: bool,
        /// Whether its developer's signature let it in, as it does for a downloaded one.
        signed: bool,
    },
    /// A copy from the Microsoft Store or the Mac App Store, which the store alone updates.
    Store,
    MacDiskImage {
        bundle: PathBuf,
        writable: bool,
    },
    MacPackage {
        bundle: PathBuf,
    },
    AppImage {
        file: PathBuf,
    },
    /// `prefix` is the folder above `bin`, holding `share`, when there is one.
    Tarball {
        exe: PathBuf,
        prefix: Option<PathBuf>,
        writable: bool,
    },
    Deb {
        flavor: Option<String>,
    },
    Rpm {
        flavor: Option<String>,
    },
    Homebrew,
    Pacman {
        package: String,
        /// Whether this copy came from a pacman repository that still offers it, or else was installed by hand.
        repo: bool,
        /// Omarchy refuses `pacman -Syu` in favor of its own command.
        omarchy: bool,
    },
    Flatpak {
        id: String,
    },
    /// A dev build, or a binary no install would put where it is.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    WindowsMsi,
    WindowsZip,
    Msix,
    Store,
    MacDiskImage,
    MacPackage,
    AppImage,
    /// A tarball's tree, under the folder above its `bin`.
    Tarball,
    /// A binary outside a `bin` folder, so an update replaces only the binary.
    Binary,
    Deb,
    Rpm,
    Homebrew,
    Pacman,
    Flatpak,
    Unknown,
}

impl Install {
    pub fn kind(&self) -> Kind {
        match self {
            Install::WindowsMsi { .. } => Kind::WindowsMsi,
            Install::WindowsZip { .. } => Kind::WindowsZip,
            Install::Msix { .. } => Kind::Msix,
            Install::Store => Kind::Store,
            Install::MacDiskImage { .. } => Kind::MacDiskImage,
            Install::MacPackage { .. } => Kind::MacPackage,
            Install::AppImage { .. } => Kind::AppImage,
            Install::Tarball { prefix: None, .. } => Kind::Binary,
            Install::Tarball { .. } => Kind::Tarball,
            Install::Deb { .. } => Kind::Deb,
            Install::Rpm { .. } => Kind::Rpm,
            Install::Homebrew => Kind::Homebrew,
            Install::Pacman { .. } => Kind::Pacman,
            Install::Flatpak { .. } => Kind::Flatpak,
            Install::Unknown => Kind::Unknown,
        }
    }

    /// Whether the user can replace this install's files.
    pub fn updatable(&self) -> bool {
        !matches!(
            self,
            Install::Tarball {
                writable: false,
                ..
            } | Install::MacDiskImage {
                writable: false,
                ..
            } | Install::WindowsZip {
                writable: false,
                ..
            } | Install::Pacman { repo: true, .. }
                | Install::Msix { winget: true, .. }
                | Install::Msix { signed: false, .. }
                | Install::Store
        )
    }

    /// Whether installing asks for an administrator's password.
    pub fn needs_password(&self) -> bool {
        matches!(
            self,
            Install::Deb { .. }
                | Install::Rpm { .. }
                | Install::Pacman { .. }
                | Install::MacPackage { .. }
                | Install::WindowsMsi { everyone: true, .. }
        )
    }

    /// What tells the user how to update an install the app doesn't update itself.
    pub fn notice(&self, app: &App) -> Notice {
        match self {
            Install::Homebrew => Notice::Homebrew(format!("brew upgrade --cask {}", app.name)),
            Install::Msix { winget: true, .. } => {
                Notice::Winget(format!("winget upgrade --id {}", winget_id(app)))
            }
            Install::Flatpak { id } => Notice::Flatpak(format!("flatpak update {id}")),
            Install::Pacman {
                package,
                repo,
                omarchy,
            } => match (repo, app.arch) {
                (true, _) if *omarchy => Notice::ArchRepository("omarchy update".to_owned()),
                (true, _) => Notice::ArchRepository("sudo pacman -Syu".to_owned()),
                (false, Some(steps)) => Notice::Arch(steps.to_owned()),
                (false, None) => Notice::Arch(format!("yay -S {package}")),
            },
            _ => Notice::Elsewhere,
        }
    }

    /// The manifest targets this install takes, best first.
    pub fn targets(&self) -> Vec<String> {
        let arch = std::env::consts::ARCH;
        let flavored = |kind: &str, flavor: &Option<String>| match flavor {
            Some(flavor) => format!("linux-{arch}-{kind}-{flavor}"),
            None => format!("linux-{arch}-{kind}"),
        };
        match self {
            Install::WindowsMsi { .. } => vec![format!("windows-{arch}-msi")],
            Install::WindowsZip { .. } => vec![format!("windows-{arch}-zip")],
            Install::Msix { .. } => vec![format!("windows-{arch}-msix")],
            Install::MacDiskImage { .. } => vec![format!("macos-{arch}-dmg")],
            Install::MacPackage { .. } => vec![format!("macos-{arch}-pkg")],
            Install::AppImage { .. } => vec![format!("linux-{arch}-appimage")],
            Install::Tarball { .. } => vec![format!("linux-{arch}-tarball")],
            Install::Deb { flavor } => vec![flavored("deb", flavor)],
            Install::Rpm { flavor } => vec![flavored("rpm", flavor)],
            Install::Pacman { .. } => vec![format!("linux-{arch}-pacman")],
            Install::Homebrew | Install::Flatpak { .. } | Install::Store | Install::Unknown => {
                Vec::new()
            }
        }
    }

    /// Whether `target` updates this copy rather than putting a package of another name beside or over it.
    pub(super) fn takes(&self, target: &Target) -> bool {
        match self {
            Install::Pacman { package, .. } => target
                .files
                .iter()
                .any(|file| pacman_name(&file.name) == Some(package)),
            _ => true,
        }
    }
}

/// How to update an install by hand, with the command to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Homebrew(String),
    Winget(String),
    Flatpak(String),
    Arch(String),
    /// A pacman repository's copy, which may get a release later than the app hears of it.
    ArchRepository(String),
    Elsewhere,
}

impl Notice {
    /// The sentence that goes above the command, in the language in use.
    pub fn text(&self, app: &App) -> String {
        self.text_with_page(app, &app.page())
    }

    /// The same, for an app whose downloads aren't on its home page or on GitHub.
    pub fn text_with_page(&self, app: &App, page: &str) -> String {
        let key = match self {
            Notice::Homebrew(_) => "update-homebrew",
            Notice::Winget(_) => "update-winget",
            Notice::Flatpak(_) => "update-flatpak",
            Notice::Arch(_) => "update-arch",
            Notice::ArchRepository(_) => "update-arch-repository",
            Notice::Elsewhere => "update-elsewhere",
        };
        text(key, &[("app", app.name.into()), ("page", page.into())])
    }

    pub fn command(&self) -> Option<&str> {
        match self {
            Notice::Homebrew(command)
            | Notice::Winget(command)
            | Notice::Flatpak(command)
            | Notice::Arch(command)
            | Notice::ArchRepository(command) => Some(command),
            Notice::Elsewhere => None,
        }
    }
}

fn winget_id(app: &App) -> String {
    format!("ScrambleTools.{}", app.name)
}

/// What finding the kind of install reads from the system, replaceable in tests.
pub(super) struct Probe<'a> {
    pub os: &'a str,
    pub exe: PathBuf,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub writable: &'a dyn Fn(&Path) -> bool,
    /// Where the links in the version folders of a Homebrew cask's folder lead.
    pub linked: &'a dyn Fn(&Path) -> Vec<PathBuf>,
    /// The trimmed output of a command that succeeded.
    pub run: &'a dyn Fn(&str, &[&str]) -> Option<String>,
    /// The MSIX package the app runs from.
    pub packaged: Option<Packaged>,
    /// Whether winget says it installed the package of this ID.
    pub winget: &'a dyn Fn(&str) -> bool,
}

/// Drops the `\\?\` prefix Windows' canonicalize adds, so a path compares as Windows usually writes it.
pub(super) fn without_verbatim(path: PathBuf) -> PathBuf {
    let plain = path.to_str().and_then(|text| {
        if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
            return Some(PathBuf::from(format!(r"\\{share}")));
        }
        text.strip_prefix(r"\\?\")
            .filter(|rest| rest.as_bytes().get(1) == Some(&b':'))
            .map(PathBuf::from)
    });
    plain.unwrap_or(path)
}

/// The running binary, also when an update has replaced it since it started, which Linux marks on its path.
pub(super) fn running() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let exe = match exe
        .to_str()
        .and_then(|path| path.strip_suffix(" (deleted)"))
    {
        Some(path) if cfg!(target_os = "linux") && !exe.exists() => PathBuf::from(path),
        _ => exe,
    };
    Ok(without_verbatim(exe.canonicalize().unwrap_or(exe)))
}

/// Has a package tool answer in English, which reading its answer relies on.
pub(super) fn in_english(command: &mut Command) -> &mut Command {
    command.env("LC_ALL", "C.UTF-8").env_remove("LANGUAGE")
}

fn cask_links(cask: &Path) -> Vec<PathBuf> {
    let entries = |folder: &Path| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
    };
    entries(cask)
        .flat_map(|version| entries(&version))
        .filter(|path| path.is_symlink())
        .filter_map(|path| path.canonicalize().ok())
        .collect()
}

/// Whether two paths name one folder on Windows, where neither case nor the kind of slash counts.
fn same_folder(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    plain(one) == plain(other)
}

/// Whether Windows lists an MSI of `name` installed for all users, as a zip can be unpacked in the same folder.
fn msi_for_everyone(name: &str, probe: &Probe) -> bool {
    let list = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    (probe.run)("reg", &["query", list, "/s", "/v", "DisplayName"])
        .is_some_and(|answer| lists_msi(&answer, name))
}

/// Whether `reg query` shows a product of `name` under a key an MSI makes, which is its product code in braces.
pub(super) fn lists_msi(answer: &str, name: &str) -> bool {
    let mut msi = false;
    answer.lines().map(str::trim).any(|line| {
        if line.starts_with("HKEY_") {
            msi = line.ends_with('}');
        }
        msi && line
            .strip_prefix("DisplayName")
            .and_then(|rest| rest.trim_start().strip_prefix("REG_SZ"))
            .is_some_and(|value| value.trim().eq_ignore_ascii_case(name))
    })
}

/// Whether a store installed this copy, so the app shows nothing about updates; quick enough for any thread.
pub fn from_store(app: &App) -> bool {
    app.production
        && match std::env::consts::OS {
            "windows" => {
                super::windows::packaged().is_some_and(|package| package.origin == Origin::Store)
            }
            "macos" => running()
                .ok()
                .as_deref()
                .and_then(bundle)
                .is_some_and(|bundle| store_receipt(&bundle).exists()),
            _ => false,
        }
}

/// The app bundle a Mac binary is in.
fn bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))
        .map(Path::to_path_buf)
}

/// What every copy from the Mac App Store has.
fn store_receipt(bundle: &Path) -> PathBuf {
    bundle.join("Contents/_MASReceipt/receipt")
}

/// Finds how the running app was installed; it may run package tools, so keep it off the UI thread.
pub fn detect(app: &App) -> Install {
    let Ok(exe) = running() else {
        return Install::Unknown;
    };
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let exists = |path: &Path| path.exists();
    let writable = |folder: &Path| {
        let probe = folder.join(format!(".{}-update-probe", std::process::id()));
        let made = std::fs::File::create_new(&probe).is_ok();
        let _ = std::fs::remove_file(&probe);
        made
    };
    let run = |program: &str, args: &[&str]| {
        let mut command = Command::new(program);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            super::apply::NO_WINDOW,
        );
        let output = in_english(&mut command)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    classify(
        app,
        &Probe {
            os: std::env::consts::OS,
            exe,
            env: &env,
            exists: &exists,
            writable: &writable,
            linked: &cask_links,
            run: &run,
            packaged: super::windows::packaged(),
            winget: &super::windows::from_winget,
        },
    )
}

pub(super) fn classify(app: &App, probe: &Probe) -> Install {
    if !app.production {
        return Install::Unknown;
    }
    let exe = without_verbatim(probe.exe.clone());
    match probe.os {
        "windows" => {
            if let Some(package) = &probe.packaged {
                return match package.origin {
                    Origin::Store => Install::Store,
                    origin => Install::Msix {
                        id: package.id.clone(),
                        winget: (probe.winget)(&winget_id(app)),
                        signed: origin == Origin::Signed,
                    },
                };
            }
            let folder = exe.parent().unwrap_or(Path::new("")).to_path_buf();
            let is = |installed: Option<PathBuf>| {
                installed.is_some_and(|installed| {
                    let installed = installed.join(app.name);
                    same_folder(&folder, &installed) || same_folder(&folder, &installed.join("bin"))
                })
            };
            let user = (probe.env)("LOCALAPPDATA").map(|local| Path::new(&local).join("Programs"));
            let everyone = (probe.env)("ProgramFiles").map(PathBuf::from);
            if is(user) {
                Install::WindowsMsi {
                    exe,
                    everyone: false,
                }
            } else if is(everyone) && msi_for_everyone(app.name, probe) {
                Install::WindowsMsi {
                    exe,
                    everyone: true,
                }
            } else {
                let above = folder
                    .file_name()
                    .filter(|name| name.eq_ignore_ascii_case("bin"))
                    .and_then(|_| folder.parent());
                let writable = (probe.writable)(&folder) && above.is_none_or(probe.writable);
                Install::WindowsZip { exe, writable }
            }
        }
        "macos" => {
            let Some(bundle) = bundle(&exe) else {
                return Install::Unknown;
            };
            if (probe.exists)(&store_receipt(&bundle)) {
                return Install::Store;
            }
            let homebrew = ["/opt/homebrew/Caskroom", "/usr/local/Caskroom"]
                .iter()
                .map(|caskroom| Path::new(caskroom).join(app.name))
                .any(|cask| match app.mac {
                    MacFormat::DiskImage => (probe.linked)(&cask).contains(&bundle),
                    // brew leaves no link to what a .pkg installs, which is always in /Applications.
                    MacFormat::Package => {
                        bundle.parent() == Some(Path::new("/Applications")) && (probe.exists)(&cask)
                    }
                });
            if homebrew {
                Install::Homebrew
            } else {
                match app.mac {
                    MacFormat::DiskImage => {
                        let writable = bundle
                            .parent()
                            .is_some_and(|folder| (probe.writable)(folder));
                        Install::MacDiskImage { bundle, writable }
                    }
                    MacFormat::Package => Install::MacPackage { bundle },
                }
            }
        }
        "linux" => {
            if let Some(id) = (probe.env)("FLATPAK_ID") {
                return Install::Flatpak { id };
            }
            if let Some(file) = (probe.env)("APPIMAGE") {
                return Install::AppImage {
                    file: PathBuf::from(file),
                };
            }
            let path = exe.to_string_lossy();
            if let Some(owner) = (probe.run)("dpkg", &["-S", &path]) {
                let package = owner.split(": ").next().unwrap_or(app.name);
                let version = (probe.run)("dpkg-query", &["-W", "-f", "${Version}", package]);
                return Install::Deb {
                    flavor: version.as_deref().and_then(deb_flavor),
                };
            }
            if let Some(release) = (probe.run)("rpm", &["-qf", "--qf", "%{RELEASE}", &path]) {
                return Install::Rpm {
                    flavor: rpm_flavor(&release),
                };
            }
            if let Some(owner) = (probe.run)("pacman", &["-Qqo", &path]) {
                let package = owner.lines().next().unwrap_or(app.name).to_owned();
                let offered = (probe.run)("pacman", &["-Si", &package]).is_some();
                let repo = offered
                    && (probe.run)("pacman", &["-Qi", &package])
                        .is_some_and(|details| from_repository(&details));
                let omarchy = (probe.run)("pacman", &["-Q", "omarchy"]).is_some();
                return Install::Pacman {
                    package,
                    repo,
                    omarchy,
                };
            }
            let folder = exe.parent().map(Path::to_path_buf);
            let prefix = folder
                .as_deref()
                .filter(|folder| folder.file_name().is_some_and(|name| name == "bin"))
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            let writable = folder
                .as_deref()
                .is_some_and(|folder| (probe.writable)(folder));
            Install::Tarball {
                exe,
                prefix,
                writable,
            }
        }
        _ => Install::Unknown,
    }
}

/// Whether `pacman -Qi` says the package was checked when installed, as a repository's always is and a local file isn't.
fn from_repository(details: &str) -> bool {
    pacman_field(details, "Validated By").is_some_and(|value| value != "None")
}

/// A field's value in what `pacman -Qi` prints.
pub(super) fn pacman_field<'a>(details: &'a str, name: &str) -> Option<&'a str> {
    details.lines().find_map(|line| {
        let (field, value) = line.split_once(':')?;
        (field.trim() == name).then(|| value.trim())
    })
}

/// The package an Arch package file holds, from a name such as `prev-2.4.3-1-x86_64.pkg.tar.zst`.
pub(super) fn pacman_name(file: &str) -> Option<&str> {
    let (stem, _) = file.split_once(".pkg.tar.")?;
    stem.rsplitn(4, '-').nth(3)
}

/// The distribution a .deb was built for, from a version such as `0.7.1-1~ubuntu24.04`.
pub(super) fn deb_flavor(version: &str) -> Option<String> {
    version
        .rsplit_once('~')
        .map(|(_, flavor)| flavor.to_owned())
        .filter(|flavor| !flavor.is_empty())
}

/// The distribution an .rpm was built for, from a release such as `1.fc44`.
pub(super) fn rpm_flavor(release: &str) -> Option<String> {
    release
        .split_once('.')
        .map(|(_, flavor)| flavor.to_owned())
        .filter(|flavor| !flavor.is_empty())
}
