use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey};

use super::apply::{replace_tree, zip_root, zip_target};
use super::install::{Probe, classify, deb_flavor, pacman_name, rpm_flavor, without_verbatim};
use super::manifest::hex_encode;
use super::windows::{Origin, Packaged};
use super::*;

const HASH: &str = "4148590afebada386688f18773da617792bf2ef03ffc1e4cbd2b1d45b023e0ba";

fn key_pair() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn public_key() -> String {
    hex_encode(key_pair().verifying_key().as_bytes())
}

fn sign(bytes: &[u8]) -> Vec<u8> {
    hex_encode(&key_pair().sign(bytes).to_bytes()).into_bytes()
}

fn manifest_json(app: &str, version: &str, file: &str) -> Vec<u8> {
    let arch = std::env::consts::ARCH;
    format!(
        r#"{{"app":"{app}","version":"{version}","tag":"v{version}","targets":{{
            "linux-{arch}-tarball":[{{"name":"{file}","size":10,"sha256":"{HASH}"}}],
            "linux-{arch}-deb-ubuntu24.04":[
                {{"name":"plaa.deb","size":10,"sha256":"{HASH}"}},
                {{"name":"avb-endpointd.deb","size":20,"sha256":"{HASH}"}}]}}}}"#
    )
    .into_bytes()
}

fn app(installs: &'static [Kind]) -> App {
    App {
        name: "prev",
        repo: "scrambletools/prev",
        version: "2.4.2",
        production: true,
        key: "",
        mac: MacFormat::DiskImage,
        installs,
        arch: None,
    }
}

#[test]
fn a_signed_manifest_reads() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let manifest = Manifest::verified(&bytes, &sign(&bytes), &public_key()).unwrap();
    assert_eq!(manifest.version, "2.4.3");
    assert_eq!(manifest.targets.len(), 2);
}

#[test]
fn a_changed_manifest_or_another_key_is_refused() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let signature = sign(&bytes);
    let mut changed = bytes.clone();
    changed[10] ^= 1;
    assert_eq!(
        Manifest::verified(&changed, &signature, &public_key()),
        Err(Error::Unsigned)
    );
    let other = hex_encode(SigningKey::from_bytes(&[8; 32]).verifying_key().as_bytes());
    assert_eq!(
        Manifest::verified(&bytes, &signature, &other),
        Err(Error::Unsigned)
    );
    assert_eq!(
        Manifest::verified(&bytes, b"not hex", &public_key()),
        Err(Error::Unsigned)
    );
    assert_eq!(
        Manifest::verified(&bytes, &signature, "abcd"),
        Err(Error::Unsigned)
    );
}

#[test]
fn a_file_name_must_stay_in_its_folder() {
    for name in ["../prev", "dir/prev", ".prev", "C:prev", ""] {
        let bytes = manifest_json("prev", "2.4.3", name);
        assert_eq!(
            Manifest::verified(&bytes, &sign(&bytes), &public_key()),
            Err(Error::Malformed),
            "{name}"
        );
    }
}

#[test]
fn only_a_newer_release_for_this_app_counts() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let manifest = Manifest::verified(&bytes, &sign(&bytes), &public_key()).unwrap();
    let tarball = Install::Tarball {
        exe: PathBuf::from("/home/user/.local/bin/prev"),
        prefix: Some(PathBuf::from("/home/user/.local")),
        writable: true,
    };
    let release = newer(&app(&[Kind::Tarball]), &tarball, &manifest)
        .unwrap()
        .unwrap();
    assert_eq!(release.version, semver::Version::new(2, 4, 3));
    assert_eq!(
        release.notes,
        "https://github.com/scrambletools/prev/releases/tag/v2.4.3"
    );
    let target = release.target.unwrap();
    assert_eq!(target.files[0].name, "prev.tar.gz");

    let mut current = app(&[Kind::Tarball]);
    current.version = "2.4.3";
    assert_eq!(newer(&current, &tarball, &manifest), Ok(None));
    current.version = "2.10.0";
    assert_eq!(newer(&current, &tarball, &manifest), Ok(None));

    let mut plaa = app(&[Kind::Tarball]);
    plaa.name = "plaa";
    assert_eq!(newer(&plaa, &tarball, &manifest), Err(Error::Malformed));
}

#[test]
fn an_install_the_app_doesnt_update_gets_no_files() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let manifest = Manifest::verified(&bytes, &sign(&bytes), &public_key()).unwrap();
    let tarball = Install::Tarball {
        exe: PathBuf::from("/usr/bin/prev"),
        prefix: Some(PathBuf::from("/usr")),
        writable: false,
    };
    let release = newer(&app(&[Kind::Tarball]), &tarball, &manifest)
        .unwrap()
        .unwrap();
    assert_eq!(release.target, None);
    let release = newer(&app(&[Kind::Deb]), &Install::Homebrew, &manifest)
        .unwrap()
        .unwrap();
    assert_eq!(release.target, None);
}

#[test]
fn a_lone_binary_updates_only_for_an_app_that_lists_it() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let manifest = Manifest::verified(&bytes, &sign(&bytes), &public_key()).unwrap();
    let lone = Install::Tarball {
        exe: PathBuf::from("/home/user/apps/prev"),
        prefix: None,
        writable: true,
    };
    assert_eq!(lone.kind(), Kind::Binary);
    let release = newer(&app(&[Kind::Tarball]), &lone, &manifest)
        .unwrap()
        .unwrap();
    assert_eq!(release.target, None);
    let release = newer(&app(&[Kind::Tarball, Kind::Binary]), &lone, &manifest)
        .unwrap()
        .unwrap();
    assert_eq!(release.target.unwrap().files[0].name, "prev.tar.gz");
}

