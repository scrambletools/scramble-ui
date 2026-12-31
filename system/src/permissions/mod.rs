//! Whether the person lets the app use the camera, the microphone and notifications, and the system's question.
//! Android's manifest must list each permission the app asks for, and Info.plist say why the app needs the camera and the microphone, or the system ends the app.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(
    not(any(target_os = "android", target_os = "ios", target_os = "macos")),
    path = "none.rs"
)]
#[allow(unsafe_code)]
mod platform;

#[cfg(target_os = "android")]
pub use platform::activity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Notifications,
    /// Another of Android's, by its whole name. Elsewhere it counts as allowed.
    Android(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Allowed,
    /// The person said no. An iPhone and a Mac ask only once, and Android twice: then only the system's settings change it.
    Refused,
    NotAsked,
}

/// The state of `wanted` together, which is allowed only if all are. Linux and Windows ask no such questions of an app on the desktop.
pub fn state(wanted: &[Permission]) -> State {
    platform::state(wanted)
}

pub fn allowed(wanted: &[Permission]) -> bool {
    state(wanted) == State::Allowed
}

/// Asks the person for what is not allowed yet, and says whether the app now has it all.
pub async fn ask(wanted: &[Permission]) -> bool {
    platform::ask(wanted).await
}
