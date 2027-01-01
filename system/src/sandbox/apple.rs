use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use objc2_foundation::{
    NSData, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
};

#[cfg(target_os = "macos")]
const KEEP: NSURLBookmarkCreationOptions = NSURLBookmarkCreationOptions::WithSecurityScope;
#[cfg(target_os = "macos")]
const TAKE: NSURLBookmarkResolutionOptions = NSURLBookmarkResolutionOptions::WithSecurityScope;

#[cfg(target_os = "ios")]
const KEEP: NSURLBookmarkCreationOptions = NSURLBookmarkCreationOptions::empty();
#[cfg(target_os = "ios")]
const TAKE: NSURLBookmarkResolutionOptions = NSURLBookmarkResolutionOptions::empty();

pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
    if !super::access_ends() {
        return None;
    }
    NSURL::from_file_path(path)?
        .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
            KEEP, None, None,
        )
        .ok()
        .map(|data| data.to_vec())
}

pub fn regain(bookmark: &[u8]) -> Option<PathBuf> {
    // Each one taken up holds on to something of the system's, so once is enough.
    static TAKEN: Mutex<BTreeMap<Vec<u8>, PathBuf>> = Mutex::new(BTreeMap::new());
    if !super::access_ends() {
        return None;
    }
    let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(path) = taken.get(bookmark).filter(|path| path.exists()) {
        return Some(path.clone());
    }
    let path = take_up(bookmark)?;
    taken.insert(bookmark.to_vec(), path.clone());
    Some(path)
}

fn take_up(bookmark: &[u8]) -> Option<PathBuf> {
    // SAFETY: no pointer is given for whether the bookmark is stale.
    let url = unsafe {
        NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            &NSData::with_bytes(bookmark),
            TAKE | NSURLBookmarkResolutionOptions::WithoutUI,
            None,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    // SAFETY: the address has a security scope, held until the app quits.
    let taken = unsafe { url.startAccessingSecurityScopedResource() };
    // On iOS a no only says that it is the app's own.
    (taken || cfg!(target_os = "ios"))
        .then(|| url.to_file_path())
        .flatten()
}

pub fn let_go(_: &[u8]) {}
