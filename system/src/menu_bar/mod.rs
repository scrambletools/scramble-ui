//! A Mac's menu bar. Elsewhere it does nothing.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menu {
    /// The first menu's is the app's name whatever it says.
    pub title: String,
    pub items: Vec<Item>,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Usual,
    /// The system lists the app's windows in it.
    Window,
    /// The system puts its search in it.
    Help,
    /// The system fills it with what other apps offer.
    Services,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Choice(Choice),
    System(System, String),
    About(String, About),
    Menu(Menu),
    Line,
}

/// Tells its ID when it is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub title: String,
    pub key: Option<Key>,
    pub enabled: bool,
    pub checked: bool,
}

/// What the system does itself, by its usual key. Those for text act on the field with the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Hide,
    HideOthers,
    ShowAll,
    Cut,
    Copy,
    Paste,
    SelectAll,
    CloseWindow,
    Minimize,
    Zoom,
    FullScreen,
    AllToFront,
}

/// What the panel says of the app. It takes what is left out from the app's `Info.plist`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    pub name: Option<String>,
    pub version: Option<String>,
    pub copyright: Option<String>,
}

/// A key that chooses an item. The window doesn't get it then, so a key without Command takes it from what is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// A small letter, another character, or one of [`keys`].
    pub key: char,
    pub command: bool,
    pub shift: bool,
    pub option: bool,
    pub control: bool,
}

/// The characters AppKit has for keys that write none.
pub mod keys {
    pub const UP: char = '\u{F700}';
    pub const DOWN: char = '\u{F701}';
    pub const LEFT: char = '\u{F702}';
    pub const RIGHT: char = '\u{F703}';
    pub const DELETE: char = '\u{F728}';
    pub const HOME: char = '\u{F729}';
    pub const END: char = '\u{F72B}';
    pub const PAGE_UP: char = '\u{F72C}';
    pub const PAGE_DOWN: char = '\u{F72D}';
    pub const BACKSPACE: char = '\u{8}';
    pub const TAB: char = '\t';
    pub const ENTER: char = '\r';
    pub const ESCAPE: char = '\u{1B}';

    /// F1 to F35.
    pub fn function(number: u8) -> Option<char> {
        let last = (1..=35).contains(&number);
        last.then(|| char::from_u32(0xF703 + u32::from(number)))?
    }
}

impl Menu {
    pub fn new(title: impl Into<String>, items: Vec<Item>) -> Self {
        Self {
            title: title.into(),
            items,
            kind: Kind::Usual,
        }
    }

    pub fn kind(self, kind: Kind) -> Self {
        Self { kind, ..self }
    }
}

impl Choice {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            key: None,
            enabled: true,
            checked: false,
        }
    }

    pub fn key(self, key: impl Into<Option<Key>>) -> Self {
        Self {
            key: key.into(),
            ..self
        }
    }

    pub fn enabled_if(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn checked_if(self, checked: bool) -> Self {
        Self { checked, ..self }
    }
}

impl From<Choice> for Item {
    fn from(choice: Choice) -> Self {
        Self::Choice(choice)
    }
}

impl From<Menu> for Item {
    fn from(menu: Menu) -> Self {
        Self::Menu(menu)
    }
}

impl Key {
    pub fn new(key: char) -> Self {
        Self {
            key,
            command: false,
            shift: false,
            option: false,
            control: false,
        }
    }

    pub fn command(key: char) -> Self {
        Self {
            command: true,
            ..Self::new(key)
        }
    }

    pub fn shift(self) -> Self {
        Self {
            shift: true,
            ..self
        }
    }

    pub fn option(self) -> Self {
        Self {
            option: true,
            ..self
        }
    }
}

/// Tells the ID of each [`Choice`] the person takes, on the main thread, in place of who was told before.
pub fn on_chosen(told: impl Fn(&str) + Send + Sync + 'static) {
    #[cfg(target_os = "macos")]
    macos::on_chosen(std::sync::Arc::new(told));
    #[cfg(not(target_os = "macos"))]
    drop(told);
}

/// Shows the menus, the app's own first. Call it on the main thread before the app's loop starts, so no other bar comes up, and after each change: only what is new reaches the system.
pub fn show(menus: &[Menu]) {
    #[cfg(target_os = "macos")]
    macos::show(menus);
    #[cfg(not(target_os = "macos"))]
    let _ = menus;
}
