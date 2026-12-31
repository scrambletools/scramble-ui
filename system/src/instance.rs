//! One running copy of an app: the first launch answers, and a later one hands it what it was opened with.

use std::ffi::OsString;
use std::io::{self, Read, Write};

use crate::App;

const ANSWER: &[u8] = b"ok";
const LONGEST: u64 = 1 << 20;

pub enum Role {
    /// This is the running copy; it hears the others once it calls [`Listener::listen`].
    First(Listener),
    /// Another copy took the request, so this one can quit.
    Passed,
}

pub struct Listener {
    listener: platform::Listener,
    name: String,
}

/// Becomes the running copy, or hands it `items`: addresses, and paths made whole with [`std::path::absolute`].
pub fn claim(app: &App, items: &[OsString]) -> io::Result<Role> {
    platform::claim(&platform::place(app)?, items, &app.folder())
}

impl Listener {
    /// Calls `heard` for each request, on a thread of its own.
    pub fn listen(self, heard: impl Fn(Vec<OsString>) + Send + 'static) -> io::Result<()> {
        std::thread::Builder::new()
            .name(format!("{}-instance", self.name))
            .spawn(move || {
                self.listener.each(|request, stream| {
                    heard(platform::items(&request));
                    let _ = stream.write_all(ANSWER).and_then(|()| stream.flush());
                });
            })
            .map(|_| ())
    }
}

/// Each item ends with a zero. No items ask the running copy to show itself.
fn request(items: &[OsString]) -> io::Result<Vec<u8>> {
    let mut request = Vec::new();
    for item in items {
        request.extend_from_slice(platform::bytes(item)?);
        request.push(0);
    }
    if request.len() as u64 > LONGEST {
        return Err(io::Error::other("too many files at once"));
    }
    Ok(request)
}

fn parts(request: &[u8]) -> impl Iterator<Item = &[u8]> {
    request
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
}

fn answered(answer: &[u8]) -> io::Result<()> {
    if answer == ANSWER {
        Ok(())
    } else {
        Err(io::Error::other("the running copy did not answer"))
    }
}

#[cfg(unix)]
mod platform {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(2);

    pub struct Listener(UnixListener);

    pub fn place(app: &App) -> io::Result<PathBuf> {
        let folder = app.runtime_dir();
        folder
            .map(|folder| folder.join("instance.sock"))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder for a socket"))
    }

