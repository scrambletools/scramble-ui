mod activity;
mod files;
mod fonts;
pub mod java;
mod keyboard;
mod permissions;
mod screen;
pub mod secrets;

use std::path::Path;

use jni::JNIEnv;
use jni::objects::{JObject, JValue};

pub use files::{
    create_file, extension, open, pick_files, pick_photos, pick_photos_or_files, save_png,
};
pub use fonts::fonts;
pub use iced_winit::android::AndroidApp;
pub use keyboard::set_field;
pub use permissions::{allowed, ask, permission};
pub use screen::{accent_changes, accent_color, animations_enabled, dress, keep_screen_on};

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
    java::start(app.clone());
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

pub fn move_to_background() {
    java::on_main(|env, activity| {
        let all = [JValue::Bool(1)];
        env.call_method(activity, "moveTaskToBack", "(Z)Z", &all)?;
        Ok(())
    });
}

pub fn open_link(address: &str) -> Result<(), String> {
    let address = address.to_owned();
    let asked = java::on_main(move |env, activity| {
        let intent = intent(env, "android.intent.action.VIEW")?;
        let address = java::uri(env, &address)?;
        env.call_method(
            &intent,
            "setData",
            "(Landroid/net/Uri;)Landroid/content/Intent;",
            &[JValue::Object(&address)],
        )?;
        java::attempt(env, |env| {
            env.call_method(
                activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[JValue::Object(&intent)],
            )
        });
        Ok(())
    });
    asked
        .then_some(())
        .ok_or_else(|| "Android did not open the link".to_owned())
}

fn intent<'a>(env: &mut JNIEnv<'a>, action: &str) -> jni::errors::Result<JObject<'a>> {
    let action = env.new_string(action)?;
    env.new_object(
        "android/content/Intent",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&action)],
    )
}
