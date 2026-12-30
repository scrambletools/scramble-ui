//! Installing a downloaded release by a helper, the app's binary started with `FLAG`, once the app exits.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::install::{in_english, pacman_field, running};
use super::{App, Error, Install, Manifest, Release};

const FLAG: &str = "--scramble-ui-update";

/// Who signs every app's releases, as their certificates name it.
const SIGNER: &str = "Scramble Tools LLC";

/// How the app starts again after an update.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restart {
    /// The command that starts the app, in place of its binary.
    pub relaunch: Option<Vec<String>>,
    /// A command run after a successful install, before the app starts.
    pub after_install: Option<Vec<String>>,
}

/// How the last update went, for the app to show after it restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finished {
    pub version: String,
    pub result: Result<(), Error>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Plan {
    version: String,
    install: Install,
    exe: PathBuf,
    pid: u32,
    manifest: String,
    signature: String,
    target: String,
    restart: Restart,
}

/// Where an app keeps its downloads, its helper and the last update's result: a folder only the user can write.
pub(super) fn folder(name: &str) -> PathBuf {
    let given = std::env::args_os()
        .nth(2)
        .filter(|_| std::env::args_os().nth(1).as_deref() == Some(OsStr::new(FLAG)));
    if let Some(folder) = given {
        return PathBuf::from(folder);
    }
    let packaged = super::windows::packaged().and_then(|app| super::windows::data(&app.family));
    if let Some(data) = packaged {
        return data.join("update");
    }
    let cache = if cfg!(target_os = "linux") {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))
    } else {
        None
    };
    match cache {
        Some(cache) => cache.join(name).join("update"),
        None => std::env::temp_dir().join(format!("{name}-update")),
    }
}

pub(super) fn downloads(name: &str) -> PathBuf {
    folder(name).join("files")
}

pub(super) fn make_private(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Starts the helper that installs `release` once the app exits; after `Ok`, the app should save and quit.
pub fn start(
    app: &App,
    install: &Install,
    release: &Release,
    restart: &Restart,
) -> Result<(), Error> {
    let target = release.target.as_ref().ok_or(Error::Malformed)?;
    let exe = running()?;
    let folder = folder(app.name);
    make_private(&folder)?;
    for file in &target.files {
        file.check(&folder.join("files").join(&file.name))?;
    }
    let plan = Plan {
        version: release.shown.clone(),
        install: install.clone(),
        exe: exe.clone(),
        pid: std::process::id(),
        manifest: release.manifest.clone(),
        signature: release.signature.clone(),
        target: target.name.clone(),
        restart: restart.clone(),
    };
    let plan = serde_json::to_vec(&plan).map_err(|error| Error::Io(error.to_string()))?;
    std::fs::write(folder.join("plan.json"), plan)?;
    let _ = std::fs::remove_file(folder.join("result.json"));
    let helper = helper_program(install, &exe, &folder)?;
    let log = std::fs::File::create(folder.join("helper.log"))?;
    let mut command = Command::new(helper);
    command
        .arg(FLAG)
        .arg(&folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(log);
    detach(&mut command);
    let mut child = command.spawn()?;
    // The helper reads to the end of this pipe, which comes when the app exits.
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// The program that runs the helper, so that nothing it replaces is in use.
fn helper_program(install: &Install, exe: &Path, folder: &Path) -> Result<PathBuf, Error> {
    let copies = folder.join("helper");
    match install {
        Install::AppImage { file } => Ok(file.clone()),
        Install::WindowsMsi { .. } | Install::WindowsZip { .. } | Install::Msix { .. } => {
            let _ = std::fs::remove_dir_all(&copies);
            std::fs::create_dir_all(&copies)?;
            let source = exe.parent().ok_or(Error::Malformed)?;
            for entry in std::fs::read_dir(source)? {
                let path = entry?.path();
                let library = path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("dll"));
                if (library || path == exe)
                    && let Some(name) = path.file_name()
                {
                    std::fs::copy(&path, copies.join(name))?;
                }
            }
            Ok(copies.join(exe.file_name().ok_or(Error::Malformed)?))
        }
        Install::MacDiskImage { bundle, .. } | Install::MacPackage { bundle } => {
            let _ = std::fs::remove_dir_all(&copies);
            std::fs::create_dir_all(&copies)?;
            let name = bundle.file_name().ok_or(Error::Malformed)?;
            let inside = exe.strip_prefix(bundle).map_err(|_| Error::Malformed)?;
            succeed(tool(
                "ditto",
                [bundle.as_os_str(), copies.join(name).as_os_str()],
            )?)?;
            Ok(copies.join(name).join(inside))
        }
        _ => Ok(exe.to_path_buf()),
    }
}

/// Runs the helper when the app was started as one, giving its exit code; call it first in `main`.
pub fn run_helper(app: &App) -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(FLAG)) {
        return None;
    }
    Some(helper(app))
}

