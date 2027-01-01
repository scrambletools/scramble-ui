//! The window and the system's look.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

use iced::Padding;
use iced::mouse::Interaction;
use iced::theme::Mode;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use super::{AndroidApp, java};
use crate::mobile::{Event, Screen, lock, send, send_insets};

const LAYOUT_STABLE: i32 = 0x100;
const LAYOUT_HIDE_NAVIGATION: i32 = 0x200;
const LAYOUT_FULLSCREEN: i32 = 0x400;
const HIDE_NAVIGATION: i32 = 0x2;
const FULLSCREEN: i32 = 0x4;
const IMMERSIVE_STICKY: i32 = 0x1000;
const LIGHT_STATUS_BAR: i32 = 0x2000;
const LIGHT_NAVIGATION_BAR: i32 = 0x10;
const LIGHT_BARS: i32 = 0x8 | 0x10;
const BARS_BY_SWIPE: i32 = 2;
const SENSOR_LANDSCAPE: i32 = 6;
const UNSPECIFIED: i32 = -1;
const NIGHT_MASK: i32 = 0x30;
const NIGHT: i32 = 0x20;

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static TURNED: AtomicI32 = AtomicI32::new(-1);
static APP: OnceLock<AndroidApp> = OnceLock::new();
static ROOM: Mutex<Room> = Mutex::new(Room {
    taken: Padding::ZERO,
    ratio: 1.0,
});

/// The room the system takes, in Android's units, and how many of winit's they are.
struct Room {
    taken: Padding,
    ratio: f32,
}

impl Room {
    fn send(&self) {
        let Padding {
            top,
            right,
            bottom,
            left,
        } = self.taken;
        send_insets(Padding {
            top: top * self.ratio,
            right: right * self.ratio,
            bottom: bottom * self.ratio,
            left: left * self.ratio,
        });
    }
}

pub fn start(app: AndroidApp) {
    let _ = APP.set(app);
}

pub fn dress(screen: Screen) -> bool {
    *lock(&SCREEN) = Some(screen);
    java::on_main(dress_now)
}

fn window<'a>(env: &mut JNIEnv<'a>, activity: &JObject) -> Result<JObject<'a>> {
    env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()
}

fn decor<'a>(env: &mut JNIEnv<'a>, window: &JObject) -> Result<JObject<'a>> {
    env.call_method(window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()
}

pub fn show_pointer(env: &mut JNIEnv, activity: &JObject, interaction: Interaction) -> Result<()> {
    let shape = [JValue::Object(activity), JValue::Int(shape(interaction))];
    let to_icon = "(Landroid/content/Context;I)Landroid/view/PointerIcon;";
    let icons = "android/view/PointerIcon";
    let icon = env
        .call_static_method(icons, "getSystemIcon", to_icon, &shape)?
        .l()?;
    let window = window(env, activity)?;
    let decor = decor(env, &window)?;
    let icon = [JValue::Object(&icon)];
    env.call_method(
        &decor,
        "setPointerIcon",
        "(Landroid/view/PointerIcon;)V",
        &icon,
    )?;
    Ok(())
}

/// `PointerIcon`'s number for it.
fn shape(interaction: Interaction) -> i32 {
    match interaction {
        Interaction::None | Interaction::Idle => 1000,
        Interaction::Hidden => 0,
        Interaction::ContextMenu => 1001,
        Interaction::Pointer => 1002,
        Interaction::Help => 1003,
        Interaction::Progress | Interaction::Wait => 1004,
        Interaction::Cell => 1006,
        Interaction::Crosshair => 1007,
        Interaction::Text => 1008,
        Interaction::Alias => 1010,
        Interaction::Copy => 1011,
        Interaction::NoDrop | Interaction::NotAllowed => 1012,
        Interaction::Move | Interaction::AllScroll => 1013,
        Interaction::ResizingHorizontally | Interaction::ResizingColumn => 1014,
        Interaction::ResizingVertically | Interaction::ResizingRow => 1015,
        Interaction::ResizingDiagonallyUp => 1016,
        Interaction::ResizingDiagonallyDown => 1017,
        Interaction::ZoomIn => 1018,
        Interaction::ZoomOut => 1019,
        Interaction::Grab => 1020,
        Interaction::Grabbing => 1021,
    }
}