#[test]
fn a_deb_takes_its_own_flavor_and_every_file_of_it() {
    let bytes = manifest_json("prev", "2.4.3", "prev.tar.gz");
    let manifest = Manifest::verified(&bytes, &sign(&bytes), &public_key()).unwrap();
    let installs = &[Kind::Deb];
    let ubuntu = Install::Deb {
        flavor: Some("ubuntu24.04".to_owned()),
    };
    let target = newer(&app(installs), &ubuntu, &manifest)
        .unwrap()
        .unwrap()
        .target
        .unwrap();
    assert_eq!(target.files.len(), 2);
    let debian = Install::Deb {
        flavor: Some("debian13".to_owned()),
    };
    let release = newer(&app(installs), &debian, &manifest).unwrap().unwrap();
    assert_eq!(release.target, None);
}

#[test]
fn flavors_come_from_package_versions() {
    assert_eq!(
        deb_flavor("0.7.1-1~ubuntu24.04").as_deref(),
        Some("ubuntu24.04")
    );
    assert_eq!(deb_flavor("2.4.2-1"), None);
    assert_eq!(rpm_flavor("1.fc44").as_deref(), Some("fc44"));
    assert_eq!(rpm_flavor("1"), None);
}

struct System {
    os: &'static str,
    exe: &'static str,
    env: Vec<(&'static str, &'static str)>,
    exists: Vec<&'static str>,
    /// Casks' folders and where a link in them leads.
    linked: Vec<(&'static str, &'static str)>,
    writable: bool,
    /// Folders the user can't write to, though `writable` says so of the rest.
    locked: Vec<&'static str>,
    /// Commands that succeed, as "program first-argument", with their output.
    commands: Vec<(&'static str, &'static str)>,
    /// Where the MSIX package it runs from came from.
    packaged: Option<Origin>,
    winget: bool,
}

impl System {
    fn new(os: &'static str, exe: &'static str) -> Self {
        Self {
            os,
            exe,
            env: Vec::new(),
            exists: Vec::new(),
            linked: Vec::new(),
            writable: true,
            locked: Vec::new(),
            commands: Vec::new(),
            packaged: None,
            winget: false,
        }
    }

    fn classify(&self, app: &App) -> Install {
        let env = |name: &str| {
            self.env
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        };
        let exists = |path: &Path| self.exists.iter().any(|known| Path::new(known) == path);
        let writable = |folder: &Path| {
            self.writable && !self.locked.iter().any(|locked| Path::new(locked) == folder)
        };
        let linked = |cask: &Path| {
            self.linked
                .iter()
                .filter(|(known, _)| Path::new(known) == cask)
                .map(|(_, target)| PathBuf::from(target))
                .collect()
        };
        let run = |program: &str, args: &[&str]| {
            let call = format!("{program} {}", args.first().unwrap_or(&""));
            self.commands
                .iter()
                .find(|(known, _)| *known == call)
                .map(|(_, output)| output.to_string())
        };
        classify(
            app,
            &Probe {
                os: self.os,
                exe: PathBuf::from(self.exe),
                env: &env,
                exists: &exists,
                writable: &writable,
                linked: &linked,
                run: &run,
                packaged: self.packaged.map(|origin| Packaged {
                    family: "ScrambleTools.viib_abc".to_owned(),
                    id: "ScrambleTools.viib_abc!App".to_owned(),
                    origin,
                }),
                winget: &|id| self.winget && id == "ScrambleTools.viib",
            },
        )
    }
}

#[test]
fn linux_installs_are_told_apart_by_who_owns_the_binary() {
    let prev = app(&[]);
    let mut system = System::new("linux", "/usr/bin/prev");
    system.commands = vec![
        ("dpkg -S", "prev: /usr/bin/prev"),
        ("dpkg-query -W", "0.7.1-1~ubuntu24.04"),
    ];
    assert_eq!(
        system.classify(&prev),
        Install::Deb {
            flavor: Some("ubuntu24.04".to_owned())
        }
    );

    system.commands = vec![("rpm -qf", "1.fc44")];
    assert_eq!(
        system.classify(&prev),
        Install::Rpm {
            flavor: Some("fc44".to_owned())
        }
    );

    system.commands = Vec::new();
    system.writable = false;
    assert_eq!(
        system.classify(&prev),
        Install::Tarball {
            exe: PathBuf::from("/usr/bin/prev"),
            prefix: Some(PathBuf::from("/usr")),
            writable: false,
        }
    );
}

/// What `pacman -Qi` prints, cut to the fields around the one that counts.
fn pacman_details(validated: &str) -> &'static str {
    let details = format!(
        "Name            : prev\nVersion         : 2.4.2-1\nInstall Script  : No\nValidated By    : {validated}"
    );
    Box::leak(details.into_boxed_str())
}