fn helper(app: &App) -> i32 {
    let folder = folder(app.name);
    let plan: Plan = match std::fs::read(folder.join("plan.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    {
        Some(plan) => plan,
        None => return 1,
    };
    let _ = std::fs::remove_file(folder.join("plan.json"));
    if !wait_for_exit(plan.pid) {
        eprintln!("the app didn't quit");
        return 1;
    }
    let result = install(app, &plan, &folder);
    eprintln!("install: {result:?}");
    if result.is_ok()
        && let Some(mut command) = plan.restart.after_install.as_deref().and_then(program)
    {
        let status = command.stdin(Stdio::null()).status();
        eprintln!("after install: {status:?}");
    }
    let finished = Finished {
        version: plan.version.clone(),
        result,
    };
    if let Ok(json) = serde_json::to_vec(&finished) {
        let _ = std::fs::write(folder.join("result.json"), json);
    }
    let _ = std::fs::remove_dir_all(folder.join("unpacked"));
    relaunch(&plan);
    0
}

/// Takes the last update's result, once, and clears its downloads and the helper's copy of the app.
pub fn finished(app: &App) -> Option<Finished> {
    let folder = folder(app.name);
    let path = folder.join("result.json");
    let finished = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(folder.join("files"));
    if finished.is_some() {
        let _ = std::fs::remove_dir_all(folder.join("helper"));
    }
    finished
}

/// Waits for the app to close its end of the helper's stdin, at most ten minutes.
fn wait_for_exit(pid: u32) -> bool {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        let _ = sender.send(());
    });
    if receiver.recv_timeout(Duration::from_secs(600)).is_err() {
        return false;
    }
    wait_for_process(pid);
    true
}

/// On Windows the app's files stay locked until its process is gone.
#[cfg(windows)]
#[allow(unsafe_code)]
fn wait_for_process(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: the handle is checked, waited on and closed here.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !handle.is_null() {
            WaitForSingleObject(handle, 30_000);
            CloseHandle(handle);
        }
    }
}

#[cfg(not(windows))]
fn wait_for_process(_pid: u32) {}

fn install(app: &App, plan: &Plan, folder: &Path) -> Result<(), Error> {
    let manifest =
        Manifest::verified(plan.manifest.as_bytes(), plan.signature.as_bytes(), app.key)?;
    if manifest.app != app.name || manifest.version != plan.version {
        return Err(Error::Malformed);
    }
    let files = manifest.targets.get(&plan.target).ok_or(Error::Malformed)?;
    let mut paths = Vec::new();
    for file in files {
        let path = folder.join("files").join(&file.name);
        file.check(&path)?;
        paths.push(path);
    }
    let first = paths.first().ok_or(Error::Malformed)?;
    match &plan.install {
        Install::Deb { .. } | Install::Rpm { .. } | Install::Pacman { repo: false, .. } => {
            packages(app.name, &plan.install, &paths)
        }
        Install::AppImage { file } => replace_file(file, first),
        Install::Tarball { exe, prefix, .. } => {
            tarball(app.name, first, folder, exe, prefix.as_deref())
        }
        Install::MacDiskImage { bundle, .. } => disk_image(first, folder, bundle),
        Install::MacPackage { bundle } => package(first, bundle, &plan.version),
        Install::Msix { .. } => msix(first),
        Install::WindowsMsi { .. } => msi(first),
        Install::WindowsZip { exe, .. } => zip(app.name, first, folder, exe),
        _ => Err(Error::Malformed),
    }
}

fn relaunch(plan: &Plan) {
    let command = plan.restart.relaunch.as_deref().and_then(program);
    let mut command = command.unwrap_or_else(|| match &plan.install {
        Install::MacDiskImage { bundle, .. } => {
            let mut command = Command::new("open");
            command.arg(bundle);
            command
        }
        Install::MacPackage { bundle } => {
            let mut command = Command::new("open");
            command.arg(installed_bundle(bundle));
            command
        }
        Install::AppImage { file } => Command::new(file),
        Install::Msix { id, .. } => {
            let mut command = Command::new("explorer.exe");
            command.arg(format!(r"shell:AppsFolder\{id}"));
            command
        }
        _ => Command::new(&plan.exe),
    });
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    let spawned = command.spawn();
    eprintln!("relaunch: {:?}", spawned.map(|child| child.id()));
}

fn program(words: &[String]) -> Option<Command> {
    let (name, args) = words.split_first()?;
    let mut command = Command::new(name);
    command.args(args);
    Some(command)
}

/// Keeps a started process running after the app, and out of its terminal.
fn detach(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, NEW_GROUP | NO_WINDOW);
}

#[cfg(windows)]
const NEW_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
pub(super) const NO_WINDOW: u32 = 0x0800_0000;

/// Runs a command-line tool and gives its output, without a console window on Windows.
fn tool<I, S>(program: impl AsRef<OsStr>, args: I) -> Result<Output, Error>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new(program.as_ref());
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    command
        .output()
        .map_err(|error| Error::Install(format!("{}: {error}", program.as_ref().to_string_lossy())))
}

