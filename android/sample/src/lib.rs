//! Each button tries one thing and says how it went, for test.sh to read: in Android's log, or an iPhone's `Documents/said.txt`.
#![cfg(any(target_os = "android", target_os = "ios"))]

mod own;

use std::io::{Read, Write};
use std::path::PathBuf;

use iced::widget::{column, container, scrollable, text, text_input};
use iced::{Element, Fill, Padding, Subscription, Task, Theme, keyboard, mouse};
use scramble_control::chat;
use scramble_system::awake::{self, Awake, Hold};
use scramble_system::files::{Choice, Dialog, File, Photos, Saved};
use scramble_system::permissions::{self, Permission};
use scramble_system::secrets::Secrets;
use scramble_system::{App, atomic, sandbox};
use scramble_ui::button::{Kind, button};
use scramble_ui::mobile::{self, Enter, Event, Field, Screen};
use scramble_ui::touch::{Fingertip, Gesture, Gestures};
use scramble_ui::{desktop, pinch, scheme};

const APP: App = App::new("sample", false);
const SECRETS: Secrets = Secrets {
    service: "sample",
    key: "sample",
    file: "secrets",
};

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: mobile::AndroidApp) {
    mobile::start(app);
    choose_graphics();
    run();
}

#[cfg(target_os = "ios")]
pub fn main() {
    let _ = std::fs::remove_file(said());
    mobile::start();
    run();
}

fn run() {
    if log::set_logger(&Drawing).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    let result = iced::application(Sample::new, Sample::update, Sample::view)
        .settings(iced::Settings {
            fonts: scramble_ui::font::files().chain(mobile::fonts()).collect(),
            default_font: scramble_ui::font::TEXT,
            ..iced::Settings::default()
        })
        .theme(Sample::theme)
        .subscription(Sample::subscription)
        .run();
    if let Err(error) = result {
        say(&format!("stopped: {error}"));
    }
}

#[cfg(target_os = "ios")]
fn said() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Documents/said.txt")
}

/// `setprop debug.sample.graphics gl` before the start tries OpenGL, and `vulkan` Vulkan.
#[cfg(target_os = "android")]
fn choose_graphics() {
    let asked = std::process::Command::new("getprop")
        .arg("debug.sample.graphics")
        .output();
    let asked = asked.map_or_else(|_| Vec::new(), |output| output.stdout);
    let asked = String::from_utf8_lossy(&asked).trim().to_owned();
    if !asked.is_empty() {
        say(&format!("graphics {asked}"));
        // SAFETY: nothing else runs yet.
        unsafe { std::env::set_var("WGPU_BACKEND", asked) };
    }
}

/// Tells which driver draws. When none does, iced draws on the processor and says nothing.
struct Drawing;

