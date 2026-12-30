//! What Windows says of the MSIX package the app runs from.

use std::path::{Path, PathBuf};

/// The MSIX package a process runs from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Packaged {
    pub family: String,
    /// What starts the app, as `FAMILY!ID`.
    pub id: String,
    pub origin: Origin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Store,
    /// Signed by its developer or a company, and installed from a file.
    Signed,
    #[cfg_attr(not(windows), allow(dead_code))]
    Other,
}

#[cfg(not(windows))]
pub(super) fn packaged() -> Option<Packaged> {
    None
}

#[cfg(windows)]
#[allow(unsafe_code)]
pub(super) fn packaged() -> Option<Packaged> {
    use windows_sys::Win32::Storage::Packaging::Appx::{
        GetCurrentApplicationUserModelId, GetCurrentPackageFamilyName, GetCurrentPackageFullName,
        GetStagedPackageOrigin, PackageOrigin_DeveloperSigned, PackageOrigin_LineOfBusiness,
        PackageOrigin_Store,
    };
    let text = |get: unsafe extern "system" fn(*mut u32, *mut u16) -> u32| {
        let mut buffer = [0u16; 512];
        let mut length = buffer.len() as u32;
        // SAFETY: the call writes at most `length` characters, the buffer's own length.
        let status = unsafe { get(&mut length, buffer.as_mut_ptr()) };
        (status == 0).then(|| {
            let end = buffer.iter().position(|unit| *unit == 0).unwrap_or(0);
            buffer[..end].to_vec()
        })
    };
    let family = text(GetCurrentPackageFamilyName)?;
    let id = text(GetCurrentApplicationUserModelId)?;
    let mut full = text(GetCurrentPackageFullName)?;
    full.push(0);
    let mut origin = 0;
    // SAFETY: the name ends in a zero, and `origin` outlives the call.
    let known = unsafe { GetStagedPackageOrigin(full.as_ptr(), &mut origin) } == 0;
    #[allow(non_upper_case_globals)]
    let origin = match origin {
        PackageOrigin_Store if known => Origin::Store,
        PackageOrigin_DeveloperSigned | PackageOrigin_LineOfBusiness if known => Origin::Signed,
        _ => Origin::Other,
    };
    Some(Packaged {
        family: String::from_utf16(&family).ok()?,
        id: String::from_utf16(&id).ok()?,
        origin,
    })
}

/// The packages' own data folders, which Windows doesn't redirect.
pub(super) fn data(family: &str) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        Path::new(&local)
            .join("Packages")
            .join(family)
            .join("LocalState"),
    )
}

/// Whether winget recorded installing `id`, in one of the lists it keeps for each of its sources.
pub(super) fn from_winget(id: &str) -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return false;
    };
    let packaged = data("Microsoft.DesktopAppInstaller_8wekyb3d8bbwe");
    [packaged, Some(local.join(r"Microsoft\WinGet\State"))]
        .into_iter()
        .flatten()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten()
        .map(|source| source.path().join("installed.db"))
        .any(|list| list.is_file() && lists(&list, id))
}

#[cfg(not(windows))]
fn lists(_list: &Path, _id: &str) -> bool {
    false
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn lists(list: &Path, id: &str) -> bool {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::ptr::{null, null_mut};

    #[link(name = "winsqlite3", kind = "raw-dylib")]
    unsafe extern "system" {
        fn sqlite3_open_v2(
            file: *const c_char,
            database: *mut *mut c_void,
            flags: c_int,
            system: *const c_char,
        ) -> c_int;
        fn sqlite3_prepare_v2(
            database: *mut c_void,
            query: *const c_char,
            length: c_int,
            statement: *mut *mut c_void,
            rest: *mut *const c_char,
        ) -> c_int;
        fn sqlite3_bind_text(
            statement: *mut c_void,
            index: c_int,
            value: *const c_char,
            length: c_int,
            free: *const c_void,
        ) -> c_int;
        fn sqlite3_step(statement: *mut c_void) -> c_int;
        fn sqlite3_finalize(statement: *mut c_void) -> c_int;
        fn sqlite3_close(database: *mut c_void) -> c_int;
    }
    const READ_ONLY: c_int = 1;
    const ROW: c_int = 100;
    let query = c"SELECT 1 FROM manifest JOIN ids ON manifest.id = ids.rowid WHERE ids.id = ?1 COLLATE NOCASE";
    let (Some(Ok(file)), Ok(id)) = (list.to_str().map(CString::new), CString::new(id)) else {
        return false;
    };
    let mut database = null_mut();
    let mut statement = null_mut();
    // SAFETY: every string outlives the statement, and both handles are closed here, which SQLite allows for null ones.
    unsafe {
        let found = sqlite3_open_v2(file.as_ptr(), &mut database, READ_ONLY, null()) == 0
            && sqlite3_prepare_v2(database, query.as_ptr(), -1, &mut statement, null_mut()) == 0
            && sqlite3_bind_text(statement, 1, id.as_ptr(), -1, null()) == 0
            && sqlite3_step(statement) == ROW;
        sqlite3_finalize(statement);
        sqlite3_close(database);
        found
    }
}