fn succeed(output: Output) -> Result<Output, Error> {
    if output.status.success() {
        Ok(output)
    } else {
        Err(Error::Install(last_line(&output)))
    }
}

fn last_line(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map_or_else(|| format!("exit status {}", output.status), str::to_owned)
}

/// The full path of `name` on `PATH`.
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// What a package file says of itself.
#[derive(Debug, Default)]
struct Package {
    name: String,
    version: String,
    depends: Vec<String>,
    provides: Vec<String>,
}

/// The files of an update to `own` that this computer takes: nothing older than what it has, and no helper it doesn't already have or need.
fn needed<'a>(own: &str, install: &Install, files: &'a [PathBuf]) -> Vec<&'a Path> {
    let packages: Vec<_> = files
        .iter()
        .map(|file| (file, read(install, file)))
        .collect();
    let carried = packages
        .iter()
        .filter_map(|(_, package)| package.as_ref())
        .find(|package| package.name == own)
        .map_or(&[][..], |package| &package.provides);
    let mut taken = Vec::new();
    let mut absent = Vec::new();
    for (index, (_, package)) in packages.iter().enumerate() {
        let Some(package) = package else {
            taken.push(index);
            continue;
        };
        if let Some(installed) = installed(install, &package.name) {
            if at_least(install, &installed, &package.version) != Some(true) {
                taken.push(index);
            }
            continue;
        }
        let providers = providers(install, &package.name);
        if package.name == own {
            taken.push(index);
        } else if providers.is_empty() {
            absent.push(index);
        } else if providers.iter().any(|name| name == own) && !carried.contains(&package.name) {
            // The app's package held this helper until now.
            taken.push(index);
        }
    }
    let mut next = 0;
    while let Some(&index) = taken.get(next) {
        if let Some(package) = &packages[index].1 {
            let (required, rest) = absent.into_iter().partition(|&index: &usize| {
                let helper = packages[index].1.as_ref();
                helper.is_some_and(|helper| package.depends.contains(&helper.name))
            });
            taken.extend::<Vec<usize>>(required);
            absent = rest;
        }
        next += 1;
    }
    taken.sort_unstable();
    taken
        .into_iter()
        .map(|index| packages[index].0.as_path())
        .collect()
}

fn read(install: &Install, file: &Path) -> Option<Package> {
    let ask = |program: &str, args: &[&str]| {
        query(
            program,
            args.iter().map(OsStr::new).chain([file.as_os_str()]),
        )
    };
    match install {
        Install::Deb { .. } => {
            let field = |name: &str| {
                query(
                    "dpkg-deb",
                    [OsStr::new("-f"), file.as_os_str(), OsStr::new(name)],
                )
            };
            Some(Package {
                name: field("Package")?,
                version: field("Version")?,
                depends: names(&field("Depends")?, [',', '|']),
                provides: names(&field("Provides")?, [',', '|']),
            })
        }
        Install::Pacman { .. } => {
            let details = ask("pacman", &["-Qip"])?;
            let field = |name| pacman_field(&details, name);
            let list = |name| field(name).map_or_else(Vec::new, |list| names(list, [' ', ' ']));
            Some(Package {
                name: field("Name")?.to_owned(),
                version: field("Version")?.to_owned(),
                depends: list("Depends On"),
                provides: list("Provides"),
            })
        }
        _ => {
            let identity = ask("rpm", &["-qp", "--nosignature", "--qf", RPM])?;
            let (name, version) = identity.split_once(' ')?;
            let list = |what| {
                ask("rpm", &["-qp", "--nosignature", what])
                    .map_or_else(Vec::new, |list| names(&list, ['\n', '\n']))
            };
            Some(Package {
                name: name.to_owned(),
                version: version.to_owned(),
                depends: list("--requires"),
                provides: list("--provides"),
            })
        }
    }
}

const RPM: &str = "%{NAME} %{EPOCHNUM}:%{VERSION}-%{RELEASE}\n";

