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
/// `Display.INVALID_DISPLAY`, which here stands for the one the window is on.
const SAME_DISPLAY: i32 = -1;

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

/// Keeps the window's corner where it can. Android refuses where windows are not free, or the app's manifest lacks the permission.
pub fn resize(env: &mut JNIEnv, activity: &JObject, width: i32, height: i32) -> Result<()> {
    if java::sdk() < 37 {
        return Ok(());
    }
    let name = env.new_string("A caller's name")?;
    let name = [JValue::Object(&name)];
    env.call_method(activity, "setTitle", "(Ljava/lang/CharSequence;)V", &name)?;
    let about = env.new_object("android/app/ActivityManager$TaskDescription", "(Ljava/lang/String;)V", &name)?;
    env.call_method(activity, "setTaskDescription", "(Landroid/app/ActivityManager$TaskDescription;)V", &[JValue::Object(&about)])?;
    let windows = env
        .call_method(
            activity,
            "getWindowManager",
            "()Landroid/view/WindowManager;",
            &[],
        )?
        .l()?;
    let [left, top, _, _] = bounds(env, &windows, "getCurrentWindowMetrics")?;
    let room = bounds(env, &windows, "getMaximumWindowMetrics")?;
    let (width, height) = (width.min(room[2] - room[0]), height.min(room[3] - room[1]));
    let left = left.min(room[2] - width).max(room[0]);
    let top = top.min(room[3] - height).max(room[1]);
    let sides = [left, top, left + width, top + height].map(JValue::Int);
    let sides = env.new_object("android/graphics/Rect", "(IIII)V", &sides)?;
    let place = [JValue::Int(SAME_DISPLAY), JValue::Object(&sides)];
    let to_place = "(ILandroid/graphics/Rect;)V";
    let place = env.new_object("android/app/TaskLocation", to_place, &place)?;
    let answer = java::class(env, activity, "tools.scramble.ui.Answer")?;
    let answer = env.new_object(answer, "()V", &[])?;
    let to_main = "()Ljava/util/concurrent/Executor;";
    let main = env
        .call_method(activity, "getMainExecutor", to_main, &[])?
        .l()?;

    let id = env.call_method(activity, "getTaskId", "()I", &[])?.i()?;
    let manager = java::service(env, activity, "android/app/ActivityManager")?;
    let tasks = env
        .call_method(&manager, "getAppTasks", "()Ljava/util/List;", &[])?
        .l()?;
    for at in 0..env.call_method(&tasks, "size", "()I", &[])?.i()? {
        let at = [JValue::Int(at)];
        let task = env
            .call_method(&tasks, "get", "(I)Ljava/lang/Object;", &at)?
            .l()?;
        let to_info = "()Landroid/app/ActivityManager$RecentTaskInfo;";
        let info = env.call_method(&task, "getTaskInfo", to_info, &[])?.l()?;
        if env.get_field(&info, "taskId", "I")?.i()? == id {
            env.call_method(
                &task,
                "moveTaskTo",
                "(Landroid/app/TaskLocation;Ljava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;)V",
                &[
                    JValue::Object(&place),
                    JValue::Object(&main),
                    JValue::Object(&answer),
                ],
            )?;
        }
    }
    Ok(())
}

/// The sides of the window or of its display, without the system's bars.
fn bounds(env: &mut JNIEnv, windows: &JObject, of: &str) -> Result<[i32; 4]> {
    let metrics = env
        .call_method(windows, of, "()Landroid/view/WindowMetrics;", &[])?
        .l()?;
    let rect = env
        .call_method(&metrics, "getBounds", "()Landroid/graphics/Rect;", &[])?
        .l()?;
    sides(env, &rect)
}

fn sides(env: &mut JNIEnv, of: &JObject) -> Result<[i32; 4]> {
    let mut sides = [0; 4];
    for (side, name) in sides.iter_mut().zip(["left", "top", "right", "bottom"]) {
        *side = env.get_field(of, name, "I")?.i()?;
    }
    Ok(sides)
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