impl log::Log for Drawing {
    fn enabled(&self, about: &log::Metadata) -> bool {
        about.level() <= log::Level::Warn || about.target().starts_with("iced_wgpu")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let words = record.args().to_string();
            say(&format!(
                "drawing: {}",
                words.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
    }

    fn flush(&self) {}
}

fn say(what: &str) {
    println!("sample: {what}");
    #[cfg(target_os = "ios")]
    {
        let said = std::fs::File::options()
            .create(true)
            .append(true)
            .open(said());
        let _ = said.and_then(|mut said| writeln!(said, "{what}"));
    }
}

#[derive(Debug, Clone)]
enum Message {
    System(Event),
    Dark(bool),
    Look(desktop::Look),
    Back,
    Picked(Result<Vec<File>, String>),
    Created(Result<Option<Saved>, String>),
    Told(String),
    PickFiles,
    PickPhotos,
    PickEither,
    Save,
    Ask,
    KeepSecret,
    Full,
    Sideways,
    Awake,
    Link,
    Own,
    Reopen,
    Forget,
    Edited(String),
    Typed(String),
    Gesture(Gesture),
    Heard(String),
}

#[derive(Default)]
struct Sample {
    insets: Padding,
    screen: Screen,
    seed: Option<iced::Color>,
    awake: Option<Hold>,
    own: bool,
    typed: String,
    last: String,
}

/// Its type is left for Android to say.
fn texts() -> Dialog {
    let folder = std::env::var_os("HOME").filter(|_| cfg!(target_os = "ios"));
    let folder = folder.map(|home| PathBuf::from(home).join("Documents"));
    Dialog::new("Texts")
        .kind("Text", &["txt"], &[])
        .folder(folder)
}

fn told(what: impl std::fmt::Display) -> Task<Message> {
    Task::done(Message::Told(what.to_string()))
}

fn read(file: &File) -> std::io::Result<(u64, PathBuf)> {
    let copy = file.copy_to(&std::env::temp_dir().join("copies"))?;
    let mut bytes = Vec::new();
    file.open()?.read_to_end(&mut bytes)?;
    assert_eq!(std::fs::read(&copy)?, bytes);
    let size = bytes.len() as u64;
    if file.size != Some(size) {
        return Err(std::io::Error::other(format!(
            "{size} bytes, not {:?}",
            file.size
        )));
    }
    Ok((size, copy))
}

fn picture(file: &File) -> std::io::Result<String> {
    let copy = file.save_png(&std::env::temp_dir().join("copies"))?;
    let bytes = std::fs::read(&copy)?;
    let number = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let name = copy.file_name().unwrap_or_default();
    Ok(format!(
        "picture {} by {} as {name:?}",
        number(16),
        number(20)
    ))
}

fn secrets() -> Result<(), String> {
    let _ = SECRETS.delete("password");
    if SECRETS.get("password")?.is_some() {
        return Err("a deleted secret is still there".into());
    }
    SECRETS.set("password", "påsswörd")?;
    if SECRETS.get("password")?.as_deref() != Some("påsswörd") {
        return Err("the secret came back wrong".into());
    }
    #[cfg(target_os = "android")]
    {
        let folder = std::env::var("HOME").map_err(|error| error.to_string())?;
        let file = PathBuf::from(folder).join("../shared_prefs/secrets.xml");
        let kept = std::fs::read_to_string(file).map_err(|error| error.to_string())?;
        if kept.contains("påsswörd") {
            return Err("the secret is kept as it is".into());
        }
    }
    SECRETS.delete("password")
}

/// Looks for a model server as the assistant's settings do.
fn find_server(address: String) {
    std::thread::spawn(move || {
        trial(&address);
        let found = chat::find_server(chat::Provider::Ollama, Some(&address));
        say(&format!("server {address} {}", found.is_some()));
    });
}

#[cfg(target_os = "android")]
fn trial(address: &str) {
    use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        say(&format!("trial needs_https {}", chat::needs_https("http://8.8.8.8")));
        let socket = unsafe {
            use std::os::fd::FromRawFd;
            let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
            let yes: libc::c_int = 1;
            for option in [libc::SO_REUSEADDR, libc::SO_REUSEPORT] {
                libc::setsockopt(fd, libc::SOL_SOCKET, option, (&raw const yes).cast(), 4);
            }
            let mut at: libc::sockaddr_in = std::mem::zeroed();
            at.sin_family = libc::AF_INET as _;
            at.sin_port = 5353u16.to_be();
            if libc::bind(fd, (&raw const at).cast(), size_of_val(&at) as _) == 0 {
                Ok(UdpSocket::from_raw_fd(fd))
            } else {
                Err(std::io::Error::last_os_error())
            }
        };
        say(&format!("trial responder {:?}", socket.as_ref().map(|_| ())));
        let Ok(socket) = socket else { return };
        let joined = socket.join_multicast_v4(&"224.0.0.251".parse().unwrap(), &"0.0.0.0".parse().unwrap());
        say(&format!("trial joined {joined:?}"));
        std::thread::spawn(move || {
            let mut buffer = [0; 1500];
            while let Ok((size, from)) = socket.recv_from(&mut buffer) {
                let asked = &buffer[..size];
                if size < 12 || asked[2] & 0x80 != 0 { continue }
                let end = asked[12..].iter().position(|byte| *byte == 0).map_or(size, |at| 12 + at + 1);
                if size < end + 4 { continue }
                let name = String::from_utf8_lossy(&asked[12..end]).to_lowercase();
                say(&format!("trial asked by {from} for {name:?} type {}", asked[end + 1]));
                if !name.contains("studio") || asked[end + 1] != 1 { continue }
                let mut reply = vec![asked[0], asked[1], 0x84, 0, 0, 1, 0, 1, 0, 0, 0, 0];
                reply.extend_from_slice(&asked[12..end + 4]);
                reply.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 0, 2, 2]);
                say(&format!("trial answered {:?}", socket.send_to(&reply, from)));
            }
        });
    });
    let place = address.trim_start_matches("http://").to_owned();
    let numbers = place.to_socket_addrs().map(|found| found.collect::<Vec<_>>());
    say(&format!("trial {place} is {numbers:?}"));
    let tcp = numbers.ok().and_then(|found| found.first().copied()).map(|at| {
        TcpStream::connect_timeout(&at, std::time::Duration::from_secs(5)).map(|_| ())
    });
    say(&format!("trial {place} tcp {tcp:?}"));
    say(&format!("trial {place} android's own: {}", own_library(&format!("{address}/api/tags"))));
}

