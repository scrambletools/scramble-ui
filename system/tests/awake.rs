//! Against a desktop of the test's own, on a bus of its own.
#![cfg(all(target_os = "linux", feature = "awake"))]

mod bus;

use std::collections::HashMap;
use std::io::{PipeReader, Read, pipe};
use std::sync::mpsc::{Sender, channel};

use bus::{alone, next};
use scramble_system::awake::{Awake, hold};
use zbus::blocking::connection;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue};

struct Saver(Sender<String>);

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Saver {
    fn inhibit(&self, app: &str, why: &str) -> u32 {
        self.0.send(format!("{app}: {why}")).unwrap();
        7
    }

    fn un_inhibit(&self, cookie: u32) {
        self.0.send(format!("over {cookie}")).unwrap();
    }
}

struct Login(Sender<(String, PipeReader)>);

#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Login {
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> OwnedFd {
        let (reader, writer) = pipe().unwrap();
        let asked = format!("{what} {who} {why} {mode}");
        self.0.send((asked, reader)).unwrap();
        std::os::fd::OwnedFd::from(writer).into()
    }
}

struct Portal(Sender<(u32, String)>);

#[zbus::interface(name = "org.freedesktop.portal.Inhibit")]
impl Portal {
    fn inhibit(
        &self,
        _window: &str,
        flags: u32,
        options: HashMap<String, OwnedValue>,
    ) -> OwnedObjectPath {
        let why = <&str>::try_from(&options["reason"]).unwrap().to_owned();
        self.0.send((flags, why)).unwrap();
        OwnedObjectPath::try_from("/request").unwrap()
    }
}

#[test]
fn a_desktop_with_a_screen_saver() {
    alone("with_a_screen_saver", |_| ());
}

#[test]
fn a_desktop_with_a_portal() {
    alone("with_a_portal", |_| ());
}

#[test]
#[ignore = "needs a bus of its own"]
fn with_a_screen_saver() {
    let (saver, saved) = channel();
    let (login, idle) = channel();
    let _bus = connection::Builder::session()
        .and_then(|bus| bus.serve_at("/org/freedesktop/ScreenSaver", Saver(saver)))
        .and_then(|bus| bus.serve_at("/org/freedesktop/login1", Login(login)))
        .and_then(|bus| bus.name("org.freedesktop.ScreenSaver"))
        .and_then(|bus| bus.name("org.freedesktop.login1"))
        .and_then(|bus| bus.build())
        .unwrap();
    let over = |asked: (String, PipeReader)| {
        assert_eq!(asked.0, "idle run.sample Testing block");
        let mut rest = Vec::new();
        let mut file = asked.1;
        file.read_to_end(&mut rest).unwrap();
    };
    let held = hold(Awake::Screen, "run.sample", "Testing").unwrap();
    assert_eq!(next(&saved), "run.sample: Testing");
    drop(held);
    assert_eq!(next(&saved), "over 7");
    over(next(&idle));

    drop(hold(Awake::Computer, "run.sample", "Testing").unwrap());
    over(next(&idle));
    assert!(saved.try_recv().is_err());
}

#[test]
#[ignore = "needs a bus of its own"]
fn with_a_portal() {
    hold(Awake::Screen, "run.sample", "Testing").unwrap_err();
    let (portal, asked) = channel();
    let _bus = connection::Builder::session()
        .and_then(|bus| bus.serve_at("/org/freedesktop/portal/desktop", Portal(portal)))
        .and_then(|bus| bus.name("org.freedesktop.portal.Desktop"))
        .and_then(|bus| bus.build())
        .unwrap();
    let _screen = hold(Awake::Screen, "run.sample", "Testing").unwrap();
    assert_eq!(next(&asked), (12, "Testing".to_owned()));
    let _computer = hold(Awake::Computer, "run.sample", "Testing").unwrap();
    assert_eq!(next(&asked), (4, "Testing".to_owned()));
}