    pub fn claim(socket: &Path, items: &[OsString], name: &str) -> io::Result<Role> {
        let request = request(items)?;
        if let Some(folder) = socket.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        for _ in 0..2 {
            match UnixListener::bind(socket) {
                Ok(listener) => {
                    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
                    return Ok(Role::First(super::Listener {
                        listener: Listener(listener),
                        name: name.to_owned(),
                    }));
                }
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    match pass(socket, &request) {
                        Ok(()) => return Ok(Role::Passed),
                        // The copy that made it is gone.
                        Err(error)
                            if matches!(
                                error.kind(),
                                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                            ) =>
                        {
                            let _ = std::fs::remove_file(socket);
                        }
                        Err(error) => return Err(error),
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("the socket keeps coming back"))
    }

    fn pass(socket: &Path, request: &[u8]) -> io::Result<()> {
        let mut stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        stream.write_all(request)?;
        stream.shutdown(std::net::Shutdown::Write)?;
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer)?;
        answered(&answer)
    }

    impl Listener {
        pub fn each(&self, heard: impl Fn(Vec<u8>, &mut UnixStream)) {
            for stream in self.0.incoming() {
                let Ok(mut stream) = stream else { continue };
                let _ = stream.set_read_timeout(Some(PATIENCE));
                let _ = stream.set_write_timeout(Some(PATIENCE));
                let mut request = Vec::new();
                let read = (&mut stream).take(LONGEST).read_to_end(&mut request);
                if read.is_ok() {
                    heard(request, &mut stream);
                }
            }
        }
    }

    pub fn bytes(item: &OsStr) -> io::Result<&[u8]> {
        Ok(item.as_bytes())
    }

    pub fn items(request: &[u8]) -> Vec<OsString> {
        parts(request)
            .map(|part| OsString::from_vec(part.to_vec()))
            .collect()
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::{OsStr, OsString};

    use interprocess::local_socket::{
        self, GenericNamespaced, ListenerOptions, Stream, prelude::*,
    };

    use super::*;

    pub struct Listener(local_socket::Listener);

    /// One for each person who uses the computer.
    pub fn place(app: &App) -> io::Result<String> {
        let user = std::env::var("USERNAME").unwrap_or_default();
        Ok(format!("{}-{user}-instance", app.folder()))
    }

    pub fn claim(pipe: &str, items: &[OsString], name: &str) -> io::Result<Role> {
        let request = request(items)?;
        for _ in 0..2 {
            let place = pipe.to_ns_name::<GenericNamespaced>()?;
            match ListenerOptions::new().name(place).create_sync() {
                Ok(listener) => {
                    return Ok(Role::First(super::Listener {
                        listener: Listener(listener),
                        name: name.to_owned(),
                    }));
                }
                // Windows says "access is denied" where there is one already.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
                {
                    match pass(pipe, &request) {
                        Ok(()) => return Ok(Role::Passed),
                        // The copy that made it quit in between.
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("the pipe keeps coming back"))
    }

    /// A pipe has no end to wait for, so the request's length goes first.
    fn pass(pipe: &str, request: &[u8]) -> io::Result<()> {
        let_it_come_forward();
        let mut stream = Stream::connect(pipe.to_ns_name::<GenericNamespaced>()?)?;
        let length = u32::try_from(request.len()).map_err(io::Error::other)?;
        stream.write_all(&length.to_le_bytes())?;
        stream.write_all(request)?;
        stream.flush()?;
        let mut answer = [0; ANSWER.len()];
        stream.read_exact(&mut answer)?;
        answered(&answer)
    }

    /// Windows lets only the app in front bring a window to the front, and that is this launch.
    #[allow(unsafe_code)]
    fn let_it_come_forward() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        // SAFETY: it takes no pointer.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }

    impl Listener {
        pub fn each(&self, heard: impl Fn(Vec<u8>, &mut Stream)) {
            for stream in self.0.incoming() {
                let Ok(mut stream) = stream else { continue };
                if let Ok(request) = read(&mut stream) {
                    heard(request, &mut stream);
                }
            }
        }
    }

    fn read(stream: &mut Stream) -> io::Result<Vec<u8>> {
        let mut length = [0; 4];
        stream.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length);
        if u64::from(length) > LONGEST {
            return Err(io::Error::other("the request is too long"));
        }
        let mut request = vec![0; length as usize];
        stream.read_exact(&mut request)?;
        Ok(request)
    }

    pub fn bytes(item: &OsStr) -> io::Result<&[u8]> {
        let text = item.to_str();
        text.map(str::as_bytes)
            .ok_or_else(|| io::Error::other(format!("{} is no valid name", item.display())))
    }

    pub fn items(request: &[u8]) -> Vec<OsString> {
        parts(request)
            .filter_map(|part| std::str::from_utf8(part).ok())
            .map(OsString::from)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(5);

    #[cfg(unix)]
    type Place = std::path::PathBuf;
    #[cfg(windows)]
    type Place = String;

    fn place(folder: &tempfile::TempDir) -> Place {
        #[cfg(unix)]
        return folder.path().join("sample").join("instance.sock");
        #[cfg(windows)]
        return format!(
            "sample-{}-{}",
            std::process::id(),
            folder.path().file_name().unwrap().display()
        );
    }

    fn passed(place: &Place, items: &[OsString]) -> bool {
        matches!(
            platform::claim(place, items, "sample").unwrap(),
            Role::Passed
        )
    }

    #[test]
    fn a_later_launch_hands_over_what_it_was_opened_with() {
        let folder = tempfile::tempdir().unwrap();
        let place = place(&folder);
        let Role::First(listener) = platform::claim(&place, &[], "sample").unwrap() else {
            panic!("the first launch is the running copy");
        };
        let (sender, receiver) = mpsc::channel();
        listener
            .listen(move |items| sender.send(items).unwrap())
            .unwrap();
        let items = ["/tmp/a b.mkv", "https://example.com/a?b=c", "שלום.pdf"].map(OsString::from);
        assert!(passed(&place, &items));
        assert_eq!(receiver.recv_timeout(PATIENCE).unwrap(), items);
        assert!(passed(&place, &[]));
        assert!(receiver.recv_timeout(PATIENCE).unwrap().is_empty());
        let long = OsString::from("a".repeat(LONGEST as usize));
        assert!(platform::claim(&place, &[long], "sample").is_err());
    }

    #[test]
    fn the_name_is_what_the_apps_have_today() {
        let app = App::new("sample", true);
        #[cfg(windows)]
        {
            let user = std::env::var("USERNAME").unwrap_or_default();
            assert_eq!(
                platform::place(&app).unwrap(),
                format!("sample-{user}-instance")
            );
        }
        #[cfg(unix)]
        if let Some(folder) = app.runtime_dir() {
            assert_eq!(platform::place(&app).unwrap(), folder.join("instance.sock"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_socket_left_behind_is_replaced_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let socket = place(&folder);
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        assert!(socket.exists());
        let role = platform::claim(&socket, &[], "sample").unwrap();
        assert!(matches!(role, Role::First(_)));
        let mode = std::fs::metadata(&socket).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn empty_items_are_left_out() {
        assert_eq!(platform::items(b"/a\0\0/b\0"), ["/a", "/b"]);
        assert!(platform::items(b"").is_empty());
    }
}
