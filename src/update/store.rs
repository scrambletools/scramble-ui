//! What `check` and `download` do in a build that only a store updates.

use std::path::PathBuf;

use super::{App, Error, Install, Release};

/// Always that there is nothing newer.
pub fn check(_: &App, _: &Install) -> Result<Option<Release>, Error> {
    Ok(None)
}

/// Always an error, as `check` never finds a release.
pub fn download(_: &App, _: &Release, _: impl FnMut(u64, u64)) -> Result<Vec<PathBuf>, Error> {
    Err(Error::NoManifest)
}