#[test]
fn an_arch_copy_is_the_repositorys_only_when_it_came_from_one() {
    let prev = app(&[Kind::Pacman]);
    let mut system = System::new("linux", "/usr/bin/prev");
    let owner = ("pacman -Qqo", "prev");
    let offered = ("pacman -Si", "Repository : omarchy");
    let omarchy = ("pacman -Q", "omarchy 4.5.0-2");
    let local = ("pacman -Qi", pacman_details("None"));
    let signed = ("pacman -Qi", pacman_details("Signature"));
    let hashed = ("pacman -Qi", pacman_details("SHA-256 Sum"));
    let by_hand = |omarchy| Install::Pacman {
        package: "prev".to_owned(),
        repo: false,
        omarchy,
    };

    system.commands = vec![owner, local];
    let install = system.classify(&prev);
    assert_eq!(install, by_hand(false));
    assert!(install.updatable() && install.needs_password());
    assert_eq!(install.notice(&prev), Notice::Arch("yay -S prev".into()));

    // By hand, while a repository also has the name.
    system.commands = vec![owner, offered, local, omarchy];
    assert_eq!(system.classify(&prev), by_hand(true));

    // From a repository that has since dropped it.
    system.commands = vec![owner, signed];
    assert_eq!(system.classify(&prev), by_hand(false));

    for from_repository in [signed, hashed] {
        system.commands = vec![owner, offered, from_repository];
        let install = system.classify(&prev);
        assert!(!install.updatable());
        let command = Notice::ArchRepository("sudo pacman -Syu".into());
        assert_eq!(install.notice(&prev), command);
        system.commands.push(omarchy);
        let command = Notice::ArchRepository("omarchy update".into());
        assert_eq!(system.classify(&prev).notice(&prev), command);
    }

    // pacman is there but doesn't own this copy.
    system.exe = "/home/user/.local/bin/prev";
    system.commands = vec![offered, omarchy];
    assert_eq!(system.classify(&prev).kind(), Kind::Tarball);
}

#[test]
fn only_a_repositorys_copy_hears_that_it_may_wait() {
    let prev = app(&[]);
    let command = || "x".to_owned();
    let waits = |notice: Notice| notice.text(&prev).contains("a little later");
    assert!(waits(Notice::ArchRepository(command())));
    assert!(waits(Notice::Winget(command())));
    assert!(!waits(Notice::Arch(command())));
    assert!(!waits(Notice::Homebrew(command())));
}

#[test]
fn a_copy_that_cannot_update_itself_names_the_download_page() {
    let viib = viib(&[]);
    assert_eq!(viib.page(), "https://viib.run");
    let github = Notice::Elsewhere.text(&app(&[]));
    assert!(github.ends_with(" https://github.com/scrambletools/prev/releases/latest"));
    let given = Notice::Elsewhere.text_with_page(&viib, "https://viib.run/#get");
    assert!(given.ends_with(" https://viib.run/#get"));
}

#[test]
fn an_arch_copy_takes_only_its_own_package() {
    let manifest = |file: &str| {
        let arch = std::env::consts::ARCH;
        let json = String::from_utf8(manifest_json("prev", "2.4.3", file)).unwrap();
        let bytes = json.replace(
            &format!("linux-{arch}-tarball"),
            &format!("linux-{arch}-pacman"),
        );
        Manifest::verified(bytes.as_bytes(), &sign(bytes.as_bytes()), &public_key()).unwrap()
    };
    let target = |installs, repo, file| {
        let install = Install::Pacman {
            package: "prev".to_owned(),
            repo,
            omarchy: false,
        };
        let release = newer(&app(installs), &install, &manifest(file));
        release.unwrap().unwrap().target
    };
    let own = "prev-2.4.3-1-x86_64.pkg.tar.zst";
    let on: &[Kind] = &[Kind::Pacman];
    assert!(target(on, false, own).is_some());
    assert!(target(on, false, "prev-2.4.3-1-aarch64.pkg.tar.xz").is_some());
    assert_eq!(target(on, true, own), None);
    assert_eq!(target(&[], false, own), None);
    for other in ["prev-bin-2.4.3-1-x86_64.pkg.tar.zst", "prev.tar.gz", "prev"] {
        assert_eq!(target(on, false, other), None, "{other}");
    }
    assert_eq!(pacman_name(own), Some("prev"));
    assert_eq!(
        pacman_name("avb-endpointd-0.8.0-1-any.pkg.tar.xz"),
        Some("avb-endpointd")
    );
}

#[test]
fn a_failed_pacman_says_what_went_wrong() {
    let new = ["prev-bin".to_owned()];
    let error = |output| super::apply::pacman_error(output, &new);
    let locked = "error: failed to init transaction (unable to lock database)\nerror: could not lock database: File exists\n  if you're sure a package manager is not already\n  running, you can remove /var/lib/pacman/db.lck\n";
    assert_eq!(error(locked), Some(Error::Busy));
    let conflict = "error: unresolvable package conflicts detected\nerror: failed to prepare transaction (conflicting dependencies)\n:: prev-bin-2.0-1 and prev-1.0-1 are in conflict\n";
    assert_eq!(error(conflict), Some(Error::Conflict("prev".into())));
    assert_eq!(error("loading packages...\n"), None);
}

