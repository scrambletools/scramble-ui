//! Against a desktop's portal of the test's own, on a bus of its own.
#![cfg(all(target_os = "linux", feature = "links", feature = "look"))]

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_executor::block_on;
use scramble_system::links;
use scramble_system::look::{self, Look};
use zbus::blocking::{Connection, connection};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Value};

const PATH: &str = "/org/freedesktop/portal/desktop";
const APPEARANCE: &str = "org.freedesktop.appearance";
const INTERFACE: &str = "org.gnome.desktop.interface";
const BUS: &str = r#"<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"#;

type Chosen = Arc<Mutex<HashMap<String, HashMap<String, OwnedValue>>>>;

struct Settings(Chosen);

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Settings {
    fn read_all(&self, namespaces: Vec<String>) -> HashMap<String, HashMap<String, OwnedValue>> {
        let chosen = self.0.lock().unwrap();
        let asked = chosen.iter().filter(|(name, _)| namespaces.contains(name));
        asked
            .map(|(name, settings)| (name.clone(), settings.clone()))
            .collect()
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Value<'_>,
    ) -> zbus::Result<()>;
}

struct Opener(Sender<String>);

impl Opener {
    async fn answer(
        &self,
        opened: String,
        options: &HashMap<String, OwnedValue>,
        header: &Header<'_>,
        bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let _ = self.0.send(opened);
        let sender = header.sender().unwrap();
        let name = sender.trim_start_matches(':').replace('.', "_");
        let token = <&str>::try_from(&options["handle_token"]).unwrap();
        let path = OwnedObjectPath::try_from(format!("{PATH}/request/{name}/{token}")).unwrap();
        let nothing = HashMap::<&str, Value<'_>>::new();
        let request = "org.freedesktop.portal.Request";
        bus.emit_signal(
            Some(sender.as_str()),
            &path,
            request,
            "Response",
            &(0u32, nothing),
        )
        .await?;
        Ok(path)
    }
}

fn named(file: &OwnedFd) -> String {
    let file = File::from(file.as_fd().try_clone_to_owned().unwrap());
    let number = std::os::fd::AsRawFd::as_raw_fd(&file);
    let name = std::fs::read_link(format!("/proc/self/fd/{number}")).unwrap();
    name.display().to_string()
}

#[zbus::interface(name = "org.freedesktop.portal.OpenURI")]
impl Opener {
    #[zbus(name = "OpenURI")]
    async fn open_uri(
        &self,
        _parent: &str,
        uri: &str,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.answer(uri.to_owned(), &options, &header, bus).await
    }

    async fn open_file(
        &self,
        _parent: &str,
        file: OwnedFd,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let opened = format!("file {}", named(&file));
        self.answer(opened, &options, &header, bus).await
    }

    async fn open_directory(
        &self,
        _parent: &str,
        file: OwnedFd,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let opened = format!("folder of {}", named(&file));
        self.answer(opened, &options, &header, bus).await
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        5
    }
}

struct Portal {
    bus: Connection,
    chosen: Chosen,
    opened: Receiver<String>,
}

impl Portal {
    fn new() -> Self {
        let chosen = Chosen::default();
        let (sender, opened) = channel();
        let bus = connection::Builder::session()
            .and_then(|bus| bus.serve_at(PATH, Settings(chosen.clone())))
            .and_then(|bus| bus.serve_at(PATH, Opener(sender)))
            .and_then(|bus| bus.name("org.freedesktop.portal.Desktop"))
            .and_then(|bus| bus.build())
            .unwrap();
        Self {
            bus,
            chosen,
            opened,
        }
    }

    fn choose(&self, namespace: &str, key: &str, value: impl Into<Value<'static>>) {
        let value = value.into();
        let settings = &mut *self.chosen.lock().unwrap();
        let settings = settings.entry(namespace.to_owned()).or_default();
        settings.insert(key.to_owned(), value.try_to_owned().unwrap());
        let emitter = SignalEmitter::new(self.bus.inner(), PATH).unwrap();
        block_on(Settings::setting_changed(&emitter, namespace, key, value)).unwrap();
    }
}

fn next<T>(from: &Receiver<T>) -> T {
    from.recv_timeout(Duration::from_secs(10)).unwrap()
}

