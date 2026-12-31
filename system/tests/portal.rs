//! Against a desktop's portal of the test's own, on a bus of its own.
#![cfg(all(
    target_os = "linux",
    feature = "files",
    feature = "links",
    feature = "look"
))]

use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_executor::block_on;
use scramble_system::files::{self, Dialog};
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

type Options = HashMap<String, OwnedValue>;
type Results = HashMap<&'static str, Value<'static>>;

async fn answer(
    code: u32,
    results: Results,
    options: &Options,
    header: &Header<'_>,
    bus: &zbus::Connection,
) -> zbus::fdo::Result<OwnedObjectPath> {
    let sender = header.sender().unwrap().as_str();
    let name = sender.trim_start_matches(':').replace('.', "_");
    let token = <&str>::try_from(&options["handle_token"]).unwrap();
    let path = OwnedObjectPath::try_from(format!("{PATH}/request/{name}/{token}")).unwrap();
    let request = "org.freedesktop.portal.Request";
    bus.emit_signal(Some(sender), &path, request, "Response", &(code, results))
        .await?;
    Ok(path)
}

struct Opener(Sender<String>);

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
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let _ = self.0.send(uri.to_owned());
        answer(0, Results::new(), &options, &header, bus).await
    }

    async fn open_file(
        &self,
        _parent: &str,
        file: OwnedFd,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let opened = format!("file {}", named(&file));
        let _ = self.0.send(opened);
        answer(0, Results::new(), &options, &header, bus).await
    }

    async fn open_directory(
        &self,
        _parent: &str,
        file: OwnedFd,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let opened = format!("folder of {}", named(&file));
        let _ = self.0.send(opened);
        answer(0, Results::new(), &options, &header, bus).await
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        5
    }
}

struct Dialogs {
    asked: Sender<(String, String, Options)>,
    /// What the person chooses next, where nothing is Escape.
    chooses: Arc<Mutex<Option<Results>>>,
}

impl Dialogs {
    async fn ask(
        &self,
        how: &str,
        title: &str,
        options: Options,
        header: &Header<'_>,
        bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let chosen = self.chooses.lock().unwrap().take();
        let code = if chosen.is_some() { 0 } else { 2 };
        let answered = answer(code, chosen.unwrap_or_default(), &options, header, bus).await;
        let _ = self.asked.send((how.to_owned(), title.to_owned(), options));
        answered
    }
}

#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl Dialogs {
    async fn open_file(
        &self,
        _parent: &str,
        title: &str,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.ask("open", title, options, &header, bus).await
    }

    async fn save_file(
        &self,
        _parent: &str,
        title: &str,
        options: Options,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        self.ask("save", title, options, &header, bus).await
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        4
    }
}

struct Portal {
    bus: Connection,
    chosen: Chosen,
    opened: Receiver<String>,
    asked: Receiver<(String, String, Options)>,
    chooses: Arc<Mutex<Option<Results>>>,
}

impl Portal {
    fn new() -> Self {
        let chosen = Chosen::default();
        let (sender, opened) = channel();
        let (asks, asked) = channel();
        let chooses = Arc::default();
        let dialogs = Dialogs {
            asked: asks,
            chooses: Arc::clone(&chooses),
        };
        let bus = connection::Builder::session()
            .and_then(|bus| bus.serve_at(PATH, Settings(chosen.clone())))
            .and_then(|bus| bus.serve_at(PATH, Opener(sender)))
            .and_then(|bus| bus.serve_at(PATH, dialogs))
            .and_then(|bus| bus.name("org.freedesktop.portal.Desktop"))
            .and_then(|bus| bus.build())
            .unwrap();
        Self {
            bus,
            chosen,
            opened,
            asked,
            chooses,
        }
    }