#[test]
fn an_update_names_the_app_it_would_remove() {
    use super::apply::{apt_removes, rpm_conflict};
    let apt = "The following packages will be REMOVED:\n  triib\nRemv triib:amd64 [1.8.0-1]\nInst gptpd (0.3.0-1 local-deb [amd64])\n";
    assert_eq!(apt_removes(apt), ["triib"]);
    let held = "The following packages have unmet dependencies:\n triib : Conflicts: gptpd but 0.3.0-1 is to be installed\nE: Error, pkgProblemResolver::Resolve generated breaks\n";
    assert_eq!(apt_removes(held), ["triib", "gptpd"]);
    assert!(apt_removes("Inst prev [1.0.0-1] (2.0.0-1 local-deb [amd64])\n").is_empty());
    let installed =
        "error: Failed dependencies:\n\tgptpd conflicts with (installed) triib-1.8.0-1.x86_64\n";
    assert_eq!(rpm_conflict(installed), Some("triib".to_owned()));
    let new = "error: Failed dependencies:\n\tavb-endpointd conflicts with triib-1.9.0-1.x86_64\n";
    assert_eq!(rpm_conflict(new), Some("avb-endpointd".to_owned()));
    let missing = "error: Failed dependencies:\n\tlibx.so.1 is needed by prev-2.0.0-1.x86_64\n";
    assert_eq!(rpm_conflict(missing), None);
    let mentions = super::apply::mentions;
    assert!(mentions(
        " plaa : Depends: avb-endpointd (>= 0.8.0)",
        "avb-endpointd"
    ));
    assert!(mentions(
        "unable to satisfy dependency 'gptpd>=1' required by plaa",
        "gptpd"
    ));
    assert!(!mentions("gptpd-tools is needed by plaa", "gptpd"));
    let prev = app(&[]);
    assert_eq!(
        reason(&prev, &Error::Conflict("triib".into())),
        "This update can't be installed beside the version of triib on this computer. Update triib first, then try again."
    );
}

#[cfg(unix)]
#[test]
fn pkexec_tells_a_dismissed_prompt_from_a_missing_one() {
    use std::os::unix::process::ExitStatusExt;
    let ended = |code: i32, stderr: &str| {
        super::apply::authorized(&std::process::Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: Vec::new(),
            stderr: stderr.into(),
        })
    };
    let prefix = "Error executing command as another user: ";
    let said = |code, reason: &str| ended(code, &format!("{prefix}{reason}\n"));
    assert_eq!(said(126, "Request dismissed"), Err(Error::Canceled));
    assert_eq!(said(127, "Not authorized"), Err(Error::Refused));
    assert_eq!(
        said(127, "No authentication agent found."),
        Err(Error::NoPrompt)
    );
    assert_eq!(ended(0, ""), Ok(()));
    assert_eq!(ended(1, "error: failed"), Ok(()));
}

#[test]
fn relations_become_package_names() {
    let names = |list| super::apply::names(list, [',', '|']);
    assert_eq!(
        names("libc6 (>= 2.39), polkitd | policykit-1, python3:any, gptpd=0.2"),
        ["libc6", "polkitd", "policykit-1", "python3", "gptpd"]
    );
    assert!(names("").is_empty());
}

#[test]
fn appimage_flatpak_and_unpacked_copies() {
    let prev = app(&[]);
    let mut system = System::new("linux", "/tmp/.mount_prevXyz/usr/bin/prev");
    system.env = vec![("APPIMAGE", "/home/user/Apps/prev.AppImage")];
    assert_eq!(
        system.classify(&prev),
        Install::AppImage {
            file: PathBuf::from("/home/user/Apps/prev.AppImage")
        }
    );
    system.env = vec![("FLATPAK_ID", "run.prev.Prev")];
    let flatpak = system.classify(&prev);
    assert_eq!(
        flatpak.notice(&prev),
        Notice::Flatpak("flatpak update run.prev.Prev".to_owned())
    );

    let system = System::new("linux", "/home/user/apps/prev");
    assert_eq!(
        system.classify(&prev),
        Install::Tarball {
            exe: PathBuf::from("/home/user/apps/prev"),
            prefix: None,
            writable: true
        }
    );
}

#[test]
fn windows_msi_installs_are_in_programs() {
    let prev = app(&[]);
    let mut system = System::new("windows", "/Users/Pat/AppData/Local/Programs/PREV/prev.exe");
    system.env = vec![("LOCALAPPDATA", "/Users/Pat/AppData/Local")];
    assert!(matches!(system.classify(&prev), Install::WindowsMsi { .. }));
    system.exe = "/portable/prev/prev.exe";
    assert!(matches!(system.classify(&prev), Install::WindowsZip { .. }));
}

#[test]
fn a_windows_msi_for_everyone_is_in_program_files_and_may_have_a_bin_folder() {
    let prev = app(&[Kind::WindowsMsi, Kind::WindowsZip]);
    let mut system = System::new("windows", "/Program Files/prev/bin/prev.exe");
    system.env = vec![
        ("LOCALAPPDATA", "/Users/Pat/AppData/Local"),
        ("ProgramFiles", "/Program Files"),
    ];
    let list = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Uninstall\\{3A302DAF-AB8F-4137-B324-A3806AFF0688}\r\n    DisplayName    REG_SZ    prev\r\n";
    system.commands = vec![("reg query", list)];
    let install = system.classify(&prev);
    assert!(matches!(
        install,
        Install::WindowsMsi { everyone: true, .. }
    ));
    assert!(install.needs_password());

    // A zip unpacked where the MSI would have put it.
    system.commands = Vec::new();
    system.locked = vec!["/Program Files/prev"];
    let install = system.classify(&prev);
    assert!(matches!(install, Install::WindowsZip { .. }));
    assert!(!install.updatable() && !install.needs_password());
    assert_eq!(install.notice(&prev), Notice::Elsewhere);

    system.exe = "/Users/Pat/AppData/Local/Programs/prev/bin/prev.exe";
    let install = system.classify(&prev);
    assert!(matches!(
        install,
        Install::WindowsMsi {
            everyone: false,
            ..
        }
    ));
    assert!(!install.needs_password());
    system.exe = "/Program Files/tools/prev/bin/prev.exe";
    assert!(matches!(system.classify(&prev), Install::WindowsZip { .. }));
}