/// The packages a list of relations names, without versions or architectures.
pub(super) fn names(list: &str, separators: [char; 2]) -> Vec<String> {
    list.split(separators)
        .filter_map(|entry| {
            entry
                .trim()
                .split([' ', '(', '<', '>', '=', ':'])
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .collect()
}

/// The version of the package `name` itself, not of one that provides it.
fn installed(install: &Install, name: &str) -> Option<String> {
    match install {
        Install::Deb { .. } => {
            let format = "${db:Status-Status} ${Version}\n";
            let answer = query("dpkg-query", ["-W", "-f", format, name])?;
            let version = answer.lines().next()?.strip_prefix("installed ")?;
            Some(version.to_owned())
        }
        Install::Pacman { .. } => {
            let answer = query("pacman", ["-Q", name])?;
            let (found, version) = answer.split_once(' ')?;
            (found == name).then(|| version.to_owned())
        }
        _ => {
            let answer = query("rpm", ["-q", "--qf", RPM, name])?;
            Some(answer.lines().last()?.split_once(' ')?.1.to_owned())
        }
    }
}

/// The installed packages of other names that stand in for `name`.
fn providers(install: &Install, name: &str) -> Vec<String> {
    let answer = match install {
        Install::Deb { .. } => {
            let format = "${db:Status-Status}\t${Package}\t${Provides}\n";
            let answer = query("dpkg-query", ["-W", "-f", format]).unwrap_or_default();
            return answer
                .lines()
                .filter_map(|line| {
                    let mut fields = line.split('\t');
                    let (status, package) = (fields.next()?, fields.next()?);
                    let provided = names(fields.next()?, [',', '|']);
                    (status == "installed" && provided.iter().any(|other| other == name))
                        .then(|| package.to_owned())
                })
                .collect();
        }
        Install::Pacman { .. } => query("pacman", ["-Q", name]),
        _ => query("rpm", ["-q", "--whatprovides", "--qf", RPM, name]),
    };
    answer
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split(' ').next().map(str::to_owned))
        .collect()
}

/// Whether the version `installed` is `new` or later, as the package tool orders them.
fn at_least(install: &Install, installed: &str, new: &str) -> Option<bool> {
    let order = match install {
        Install::Deb { .. } => {
            let compared = tool("dpkg", ["--compare-versions", installed, "ge", new]).ok()?;
            return Some(compared.status.success());
        }
        Install::Pacman { .. } => query("vercmp", [installed, new])?,
        _ => {
            let plain = |text: &str| {
                text.chars()
                    .all(|c| c.is_ascii_alphanumeric() || ":-._+~^".contains(c))
            };
            if !plain(installed) || !plain(new) {
                return None;
            }
            let script = format!("%{{lua:print(rpm.vercmp('{installed}', '{new}'))}}");
            query("rpm", ["--eval", &script])?
        }
    };
    order.parse::<i32>().ok().map(|order| order >= 0)
}

/// What a successful command printed.
fn query<I, S>(program: &str, args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let output = in_english(&mut Command::new(program))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
}

/// Installs an update's packages with the system's package tool, which asks for the password once.
pub(super) fn packages(app: &str, install: &Install, files: &[PathBuf]) -> Result<(), Error> {
    let own = match install {
        Install::Pacman { package, .. } => package,
        _ => app,
    };
    let arch = matches!(install, Install::Pacman { .. });
    if arch
        && !files
            .iter()
            .any(|file| read(install, file).is_some_and(|new| new.name == own))
    {
        return Err(Error::Malformed);
    }
    let all = files;
    let files = needed(own, install, all);
    if files.is_empty() {
        return Ok(());
    }
    let replaces = clash(own, install, all, &files)?;
    let tools: &[&[&str]] = match install {
        Install::Deb { .. } if replaces => &[APT],
        Install::Deb { .. } => &[&[APT, &["--no-remove"]].concat()],
        Install::Pacman { .. } => &[&["pacman", "-U", "--noconfirm"]],
        _ => &[
            &["dnf", "install", "-y"],
            &[
                "zypper",
                "--non-interactive",
                "install",
                "--allow-unsigned-rpm",
            ],
        ],
    };
    let (path, args) = tools
        .iter()
        .find_map(|words| Some((on_path(words[0])?, &words[1..])))
        .ok_or_else(|| Error::Install("no package tool found".to_owned()))?;
    let pkexec =
        on_path("pkexec").ok_or_else(|| Error::Install("pkexec isn't installed".to_owned()))?;
    if arch {
        wait_for_pacman()?;
    }
    let mut command = Command::new(pkexec);
    // Its own agent would ask in a terminal that nobody may be looking at.
    command.arg("--disable-internal-agent").arg(path).args(args);
    command.args(&files).stdin(Stdio::null());
    if arch {
        in_english(&mut command);
    }
    let output = command
        .output()
        .map_err(|error| Error::Install(format!("pkexec: {error}")))?;
    authorized(&output)?;
    let said = [output.stderr.as_slice(), &output.stdout].concat();
    match output.status.success() {
        true => Ok(()),
        false
            if let Some(other) =
                outdated(own, install, all, &files, &String::from_utf8_lossy(&said)) =>
        {
            Err(Error::Conflict(other))
        }
        false if arch => {
            let new: Vec<_> = files
                .iter()
                .filter_map(|file| Some(read(install, file)?.name))
                .collect();
            Err(pacman_error(&String::from_utf8_lossy(&said), &new)
                .unwrap_or_else(|| Error::Install(last_line(&output))))
        }
        false => Err(Error::Install(last_line(&output))),
    }
}

const APT: &[&str] = &["apt-get", "install", "-y", "-o", "DPkg::Lock::Timeout=120"];

/// Fails when installing `files` would remove another package or conflict with it, before asking for a password.
/// Otherwise it gives whether they remove one that the app's own new package replaces.
fn clash(own: &str, install: &Install, all: &[PathBuf], files: &[&Path]) -> Result<bool, Error> {
    let tried = |words: &[&str]| {
        let output = in_english(&mut Command::new(words[0]))
            .args(&words[1..])
            .args(files)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let said = [output.stdout.as_slice(), &output.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        Some((output.status.success(), said))
    };
    let mut replaces = false;
    let other = match install {
        Install::Deb { .. } => {
            let replaced = files
                .iter()
                .filter(|file| read(install, file).is_some_and(|new| new.name == own))
                .filter_map(|file| {
                    let field = [OsStr::new("-f"), file.as_os_str(), OsStr::new("Replaces")];
                    query("dpkg-deb", field)
                })
                .flat_map(|list| names(&list, [',', '|']))
                .collect::<Vec<_>>();
            let (possible, said) = tried(&["apt-get", "-s", "install", "-y"]).unwrap_or_default();
            if !possible && let Some(other) = outdated(own, install, all, files, &said) {
                return Err(Error::Conflict(other));
            }
            let mut removed = apt_removes(&said);
            removed.retain(|name| {
                !files
                    .iter()
                    .any(|file| read(install, file).is_some_and(|new| new.name == *name))
            });
            replaces = !removed.is_empty();
            removed.into_iter().find(|name| !replaced.contains(name))
        }
        Install::Rpm { .. } => {
            tried(&["rpm", "-U", "--test", "--nosignature"]).and_then(|(_, said)| {
                rpm_conflict(&said).or_else(|| {
                    let missing: Vec<_> = said
                        .lines()
                        .filter(|line| line.contains(" is needed by "))
                        .collect();
                    outdated(own, install, all, files, &missing.join("\n"))
                })
            })
        }
        Install::Pacman { .. } => tried(&["pacman", "-U", "--print", "--noconfirm"])
            .filter(|(possible, _)| !possible)
            .and_then(|(_, said)| outdated(own, install, all, files, &said)),
        _ => None,
    };
    match other {
        Some(other) => Err(Error::Conflict(other)),
        None => Ok(replaces),
    }
}

/// The installed package that stands in for a helper left out of `files`, when the tool's failure names that helper: its
/// own copy is too old for the update.
fn outdated(
    own: &str,
    install: &Install,
    all: &[PathBuf],
    files: &[&Path],
    said: &str,
) -> Option<String> {
    all.iter()
        .filter(|file| !files.contains(&file.as_path()))
        .filter_map(|file| Some(read(install, file)?.name))
        .filter(|helper| mentions(said, helper) && installed(install, helper).is_none())
        .find_map(|helper| {
            providers(install, &helper)
                .into_iter()
                .find(|name| name != own)
        })
}

/// Whether `text` has `name` as a whole package name.
pub(super) fn mentions(text: &str, name: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || "-_.+".contains(c)))
        .any(|word| word == name)
}

