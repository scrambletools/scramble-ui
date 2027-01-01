//! TLS by Apple's own encryption on a Mac, an iPhone and an iPad, and by rustls elsewhere.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg_attr(target_vendor = "apple", path = "apple.rs")]
#[cfg_attr(not(target_vendor = "apple"), path = "rustls.rs")]
mod system;

#[cfg(feature = "server")]
mod identity;

#[cfg(feature = "server")]
pub use identity::Identity;

/// Whose certificates a server may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust<'a> {
    /// Those of the authorities the system trusts.
    System,
    /// Those of these authorities alone, in DER.
    Only(&'a [Vec<u8>]),
    /// This certificate alone, in DER, whatever its names and dates: that of a server the app has paired with.
    Exactly(&'a [u8]),
    /// Any at all: this keeps out listeners, but not someone who answers in the server's place.
    Anyone,
}

/// Connects to the server called `name`, a host's name or an IP address, over `socket`.
///
/// The socket has to block. The handshake fails once one of its timeouts passes.
pub fn connect(name: &str, socket: TcpStream, trust: Trust<'_>) -> io::Result<Stream> {
    let Trust::Exactly(expected) = trust else {
        return system::connect(name, socket, trust).map(Stream);
    };
    let stream = Stream(system::connect(name, socket, Trust::Anyone)?);
    if stream.certificate()?.as_deref() != Some(expected) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the server has another certificate than the one expected",
        ));
    }
    Ok(stream)
}

/// Fills `bytes` with the system's random numbers, good enough for keys.
pub fn random(bytes: &mut [u8]) -> io::Result<()> {
    system::random(bytes)
}

/// What ureq needs for https: put it in `tls_config` of its settings.
#[cfg(feature = "ureq")]
pub fn ureq() -> ureq::tls::TlsConfig {
    system::ureq()
}

/// A connection, which may block or not as its socket does.
///
/// Without blocking, what was written may wait for the socket; `flush` until it is `Ok`.
pub struct Stream(system::Tls);

impl Stream {
    /// The socket beneath, for its timeouts and addresses.
    pub fn socket(&self) -> &TcpStream {
        system::socket(&self.0)
    }

    /// The certificate whose key the server proved to have, in DER, and `None` on the server's own side.
    ///
    /// After `Trust::Anyone` nobody has compared it yet; `Trust::Exactly` does.
    pub fn certificate(&self) -> io::Result<Option<Vec<u8>>> {
        system::certificate(&self.0)
    }

    /// Tells the other side that nothing more comes.
    pub fn close(&mut self) -> io::Result<()> {
        system::close(&mut self.0)
    }

    /// Two halves for two threads, of a connection whose socket blocks.
    ///
    /// A write that has to wait for the other side holds up the reader until the socket's timeout.
    pub fn split(self) -> io::Result<(Reader, Writer)> {
        let socket = self.socket().try_clone()?;
        let shared = Arc::new(Mutex::new(self));
        let reader = Reader {
            socket,
            stream: shared.clone(),
        };
        Ok((reader, Writer(shared)))
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Stream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        system::flush(&mut self.0)
    }
}

fn lock(stream: &Mutex<Stream>) -> MutexGuard<'_, Stream> {
    stream.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The half that reads. It waits without holding up the other one.
pub struct Reader {
    socket: TcpStream,
    stream: Arc<Mutex<Stream>>,
}

impl Reader {
    pub fn socket(&self) -> &TcpStream {
        &self.socket
    }
}

impl Read for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        {
            let mut stream = lock(&self.stream);
            if system::waiting(&mut stream.0)? {
                return stream.read(buffer);
            }
        }
        loop {
            self.socket.peek(&mut [0])?;
            // What came may be no data, and waiting for more would hold up the writer.
            let mut stream = lock(&self.stream);
            self.socket.set_nonblocking(true)?;
            let read = stream.read(buffer);
            self.socket.set_nonblocking(false)?;
            match read {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                read => return read,
            }
        }
    }
}

/// The half that writes.
pub struct Writer(Arc<Mutex<Stream>>);

impl Writer {
    /// Tells the other side that nothing more comes.
    pub fn close(&mut self) -> io::Result<()> {
        lock(&self.0).close()
    }
}

impl Write for Writer {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        lock(&self.0).write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        lock(&self.0).flush()
    }
}