#[test]
fn only_an_msis_own_entry_counts_as_installed() {
    let entry = |key: &str, name: &str| {
        format!(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Uninstall\\{key}\r\n    DisplayName    REG_SZ    {name}\r\n\r\n"
        )
    };
    let product = "{3A302DAF-AB8F-4137-B324-A3806AFF0688}";
    let lists = |answer: &str| super::install::lists_msi(answer, "prev");
    assert!(lists(&(entry("7-Zip", "7-Zip") + &entry(product, "prev"))));
    assert!(!lists(&entry(product, "prev tools")));
    assert!(!lists(&entry("prev", "prev")));
    assert!(!lists(&(entry(product, "other") + &entry("prev", "prev"))));
    assert!(!lists("End of search: 0 match(es) found."));
}

#[test]
fn a_zip_goes_over_the_folder_it_was_unpacked_as() {
    for inside in ["prev.exe", "bin/prev.exe"] {
        let work = tempfile::tempdir().unwrap();
        let (unpacked, installed) = (work.path().join("unpacked"), work.path().join("prev"));
        let put = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put(unpacked.join("prev").join(inside), "new");
        put(unpacked.join("prev/share/prev/data"), "new");
        put(installed.join(inside), "old");
        put(installed.join("share/prev/data"), "old");
        put(installed.join("mine"), "kept");

        let (root, program) = zip_root(&unpacked, "prev").unwrap();
        let exe = installed.join(inside);
        let target = zip_target(&exe, &program).unwrap();
        assert_eq!(target, installed);
        replace_tree(&root, target).unwrap();
        let read = |path: &str| std::fs::read_to_string(installed.join(path)).unwrap();
        assert_eq!(read(inside), "new");
        assert_eq!(read("share/prev/data"), "new");
        assert_eq!(read("mine"), "kept");
        assert!(!installed.join("share/prev/data.old").exists());
    }
    assert_eq!(
        zip_target(Path::new("/apps/prev.exe"), Path::new("bin/prev.exe")),
        None
    );
}

#[test]
fn windows_paths_lose_the_verbatim_prefix_canonicalize_adds() {
    let plain = |text: &str| without_verbatim(PathBuf::from(text));
    assert_eq!(
        plain(r"\\?\C:\Users\Pat\AppData\Local\Programs\prev\prev.exe"),
        PathBuf::from(r"C:\Users\Pat\AppData\Local\Programs\prev\prev.exe")
    );
    assert_eq!(
        plain(r"\\?\UNC\server\share\prev\prev.exe"),
        PathBuf::from(r"\\server\share\prev\prev.exe")
    );
    assert_eq!(
        plain(r"\\?\Volume{1234}\prev.exe"),
        PathBuf::from(r"\\?\Volume{1234}\prev.exe")
    );
    assert_eq!(plain("/usr/bin/prev"), PathBuf::from("/usr/bin/prev"));
}

#[cfg(windows)]
#[test]
fn a_verbatim_path_in_programs_is_still_an_msi_install() {
    let prev = app(&[]);
    let mut system = System::new(
        "windows",
        r"\\?\C:\Users\Pat\AppData\Local\Programs\prev\prev.exe",
    );
    system.env = vec![("LOCALAPPDATA", r"C:\Users\Pat\AppData\Local")];
    assert!(matches!(system.classify(&prev), Install::WindowsMsi { .. }));
}

#[test]
fn mac_installs_follow_what_the_app_ships() {
    let mut prev = app(&[]);
    let system = System::new("macos", "/Applications/prev.app/Contents/MacOS/prev");
    assert_eq!(
        system.classify(&prev),
        Install::MacDiskImage {
            bundle: PathBuf::from("/Applications/prev.app"),
            writable: true,
        }
    );
    prev.mac = MacFormat::Package;
    assert!(matches!(system.classify(&prev), Install::MacPackage { .. }));
    let system = System::new("macos", "/Users/pat/prev/target/release/prev");
    assert_eq!(system.classify(&prev), Install::Unknown);
}

#[test]
fn a_mac_copy_is_homebrews_only_when_brew_put_it_there() {
    let mut prev = app(&[]);
    let kind = |app: &App, exe, exists: &[&'static str], linked: &[_]| {
        let mut system = System::new("macos", exe);
        system.exists = exists.to_vec();
        system.linked = linked.to_vec();
        system.classify(app).kind()
    };
    let installed = "/Applications/prev.app/Contents/MacOS/prev";
    let dragged = "/Users/pat/Applications/prev.app/Contents/MacOS/prev";
    for cask in ["/opt/homebrew/Caskroom/prev", "/usr/local/Caskroom/prev"] {
        let linked = [(cask, "/Applications/prev.app")];
        assert_eq!(kind(&prev, installed, &[cask], &linked), Kind::Homebrew);
        assert_eq!(kind(&prev, dragged, &[cask], &linked), Kind::MacDiskImage);
        assert_eq!(kind(&prev, installed, &[cask], &[]), Kind::MacDiskImage);
    }
    let other = "/opt/homebrew/Caskroom/plaa";
    let linked = [(other, "/Applications/plaa.app")];
    assert_eq!(
        kind(&prev, installed, &[other], &linked),
        Kind::MacDiskImage
    );

    prev.mac = MacFormat::Package;
    let cask = "/opt/homebrew/Caskroom/prev";
    assert_eq!(kind(&prev, installed, &[cask], &[]), Kind::Homebrew);
    assert_eq!(kind(&prev, dragged, &[cask], &[]), Kind::MacPackage);
    assert_eq!(kind(&prev, installed, &[], &[]), Kind::MacPackage);
}

