//! Keeps the screen or the computer from going to sleep.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "ios", path = "ios.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "linux",
        target_os = "macos",
        windows
    )),
    path = "none.rs"
)]
#[allow(unsafe_code)]
mod platform;

#[cfg(target_os = "android")]
pub use platform::activity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Awake {
    Screen,
    /// The computer goes on with its screen off. A phone's app needs a service or sound for that, so it gives no hold there.
    Computer,
}

/// Lasts until it is dropped, or the app ends.
#[must_use]
pub struct Hold(#[allow(dead_code)] platform::Hold);

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hold")
    }
}

/// `app` is its ID, such as `run.plaa`, and `why` is for the person, whose desktop may show both. On Linux it waits for the desktop.
pub fn hold(what: Awake, app: &str, why: &str) -> Result<Hold, String> {
    platform::hold(what, app, why).map(Hold)
}
