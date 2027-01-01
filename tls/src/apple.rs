use std::io;
use std::net::{IpAddr, TcpStream};

use core_foundation::base::TCFType;
use security_framework::certificate::SecCertificate;
use security_framework::random::SecRandom;
use security_framework::secure_transport::{
    ClientBuilder, ClientHandshakeError, SslProtocol, SslStream,
};
use security_framework_sys::secure_transport::{SSLWrite, errSSLWouldBlock};

use crate::Trust;

pub(crate) type Tls = SslStream<TcpStream>;

pub(crate) fn connect(name: &str, socket: TcpStream, trust: Trust<'_>) -> io::Result<Tls> {
    let mut builder = ClientBuilder::new();
    builder
        .protocol_min(SslProtocol::TLS12)
        .use_sni(name.parse::<IpAddr>().is_err());
    match trust {
        Trust::System => {}
        Trust::Only(authorities) => {
            let authorities: Vec<SecCertificate> = authorities
                .iter()
                .map(|authority| SecCertificate::from_der(authority))
                .collect::<Result<_, _>>()
                .map_err(io::Error::other)?;
            builder
                .anchor_certificates(&authorities)
                .trust_anchor_certificates_only(true);
        }
        Trust::Exactly(_) => return Err(io::ErrorKind::Unsupported.into()),
        Trust::Anyone => {
            builder
                .danger_accept_invalid_certs(true)
                .danger_accept_invalid_hostnames(true);
        }
    }
    builder
        .handshake(name, socket)
        .map_err(|error| match error {
            ClientHandshakeError::Failure(error) => io::Error::other(error),
            ClientHandshakeError::Interrupted(_) => io::ErrorKind::TimedOut.into(),
        })
}

pub(crate) fn socket(tls: &Tls) -> &TcpStream {
    tls.get_ref()
}

// Its successor needs macOS 12.
#[allow(deprecated)]
pub(crate) fn certificate(tls: &Tls) -> io::Result<Option<Vec<u8>>> {
    let trust = tls.context().peer_trust2().map_err(io::Error::other)?;
    Ok(trust
        .and_then(|trust| trust.certificate_at_index(0))
        .map(|certificate| certificate.to_der()))
}

pub(crate) fn waiting(tls: &mut Tls) -> io::Result<bool> {
    tls.context()
        .buffered_read_size()
        .map(|size| size > 0)
        .map_err(io::Error::other)
}

/// An empty write sends what an earlier one left waiting for the socket.
#[allow(unsafe_code)]
pub(crate) fn flush(tls: &mut Tls) -> io::Result<()> {
    let mut written = 0;
    // SAFETY: the context is open as long as `tls`, and no byte of the empty buffer is read.
    let status = unsafe {
        SSLWrite(
            tls.context().as_concrete_TypeRef(),
            [0_u8; 0].as_ptr().cast(),
            0,
            &raw mut written,
        )
    };
    match status {
        0 => Ok(()),
        status if status == errSSLWouldBlock => Err(io::ErrorKind::WouldBlock.into()),
        status => Err(io::Error::other(
            security_framework::base::Error::from_code(status),
        )),
    }
}

pub(crate) fn close(tls: &mut Tls) -> io::Result<()> {
    tls.close()
}

pub(crate) fn random(bytes: &mut [u8]) -> io::Result<()> {
    SecRandom::default().copy_bytes(bytes)
}

#[cfg(feature = "ureq")]
pub(crate) fn ureq() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

#[cfg(feature = "server")]
pub(crate) mod server {
    use super::*;
    use core_foundation::base::CFAllocatorRef;
    use core_foundation::data::CFData;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::error::CFError;
    use core_foundation::string::CFString;
    use rcgen::{CertificateParams, KeyIdMethod, PublicKeyData, SerialNumber, SigningKey};
    use security_framework::identity::SecIdentity;
    use security_framework::key::{Algorithm, GenerateKeyOptions, KeyType, SecKey};
    use security_framework::secure_transport::{
        HandshakeError, SslConnectionType, SslContext, SslProtocolSide,
    };
    use security_framework_sys::base::{SecCertificateRef, SecIdentityRef, SecKeyRef};
    use security_framework_sys::item::{
        kSecAttrKeyClass, kSecAttrKeyClassPrivate, kSecAttrKeyType, kSecAttrKeyTypeECSECPrimeRandom,
    };
    use security_framework_sys::key::SecKeyCreateWithData;

    pub(crate) const CERT: &str = "apple-cert.der";
    pub(crate) const KEY: &str = "apple-key.x963";

    pub(crate) type Identity = SecIdentity;

    struct Signer {
        private: SecKey,
        public: Vec<u8>,
    }

