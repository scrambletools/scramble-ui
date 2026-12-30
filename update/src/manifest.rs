use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::Error;

/// A release's `update.json`: its files for each target.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub app: String,
    pub version: String,
    pub tag: String,
    /// The page with the release's notes, for an app that isn't released on GitHub.
    #[serde(default)]
    pub notes: Option<String>,
    pub targets: BTreeMap<String, Vec<File>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct File {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// The files one kind of install takes, such as plaa's .deb with its daemons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub files: Vec<File>,
}

impl Manifest {
    /// Reads a manifest whose hex `signature` verifies with the hex Ed25519 `key`.
    pub fn verified(bytes: &[u8], signature: &[u8], key: &str) -> Result<Self, Error> {
        let key = hex_decode(key)
            .and_then(|key| <[u8; 32]>::try_from(key).ok())
            .and_then(|key| VerifyingKey::from_bytes(&key).ok())
            .ok_or(Error::Unsigned)?;
        let signature = std::str::from_utf8(signature)
            .ok()
            .and_then(|text| hex_decode(text.trim()))
            .and_then(|signature| Signature::from_slice(&signature).ok())
            .ok_or(Error::Unsigned)?;
        key.verify_strict(bytes, &signature)
            .map_err(|_| Error::Unsigned)?;
        let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| Error::Malformed)?;
        let sound = manifest.targets.values().all(|files| {
            !files.is_empty()
                && files.iter().all(|file| {
                    plain_name(&file.name)
                        && file.sha256.len() == 64
                        && hex_decode(&file.sha256).is_some()
                })
        });
        let page = manifest.notes.as_deref();
        if page.is_some_and(|page| !page.starts_with("https://")) {
            return Err(Error::Malformed);
        }
        if !sound || !plain_name(&manifest.tag) {
            return Err(Error::Malformed);
        }
        Ok(manifest)
    }

    /// The first of `names` the manifest has files for.
    pub fn pick(&self, names: &[String]) -> Option<Target> {
        names.iter().find_map(|name| {
            self.targets.get(name).map(|files| Target {
                name: name.clone(),
                files: files.clone(),
            })
        })
    }
}

impl File {
    /// Whether the file saved at `path` is this one.
    pub(super) fn check(&self, path: &Path) -> Result<(), Error> {
        let (size, sha256) = hash(path)?;
        match size == self.size && sha256.eq_ignore_ascii_case(&self.sha256) {
            true => Ok(()),
            false => Err(Error::Damaged),
        }
    }
}

/// A saved file's size and SHA-256.
pub(super) fn hash(path: &Path) -> Result<(u64, String), Error> {
    let mut file = std::fs::File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
        size += count as u64;
    }
    Ok((size, hex_encode(&digest.finalize())))
}

/// A file name that stays inside the folder it's saved in.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && name.chars().all(|character| !character.is_control())
}

pub(crate) fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(text.get(start..start + 2)?, 16).ok())
        .collect()
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