#[cfg(target_os = "android")]
fn own_library(address: &str) -> String {
    let asked = || -> Result<i32, String> {
        let (vm, _) = mobile::java::pointers().ok_or("no java")?;
        let vm = unsafe { jni::JavaVM::from_raw(vm.cast()) }.map_err(|error| error.to_string())?;
        let mut env = vm.attach_current_thread().map_err(|error| error.to_string())?;
        let address = env.new_string(address).map_err(|error| error.to_string())?;
        let asked = (|| {
            let url = env.new_object("java/net/URL", "(Ljava/lang/String;)V", &[(&address).into()])?;
            let to = env.call_method(&url, "openConnection", "()Ljava/net/URLConnection;", &[])?.l()?;
            env.call_method(&to, "getResponseCode", "()I", &[])?.i()
        })();
        asked.map_err(|error: jni::errors::Error| {
            let Ok(thrown) = env.exception_occurred() else { return error.to_string() };
            let _ = env.exception_clear();
            let said = env.call_method(&thrown, "toString", "()Ljava/lang/String;", &[]).and_then(|said| said.l());
            said.and_then(|said| env.get_string(&said.into()).map(String::from)).unwrap_or_else(|error| error.to_string())
        })
    };
    format!("{:?}", asked())
}

#[cfg(target_os = "ios")]
fn trial(_: &str) {}

fn kept() -> PathBuf {
    APP.state_dir().unwrap_or_default().join("kept")
}

/// Keeps a file and its folder for the sample's next start.
fn keep(file: &File) -> std::io::Result<()> {
    let bookmark = sandbox::bookmark(&file.path).ok_or(std::io::ErrorKind::PermissionDenied)?;
    if let Some(folder) = file.path.parent() {
        sandbox::keep_folder(&APP, "picked", folder)?;
    }
    atomic::write_in_folder(&kept(), &bookmark)
}

fn reopen() -> std::io::Result<String> {
    let Some(path) = sandbox::regain(&std::fs::read(kept())?) else {
        return Ok("reopened nothing".to_owned());
    };
    let file = File {
        path,
        name: None,
        size: None,
        media_type: None,
    };
    let mut bytes = Vec::new();
    file.open()?.read_to_end(&mut bytes)?;
    file.write()?.write_all(&bytes)?;
    Ok(format!(
        "reopened {:?} of {} bytes, folder {}",
        file.path.file_name().unwrap_or_default(),
        bytes.len(),
        sandbox::kept_folder(&APP, "picked").is_some()
    ))
}

/// What a keyboard, a mouse, a touchpad and fingers do, whoever takes it.
fn heard(event: iced::Event, _: iced::event::Status, _: iced::window::Id) -> Option<Message> {
    let pinched = pinch::read(&event);
    Some(Message::Heard(match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            text,
            modifiers,
            ..
        }) => format!("key {key:?} {modified_key:?} {text:?} {modifiers:?}"),
        iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
            format!("pointer {} {}", position.x as i32, position.y as i32)
        }
        iced::Event::Mouse(event) => match pinched {
            Some((factor, turned)) => format!("pinched {factor} {turned:?}"),
            None => format!("mouse {event:?}"),
        },
        iced::Event::Touch(iced::touch::Event::FingerPressed { .. }) => "finger".into(),
        _ => return None,
    }))
}