fn viib(installs: &'static [Kind]) -> App {
    App {
        name: "viib",
        repo: "https://viib.run/updates/linux/",
        version: "1.0",
        ..app(installs)
    }
}

#[test]
fn an_msix_copy_follows_where_it_came_from() {
    let viib = viib(&[Kind::Msix]);
    let mut system = System::new("windows", r"C:\Program Files\WindowsApps\viib\viib-app.exe");
    let takes = |install: &Install| viib.installs.contains(&install.kind()) && install.updatable();
    system.packaged = Some(Origin::Signed);
    let website = system.classify(&viib);
    assert!(takes(&website));
    assert!(!website.needs_password());
    let arch = std::env::consts::ARCH;
    assert_eq!(website.targets(), [format!("windows-{arch}-msix")]);

    system.winget = true;
    let winget = system.classify(&viib);
    assert!(!takes(&winget));
    assert_eq!(
        winget.notice(&viib).command(),
        Some("winget upgrade --id ScrambleTools.viib")
    );

    system.winget = false;
    system.packaged = Some(Origin::Other);
    let other = system.classify(&viib);
    assert!(!takes(&other));
    assert_eq!(other.notice(&viib), Notice::Elsewhere);

    system.packaged = Some(Origin::Store);
    let store = system.classify(&viib);
    assert_eq!(store, Install::Store);
    assert!(!takes(&store));
    assert_eq!(read(&viib, &store, b"", b""), Ok(None));
}

#[test]
fn a_copy_from_the_mac_app_store_has_a_receipt() {
    let mut system = System::new("macos", "/Applications/viib.app/Contents/MacOS/viib-app");
    system.exists = vec!["/Applications/viib.app/Contents/_MASReceipt/receipt"];
    assert_eq!(system.classify(&viib(&[])), Install::Store);
    system.exists.clear();
    assert_eq!(system.classify(&viib(&[])).kind(), Kind::MacDiskImage);
}

#[test]
fn an_app_with_its_own_website_gets_everything_from_it() {
    let viib = viib(&[]);
    assert!(!viib.on_github());
    assert_eq!(
        viib.latest("update.json"),
        "https://viib.run/updates/linux/update.json"
    );
    assert_eq!(
        viib.file("1.1", "viib-1.1.deb"),
        "https://viib.run/updates/linux/viib-1.1.deb"
    );
    assert_eq!(
        app(&[]).file("v2.4.3", "prev.deb"),
        "https://github.com/scrambletools/prev/releases/download/v2.4.3/prev.deb"
    );
    assert_eq!(
        reason(&viib, &Error::Network(String::new())),
        "The app's website couldn't be reached."
    );
}

#[test]
fn a_release_may_name_its_notes_and_a_short_version() {
    let read = |notes: &str| {
        let bytes = String::from_utf8(manifest_json("viib", "1.1", "viib.tar.gz")).unwrap();
        let bytes = bytes.replacen('{', &format!("{{{notes}"), 1).into_bytes();
        Manifest::verified(&bytes, &sign(&bytes), &public_key())
    };
    let notes = r#""notes":"https://viib.run/news","#;
    let release = newer(&viib(&[]), &Install::Unknown, &read(notes).unwrap());
    let release = release.unwrap().unwrap();
    assert_eq!(release.shown, "1.1");
    assert_eq!(release.version, semver::Version::new(1, 1, 0));
    assert_eq!(release.notes, "https://viib.run/news");
    let release = newer(&viib(&[]), &Install::Unknown, &read("").unwrap());
    assert_eq!(release.unwrap().unwrap().notes, "");
    let unsafe_page = r#""notes":"file:///etc/passwd","#;
    assert_eq!(read(unsafe_page), Err(Error::Malformed));
}

#[test]
fn an_app_may_download_everything_itself() {
    let mut own = viib(&[Kind::Tarball]);
    own.name = "scramble-update-own-downloads";
    assert_eq!(
        manifest_addresses(&own),
        ["update.json", "update.json.sig"].map(|file| own.latest(file))
    );
    let key: &'static str = public_key().leak();
    own.key = key;
    let exe = PathBuf::from("/home/user/.local/bin/viib-app");
    let install = Install::Tarball {
        prefix: Some(PathBuf::from("/home/user/.local")),
        exe,
        writable: true,
    };
    if !cfg!(target_os = "linux") {
        return;
    }
    let list = manifest_json(own.name, "1.1", "viib.tar.gz");
    assert_eq!(read(&own, &install, &list, b"00"), Err(Error::Unsigned));
    let release = read(&own, &install, &list, &sign(&list)).unwrap().unwrap();
    let wanted = downloads(&own, &release).unwrap();
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].url, own.latest("viib.tar.gz"));
    std::fs::write(&wanted[0].path, "0123456789").unwrap();
    let started = start(&own, &install, &release, &Restart::default());
    assert_eq!(started, Err(Error::Damaged));
    let folder = wanted[0].path.ancestors().nth(3).unwrap();
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_android_list_tells_of_a_release_without_installing_it() {
    let list = br#"{"app":"viib","version":"1.1","tag":"1.1","targets":{}}"#;
    let list = Manifest::verified(list, &sign(list), &public_key()).unwrap();
    let mut system = System::new("android", "/data/app/run.viib/lib/arm64/libviib.so");
    system.exists.clear();
    let viib = viib(&[Kind::Deb]);
    let install = system.classify(&viib);
    assert_eq!(install.notice(&viib), Notice::Elsewhere);
    let release = newer(&viib, &install, &list).unwrap().unwrap();
    assert_eq!((release.shown.as_str(), release.target), ("1.1", None));
}

