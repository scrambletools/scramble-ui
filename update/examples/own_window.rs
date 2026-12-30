//! An app that shows updates without iced: it prints what its own window would show, or updates when given `update`.

use scramble_update::{App, Kind, MacFormat, Notice, Restart};

const APP: App = App {
    name: "viib",
    repo: match option_env!("UPDATE_REPO") {
        Some(repo) => repo,
        None => "https://viib.run/updates",
    },
    version: match option_env!("UPDATE_VERSION") {
        Some(version) => version,
        None => "1.0",
    },
    production: true,
    key: match option_env!("UPDATE_KEY") {
        Some(key) => key,
        None => "",
    },
    mac: MacFormat::DiskImage,
    installs: &[
        Kind::Msix,
        Kind::WindowsMsi,
        Kind::WindowsZip,
        Kind::MacDiskImage,
        Kind::AppImage,
        Kind::Tarball,
        Kind::Deb,
        Kind::Rpm,
        Kind::Pacman,
    ],
    arch: None,
};

fn say(line: &str) {
    println!("{line}");
    if let Some(log) = option_env!("UPDATE_LOG") {
        use std::io::Write;
        let file = std::fs::File::options().create(true).append(true).open(log);
        let _ = file.and_then(|mut file| writeln!(file, "{}: {line}", APP.version));
    }
}

fn main() {
    if let Some(code) = scramble_update::run_helper(&APP) {
        std::process::exit(code);
    }
    scramble_update::set_language("en");
    if scramble_update::from_store(&APP) {
        return say("from a store: show nothing about updates");
    }
    let last = scramble_update::finished(&APP);
    match &last {
        Some(last) => match &last.result {
            Ok(()) => say(&format!("updated to {}", last.version)),
            Err(error) => say(&format!(
                "not updated: {}",
                scramble_update::reason(&APP, error)
            )),
        },
        None => say("started"),
    }
    let install = scramble_update::detect(&APP);
    say(&format!("{install:?}"));
    let release = match scramble_update::check(&APP, &install) {
        Ok(Some(release)) => release,
        Ok(None) => return say("up to date"),
        Err(error) => {
            return say(&format!(
                "{} {error}",
                scramble_update::reason(&APP, &error)
            ));
        }
    };
    say(&format!("{} is available", release.shown));
    if release.target.is_none() {
        let notice: Notice = install.notice(&APP);
        say(&notice.text(&APP));
        return say(notice.command().unwrap_or_default());
    }
    let asked = std::env::args().any(|argument| argument == "update");
    if last.is_some() || !(asked || option_env!("UPDATE_LOG").is_some()) {
        return;
    }
    let started = scramble_update::download(&APP, &release, |_, _| ())
        .and_then(|_| scramble_update::start(&APP, &install, &release, &Restart::default()));
    match started {
        Ok(()) => say("quitting to install"),
        Err(error) => say(&scramble_update::reason(&APP, &error)),
    }
}
