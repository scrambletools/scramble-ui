mod activity;
mod fonts;
mod keyboard;
mod screen;

use std::path::Path;

use iced::Subscription;
use jni::objects::JValue;

use super::{Event, send};

pub use fonts::fonts;
pub use iced_widget::ime_context::{set as set_text, show_menu};
pub use iced_winit::android::AndroidApp;
pub use keyboard::set_field;
pub use scramble_system::android as java;
pub use screen::dress;

/// Call it first in `android_main`, before anything reads the environment or starts a thread.
pub fn start(app: AndroidApp) {
    // winit has one event loop for each process, so the one that runs takes over an activity made later.
    app.set_outlive_activity(true);
    if let Some(home) = app.internal_data_path() {
        let cache = home.join("../cache");
        // SAFETY: nothing of the app's reads the environment yet.
        unsafe {
            std::env::set_var("TMPDIR", &cache);
            std::env::set_var("HOME", &home);
        }
        trust(&cache.join("authorities.pem"));
    }
    if let Ok(mut fonts) = iced::advanced::graphics::text::font_system().write() {
        let fonts = fonts.raw().db_mut();
        fonts.set_sans_serif_family("Roboto");
        fonts.set_monospace_family("Droid Sans Mono");
    }
    // SAFETY: both are the process's, and android-activity keeps the activity's reference.
    unsafe { java::start(app.vm_as_ptr(), app.activity_as_ptr()) };
    scramble_system::files::on_opened(|files| send(Event::Opened(files)));
    screen::start(app.clone());
    keyboard::start(app);
}

/// OpenSSL takes the trusted authorities as one file; Android has a file for each.
fn trust(bundle: &Path) {
    let folders = [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ];
    let authorities = folders.iter().find_map(|folder| {
        let mut all = Vec::new();
        for file in std::fs::read_dir(folder).ok()?.flatten() {
            all.extend(std::fs::read(file.path()).ok()?);
            all.push(b'\n');
        }
        (!all.is_empty()).then_some(all)
    });
    let Some(authorities) = authorities else {
        eprintln!("scramble-ui: Android's certificate authorities were not found");
        return;
    };
    match std::fs::write(bundle, authorities) {
        // SAFETY: nothing of the app's reads the environment yet.
        Ok(()) => unsafe { std::env::set_var("SSL_CERT_FILE", bundle) },
        Err(error) => eprintln!("scramble-ui: {}: {error}", bundle.display()),
    }
}

/// Android has the letters of each language in one font, and iced takes the ones of the system's language.
pub fn prefer_languages(_: &[String]) {}

pub fn window() -> Subscription<Event> {
    Subscription::none()
}

pub fn move_to_background() {
    java::on_main(|env, activity| {
        let all = [JValue::Bool(1)];
        env.call_method(activity, "moveTaskToBack", "(Z)Z", &all)?;
        Ok(())
    });
}