/// Runs one of the tests below again, with a bus that has nothing but the test.
fn alone(test: &str, change: impl FnOnce(&mut Command)) {
    let folder = tempfile::tempdir().unwrap();
    let config = folder.path().join("bus.conf");
    std::fs::write(&config, BUS).unwrap();
    let mut run = Command::new("dbus-run-session");
    run.arg(format!("--config-file={}", config.display()))
        .arg("--")
        .arg(std::env::current_exe().unwrap())
        .args([test, "--exact", "--ignored", "--nocapture"]);
    change(&mut run);
    assert!(run.status().unwrap().success(), "{test}");
}

#[test]
fn a_desktop_with_a_portal() {
    alone("with_a_portal", |_| ());
}

#[test]
fn a_desktop_without_one() {
    let folder = tempfile::tempdir().unwrap();
    let opener = folder.path().join("xdg-open");
    let opened = folder.path().join("opened");
    let script = "#!/bin/sh\necho \"$1\" >> \"$OPENED.part\"\nmv \"$OPENED.part\" \"$OPENED\"\n";
    std::fs::write(&opener, script).unwrap();
    let rights = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&opener, rights).unwrap();
    let path = std::env::var("PATH").unwrap();
    alone("without_a_portal", |run| {
        run.env("PATH", format!("{}:{path}", folder.path().display()))
            .env("OPENED", &opened);
    });
}

#[test]
#[ignore = "needs a bus of its own"]
fn with_a_portal() {
    let portal = Portal::new();
    portal.choose(APPEARANCE, "color-scheme", 1u32);
    portal.choose(INTERFACE, "text-scaling-factor", 1.5);
    portal.choose(INTERFACE, "enable-animations", true);
    let expected = Look {
        dark: Some(true),
        accent: None,
        text_scale: 1.5,
        animations: Some(true),
    };
    assert_eq!(look::now(), expected);
    assert_eq!(block_on(look::read()), expected);

    let (sender, looks) = channel();
    let following = look::follow(move |look| sender.send(look).unwrap());
    assert_eq!(next(&looks), expected);
    std::thread::sleep(Duration::from_secs(1));
    portal.choose(APPEARANCE, "color-scheme", 2u32);
    portal.choose(APPEARANCE, "accent-color", (0.0, 0.5, 1.0));
    let expected = Look {
        dark: Some(false),
        accent: Some([0, 128, 255]),
        ..expected
    };
    assert_eq!(next(&looks), expected);
    portal.choose(INTERFACE, "gtk-theme", "another");
    portal.choose(APPEARANCE, "reduced-motion", 1u32);
    let expected = Look {
        animations: Some(false),
        ..expected
    };
    assert_eq!(next(&looks), expected);
    drop(following);
    let ended = looks.recv_timeout(Duration::from_secs(10));
    assert_eq!(ended, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));

    block_on(links::open("https://example.com/a?b=c".into())).unwrap();
    assert_eq!(next(&portal.opened), "https://example.com/a?b=c");
    block_on(links::open("file:///etc/passwd".into())).unwrap_err();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().canonicalize().unwrap().join("a b.txt");
    std::fs::write(&file, "a").unwrap();
    block_on(links::open_path(file.clone())).unwrap();
    assert_eq!(next(&portal.opened), format!("file {}", file.display()));
    block_on(links::show(file.clone())).unwrap();
    let shown = format!("folder of {}", file.display());
    assert_eq!(next(&portal.opened), shown);
    block_on(links::open_path(folder.path().join("none"))).unwrap_err();
}

#[test]
#[ignore = "needs a bus of its own"]
fn without_a_portal() {
    assert_eq!(look::now(), Look::default());
    let (sender, looks) = channel();
    let _following = look::follow(move |look| sender.send(look).unwrap());
    assert_eq!(next(&looks), Look::default());

    let opened = PathBuf::from(std::env::var_os("OPENED").unwrap());
    let told = || {
        for _ in 0..100 {
            if let Ok(told) = std::fs::read_to_string(&opened) {
                std::fs::remove_file(&opened).unwrap();
                return told;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("nothing was opened");
    };
    block_on(links::open("https://example.com/".into())).unwrap();
    assert_eq!(told(), "https://example.com/\n");
    block_on(links::open_path(opened.with_file_name("xdg-open"))).unwrap();
    assert!(told().ends_with("/xdg-open\n"));
    block_on(links::show(opened.with_file_name("xdg-open"))).unwrap();
    let folder = opened.parent().unwrap().display().to_string();
    assert_eq!(told(), format!("{folder}\n"));
}
