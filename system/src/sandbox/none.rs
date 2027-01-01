use std::path::{Path, PathBuf};

pub fn bookmark(_: &Path) -> Option<Vec<u8>> {
    None
}

pub fn regain(_: &[u8]) -> Option<PathBuf> {
    None
}

pub fn let_go(_: &[u8]) {}
