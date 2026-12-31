use std::path::Path;

use zbus::blocking::Connection;
use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};

use super::Awake;

const SAVER: &str = "org.freedesktop.ScreenSaver";
const SAVER_PATH: &str = "/org/freedesktop/ScreenSaver";
const LOGIND: &str = "org.freedesktop.login1";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const SLEEP: u32 = 4;
const IDLE: u32 = 8;

/// Each ends with its connection or file, also if the app ends without a word.
#[derive(Default)]
pub struct Hold {
    saver: Option<(Connection, u32)>,
    portal: Option<Connection>,
    idle: Option<OwnedFd>,
}

pub fn hold(what: Awake, app: &str, why: &str) -> Result<Hold, String> {
    let mut hold = Hold::default();
    let mut errors = Vec::new();
    let mut kept = |error: zbus::Error| errors.push(error.to_string());
    if what == Awake::Screen {
        hold.saver = saver(app, why).map_err(&mut kept).ok();
    }
    // It also stops idle programs such as hypridle, where there is no screen saver service.
    hold.idle = idle(app, why).map_err(&mut kept).ok();
    let boxed = Path::new("/.flatpak-info").exists();
    if boxed || (hold.saver.is_none() && hold.idle.is_none()) {
        hold.portal = portal(what, why).map_err(&mut kept).ok();
    }
    if hold.saver.is_none() && hold.idle.is_none() && hold.portal.is_none() {
        return Err(errors.join("; "));
    }
    Ok(hold)
}

fn saver(app: &str, why: &str) -> zbus::Result<(Connection, u32)> {
    let bus = Connection::session()?;
    let answer = bus.call_method(Some(SAVER), SAVER_PATH, Some(SAVER), "Inhibit", &(app, why))?;
    let cookie = answer.body().deserialize()?;
    Ok((bus, cookie))
}

fn idle(app: &str, why: &str) -> zbus::Result<OwnedFd> {
    let bus = Connection::system()?;
    let (path, interface) = ("/org/freedesktop/login1", "org.freedesktop.login1.Manager");
    let asked = ("idle", app, why, "block");
    let answer = bus.call_method(Some(LOGIND), path, Some(interface), "Inhibit", &asked)?;
    answer.body().deserialize()
}

fn portal(what: Awake, why: &str) -> zbus::Result<Connection> {
    let bus = Connection::session()?;
    let (path, interface) = (
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Inhibit",
    );
    let flags = match what {
        Awake::Screen => SLEEP | IDLE,
        Awake::Computer => SLEEP,
    };
    let options = std::collections::HashMap::from([("reason", Value::from(why))]);
    let asked = ("", flags, options);
    let answer = bus.call_method(Some(PORTAL), path, Some(interface), "Inhibit", &asked)?;
    answer.body().deserialize::<OwnedObjectPath>()?;
    Ok(bus)
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some((bus, cookie)) = &self.saver {
            let asked = zbus::Message::method_call(SAVER_PATH, "UnInhibit")
                .and_then(|message| message.destination(SAVER))
                .and_then(|message| message.interface(SAVER))
                .and_then(|message| message.build(cookie));
            let _ = asked.and_then(|asked| bus.send(&asked));
        }
    }
}