    impl PublicKeyData for Signer {
        fn der_bytes(&self) -> &[u8] {
            &self.public
        }

        fn algorithm(&self) -> &'static rcgen::SignatureAlgorithm {
            &rcgen::PKCS_ECDSA_P256_SHA256
        }
    }

    impl SigningKey for Signer {
        fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rcgen::Error> {
            self.private
                .create_signature(Algorithm::ECDSASignatureMessageX962SHA256, message)
                .map_err(|_| rcgen::Error::RemoteKeyError)
        }
    }

    pub(crate) fn make(names: Vec<String>) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let mut options = GenerateKeyOptions::default();
        options
            .set_key_type(KeyType::ec_sec_prime_random())
            .set_size_in_bits(256);
        let made = SecKey::new(&options).map_err(|error| io::Error::other(error.to_string()))?;
        let key = made
            .external_representation()
            .ok_or_else(|| io::Error::other("the new key could not be read"))?
            .to_vec();
        let private = private_key(&key)?;
        let public = private
            .public_key()
            .and_then(|key| key.external_representation())
            .ok_or_else(|| io::Error::other("the new key has no public half"))?
            .to_vec();
        let (mut serial, mut key_id) = ([0; 16], [0; 20]);
        random(&mut serial)?;
        random(&mut key_id)?;
        serial[0] &= 0x7f;
        let mut params = CertificateParams::new(names).map_err(io::Error::other)?;
        params.serial_number = Some(SerialNumber::from_slice(&serial));
        params.key_identifier_method = KeyIdMethod::PreSpecified(key_id.to_vec());
        let cert = params
            .self_signed(&Signer { private, public })
            .map_err(io::Error::other)?;
        Ok((cert.der().to_vec(), key))
    }

    #[allow(unsafe_code)]
    fn private_key(bytes: &[u8]) -> io::Result<SecKey> {
        let data = CFData::from_buffer(bytes);
        let mut error = std::ptr::null_mut();
        // SAFETY: the constants are the framework's own, `data` and `attributes` outlive the
        // call, and what it returns is ours to release.
        unsafe {
            let attributes = CFDictionary::from_CFType_pairs(&[
                (
                    CFString::wrap_under_get_rule(kSecAttrKeyType),
                    CFString::wrap_under_get_rule(kSecAttrKeyTypeECSECPrimeRandom),
                ),
                (
                    CFString::wrap_under_get_rule(kSecAttrKeyClass),
                    CFString::wrap_under_get_rule(kSecAttrKeyClassPrivate),
                ),
            ]);
            let key = SecKeyCreateWithData(
                data.as_concrete_TypeRef(),
                attributes.as_concrete_TypeRef(),
                &raw mut error,
            );
            if !key.is_null() {
                return Ok(SecKey::wrap_under_create_rule(key));
            }
            if error.is_null() {
                return Err(io::Error::other("the key could not be used"));
            }
            let error = CFError::wrap_under_create_rule(error);
            Err(io::Error::other(error.to_string()))
        }
    }

    #[allow(unsafe_code)]
    pub(crate) fn join(cert: &[u8], key: &[u8]) -> io::Result<Identity> {
        #[link(name = "Security", kind = "framework")]
        unsafe extern "C" {
            fn SecIdentityCreate(
                allocator: CFAllocatorRef,
                certificate: SecCertificateRef,
                key: SecKeyRef,
            ) -> SecIdentityRef;
        }
        let key = private_key(key)?;
        let cert = SecCertificate::from_der(cert).map_err(io::Error::other)?;
        // SAFETY: both references outlive the call, and what it returns is ours to release.
        unsafe {
            let identity = SecIdentityCreate(
                std::ptr::null(),
                cert.as_concrete_TypeRef(),
                key.as_concrete_TypeRef(),
            );
            if identity.is_null() {
                return Err(io::Error::other("the certificate and its key do not match"));
            }
            Ok(SecIdentity::wrap_under_create_rule(identity))
        }
    }

    pub(crate) fn accept(identity: &Identity, socket: TcpStream) -> io::Result<Tls> {
        let mut context = SslContext::new(SslProtocolSide::SERVER, SslConnectionType::STREAM)
            .map_err(io::Error::other)?;
        context
            .set_certificate(identity, &[])
            .and_then(|()| context.set_protocol_version_min(SslProtocol::TLS12))
            .map_err(io::Error::other)?;
        context.handshake(socket).map_err(|error| match error {
            HandshakeError::Failure(error) => io::Error::other(error),
            HandshakeError::Interrupted(_) => io::ErrorKind::TimedOut.into(),
        })
    }
}