/// The packages that a simulated `apt-get install` removes, or both sides of a conflict that stops it.
pub(super) fn apt_removes(said: &str) -> Vec<String> {
    let first = |list: &str| names(list, [',', '|']).into_iter().next();
    let mut found = Vec::new();
    for line in said.lines() {
        if let Some(removed) = line.strip_prefix("Remv ") {
            found.extend(first(removed));
        } else if let Some((one, rest)) = line.split_once(" : ") {
            let other = ["Conflicts: ", "Breaks: "]
                .iter()
                .find_map(|relation| rest.strip_prefix(relation));
            if let Some(other) = other {
                found.extend([first(one), first(other)].into_iter().flatten());
            }
        }
    }
    found
}

/// The installed package that `rpm --test` finds a conflict with.
pub(super) fn rpm_conflict(said: &str) -> Option<String> {
    let (one, other) = said
        .lines()
        .find_map(|line| line.trim().split_once(" conflicts with "))?;
    match other.strip_prefix("(installed) ") {
        Some(installed) => installed.rsplitn(3, '-').nth(2).map(str::to_owned),
        None => one.split(' ').next().map(str::to_owned),
    }
}

/// Why pkexec ran nothing: it exits 126 when the password prompt is dismissed, and 127 otherwise.
pub(super) fn authorized(output: &Output) -> Result<(), Error> {
    let reason = String::from_utf8_lossy(&output.stderr);
    match output.status.code() {
        Some(126) => Err(Error::Canceled),
        Some(127) if reason.contains("No authentication agent found") => Err(Error::NoPrompt),
        Some(127) if reason.contains("Not authorized") => Err(Error::Refused),
        _ => Ok(()),
    }
}

