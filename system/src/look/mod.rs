//! How the system is set to look. In plain values, so it says nothing of what an app makes of them.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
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

use std::sync::mpsc;
use std::time::Duration;

#[cfg(target_os = "android")]
pub use platform::changed;

/// What changes together is told at once.
const SETTLED: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// `None` where the person chose neither, or the system does not say.
    pub dark: Option<bool>,
    /// Red, green and blue, where the system has an accent color.
    pub accent: Option<[u8; 3]>,
    /// How large the person wants text, where 1.0 is usual.
    pub text_scale: f32,
    /// Whether things may move, where the system says.
    pub animations: Option<bool>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            dark: None,
            accent: None,
            text_scale: 1.0,
            animations: None,
        }
    }
}

/// Reads it now. A busy desktop can take a while to answer, so call it on no thread that draws.
pub fn now() -> Look {
    platform::read()
}

/// As [`now`], for code that waits without holding its thread.
pub async fn read() -> Look {
    crate::apart(now).await.unwrap_or_default()
}

/// Goes on until it is dropped.
#[must_use]
pub struct Following(#[allow(dead_code)] platform::Watch);

/// Tells the look now and each time it changes, on a thread of its own. A Mac says so only while the app's main thread runs its loop.
pub fn follow(mut tell: impl FnMut(Look) + Send + 'static) -> Following {
    let (sender, changes) = mpsc::channel();
    let watch = platform::watch(sender);
    let _ = std::thread::Builder::new()
        .name("system-look".into())
        .spawn(move || {
            let mut last = now();
            tell(last);
            while changes.recv().is_ok() {
                while changes.recv_timeout(SETTLED).is_ok() {}
                let look = now();
                if look != last {
                    last = look;
                    tell(look);
                }
            }
        });
    Following(watch)
}
