//! What `ScrambleActivity.kt` passes on, on Android's own thread.

use jni::JNIEnv;
use jni::objects::{JIntArray, JObject, JObjectArray};
use jni::sys::{jboolean, jint};

use super::{files, fonts, java, keyboard, permissions, screen};
use crate::mobile::{Event, send};

const LAUNCHED_FROM_HISTORY: i32 = 0x0010_0000;

macro_rules! told {
    ($env:ident, $body:expr) => {{
        let result = $body;
        java::told(&mut $env, result);
    }};
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_created(
    mut env: JNIEnv,
    activity: JObject,
    view: JObject,
    first: jboolean,
) {
    told!(env, created(&mut env, &activity, &view, first != 0));
}

fn created(
    env: &mut JNIEnv,
    activity: &JObject,
    view: &JObject,
    first: bool,
) -> jni::errors::Result<()> {
    java::hold(env, activity)?;
    screen::spread(env, activity)?;
    keyboard::attach(env, activity, view)?;
    let resources = env
        .call_method(
            activity,
            "getResources",
            "()Landroid/content/res/Resources;",
            &[],
        )?
        .l()?;
    let config = env
        .call_method(
            &resources,
            "getConfiguration",
            "()Landroid/content/res/Configuration;",
            &[],
        )?
        .l()?;
    screen::configured(env, &config)?;
    screen::tinted(env, activity)?;
    screen::turned(env, activity)?;
    screen::dress_now(env, activity)?;
    let intent = env
        .call_method(activity, "getIntent", "()Landroid/content/Intent;", &[])?
        .l()?;
    let flags = env.call_method(&intent, "getFlags", "()I", &[])?.i()?;
    if first && flags & LAUNCHED_FROM_HISTORY == 0 {
        files::opened(env, &intent)?;
    }
    Ok(())
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_gone(
    mut env: JNIEnv,
    activity: JObject,
) {
    told!(env, java::let_go(&mut env, &activity));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_covered(
    mut env: JNIEnv,
    activity: JObject,
    insets: JObject,
) {
    told!(env, screen::covered(&mut env, &activity, &insets));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_back(_: JNIEnv, _: JObject) {
    keyboard::back();
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_seen(
    mut env: JNIEnv,
    activity: JObject,
    now: jboolean,
) {
    if now == 0 {
        fonts::release();
    } else {
        told!(env, screen::tinted(&mut env, &activity));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_leaving(_: JNIEnv, _: JObject) {
    send(Event::Leaving);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_configured(
    mut env: JNIEnv,
    activity: JObject,
    config: JObject,
) {
    told!(env, screen::configured(&mut env, &config));
    told!(env, screen::tinted(&mut env, &activity));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_sized(
    _: JNIEnv,
    _: JObject,
    width: jint,
    height: jint,
) {
    winit::platform::android::set_surface_size(width.unsigned_abs(), height.unsigned_abs());
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_opened(
    mut env: JNIEnv,
    _: JObject,
    intent: JObject,
) {
    told!(env, files::opened(&mut env, &intent));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_answered(
    mut env: JNIEnv,
    _: JObject,
    request: jint,
    result: jint,
    data: JObject,
) {
    told!(env, files::answered(&mut env, request, result, &data));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_allowed(
    mut env: JNIEnv,
    activity: JObject,
    request: jint,
    permissions: JObjectArray,
    results: JIntArray,
) {
    told!(
        env,
        permissions::answered(&mut env, &activity, request, &permissions, &results)
    );
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_turned(
    mut env: JNIEnv,
    activity: JObject,
) {
    told!(env, screen::turned(&mut env, &activity));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_chosen(
    mut env: JNIEnv,
    activity: JObject,
    choice: jint,
) {
    told!(env, files::chosen(&mut env, &activity, choice));
}
