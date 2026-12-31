//! Whether the person lets the app use the camera, the microphone and notifications, and the system's question.
//! Android's manifest must list each permission the app asks for, and Info.plist say why the app needs the camera and the microphone, or the system ends the app.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(
    not(any(target_os = "android", target_os = "ios", target_os = "macos")),
    path = "desktop.rs"
)]
#[allow(unsafe_code)]
mod platform;

use std::sync::{Mutex, PoisonError};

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

/// The names that were not in the code, each kept once.
static NAMED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

impl Permission {
    /// By Android's whole name, such as `android.permission.CAMERA`, where that is not in the code.
    pub fn named(name: &str) -> Self {
        let known = [Self::Camera, Self::Microphone, Self::Notifications];
        if let Some(known) = known.into_iter().find(|known| known.name() == name) {
            return known;
        }
        let mut named = NAMED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = named.iter().find(|kept| **kept == name) {
            return Self::Android(kept);
        }
        let kept = String::from(name).leak();
        named.push(kept);
        Self::Android(kept)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Camera => "android.permission.CAMERA",
            Self::Microphone => "android.permission.RECORD_AUDIO",
            Self::Notifications => "android.permission.POST_NOTIFICATIONS",
            Self::Android(name) => name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Allowed,
    /// The person said no. An iPhone and a Mac ask only once, and Android twice: then only the system's settings change it.
    /// On Windows its privacy settings say no, and on Linux this account may open no camera.
    Refused,
    NotAsked,
}

/// The state of `wanted` together, which is allowed only if all are.
pub fn state(wanted: &[Permission]) -> State {
    platform::state(wanted)
}

pub fn allowed(wanted: &[Permission]) -> bool {
    state(wanted) == State::Allowed
}

/// Asks the person for what is not allowed yet, and says whether the app may go on. Newer Windows asks only as the app goes on.
pub async fn ask(wanted: &[Permission]) -> bool {
    platform::ask(wanted).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_the_same_permission_each_time() {
        assert_eq!(
            Permission::named("android.permission.CAMERA"),
            Permission::Camera
        );
        let scan = || Permission::named(&["android.permission", "BLUETOOTH_SCAN"].join("."));
        assert_eq!(
            scan(),
            Permission::Android("android.permission.BLUETOOTH_SCAN")
        );
        assert!(std::ptr::eq(scan().name(), scan().name()));
    }
}