/// Each by the name test.sh starts it with, as in `sample:save`.
fn actions() -> [(&'static str, &'static str, Message); 13] {
    [
        ("files", "Pick files", Message::PickFiles),
        ("photo", "Pick a photo", Message::PickPhotos),
        ("either", "Pick either", Message::PickEither),
        ("save", "Save", Message::Save),
        ("ask", "Ask for the camera", Message::Ask),
        ("secret", "Keep a secret", Message::KeepSecret),
        ("full", "Full screen", Message::Full),
        ("sideways", "Sideways", Message::Sideways),
        ("awake", "Stay awake", Message::Awake),
        ("link", "Open a link", Message::Link),
        ("own", "Own text field", Message::Own),
        ("reopen", "Reopen the file", Message::Reopen),
        ("forget", "Forget the file", Message::Forget),
    ]
}

impl Sample {
    fn new() -> (Self, Task<Message>) {
        say(&format!(
            "started, fonts {}, certificates {}",
            mobile::fonts().len(),
            std::env::var("SSL_CERT_FILE").is_ok_and(|file| std::fs::metadata(file).is_ok()),
        ));
        #[cfg(target_os = "android")]
        {
            let pointers = mobile::java::pointers()
                .is_some_and(|(vm, context)| !vm.is_null() && !context.is_null());
            say(&format!("java {pointers}"));
        }
        let dark = iced::system::theme().map(|mode| Message::Dark(mode == iced::theme::Mode::Dark));
        (Self::default(), dark)
    }

    fn theme(&self) -> Theme {
        let seed = self.seed.unwrap_or(scheme::DEFAULT_SEED);
        scheme::theme("sample".into(), seed, self.screen.dark)
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            mobile::events().map(Message::System),
            iced::system::theme_changes()
                .map(|mode| Message::Dark(mode == iced::theme::Mode::Dark)),
            Subscription::run(desktop::looks).map(Message::Look),
            iced::window::resize_events().map(|(_, size)| {
                Message::Told(format!(
                    "window {} by {}",
                    size.width as u32, size.height as u32
                ))
            }),
            iced::event::listen_with(heard),
            keyboard::listen().filter_map(|event| match event {
                keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::BrowserBack),
                    ..
                } => Some(Message::Back),
                _ => None,
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.act(message);
        mobile::dress(self.screen);
        task
    }

