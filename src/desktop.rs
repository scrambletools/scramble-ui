//! Opening links and reading the system's look, from scramble-system, as
//! futures and streams for iced. Errors are the system's own text, for the
//! app to put in its own words.

#[cfg(target_family = "wasm")]
pub use nowhere::*;
#[cfg(not(target_family = "wasm"))]
pub use system::*;

use std::sync::OnceLock;

/// Whether the window manager draws a title bar, with its close button,
/// above the app's windows. Windows and macOS do, and so do most Linux
/// desktops; tiling Wayland compositors such as Hyprland, niri, river and
/// dwl agree to draw a window's decorations and then draw only a border,
/// which Wayland gives an app no way to tell from a desktop that draws a
/// whole title bar, so they are known by name. Where this is false, an app
/// shows a close button of its own. `SCRAMBLE_UI_TITLE_BARS=0` or `1`
/// decides it on a desktop this does not know, such as sway set up without
/// title bars.
pub fn draws_title_bars() -> bool {
    static DRAWS: OnceLock<bool> = OnceLock::new();
    *DRAWS.get_or_init(|| title_bars_from(|name| std::env::var(name).ok()))
}

/// The compositors that draw no title bars, as `XDG_CURRENT_DESKTOP`
/// names them.
const BARE: [&str; 4] = ["hyprland", "niri", "river", "dwl"];

fn title_bars_from(var: impl Fn(&str) -> Option<String>) -> bool {
    if let Some(choice) = var("SCRAMBLE_UI_TITLE_BARS") {
        return choice.trim() != "0";
    }
    if cfg!(any(windows, target_os = "macos")) {
        return true;
    }
    // Without Wayland, an X11 window manager places the window, and it
    // decorates it.
    if var("WAYLAND_DISPLAY").is_none() {
        return true;
    }
    if var("HYPRLAND_INSTANCE_SIGNATURE").is_some() || var("NIRI_SOCKET").is_some() {
        return false;
    }
    let desktops = var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    !desktops.split(':').any(|desktop| BARE.contains(&desktop))
}

#[cfg(not(target_family = "wasm"))]
mod system {
    use std::future::ready;

    use iced::futures::channel::mpsc;
    use iced::futures::{Stream, StreamExt};
    use iced::theme::Mode;
    pub use scramble_system::look::{Look, read as look};
    use scramble_system::{links, look::follow};

    /// Opens a link in the app the person has for it. For a file or a
    /// folder there is `scramble_system::links`.
    pub async fn open_uri(uri: String) -> Result<(), String> {
        links::open(uri).await
    }

    /// Whether the system wants animations. `None` when it cannot tell.
    pub async fn animations_enabled() -> Option<bool> {
        look().await.animations
    }

    /// The system's accent color, when it has one.
    pub async fn accent_color() -> Option<(u8, u8, u8)> {
        look().await.accent.map(Into::into)
    }

    /// The system's light or dark preference. iced reads it at startup
    /// too, but gives Linux's portal only a fifth of a second, which a
    /// busy desktop can miss.
    pub async fn color_scheme() -> Option<Mode> {
        let dark = look().await.dark?;
        Some(if dark { Mode::Dark } else { Mode::Light })
    }

    /// The system's look now, and each time it changes.
    pub fn looks() -> impl Stream<Item = Look> + Send + 'static {
        let (sender, receiver) = mpsc::unbounded();
        let following = follow(move |look| drop(sender.unbounded_send(look)));
        receiver.inspect(move |_| {
            let _ = &following;
        })
    }

    /// The accent color now, and each time it changes.
    pub fn accent_changes() -> impl Stream<Item = Option<(u8, u8, u8)>> + Send + 'static {
        let mut last = None;
        looks().filter_map(move |look| {
            let accent = look.accent.map(Into::into);
            ready((last.replace(accent) != Some(accent)).then_some(accent))
        })
    }
}

#[cfg(target_family = "wasm")]
mod nowhere {
    use iced::futures::stream::{Stream, pending};

    pub async fn open_uri(_: String) -> Result<(), String> {
        Err("nothing here opens a link".to_owned())
    }

    pub async fn animations_enabled() -> Option<bool> {
        None
    }

    pub async fn accent_color() -> Option<(u8, u8, u8)> {
        None
    }

    pub async fn color_scheme() -> Option<iced::theme::Mode> {
        None
    }

    pub fn accent_changes() -> impl Stream<Item = Option<(u8, u8, u8)>> {
        pending()
    }
}

#[cfg(test)]
mod tests {
    use super::title_bars_from;

    fn with(vars: &[(&str, &str)]) -> bool {
        title_bars_from(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    #[cfg(not(any(windows, target_os = "macos")))]
    fn tiling_compositors_draw_no_title_bars() {
        let wayland = ("WAYLAND_DISPLAY", "wayland-1");
        assert!(!with(&[wayland, ("XDG_CURRENT_DESKTOP", "Hyprland")]));
        assert!(!with(&[wayland, ("HYPRLAND_INSTANCE_SIGNATURE", "abc")]));
        assert!(!with(&[wayland, ("NIRI_SOCKET", "/run/niri.sock")]));
        assert!(!with(&[wayland, ("XDG_CURRENT_DESKTOP", "river")]));
        assert!(with(&[wayland, ("XDG_CURRENT_DESKTOP", "GNOME")]));
        assert!(with(&[wayland, ("XDG_CURRENT_DESKTOP", "KDE")]));
        assert!(with(&[wayland, ("XDG_CURRENT_DESKTOP", "sway")]));
        // Under X11 the window manager decorates, whatever the desktop.
        assert!(with(&[("XDG_CURRENT_DESKTOP", "Hyprland")]));
    }

    #[test]
    fn the_variable_decides_first() {
        let wayland = ("WAYLAND_DISPLAY", "wayland-1");
        assert!(with(&[
            wayland,
            ("XDG_CURRENT_DESKTOP", "Hyprland"),
            ("SCRAMBLE_UI_TITLE_BARS", "1")
        ]));
        assert!(!with(&[("SCRAMBLE_UI_TITLE_BARS", "0")]));
    }
}