/// Lets the app draw behind the system's bars.
pub fn spread(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let name = env.new_string("A caller's name")?;
    let name = [JValue::Object(&name)];
    env.call_method(activity, "setTitle", "(Ljava/lang/CharSequence;)V", &name)?;
    let about = "android/app/ActivityManager$TaskDescription";
    let about = env.new_object(about, "(Ljava/lang/String;)V", &name)?;
    let to_about = "(Landroid/app/ActivityManager$TaskDescription;)V";
    env.call_method(activity, "setTaskDescription", to_about, &[JValue::Object(&about)])?;
    eprintln!("sample: titled");
    let window = window(env, activity)?;
    if java::sdk() >= 30 {
        let no = [JValue::Bool(0)];
        env.call_method(&window, "setDecorFitsSystemWindows", "(Z)V", &no)?;
    }
    let clear = [JValue::Int(0)];
    env.call_method(&window, "setStatusBarColor", "(I)V", &clear)?;
    env.call_method(&window, "setNavigationBarColor", "(I)V", &clear)?;
    if java::sdk() >= 29 {
        let no = [JValue::Bool(0)];
        env.call_method(&window, "setNavigationBarContrastEnforced", "(Z)V", &no)?;
    }
    Ok(())
}

pub fn dress_now(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let screen = *lock(&SCREEN);
    let window = window(env, activity)?;
    let way = if screen.is_some_and(|screen| screen.sideways) {
        SENSOR_LANDSCAPE
    } else {
        UNSPECIFIED
    };
    env.call_method(
        activity,
        "setRequestedOrientation",
        "(I)V",
        &[JValue::Int(way)],
    )?;
    let full = screen.is_some_and(|screen| screen.full);
    let dark = is_dark(env, activity)?;
    if java::sdk() < 30 {
        let decor = decor(env, &window)?;
        let flags = [JValue::Int(before_11(full, dark))];
        env.call_method(&decor, "setSystemUiVisibility", "(I)V", &flags)?;
        return Ok(());
    }
    let bars = env
        .call_method(
            &window,
            "getInsetsController",
            "()Landroid/view/WindowInsetsController;",
            &[],
        )?
        .l()?;
    if bars.is_null() {
        return Ok(());
    }
    let swipe = [JValue::Int(BARS_BY_SWIPE)];
    env.call_method(&bars, "setSystemBarsBehavior", "(I)V", &swipe)?;
    let all = [JValue::Int(kind(env, "systemBars")?)];
    let change = if full { "hide" } else { "show" };
    env.call_method(&bars, change, "(I)V", &all)?;
    let light = if dark { 0 } else { LIGHT_BARS };
    env.call_method(
        &bars,
        "setSystemBarsAppearance",
        "(II)V",
        &[JValue::Int(light), JValue::Int(LIGHT_BARS)],
    )?;
    if java::sdk() == 30 {
        // Android 11 forgets the above as soon as a flag of the window changes, and goes by these.
        let decor = decor(env, &window)?;
        let flags = [JValue::Int(IMMERSIVE_STICKY | light_before_11(dark))];
        env.call_method(&decor, "setSystemUiVisibility", "(I)V", &flags)?;
    }
    Ok(())
}

fn before_11(full: bool, dark: bool) -> i32 {
    let way = if full {
        FULLSCREEN | HIDE_NAVIGATION | IMMERSIVE_STICKY
    } else {
        LAYOUT_STABLE
    };
    LAYOUT_FULLSCREEN | LAYOUT_HIDE_NAVIGATION | way | light_before_11(dark)
}

fn light_before_11(dark: bool) -> i32 {
    if dark {
        0
    } else {
        LIGHT_STATUS_BAR | LIGHT_NAVIGATION_BAR
    }
}