#[test]
fn versions_may_leave_out_zeros() {
    let full = |text| version(text).map(|version| version.to_string());
    for (text, meant) in [("1", "1.0.0"), ("1.2", "1.2.0"), ("1.2-rc.1", "1.2.0-rc.1")] {
        assert_eq!(full(text), Ok(meant.to_owned()));
    }
    assert_eq!(full("1.2.3+4.5"), Ok("1.2.3+4.5".to_owned()));
    for text in ["", "1.", "1.2.3.4", "one"] {
        assert_eq!(full(text), Err(Error::Malformed), "{text}");
    }
}

#[test]
fn dev_builds_never_update() {
    let mut prev = app(&[Kind::Tarball]);
    prev.production = false;
    let system = System::new("linux", "/home/user/Development/prev/target/debug/prev");
    assert_eq!(system.classify(&prev), Install::Unknown);
    assert_eq!(
        read(&prev, &Install::Unknown, b"", b""),
        Err(Error::DevBuild)
    );
}

#[test]
fn targets_name_the_processor() {
    let arch = std::env::consts::ARCH;
    let deb = Install::Deb { flavor: None };
    assert_eq!(deb.targets(), vec![format!("linux-{arch}-deb")]);
    let pkg = Install::MacPackage {
        bundle: PathBuf::new(),
    };
    assert_eq!(pkg.targets(), vec![format!("macos-{arch}-pkg")]);
    assert!(Install::Homebrew.targets().is_empty());
}

#[test]
fn the_release_script_signs_what_the_app_reads() {
    let key = include_str!("fixture/key.hex").trim();
    let manifest = Manifest::verified(
        include_bytes!("fixture/update.json"),
        include_bytes!("fixture/update.json.sig"),
        key,
    )
    .unwrap();
    assert_eq!(manifest.tag, "v2.4.3");
    assert_eq!(manifest.targets["linux-x86_64-deb"].len(), 2);
    for (processor, ending) in [
        ("x86_64", ".pkg.tar.zst"),
        ("aarch64", ".pkg.tar.xz"),
        ("riscv64", ".pkg.tar.zst"),
    ] {
        let files = &manifest.targets[&format!("linux-{processor}-pacman")];
        assert!(files[0].name.ends_with(ending), "{processor}");
    }
}

/// Each message's key and the `{ $variables }` its text uses.
fn messages(
    source: &str,
) -> std::collections::BTreeMap<String, std::collections::BTreeSet<String>> {
    let mut messages = std::collections::BTreeMap::new();
    for line in source.lines().filter(|line| !line.starts_with('#')) {
        let Some((key, value)) = line.split_once(" = ") else {
            continue;
        };
        let variables = value
            .split("{ $")
            .skip(1)
            .filter_map(|rest| rest.split_once(' ').map(|(name, _)| name.to_owned()))
            .collect();
        messages.insert(key.to_owned(), variables);
    }
    messages
}

#[test]
fn every_language_folder_is_built_in_and_matches_english() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    let mut folders: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    folders.sort();
    let mut listed: Vec<String> = super::text::CATALOGS
        .iter()
        .map(|(tag, _)| tag.to_string())
        .collect();
    listed.sort();
    assert_eq!(folders, listed);
    let english = messages(include_str!("../i18n/en/update.ftl"));
    for (tag, source) in super::text::CATALOGS {
        let resource = fluent_bundle::FluentResource::try_new(source.to_string());
        assert!(resource.is_ok(), "{tag} doesn't parse");
        let translated = messages(source);
        if *tag != "en-GB" {
            assert_eq!(
                translated.keys().collect::<Vec<_>>(),
                english.keys().collect::<Vec<_>>(),
                "{tag}"
            );
        }
        for (key, variables) in translated {
            assert_eq!(Some(&variables), english.get(&key), "{tag} {key}");
        }
    }
}

#[test]
fn text_follows_the_language_and_falls_back_to_english() {
    super::text::set_language("en");
    assert_eq!(
        super::text::text(
            "update-available",
            &[("app", "prev".into()), ("version", "2.4.3".into())]
        ),
        "prev 2.4.3 is available."
    );
    assert_eq!(super::text::text("update-check", &[]), "Check for Updates");
    super::text::set_language("en-GB");
    assert_eq!(super::text::text("update-check", &[]), "Check for Updates");
    super::text::set_language("xx");
    assert_eq!(super::text::text("update-section", &[]), "Updates");
    super::text::set_language("en");
}

#[test]
fn a_desktop_entry_keeps_the_full_path_it_had() {
    let new = "[Desktop Entry]\nName=prev\nExec=prev %F\nTryExec=prev\n";
    let exe = Path::new("/home/pat/.local/bin/prev");
    let old = "[Desktop Entry]\nExec=/home/pat/.local/bin/prev %F\n";
    assert_eq!(
        super::apply::desktop_entry(new, Some(old), "prev", exe),
        "[Desktop Entry]\nName=prev\nExec=/home/pat/.local/bin/prev %F\nTryExec=/home/pat/.local/bin/prev\n"
    );
    assert_eq!(
        super::apply::desktop_entry(new, Some("Exec=prev %F"), "prev", exe),
        new
    );
    assert_eq!(super::apply::desktop_entry(new, None, "prev", exe), new);
    let spaced = Path::new("/home/pat/my apps/bin/prev");
    assert!(
        super::apply::desktop_entry(new, Some(old), "prev", spaced)
            .contains("Exec=\"/home/pat/my apps/bin/prev\" %F")
    );
}

