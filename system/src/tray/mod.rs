//! An icon in the system tray, or in a Mac's menu bar, with a menu.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    path = "none.rs"
)]
#[allow(unsafe_code)]
mod platform;

/// Width and height, then the red, green, blue and opacity of each pixel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Icon {
    /// The app's own name for it, such as `tools.scramble.sample`.
    pub id: String,
    pub title: String,
    /// Shown where the pointer rests on it.
    pub tip: String,
    /// The same picture in each size there is. The system takes the one that fits.
    pub pictures: Vec<Picture>,
    /// An icon of the desktop's theme, which Linux takes over the pictures.
    pub theme_icon: Option<String>,
    /// One of Apple's symbols, such as `phone.fill`, which a Mac takes over the pictures.
    pub symbol: Option<String>,
    pub menu: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Choice {
        id: String,
        label: String,
        enabled: bool,
    },
    Line,
}

impl Item {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Choice {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled_if(mut self, is_enabled: bool) -> Self {
        if let Self::Choice { enabled, .. } = &mut self {
            *enabled = is_enabled;
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    /// The icon itself. A Mac shows the menu then, if there is one.
    Icon,
    /// The ID of an [`Item`].
    Item(String),
}

/// The icon is there until this is dropped.
#[must_use]
pub struct Tray {
    shown: platform::Shown,
    icon: Icon,
}

impl Tray {
    /// Tells what the person chooses, on a thread of its own or a Mac's main thread. The icon shows once a Linux desktop's panel is there, or a Mac's app runs its loop.
    pub fn show(
        icon: Icon,
        chosen: impl Fn(Chosen) + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let shown = platform::Shown::new(icon.clone(), Box::new(chosen))?;
        Ok(Self { shown, icon })
    }

    pub fn change(&mut self, icon: Icon) {
        if icon != self.icon {
            self.shown.change(icon.clone());
            self.icon = icon;
        }
    }
}

type Tell = Box<dyn Fn(Chosen) + Send + Sync>;

/// Whether the system shows such icons now. Some Linux desktops never do, and an app that has no other window should ask.
pub fn available() -> bool {
    platform::available()
}