/// Gives another pacman a while to finish, before asking for a password that would be wasted.
fn wait_for_pacman() -> Result<(), Error> {
    for _ in 0..30 {
        if !Path::new("/var/lib/pacman/db.lck").exists() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    Err(Error::Busy)
}

/// What stopped pacman from installing the packages `new`, from its error line and the detail under it, as its last line may only be advice.
pub(super) fn pacman_error(output: &str, new: &[String]) -> Option<Error> {
    if output.contains("unable to lock database") {
        return Some(Error::Busy);
    }
    let conflict = output.lines().find_map(|line| {
        let (one, rest) = line.strip_prefix(":: ")?.split_once(" and ")?;
        let (other, _) = rest.split_once(" are in conflict")?;
        [one, other]
            .into_iter()
            .filter_map(|package| package.rsplitn(3, '-').nth(2))
            .find(|name| !new.iter().any(|new| new == name))
    });
    if let Some(other) = conflict {
        return Some(Error::Conflict(other.to_owned()));
    }
    let error = output
        .lines()
        .find_map(|line| line.strip_prefix("error: "))?;
    let detail = output
        .lines()
        .filter_map(|line| line.strip_prefix(":: "))
        .rfind(|line| !line.contains("[y/N]") && !line.contains("[Y/n]"));
    Some(Error::Install(match detail {
        Some(detail) => format!("{error}: {detail}"),
        None => error.to_owned(),
    }))
}

/// Replaces `target` with a copy of `new` by a rename in its own folder, keeping its permissions.
fn replace_file(target: &Path, new: &Path) -> Result<(), Error> {
    let folder = target.parent().ok_or(Error::Malformed)?;
    let name = target
        .file_name()
        .ok_or(Error::Malformed)?
        .to_string_lossy();
    let staged = folder.join(format!(".{name}.update"));
    std::fs::copy(new, &staged)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            std::fs::metadata(target).map_or(0o755, |metadata| metadata.permissions().mode());
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(mode | 0o755))?;
    }
    std::fs::rename(&staged, target).inspect_err(|_| {
        let _ = std::fs::remove_file(&staged);
    })?;
    Ok(())
}

/// The folder in an unpacked archive that holds `bin/NAME`: its top, `usr`, or either inside one folder.
pub(super) fn source_root(unpacked: &Path, name: &str) -> Option<PathBuf> {
    let mut candidates = vec![unpacked.to_path_buf(), unpacked.join("usr")];
    if let Ok(entries) = std::fs::read_dir(unpacked) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                candidates.push(entry.path());
                candidates.push(entry.path().join("usr"));
            }
        }
    }
    candidates
        .into_iter()
        .find(|root| root.join("bin").join(name).is_file())
}

