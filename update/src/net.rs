use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use super::Error;
use super::manifest::hex_encode;

fn agent() -> ureq::Agent {
    ureq::Agent::new_with_config(
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .tls_config(tls())
            .build(),
    )
}

#[cfg(not(target_vendor = "apple"))]
fn tls() -> TlsConfig {
    TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(std::sync::Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .build()
}

#[cfg(target_vendor = "apple")]
fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

fn network(error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(404) => Error::NoManifest,
        error => Error::Network(error.to_string()),
    }
}

/// A small file, up to `limit` bytes.
pub(super) fn get(url: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let mut response = agent().get(url).call().map_err(network)?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(network)
}

/// Saves `url` to `path`, stopping once it is longer than `expected`, and gives its size and SHA-256.
pub(super) fn save(
    url: &str,
    path: &Path,
    expected: u64,
    mut progress: impl FnMut(u64),
) -> Result<(u64, String), Error> {
    let mut response = agent().get(url).call().map_err(|error| match error {
        ureq::Error::StatusCode(code) => Error::Network(format!("http status: {code}")),
        error => Error::Network(error.to_string()),
    })?;
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut file = std::fs::File::create(path)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut received = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| Error::Network(error.to_string()))?;
        if count == 0 {
            break;
        }
        file.write_all(&buffer[..count])?;
        digest.update(&buffer[..count]);
        received += count as u64;
        if received > expected {
            break;
        }
        progress(received);
    }
    file.sync_all()?;
    Ok((received, hex_encode(&digest.finalize())))
}
