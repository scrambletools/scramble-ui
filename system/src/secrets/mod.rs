//! Passwords and keys, encrypted in the system's own store.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(target_os = "android"), path = "keychain.rs")]
mod platform;

/// Where an app's secrets are. An app must not change its names, or it loses what it kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Secrets {
    /// What the system calls them all, such as in a Mac's keychain.
    pub service: &'static str,
    /// The name of the key in Android's keystore, which seals them.
    pub key: &'static str,
    /// The name of the app's preferences that hold them on Android.
    pub file: &'static str,
}

/// Each call may wait for the person to unlock the store, so it is not for a thread that draws.
impl Secrets {
    pub fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        platform::set(self, name, secret)
    }

    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        platform::get(self, name)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        platform::delete(self, name)
    }
}
