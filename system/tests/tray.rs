//! Against a panel of the test's own, on a bus of its own.
#![cfg(all(target_os = "linux", feature = "tray"))]

mod bus;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use bus::{alone, next};
use scramble_system::tray::{self, Chosen, Icon, Item, Picture, Tray};
use zbus::blocking::{Connection, Proxy, connection};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";

struct Watcher(Sender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: &str) {
        self.0.send(service.to_owned()).unwrap();
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
}

struct Panel {
    bus: Connection,
    icons: Receiver<String>,
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

impl Panel {
    fn new() -> Self {
        let (sender, icons) = channel();
        let bus = connection::Builder::session()
            .and_then(|bus| bus.serve_at("/StatusNotifierWatcher", Watcher(sender)))
            .and_then(|bus| bus.name(WATCHER))
            .and_then(|bus| bus.build())
            .unwrap();
        Self { bus, icons }
    }

    fn icon(&self, name: &str) -> Proxy<'static> {
        let interface = "org.kde.StatusNotifierItem";
        let name = name.to_owned();
        Proxy::new(&self.bus, name, "/StatusNotifierItem", interface).unwrap()
    }

    /// The number and the properties of each item.
    fn menu(&self, icon: &Proxy<'_>) -> (Proxy<'static>, Vec<Layout>) {
        let path: OwnedObjectPath = icon.get_property("Menu").unwrap();
        let (name, interface) = (icon.destination().to_string(), "com.canonical.dbusmenu");
        let menu = Proxy::new(&self.bus, name, path, interface).unwrap();
        let none: Vec<String> = Vec::new();
        let (_, root): (u32, Layout) = menu.call("GetLayout", &(0, -1, none)).unwrap();
        let items = root.2.into_iter().map(Layout::try_from);
        let items = items.collect::<Result<_, _>>().unwrap();
        (menu, items)
    }
}

fn text(item: &Layout, name: &str) -> Option<String> {
    let value = item.1.get(name)?.try_clone().unwrap();
    Some(String::try_from(value).unwrap())
}

fn icon() -> Icon {
    let pixels = [1, 2, 3, 4].repeat(4);
    Icon {
        id: "tools.scramble.sample".into(),
        title: "Sample".into(),
        tip: "Resting".into(),
        pictures: vec![Picture {
            width: 2,
            height: 2,
            pixels,
        }],
        theme_icon: Some("call-start-symbolic".into()),
        symbol: None,
        menu: vec![
            Item::new("open", "Open a_b"),
            Item::Line,
            Item::new("call", "Call").enabled_if(false),
        ],
    }
}

#[test]
fn a_desktop_with_a_tray() {
    alone("with_a_tray", |_| ());
}

#[test]
fn a_desktop_without_one() {
    alone("without_a_tray", |_| ());
}

#[test]
#[ignore = "needs a bus of its own"]
fn with_a_tray() {
    let panel = Panel::new();
    assert!(tray::available());
    let (sender, chosen) = channel();
    let mut tray = Tray::show(icon(), move |what| sender.send(what).unwrap()).unwrap();
    let name = next(&panel.icons);
    let shown = panel.icon(&name);
    let property = |name: &str| -> String { shown.get_property(name).unwrap() };
    assert_eq!(property("Id"), "tools.scramble.sample");
    assert_eq!(property("Title"), "Sample");
    assert_eq!(property("IconName"), "call-start-symbolic");
    let pictures: Vec<(i32, i32, Vec<u8>)> = shown.get_property("IconPixmap").unwrap();
    assert_eq!(pictures, [(2, 2, [4, 1, 2, 3].repeat(4))]);

    let _: () = shown.call("Activate", &(0, 0)).unwrap();
    assert_eq!(next(&chosen), Chosen::Icon);
    let (menu, items) = panel.menu(&shown);
    assert_eq!(text(&items[0], "label").as_deref(), Some("Open a__b"));
    assert_eq!(text(&items[1], "type").as_deref(), Some("separator"));
    let enabled = items[2].1["enabled"].try_clone().unwrap();
    assert_eq!(bool::try_from(enabled), Ok(false));
    let click = |item: &Layout| {
        let event = (item.0, "clicked", Value::from(0), 0u32);
        let _: () = menu.call("Event", &event).unwrap();
    };
    click(&items[0]);
    assert_eq!(next(&chosen), Chosen::Item("open".into()));

    tray.change(Icon {
        title: "Calling".into(),
        menu: vec![Item::new("end", "End")],
        ..icon()
    });
    let (_, items) = panel.menu(&shown);
    assert_eq!(items.len(), 1);
    click(&items[0]);
    assert_eq!(next(&chosen), Chosen::Item("end".into()));

    drop(tray);
    let gone: zbus::Result<String> = panel.icon(&name).get_property("Id");
    gone.unwrap_err();
}

#[test]
#[ignore = "needs a bus of its own"]
fn without_a_tray() {
    assert!(!tray::available());
    let _tray = Tray::show(icon(), |_| ()).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let panel = Panel::new();
    let name = next(&panel.icons);
    let title: String = panel.icon(&name).get_property("Title").unwrap();
    assert_eq!(title, "Sample");
}