#[test]
fn only_a_valid_signature_by_the_company_passes_on_windows() {
    let subject = "CN=Scramble Tools LLC, O=Scramble Tools LLC, L=Austin, S=Texas, C=US";
    assert!(super::apply::signed_by_us(&format!("Valid|{subject}")));
    assert!(!super::apply::signed_by_us(&format!(
        "HashMismatch|{subject}"
    )));
    assert!(!super::apply::signed_by_us(
        "Valid|CN=Scramble Tools LLC Fake, O=Other"
    ));
    assert!(!super::apply::signed_by_us("NotSigned|"));
}

#[test]
fn a_finished_update_survives_the_restart() {
    let finished = Finished {
        version: "2.4.3".to_owned(),
        result: Err(Error::Install("dpkg: error".to_owned())),
    };
    let json = serde_json::to_vec(&finished).unwrap();
    assert_eq!(serde_json::from_slice::<Finished>(&json).unwrap(), finished);
}

#[cfg(unix)]
#[test]
fn a_tarball_replaces_the_files_under_its_prefix() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = tempfile::tempdir().unwrap();
    let tree = scratch.path().join("tree/usr");
    std::fs::create_dir_all(tree.join("bin")).unwrap();
    std::fs::create_dir_all(tree.join("share/applications")).unwrap();
    std::fs::write(tree.join("bin/prev"), "new binary").unwrap();
    std::fs::set_permissions(
        tree.join("bin/prev"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::fs::write(
        tree.join("share/applications/run.prev.Prev.desktop"),
        "[Desktop Entry]\nExec=prev %F\n",
    )
    .unwrap();
    let archive = scratch.path().join("prev.tar.gz");
    let packed = std::process::Command::new("tar")
        .arg("-C")
        .arg(scratch.path().join("tree"))
        .args(["-czf"])
        .arg(&archive)
        .arg("usr")
        .status()
        .unwrap();
    assert!(packed.success());

    let prefix = scratch.path().join("home/.local");
    std::fs::create_dir_all(prefix.join("bin")).unwrap();
    std::fs::create_dir_all(prefix.join("share/applications")).unwrap();
    let exe = prefix.join("bin/prev");
    std::fs::write(&exe, "old binary").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    let entry = prefix.join("share/applications/run.prev.Prev.desktop");
    std::fs::write(
        &entry,
        format!("[Desktop Entry]\nExec={} %F\n", exe.display()),
    )
    .unwrap();
    std::fs::write(prefix.join("share/keep.txt"), "untouched").unwrap();

    let work = scratch.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    super::apply::tarball("prev", &archive, &work, &exe, Some(&prefix)).unwrap();
    assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new binary");
    let mode = std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o755);
    assert_eq!(
        std::fs::read_to_string(&entry).unwrap(),
        format!("[Desktop Entry]\nExec={} %F\n", exe.display())
    );
    assert_eq!(
        std::fs::read_to_string(prefix.join("share/keep.txt")).unwrap(),
        "untouched"
    );
    let leftovers: Vec<_> = std::fs::read_dir(prefix.join("bin"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, vec![std::ffi::OsString::from("prev")]);
}

#[test]
fn an_unpacked_tree_is_found_at_its_top_in_usr_or_one_folder_down() {
    let scratch = tempfile::tempdir().unwrap();
    let nested = scratch.path().join("dreem-0.2.0/usr/bin");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(nested.join("dreem"), "").unwrap();
    assert_eq!(
        super::apply::source_root(scratch.path(), "dreem"),
        Some(scratch.path().join("dreem-0.2.0/usr"))
    );
    assert_eq!(super::apply::source_root(scratch.path(), "prev"), None);
}

#[cfg(feature = "net")]
#[test]
#[ignore = "needs the network"]
fn fetches_over_tls_with_the_system_roots() {
    let page = super::net::get("https://github.com/scrambletools/scramble-ui", 4 << 20).unwrap();
    assert!(!page.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "installs the packages in the folder PACKAGES, as root in a container"]
fn an_update_keeps_a_newer_daemon() {
    let folder = PathBuf::from(std::env::var_os("PACKAGES").unwrap());
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let install = match files[0].extension().and_then(|end| end.to_str()) {
        Some("deb") => Install::Deb { flavor: None },
        Some("zst" | "xz") => Install::Pacman {
            package: "app".to_owned(),
            repo: false,
            omarchy: false,
        },
        _ => Install::Rpm { flavor: None },
    };
    super::apply::packages("app", &install, &files).unwrap();
}

#[test]
#[ignore = "run as an installed copy of prev, with the kind it should be in COPY"]
fn this_copy_is_of_the_kind() {
    let mut prev = app(&[]);
    if std::env::var("MAC").is_ok_and(|format| format == "pkg") {
        prev.mac = MacFormat::Package;
    }
    let install = detect(&prev);
    println!("{install:?}");
    let expected = std::env::var("COPY").unwrap();
    assert_eq!(format!("{:?}", install.kind()), expected);
}

#[cfg(windows)]
#[test]
#[ignore = "asks winget's own lists about the package in WINGET"]
fn winget_knows_what_it_installed() {
    let id = std::env::var("WINGET").unwrap();
    assert!(super::windows::from_winget(&id));
    assert!(!super::windows::from_winget("ScrambleTools.nothing"));
}
