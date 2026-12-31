//! Asks to be the app that opens the files it can open.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
#[allow(unsafe_code)]
mod platform;
#[cfg(any(target_os = "android", target_os = "ios"))]
#[path = "none.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
#[allow(unsafe_code)]
mod platform;

/// The app as its packages tell the system of it.
#[derive(Debug, Clone, Default)]
pub struct Opener {
    /// Its desktop entry on Linux without `.desktop`, such as `run.sample`. In a Flatpak it is the Flatpak's.
    pub entry: &'static str,
    /// The name it has under `RegisteredApplications` in Windows' registry.
    pub registered: &'static str,
    /// The types its desktop entry lists, such as `image/png`.
    pub mime_types: Vec<&'static str>,
    /// The types to ask a Mac for, such as `public.png`. A Mac asks the person about each, so keep them few.
    pub content_types: Vec<&'static str>,
    /// The extensions its Windows package registers, such as `png`.
    pub extensions: Vec<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Linux: it is the default now.
    Set,
    /// A Mac asks the person about each type.
    Asked,
    /// Windows shows its page where the person chooses.
    OpenedSettings,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Linux finds no desktop entry of the app, or a Mac runs it outside of a bundle.
    NotInstalled,
    /// In the system's own words.
    Other(String),
}

/// How many of its types open with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Share {
    pub ours: usize,
    pub all: usize,
}

impl Opener {
    /// Asks to be the default. Nothing is changed for a phone, which has no such choice.
    pub async fn ask(&self) -> Result<Done, Failure> {
        platform::ask(self).await
    }

    /// Reads what is chosen now, off the interface's thread. `None` where that can't be told.
    pub fn share(&self) -> Option<Share> {
        platform::share(self)
    }

    /// Takes over what the person chose for the app under an older name, `old`: a desktop entry or a Mac's bundle. `false` while an app of that name is still installed. A Mac asks the person, so call it no more once it was `true`.
    pub fn take_over(&self, old: &str) -> bool {
        platform::take_over(self, old)
    }
}