/// Installs a tarball's tree over `prefix`, or just its binary over `exe` when the binary isn't in a `bin` folder.
pub(super) fn tarball(
    name: &str,
    archive: &Path,
    folder: &Path,
    exe: &Path,
    prefix: Option<&Path>,
) -> Result<(), Error> {
    let unpacked = folder.join("unpacked");
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked)?;
    succeed(tool(
        "tar",
        [
            OsStr::new("-xzf"),
            archive.as_os_str(),
            OsStr::new("-C"),
            unpacked.as_os_str(),
        ],
    )?)?;
    let running = exe.file_name().unwrap_or_default().to_string_lossy();
    let (root, name) = [&running, name]
        .into_iter()
        .find_map(|name| Some((source_root(&unpacked, name)?, name)))
        .ok_or(Error::Malformed)?;
    let Some(prefix) = prefix else {
        return replace_file(exe, &root.join("bin").join(name));
    };
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    for file in files {
        let relative = file.strip_prefix(&root).map_err(|_| Error::Malformed)?;
        let target = prefix.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let desktop = file
            .extension()
            .is_some_and(|extension| extension == "desktop");
        if desktop {
            let new = std::fs::read_to_string(&file)?;
            let old = std::fs::read_to_string(&target).ok();
            std::fs::write(&file, desktop_entry(&new, old.as_deref(), name, exe))?;
        }
        replace_file(&target, &file)?;
    }
    Ok(())
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// A new desktop entry that runs `exe` by its full path when the installed one did.
pub(super) fn desktop_entry(new: &str, old: Option<&str>, name: &str, exe: &Path) -> String {
    let full_path = old.is_some_and(|old| {
        old.lines().any(|line| {
            line.strip_prefix("Exec=")
                .is_some_and(|value| value.starts_with('/'))
        })
    });
    if !full_path {
        return new.to_owned();
    }
    let exe = exe.to_string_lossy();
    let exe = if exe.contains(char::is_whitespace) {
        format!("\"{exe}\"")
    } else {
        exe.into_owned()
    };
    let mut entry: String = new
        .lines()
        .map(|line| {
            for key in ["Exec=", "TryExec="] {
                if let Some(value) = line.strip_prefix(key) {
                    let (program, rest) = value.split_at(value.find(' ').unwrap_or(value.len()));
                    if program == name {
                        return format!("{key}{exe}{rest}");
                    }
                }
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n");
    if new.ends_with('\n') {
        entry.push('\n');
    }
    entry
}

/// The identifier and team ID a Mac bundle is signed with.
fn mac_signing(bundle: &Path) -> Option<(String, String)> {
    let output = tool(
        "codesign",
        [
            OsStr::new("-dv"),
            OsStr::new("--verbose=2"),
            bundle.as_os_str(),
        ],
    )
    .ok()?;
    let details = String::from_utf8_lossy(&output.stderr);
    let field = |name: &str| {
        details
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::to_owned)
            .filter(|value| !value.is_empty() && value != "not set")
    };
    Some((field("Identifier=")?, field("TeamIdentifier=")?))
}

/// Swaps in the bundle from a disk image, once it is signed like the installed one and notarized.
fn disk_image(image: &Path, folder: &Path, bundle: &Path) -> Result<(), Error> {
    let mount = folder.join("mount");
    std::fs::create_dir_all(&mount)?;
    let attach = [
        OsStr::new("attach"),
        OsStr::new("-nobrowse"),
        OsStr::new("-readonly"),
        OsStr::new("-noautoopen"),
        OsStr::new("-mountpoint"),
        mount.as_os_str(),
        image.as_os_str(),
    ];
    succeed(tool("hdiutil", attach)?)?;
    let result = swap_bundle(&mount, bundle);
    let _ = tool("hdiutil", [OsStr::new("detach"), mount.as_os_str()]);
    result
}

fn swap_bundle(mount: &Path, bundle: &Path) -> Result<(), Error> {
    let name = bundle.file_name().ok_or(Error::Malformed)?;
    let new = mount.join(name);
    let (identifier, team) = mac_signing(bundle).ok_or(Error::Unsigned)?;
    let requirement = format!(
        "=anchor apple generic and identifier \"{identifier}\" and certificate leaf[subject.OU] = \"{team}\""
    );
    let verify = [
        OsStr::new("--verify"),
        OsStr::new("--deep"),
        OsStr::new("--strict"),
        OsStr::new("-R"),
        OsStr::new(&requirement),
        new.as_os_str(),
    ];
    succeed(tool("codesign", verify)?).map_err(|_| Error::Unsigned)?;
    let assessed = tool(
        "spctl",
        [
            OsStr::new("--assess"),
            OsStr::new("--type"),
            OsStr::new("execute"),
            OsStr::new("-v"),
            new.as_os_str(),
        ],
    )?;
    if !assessed.status.success()
        || !String::from_utf8_lossy(&assessed.stderr).contains("Notarized Developer ID")
    {
        return Err(Error::Unsigned);
    }
    let parent = bundle.parent().ok_or(Error::Malformed)?;
    let name = name.to_string_lossy();
    let staged = parent.join(format!(".{name}.update"));
    let old = parent.join(format!(".{name}.old"));
    let _ = std::fs::remove_dir_all(&staged);
    let _ = std::fs::remove_dir_all(&old);
    succeed(tool("ditto", [new.as_os_str(), staged.as_os_str()])?)?;
    std::fs::rename(bundle, &old)?;
    if let Err(error) = std::fs::rename(&staged, bundle) {
        let _ = std::fs::rename(&old, bundle);
        return Err(error.into());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Where a .pkg puts the app: /Applications when it's there, otherwise the copy that ran.
fn installed_bundle(bundle: &Path) -> PathBuf {
    bundle
        .file_name()
        .map(|name| Path::new("/Applications").join(name))
        .filter(|installed| installed.exists())
        .unwrap_or_else(|| bundle.to_path_buf())
}

/// Installs a signed, notarized .pkg through Apple's Installer, which asks for the password itself.
fn package(file: &Path, bundle: &Path, version: &str) -> Result<(), Error> {
    let (_, team) = mac_signing(bundle).ok_or(Error::Unsigned)?;
    let checked = tool(
        "pkgutil",
        [OsStr::new("--check-signature"), file.as_os_str()],
    )?;
    let report = String::from_utf8_lossy(&checked.stdout);
    let signed = report.contains(&format!("Developer ID Installer: {SIGNER} ({team})"));
    if !checked.status.success()
        || !signed
        || !report.contains("trusted by the Apple notary service")
    {
        return Err(Error::Unsigned);
    }
    let installer = ["-W", "-b", "com.apple.installer"].map(OsStr::new);
    succeed(tool(
        "open",
        installer.into_iter().chain([file.as_os_str()]),
    )?)?;
    // Installer quits the same way whether it installed or not, so the installed app's version tells.
    let plist = installed_bundle(bundle).join("Contents").join("Info.plist");
    let key = ["-extract", "CFBundleShortVersionString", "raw", "-o", "-"].map(OsStr::new);
    let read = tool("plutil", key.into_iter().chain([plist.as_os_str()]))?;
    if read.status.success() && String::from_utf8_lossy(&read.stdout).trim() == version {
        Ok(())
    } else {
        Err(Error::Canceled)
    }
}

/// Whether Windows finds `file` validly signed by `SIGNER`.
fn authenticode(file: &Path) -> Result<(), Error> {
    let script = "$s = Get-AuthenticodeSignature -LiteralPath $env:SCRAMBLE_UI_FILE; \"$($s.Status)|$($s.SignerCertificate.Subject)\"";
    let output = powershell(script, file)?;
    let report = String::from_utf8_lossy(&output.stdout);
    if signed_by_us(report.trim()) {
        Ok(())
    } else {
        Err(Error::Unsigned)
    }
}

/// Runs a PowerShell script that finds `file` in `SCRAMBLE_UI_FILE`.
fn powershell(script: &str, file: &Path) -> Result<Output, Error> {
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("SCRAMBLE_UI_FILE", file)
        // Set by PowerShell 7 when the app was started from it, and its modules don't load here.
        .env_remove("PSModulePath")
        .stdin(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    Ok(command.output()?)
}

pub(super) fn signed_by_us(report: &str) -> bool {
    report.split_once('|').is_some_and(|(status, subject)| {
        status == "Valid"
            && subject
                .split(", ")
                .any(|part| part == format!("CN={SIGNER}") || part == format!("O={SIGNER}"))
    })
}

fn msi(file: &Path) -> Result<(), Error> {
    authenticode(file)?;
    let output = tool(
        "msiexec",
        [
            OsStr::new("/i"),
            file.as_os_str(),
            OsStr::new("/passive"),
            OsStr::new("/norestart"),
        ],
    )?;
    match output.status.code() {
        Some(0 | 3010) => Ok(()),
        Some(1602) => Err(Error::Canceled),
        code => Err(Error::Install(format!("msiexec exit code {code:?}"))),
    }
}

/// Installs an MSIX package over the app's own, closing what still runs from it.
fn msix(file: &Path) -> Result<(), Error> {
    authenticode(file)?;
    let script = "try { Add-AppxPackage -Path $env:SCRAMBLE_UI_FILE -ForceApplicationShutdown -ErrorAction Stop } catch { [Console]::Error.WriteLine($_.Exception.Message.Split(\"`n\")[0]); exit 1 }";
    succeed(powershell(script, file)?)?;
    Ok(())
}

/// Replaces the files in the app's folder with the zip's, putting the old ones back if one fails.
fn zip(name: &str, archive: &Path, folder: &Path, exe: &Path) -> Result<(), Error> {
    let unpacked = folder.join("unpacked");
    let _ = std::fs::remove_dir_all(&unpacked);
    std::fs::create_dir_all(&unpacked)?;
    succeed(tool(
        "tar",
        [
            OsStr::new("-xf"),
            archive.as_os_str(),
            OsStr::new("-C"),
            unpacked.as_os_str(),
        ],
    )?)?;
    let running = exe.file_stem().unwrap_or_default().to_string_lossy();
    let (root, program) = [&running, name]
        .into_iter()
        .find_map(|name| zip_root(&unpacked, name))
        .ok_or(Error::Malformed)?;
    authenticode(&root.join(&program))?;
    replace_tree(&root, zip_target(exe, &program).ok_or(Error::Malformed)?)
}

/// The folder in an unpacked zip that holds the app, and its program there: `NAME.exe` or `bin/NAME.exe`.
pub(super) fn zip_root(unpacked: &Path, name: &str) -> Option<(PathBuf, PathBuf)> {
    let program = PathBuf::from(format!("{name}.exe"));
    let programs = [Path::new("bin").join(&program), program];
    let mut roots = vec![unpacked.to_path_buf()];
    for entry in std::fs::read_dir(unpacked).ok()?.flatten() {
        roots.push(entry.path());
    }
    roots.into_iter().find_map(|root| {
        let program = programs
            .iter()
            .find(|program| root.join(program).is_file())?;
        Some((root, program.clone()))
    })
}

/// The folder a zip goes over: the one above `bin` when its program is in `bin`.
pub(super) fn zip_target<'a>(exe: &'a Path, program: &Path) -> Option<&'a Path> {
    let folder = exe.parent()?;
    if program.starts_with("bin") {
        let bin = folder.file_name()?.eq_ignore_ascii_case("bin");
        return folder.parent().filter(|_| bin);
    }
    Some(folder)
}

/// Puts the files under `root` over those in `target`, or the old ones back if one fails.
pub(super) fn replace_tree(root: &Path, target: &Path) -> Result<(), Error> {
    let mut files = Vec::new();
    collect(root, &mut files)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut placed: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<(), Error> {
        for file in &files {
            let relative = file.strip_prefix(root).map_err(|_| Error::Malformed)?;
            let destination = target.join(relative);
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if destination.exists() {
                let mut old = destination.clone().into_os_string();
                old.push(".old");
                let old = PathBuf::from(old);
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&destination, &old)?;
                moved.push((destination.clone(), old));
            }
            std::fs::copy(file, &destination)?;
            placed.push(destination);
        }
        Ok(())
    })();
    if result.is_err() {
        for path in &placed {
            if !moved.iter().any(|(destination, _)| destination == path) {
                let _ = std::fs::remove_file(path);
            }
        }
        for (destination, old) in moved.iter().rev() {
            let _ = std::fs::remove_file(destination);
            let _ = std::fs::rename(old, destination);
        }
    } else {
        for (_, old) in &moved {
            let _ = std::fs::remove_file(old);
        }
    }
    result
}
