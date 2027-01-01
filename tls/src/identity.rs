use std::io;
use std::net::TcpStream;
use std::path::Path;

use crate::Stream;
use crate::system::server;

/// A certificate the app signs itself, and its key, to answer connections with.
#[derive(Clone)]
pub struct Identity {
    joined: server::Identity,
    certificate: Vec<u8>,
}

impl Identity {
    /// The one kept in `dir` when it is for every one of `names`, or a new one, kept there for next time.
    ///
    /// A new one is also for the names before, so that an address may come and go without the other side having to accept another certificate.
    pub fn kept(dir: &Path, names: &[String]) -> io::Result<Identity> {
        let list = dir.join("names.txt");
        let (certificate, key) = (dir.join(server::CERT), dir.join(server::KEY));
        let before = std::fs::read_to_string(&list).unwrap_or_default();
        let mut all: Vec<String> = before.lines().map(str::to_owned).collect();
        let had = all.len();
        for name in names {
            if !all.contains(name) {
                all.push(name.clone());
            }
        }
        if all.len() == had
            && let (Ok(certificate), Ok(key)) = (std::fs::read(&certificate), std::fs::read(&key))
            && let Ok(joined) = server::join(&certificate, &key)
        {
            return Ok(Identity {
                joined,
                certificate,
            });
        }
        let (made, secret) = server::make(all.clone())?;
        let joined = server::join(&made, &secret)?;
        std::fs::create_dir_all(dir)?;
        write_private(&key, &secret)?;
        std::fs::write(&certificate, &made)?;
        std::fs::write(&list, all.join("\n") + "\n")?;
        Ok(Identity {
            joined,
            certificate: made,
        })
    }

    /// The certificate, in DER.
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// Answers a connection. The socket has to block; the handshake fails once one of its timeouts passes.
    pub fn accept(&self, socket: TcpStream) -> io::Result<Stream> {
        server::accept(&self.joined, socket).map(Stream)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    io::Write::write_all(&mut options.open(path)?, bytes)
}
