//! The window and the system's look.

use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

use iced::Padding;
use iced::futures::Stream;
use iced::futures::channel::mpsc;
use iced::theme::Mode;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use super::java;
use crate::mobile::{Event, Screen, is_awake, lock, send, send_insets};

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
const KEEP_SCREEN_ON: i32 = 0x80;
const SENSOR_LANDSCAPE: i32 = 6;
const UNSPECIFIED: i32 = -1;
const NIGHT_MASK: i32 = 0x30;
const NIGHT: i32 = 0x20;

type Accent = Option<(u8, u8, u8)>;

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static TURNED: AtomicI32 = AtomicI32::new(-1);
static ACCENT: AtomicI32 = AtomicI32::new(0);
static ACCENT_CHANGES: Mutex<Vec<mpsc::UnboundedSender<Accent>>> = Mutex::new(Vec::new());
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

pub fn dress(screen: Screen) -> bool {
    *lock(&SCREEN) = Some(screen);
    java::on_main(dress_now)
}

pub fn keep_screen_on() {
    java::on_main(dress_now);
}

fn window<'a>(env: &mut JNIEnv<'a>, activity: &JObject) -> Result<JObject<'a>> {
    env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?
        .l()
}

fn decor<'a>(env: &mut JNIEnv<'a>, window: &JObject) -> Result<JObject<'a>> {
    env.call_method(window, "getDecorView", "()Landroid/view/View;", &[])?
        .l()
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
    let change = if is_awake() { "addFlags" } else { "clearFlags" };
    env.call_method(&window, change, "(I)V", &[JValue::Int(KEEP_SCREEN_ON)])?;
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
    Ok(())
}

fn before_11(full: bool, dark: bool) -> i32 {
    let mut flags = LAYOUT_FULLSCREEN | LAYOUT_HIDE_NAVIGATION;
    flags |= if full {
        FULLSCREEN | HIDE_NAVIGATION | IMMERSIVE_STICKY
    } else {
        LAYOUT_STABLE
    };
    if !dark {
        flags |= LIGHT_STATUS_BAR | LIGHT_NAVIGATION_BAR;
    }
    flags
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
    let resources = "()Landroid/content/res/Resources;";
    let resources = env.call_method(activity, "getResources", resources, &[])?;
    let config = "()Landroid/content/res/Configuration;";
    let config = env.call_method(resources.l()?, "getConfiguration", config, &[])?;
    night(env, &config.l()?)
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
    let ratio = java::density()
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

/// Reads the accent color, which Android has from version 12.
pub fn tinted(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if java::sdk() < 31 {
        return Ok(());
    }
    let name = env.get_static_field("android/R$color", "system_accent1_500", "I")?;
    let color = env.call_method(activity, "getColor", "(I)I", &[JValue::Int(name.i()?)])?;
    let color = color.i()?;
    if ACCENT.swap(color, Ordering::Relaxed) != color {
        let now = accent_color();
        lock(&ACCENT_CHANGES).retain(|changes| changes.unbounded_send(now).is_ok());
    }
    Ok(())
}

pub fn accent_color() -> Accent {
    let [_, red, green, blue] = ACCENT.load(Ordering::Relaxed).to_be_bytes();
    ((red, green, blue) != (0, 0, 0)).then_some((red, green, blue))
}

/// The accent color now, if there is one, and each time it changes.
pub fn accent_changes() -> impl Stream<Item = Accent> {
    let (sender, receiver) = mpsc::unbounded();
    if let Some(color) = accent_color() {
        let _ = sender.unbounded_send(Some(color));
    }
    lock(&ACCENT_CHANGES).push(sender);
    receiver
}

pub fn animations_enabled() -> Option<bool> {
    java::with_context(|env, _| {
        env.call_static_method(
            "android/animation/ValueAnimator",
            "areAnimatorsEnabled",
            "()Z",
            &[],
        )?
        .z()
    })
}
