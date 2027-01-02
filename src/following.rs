//! The app's theme from its settings and the system's look, which it follows.

use iced::futures::channel::mpsc;
use iced::futures::{StreamExt, stream};
use iced::{Color, Subscription, Theme};
pub use scramble_system::look::Look;

use crate::appearance::{Appearance, Inputs, choose};
use crate::{desktop, motion, omarchy, scheme};

/// What the person has in the app's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wanted {
    pub appearance: Appearance,
    /// Whether to take the system's accent color, where it has one.
    pub system_accent: bool,
    /// The color otherwise: the one picked, or the app's own.
    pub accent: Color,
    pub animations: bool,
}

/// What the system looks like, as last told.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct System {
    pub look: Look,
    pub omarchy: Option<omarchy::Palette>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Look(Look),
    Omarchy(Option<omarchy::Palette>),
}

/// Where the app's color comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accent<'a> {
    /// From the settings.
    Picked,
    /// From the settings, as the system has none.
    Missing,
    System,
    /// From the Omarchy theme of this name.
    Omarchy(&'a str),
}

impl Accent<'_> {
    /// Whether it is the settings' color, so they show the colors to pick from.
    pub fn is_picked(self) -> bool {
        matches!(self, Self::Picked | Self::Missing)
    }
}

/// The system's look, soon after the app starts and at each change.
pub fn changes() -> Subscription<Change> {
    Subscription::run(|| {
        let (sender, themes) = mpsc::unbounded();
        let folder = omarchy::current_theme_dir().filter(|_| cfg!(target_os = "linux"));
        if let Some(folder) = folder {
            omarchy::watch(folder.clone(), move || {
                drop(sender.unbounded_send(omarchy::load(&folder)));
            });
        }
        stream::select(
            themes.map(Change::Omarchy),
            desktop::looks().map(Change::Look),
        )
    })
}

impl System {
    /// What is known at once. The rest comes with [`changes`].
    pub fn new() -> Self {
        let folder = omarchy::current_theme_dir().filter(|_| cfg!(target_os = "linux"));
        Self {
            look: Look::default(),
            omarchy: folder.as_deref().and_then(omarchy::load),
        }
    }

    pub fn update(&mut self, change: Change) {
        match change {
            Change::Look(look) => self.look = look,
            Change::Omarchy(palette) => self.omarchy = palette,
        }
    }

    pub fn accent(&self, wanted: &Wanted) -> Accent<'_> {
        match (&self.omarchy, self.look.accent) {
            _ if !wanted.system_accent => Accent::Picked,
            (Some(palette), _) => Accent::Omarchy(&palette.name),
            (None, Some(_)) => Accent::System,
            (None, None) => Accent::Missing,
        }
    }

    /// Whether there is an accent color to follow, so the settings show a switch for it. An iPhone and some Linux desktops have none.
    pub fn has_accent(&self) -> bool {
        self.omarchy.is_some() || self.look.accent.is_some()
    }

    /// Whether things move, as both the person and the system must want it.
    pub fn is_animated(&self, wanted: &Wanted) -> bool {
        wanted.animations && self.look.animations != Some(false)
    }

    /// The theme for an app called `name`. It also stops or starts what moves, so call it after each change here or in the settings.
    pub fn apply(&self, name: &str, wanted: &Wanted) -> Theme {
        motion::set_reduced(!self.is_animated(wanted));
        let accent = self.look.accent;
        let (seed, dark) = choose(Inputs {
            appearance: wanted.appearance,
            system_accent: wanted.system_accent,
            omarchy: self.omarchy.as_ref(),
            system_accent_color: accent
                .map(|[red, green, blue]| Color::from_rgb8(red, green, blue)),
            system_dark: self.look.dark == Some(true),
            chosen_accent: wanted.accent,
        });
        let name = match self.accent(wanted) {
            Accent::Omarchy(theme) => format!("{name} ({theme})"),
            _ => name.to_owned(),
        };
        scheme::theme(name, seed, dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scheme;

    const OWN: Color = Color::from_rgb8(0x70, 0x48, 0xe8);

    fn wanted() -> Wanted {
        Wanted {
            appearance: Appearance::System,
            system_accent: true,
            accent: OWN,
            animations: true,
        }
    }

    fn palette() -> omarchy::Palette {
        let gray = |level| omarchy::Rgb {
            red: level,
            green: level,
            blue: level,
        };
        omarchy::Palette {
            name: "Night".into(),
            mode: omarchy::Mode::Dark,
            background: gray(0),
            foreground: gray(255),
            accent: gray(100),
            success: gray(1),
            warning: gray(2),
            danger: gray(3),
        }
    }

    #[test]
    fn follows_the_system_until_the_person_picks() {
        let mut system = System::default();
        assert_eq!(system.accent(&wanted()), Accent::Missing);
        assert!(!system.has_accent());
        assert_eq!(Scheme::of(&system.apply("app", &wanted())).seed, OWN);
        system.update(Change::Look(Look {
            dark: Some(true),
            accent: Some([200, 0, 0]),
            ..Look::default()
        }));
        assert_eq!(system.accent(&wanted()), Accent::System);
        assert!(system.has_accent());
        let theme = system.apply("app", &wanted());
        let scheme = Scheme::of(&theme);
        assert_eq!(
            (scheme.seed, scheme.dark),
            (Color::from_rgb8(200, 0, 0), true)
        );
        assert_eq!(theme.to_string(), "app");
        let picked = Wanted {
            system_accent: false,
            appearance: Appearance::Light,
            ..wanted()
        };
        let scheme = Scheme::of(&system.apply("app", &picked));
        assert_eq!((scheme.seed, scheme.dark), (OWN, false));
        assert!(system.accent(&picked).is_picked());
    }

    #[test]
    fn an_omarchy_theme_comes_before_the_system() {
        let mut system = System::default();
        system.update(Change::Omarchy(Some(palette())));
        assert_eq!(system.accent(&wanted()), Accent::Omarchy("Night"));
        assert!(system.has_accent());
        let theme = system.apply("app", &wanted());
        assert_eq!(theme.to_string(), "app (Night)");
        assert!(Scheme::of(&theme).dark);
        system.update(Change::Omarchy(None));
        assert!(!Scheme::of(&system.apply("app", &wanted())).dark);
    }

    #[test]
    fn things_move_only_if_both_want_it() {
        let mut system = System::default();
        assert!(system.is_animated(&wanted()));
        system.look.animations = Some(false);
        assert!(!system.is_animated(&wanted()));
        system.look.animations = Some(true);
        let still = Wanted {
            animations: false,
            ..wanted()
        };
        assert!(!system.is_animated(&still));
    }
}
