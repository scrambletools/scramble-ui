#![cfg(all(target_os = "linux", feature = "default-app"))]
#![allow(unsafe_code)]

use std::fs;

use scramble_system::default_app::{Done, Failure, Opener, Share};

#[test]
fn an_app_becomes_the_default_and_keeps_it_under_a_new_name() {
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    // SAFETY: no other test runs in this program.
    unsafe {
        std::env::remove_var("FLATPAK_ID");
        std::env::set_var("HOME", folder.path());
        std::env::set_var("XDG_CONFIG_HOME", at("config"));
        std::env::set_var("XDG_CONFIG_DIRS", at("etc"));
        std::env::set_var("XDG_DATA_HOME", at("data"));
        std::env::set_var("XDG_DATA_DIRS", at("share"));
        std::env::set_var("XDG_CURRENT_DESKTOP", "Sample:GNOME");
    }
    let opener = Opener {
        entry: "run.sample",
        mime_types: vec!["image/png", "application/pdf"],
        ..Opener::default()
    };
    let share = |ours| Some(Share { ours, all: 2 });
    let ask = || futures_executor::block_on(opener.ask());
    assert_eq!(ask(), Err(Failure::NotInstalled));
    assert_eq!(opener.share(), share(0));

    fs::create_dir_all(at("share/applications")).unwrap();
    fs::create_dir_all(at("config")).unwrap();
    let entry = at("share/applications/run.sample.desktop");
    fs::write(&entry, "[Desktop Entry]\n").unwrap();
    let usual = "[Default Applications]\nimage/png=other.desktop\n";
    fs::write(at("share/applications/mimeapps.list"), usual).unwrap();
    fs::write(at("config/gnome-mimeapps.list"), usual).unwrap();
    assert_eq!(ask(), Ok(Done::Set));
    assert_eq!(opener.share(), share(2));
    fs::write(at("config/gnome-mimeapps.list"), usual).unwrap();
    assert_eq!(opener.share(), share(1));

    let old = "[Default Applications]\nimage/png=com.old.desktop\n";
    fs::write(at("config/gnome-mimeapps.list"), old).unwrap();
    let old = at("share/applications/com.old.desktop");
    fs::write(&old, "[Desktop Entry]\n").unwrap();
    assert!(!opener.take_over("com.old"));
    assert_eq!(opener.share(), share(1));
    fs::remove_file(&old).unwrap();
    assert!(opener.take_over("com.old"));
    assert_eq!(opener.share(), share(2));
}
