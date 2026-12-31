//! Through the StatusNotifierItem protocol, which most desktops' panels show.

use std::path::Path;

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{MenuItem, StandardItem};

use super::{Chosen, Icon, Item, Tell};

struct Entry {
    icon: Icon,
    tell: Tell,
}

impl ksni::Tray for Entry {
    fn id(&self) -> String {
        self.icon.id.clone()
    }

    fn title(&self) -> String {
        self.icon.title.clone()
    }

    fn icon_name(&self) -> String {
        self.icon.theme_icon.clone().unwrap_or_default()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let pictures = self.icon.pictures.iter().map(|picture| {
            let mut data = picture.pixels.clone();
            // The protocol has opacity first.
            for pixel in data.as_chunks_mut::<4>().0 {
                pixel.rotate_right(1);
            }
            ksni::Icon {
                width: picture.width as i32,
                height: picture.height as i32,
                data,
            }
        });
        pictures.collect()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.icon.title.clone(),
            description: self.icon.tip.clone(),
            ..ksni::ToolTip::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32) {
        (self.tell)(Chosen::Icon);
    }

    fn secondary_activate(&mut self, _: i32, _: i32) {
        (self.tell)(Chosen::Icon);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        self.icon.menu.iter().map(item).collect()
    }
}

fn item(item: &Item) -> MenuItem<Entry> {
    match item {
        Item::Line => MenuItem::Separator,
        Item::Choice { id, label, enabled } => {
            let id = id.clone();
            StandardItem {
                // One alone underlines the next letter.
                label: label.replace('_', "__"),
                enabled: *enabled,
                activate: Box::new(move |entry: &mut Entry| {
                    (entry.tell)(Chosen::Item(id.clone()));
                }),
                ..StandardItem::default()
            }
            .into()
        }
    }
}

pub struct Shown(Handle<Entry>);

impl Shown {
    pub fn new(icon: Icon, tell: Tell) -> Result<Self, String> {
        // Flatpak and Snap give an app no name for the icon alone.
        let boxed = Path::new("/.flatpak-info").exists() || std::env::var_os("SNAP").is_some();
        Entry { icon, tell }
            .assume_sni_available(true)
            .disable_dbus_name(boxed)
            .spawn()
            .map(Self)
            .map_err(|error| error.to_string())
    }

    pub fn change(&self, icon: Icon) {
        self.0.update(|entry| entry.icon = icon);
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.0.shutdown().wait();
    }
}

pub fn available() -> bool {
    let asked = || {
        let bus = zbus::blocking::Connection::session().ok()?;
        let watcher = "org.kde.StatusNotifierWatcher".try_into().ok()?;
        let bus = zbus::blocking::fdo::DBusProxy::new(&bus).ok()?;
        bus.name_has_owner(watcher).ok()
    };
    asked().unwrap_or(false)
}