fn kind(env: &mut JNIEnv, name: &str) -> Result<i32> {
    env.call_static_method("android/view/WindowInsets$Type", name, "()I", &[])?
        .i()
}

/// Whether the app is dark, or before it said so, the system.
pub fn is_dark(env: &mut JNIEnv, activity: &JObject) -> Result<bool> {
    if let Some(screen) = *lock(&SCREEN) {
        return Ok(screen.dark);
    }
    let config = java::configuration(env, activity)?;
    night(env, &config)
}

fn night(env: &mut JNIEnv, config: &JObject) -> Result<bool> {
    Ok(env.get_field(config, "uiMode", "I")?.i()? & NIGHT_MASK == NIGHT)
}

pub fn configured(env: &mut JNIEnv, config: &JObject) -> Result<()> {
    let mode = if night(env, config)? {
        Mode::Dark
    } else {
        Mode::Light
    };
    iced_winit::android::set_system_theme(mode);

    // winit keeps the density the process began with, also when the person changes it.
    let density = env.get_field(config, "densityDpi", "I")?.i()?;
    let began = APP.get().and_then(|app| app.config().density());
    let ratio = began
        .filter(|began| *began > 0 && density > 0)
        .map_or(1.0, |began| density as f32 / began as f32);
    let mut room = lock(&ROOM);
    if room.ratio != ratio {
        room.ratio = ratio;
        room.send();
    }
    Ok(())
}

pub fn covered(env: &mut JNIEnv, activity: &JObject, insets: &JObject) -> Result<()> {
    let scale = scale(env, activity)?;
    let [top, right, bottom, left] = if java::sdk() >= 30 {
        let mut kinds = 0;
        for name in ["systemBars", "displayCutout", "ime"] {
            kinds |= kind(env, name)?;
        }
        let taken = env
            .call_method(
                insets,
                "getInsets",
                "(I)Landroid/graphics/Insets;",
                &[JValue::Int(kinds)],
            )?
            .l()?;
        let mut sides = [0; 4];
        for (side, name) in sides.iter_mut().zip(["top", "right", "bottom", "left"]) {
            *side = env.get_field(&taken, name, "I")?.i()?;
        }
        sides
    } else {
        // `adjustResize` in the manifest has these count the keyboard.
        let mut sides = [0; 4];
        for (side, name) in sides.iter_mut().zip(["Top", "Right", "Bottom", "Left"]) {
            let name = format!("getSystemWindowInset{name}");
            *side = env.call_method(insets, name, "()I", &[])?.i()?;
        }
        sides
    }
    .map(|side| side as f32 / scale);
    let mut room = lock(&ROOM);
    room.taken = Padding {
        top,
        right,
        bottom,
        left,
    };
    room.send();
    Ok(())
}

/// How many pixels one of Android's units is.
pub fn scale(env: &mut JNIEnv, activity: &JObject) -> Result<f32> {
    let resources = "()Landroid/content/res/Resources;";
    let resources = env.call_method(activity, "getResources", resources, &[])?;
    let metrics = "()Landroid/util/DisplayMetrics;";
    let metrics = env.call_method(resources.l()?, "getDisplayMetrics", metrics, &[])?;
    env.get_field(metrics.l()?, "density", "F")?.f()
}

pub fn turned(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let to_display = "()Landroid/view/Display;";
    let display = if java::sdk() >= 30 {
        env.call_method(activity, "getDisplay", to_display, &[])?
    } else {
        let manager = "()Landroid/view/WindowManager;";
        let manager = env.call_method(activity, "getWindowManager", manager, &[])?;
        env.call_method(manager.l()?, "getDefaultDisplay", to_display, &[])?
    };
    let display = display.l()?;
    if display.is_null() {
        return Ok(());
    }
    let quarters = env.call_method(&display, "getRotation", "()I", &[])?.i()?;
    if TURNED.swap(quarters, Ordering::Relaxed) != quarters {
        send(Event::Turned(quarters.rem_euclid(4) as u8));
    }
    Ok(())
}