    fn will_choose(&self, addresses: &[&str]) {
        let addresses: Vec<String> = addresses.iter().map(|&one| one.to_owned()).collect();
        *self.chooses.lock().unwrap() = Some(Results::from([("uris", addresses.into())]));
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
    dialogs(&portal);
}

fn dialogs(portal: &Portal) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a b.txt");
    std::fs::write(&file, "four").unwrap();
    let pictures = || {
        Dialog::new("Pictures")
            .kind("Pictures", &["png"], &["image/*"])
            .kind("All", &[files::ANY], &[])
            .folder(Some(folder.path().into()))
    };

    portal.will_choose(&[&format!("file://{}/a%20b.txt", folder.path().display())]);
    let chosen = block_on(pictures().one()).unwrap().unwrap();
    assert_eq!((chosen.path.clone(), chosen.size), (file, Some(4)));
    assert_eq!(chosen.name.as_deref(), Some("a b.txt"));
    let (how, title, options) = next(&portal.asked);
    assert_eq!((how.as_str(), title.as_str()), ("open", "Pictures"));
    assert_eq!(bool::try_from(&options["multiple"]), Ok(false));
    type Filter = (String, Vec<(u32, String)>);
    let filters = Vec::<Filter>::try_from(options["filters"].clone()).unwrap();
    let patterns = |patterns: &[(u32, &str)]| -> Vec<(u32, String)> {
        let owned = patterns.iter().map(|(kind, text)| (*kind, (*text).into()));
        owned.collect()
    };
    let expected: [Filter; 2] = [
        (
            "Pictures".into(),
            patterns(&[(1, "image/*"), (0, "*.png"), (0, "*.PNG")]),
        ),
        ("All".into(), patterns(&[(0, "*")])),
    ];
    assert_eq!(filters, expected);
    let first = Filter::try_from(options["current_filter"].clone()).unwrap();
    assert_eq!(first, expected[0]);
    let mut start = Vec::<u8>::try_from(options["current_folder"].clone()).unwrap();
    assert_eq!(start.pop(), Some(0));
    assert_eq!(start, folder.path().as_os_str().as_encoded_bytes());

    portal.will_choose(&["file:///a", "file:///b"]);
    let chosen = block_on(pictures().several()).unwrap();
    let paths: Vec<_> = chosen.iter().map(|file| file.address()).collect();
    assert_eq!(paths, ["/a", "/b"]);
    let (_, _, options) = next(&portal.asked);
    assert_eq!(bool::try_from(&options["multiple"]), Ok(true));

    assert_eq!(block_on(pictures().several()), Ok(Vec::new()));
    next(&portal.asked);
    let gone = Dialog::new("Folder").folder(Some("/not/there".into()));
    assert_eq!(block_on(gone.whole_folder()), Ok(None));
    let (_, _, options) = next(&portal.asked);
    assert_eq!(bool::try_from(&options["directory"]), Ok(true));
    assert!(!options.contains_key("current_folder"));

    portal.will_choose(&["file:///tmp/a.png"]);
    let choices = vec![("size".to_owned(), "large".to_owned())];
    let with_choices = |results: &mut Option<Results>| {
        results
            .as_mut()
            .unwrap()
            .insert("choices", choices.clone().into());
    };
    with_choices(&mut portal.chooses.lock().unwrap());
    let option = |id: &str| (id.to_owned(), id.to_uppercase());
    let menu = files::Menu {
        id: "size".into(),
        label: "Size".into(),
        options: vec![option("small"), option("large")],
        chosen: "small".into(),
    };
    let saved = block_on(pictures().menus(vec![menu]).save("b.png"));
    let saved = saved.unwrap().unwrap();
    assert_eq!(saved.file.address(), "/tmp/a.png");
    assert_eq!(saved.menus, choices);
    let (how, _, options) = next(&portal.asked);
    assert_eq!(how, "save");
    assert_eq!(<&str>::try_from(&options["current_name"]), Ok("b.png"));
    assert!(options.contains_key("choices"));
    assert_eq!(block_on(pictures().save("b.png")), Ok(None));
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
