use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    ClientConfig, ClientConnection, Connection, DigitallySignedStruct, RootCertStore,
    SignatureScheme, StreamOwned,
};

use crate::Trust;

pub(crate) enum Tls {
    Client(StreamOwned<ClientConnection, TcpStream>),
    #[cfg(feature = "server")]
    Server(StreamOwned<rustls::ServerConnection, TcpStream>),
}

macro_rules! either {
    ($tls:expr, $stream:ident => $done:expr) => {
        match $tls {
            Tls::Client($stream) => $done,
            #[cfg(feature = "server")]
            Tls::Server($stream) => $done,
        }
    };
}

impl Read for Tls {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        either!(self, stream => stream.read(buffer))
    }
}

impl Write for Tls {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        either!(self, stream => stream.write(buffer))
    }

    fn flush(&mut self) -> io::Result<()> {
        either!(self, stream => stream.flush())
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

pub(crate) fn connect(name: &str, socket: TcpStream, trust: Trust<'_>) -> io::Result<Tls> {
    let provider = provider();
    let config = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?;
    let config = match trust {
        Trust::System => system(config)?,
        Trust::Only(authorities) => {
            let mut roots = RootCertStore::empty();
            for authority in authorities {
                roots
                    .add(CertificateDer::from(authority.as_slice()))
                    .map_err(io::Error::other)?;
            }
            config.with_root_certificates(roots)
        }
        Trust::Exactly(_) => return Err(io::ErrorKind::Unsupported.into()),
        Trust::Anyone => config
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider))),
    }
    .with_no_client_auth();
    let name = ServerName::try_from(name.to_owned()).map_err(io::Error::other)?;
    let connection = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    handshake(connection.into(), socket)
}

type Wanted = rustls::ConfigBuilder<ClientConfig, rustls::WantsVerifier>;
type Checked = rustls::ConfigBuilder<ClientConfig, rustls::client::WantsClientCert>;

#[cfg(not(target_os = "android"))]
fn system(config: Wanted) -> io::Result<Checked> {
    use rustls_platform_verifier::BuilderVerifierExt;
    config.with_platform_verifier().map_err(io::Error::other)
}

#[cfg(target_os = "android")]
fn system(config: Wanted) -> io::Result<Checked> {
    use rustls::pki_types::pem::PemObject;
    let bundle = std::env::var_os("SSL_CERT_FILE")
        .ok_or_else(|| io::Error::other("SSL_CERT_FILE has no authorities"))?;
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(
        CertificateDer::pem_file_iter(bundle)
            .map_err(io::Error::other)?
            .flatten(),
    );
    Ok(config.with_root_certificates(roots))
}

fn handshake(mut connection: Connection, mut socket: TcpStream) -> io::Result<Tls> {
    while connection.is_handshaking() {
        if connection.complete_io(&mut socket)? == (0, 0) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    Ok(match connection {
        Connection::Client(connection) => Tls::Client(StreamOwned::new(connection, socket)),
        #[cfg(feature = "server")]
        Connection::Server(connection) => Tls::Server(StreamOwned::new(connection, socket)),
        #[cfg(not(feature = "server"))]
        Connection::Server(_) => unreachable!("only `connect` makes connections here"),
    })
}

pub(crate) fn socket(tls: &Tls) -> &TcpStream {
    either!(tls, stream => &stream.sock)
}

pub(crate) fn certificate(tls: &Tls) -> io::Result<Option<Vec<u8>>> {
    let all = either!(tls, stream => stream.conn.peer_certificates());
    Ok(all.and_then(|all| all.first()).map(|first| first.to_vec()))
}

pub(crate) fn waiting(tls: &mut Tls) -> io::Result<bool> {
    let state =
        either!(tls, stream => stream.conn.process_new_packets()).map_err(io::Error::other)?;
    Ok(state.plaintext_bytes_to_read() > 0)
}

pub(crate) fn flush(tls: &mut Tls) -> io::Result<()> {
    tls.flush()
}

pub(crate) fn close(tls: &mut Tls) -> io::Result<()> {
    either!(tls, stream => stream.conn.send_close_notify());
    tls.flush()
}

pub(crate) fn random(bytes: &mut [u8]) -> io::Result<()> {
    provider()
        .secure_random
        .fill(bytes)
        .map_err(|_| io::Error::other("no random numbers from the system"))
}

#[cfg(feature = "ureq")]
pub(crate) fn ureq() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(provider())
        .build()
}

/// Takes any certificate, but still has the server prove that it holds its key.
#[derive(Debug)]
struct AnyCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls12_signature(message, certificate, signed, known)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let known = &self.0.signature_verification_algorithms;
        rustls::crypto::verify_tls13_signature(message, certificate, signed, known)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(feature = "server")]
pub(crate) mod server {
    use super::*;
    use rustls::pki_types::PrivatePkcs8KeyDer;
    use rustls::{ServerConfig, ServerConnection};

    pub(crate) const CERT: &str = "cert.der";
    pub(crate) const KEY: &str = "key.der";

    #[derive(Clone)]
    pub(crate) struct Identity(Arc<ServerConfig>);

    pub(crate) fn make(names: Vec<String>) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let made = rcgen::generate_simple_self_signed(names).map_err(io::Error::other)?;
        Ok((made.cert.der().to_vec(), made.signing_key.serialize_der()))
    }

    pub(crate) fn join(cert: &[u8], key: &[u8]) -> io::Result<Identity> {
        ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert.to_vec())],
                PrivatePkcs8KeyDer::from(key.to_vec()).into(),
            )
            .map(|config| Identity(Arc::new(config)))
            .map_err(io::Error::other)
    }

    pub(crate) fn accept(identity: &Identity, socket: TcpStream) -> io::Result<Tls> {
        let connection = ServerConnection::new(identity.0.clone()).map_err(io::Error::other)?;
        handshake(connection.into(), socket)
    }
}