    fn act(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::System(Event::Insets(insets)) => {
                let grew = insets.bottom > self.insets.bottom;
                self.insets = insets;
                say(&format!(
                    "insets top {} bottom {} left {} right {}",
                    insets.top, insets.bottom, insets.left, insets.right
                ));
                if grew {
                    return mobile::scroll_to_focused();
                }
            }
            Message::System(Event::Opened(files)) => {
                return Task::batch(files.into_iter().map(|file| {
                    if let Some(action) = file.address().strip_prefix("sample:") {
                        if action == "again" {
                            return Task::none();
                        }
                        if let Some(address) = action.strip_prefix("server=") {
                            find_server(address.to_owned());
                            return Task::none();
                        }
                        return match actions().into_iter().find(|(name, _, _)| *name == action) {
                            Some((_, _, message)) => Task::done(message),
                            None => told(format!("failed: no {action}")),
                        };
                    }
                    if file.is_link() {
                        return told(format!("opened link {}", file.address()));
                    }
                    let shown = if file.media_type.as_deref() == Some("image/heic") {
                        told(picture(&file).unwrap_or_else(|error| format!("failed: {error}")))
                    } else {
                        Task::none()
                    };
                    let opened = told(match read(&file) {
                        Ok((size, copy)) => format!(
                            "opened {:?} of {size} bytes as {:?}",
                            file.name,
                            copy.file_name().unwrap_or_default()
                        ),
                        Err(error) => format!("failed to open {file:?}: {error}"),
                    });
                    say(&format!("kept {}", keep(&file).is_ok()));
                    opened.chain(shown)
                }));
            }
            Message::System(event) => say(&format!("event {event:?}")),
            Message::Dark(dark) => {
                self.screen.dark = dark;
                say(&format!("dark {dark}"));
            }
            Message::Look(look) => {
                let accent = look.accent;
                self.seed =
                    accent.map(|[red, green, blue]| iced::Color::from_rgb8(red, green, blue));
                say(&format!("look {look:?}"));
            }
            Message::Back if self.screen.full || self.screen.sideways => {
                self.screen.full = false;
                self.screen.sideways = false;
                say("back to the whole");
            }
            Message::Back => mobile::move_to_background(),
            Message::PickFiles => {
                return Task::perform(texts().several(), Message::Picked);
            }
            Message::PickPhotos => {
                let photo = Dialog::new("Photo").photos(Photos::Pictures).one();
                return Task::perform(photo, |photo| {
                    Message::Picked(photo.map(|photo| photo.into_iter().collect()))
                });
            }
            Message::PickEither => {
                let choice = Choice {
                    photos: "Photo library".into(),
                    files: "Files".into(),
                    cancel: "Cancel".into(),
                };
                let dialog = texts().photos_or_files(Photos::Both, choice);
                let dialog = dialog.dark(self.screen.dark);
                return Task::perform(dialog.several(), Message::Picked);
            }
            Message::Picked(Ok(files)) => {
                say(&format!("picked {}", files.len()));
                return if files.is_empty() {
                    Task::none()
                } else {
                    Task::done(Message::System(Event::Opened(files)))
                };
            }
            Message::Save => {
                return Task::perform(texts().save("sample.txt"), Message::Created);
            }
            Message::Created(Ok(Some(Saved { file, .. }))) => {
                let written = file.write().and_then(|mut to| to.write_all(b"saved here"));
                return told(match written {
                    Ok(()) => format!("saved {:?}", file.name),
                    Err(error) => format!("failed to save: {error}"),
                });
            }
            Message::Created(Ok(None)) => return told("saved nowhere"),
            Message::Picked(Err(error)) | Message::Created(Err(error)) => {
                return told(format!("failed: {error}"));
            }
            Message::Ask => {
                say(&format!(
                    "had camera {:?}",
                    permissions::state(&[Permission::Camera])
                ));
                return Task::perform(permissions::ask(&[Permission::Camera]), |allowed| {
                    let now = permissions::state(&[Permission::Camera]);
                    Message::Told(format!("camera {allowed} {now:?}"))
                });
            }
            Message::KeepSecret => {
                return told(match secrets() {
                    Ok(()) => "secrets good".to_owned(),
                    Err(error) => format!("failed to keep a secret: {error}"),
                });
            }
            Message::Full => self.screen.full = !self.screen.full,
            Message::Sideways => self.screen.sideways = !self.screen.sideways,
            Message::Awake => {
                self.awake = match self.awake.take() {
                    Some(_) => None,
                    None => awake::hold(Awake::Screen, "sample", "Testing").ok(),
                };
                say(&format!("awake {}", self.awake.is_some()));
            }
            Message::Link => {
                return Task::perform(desktop::open_uri("https://example.com/".into()), |done| {
                    Message::Told(format!("link {done:?}"))
                });
            }
            Message::Own => {
                self.own = !self.own;
                say(&format!("own {}", self.own));
            }
            Message::Reopen => {
                return told(reopen().unwrap_or_else(|error| format!("failed to reopen: {error}")));
            }
            Message::Forget => {
                sandbox::let_go(&std::fs::read(kept()).unwrap_or_default());
                return told("forgot the file");
            }
            Message::Edited(text) => say(&format!("edited {text:?}")),
            Message::Typed(typed) => {
                say(&format!("typed {typed:?}"));
                self.typed = typed;
            }
            Message::Heard(what) => say(&what),
            Message::Gesture(gesture) => return told(format!("gesture {gesture:?}")),
            Message::Told(what) => {
                say(&what);
                self.last = what;
            }
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let buttons = actions().into_iter().map(|(_, label, message)| {
            Fingertip::new(button(Kind::Tonal, label).on_press(message)).into()
        });
        let page = container(text("العربية 日本語 हिन्दी ไทย"))
            .center(Fill)
            .style(container::rounded_box);
        let page = container(Gestures::new(page, Message::Gesture)).height(120);
        let field: Element<'_, Message> = if self.own {
            own::Own::new("Edit here", Message::Edited).into()
        } else {
            text_input("Type here", &self.typed)
                .on_input(Message::Typed)
                .into()
        };
        let field = Field::new(field).enter(Enter::Search);
        let shown = column![
            page,
            field,
            text(&self.last),
            scrollable(iced::widget::Column::with_children(buttons).spacing(8)),
        ];
        container(shown.spacing(8).padding(8))
            .padding(self.insets)
            .into()
    }
}
