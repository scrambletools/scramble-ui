//! For an app's own calls to Java.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

pub use jni;

use jni::errors::Result;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

use super::AndroidApp;
use crate::mobile::lock;

/// Android makes the activity before `APP` is set, so what the activity does cannot count on that.
static VM: OnceLock<JavaVM> = OnceLock::new();
static APP: OnceLock<AndroidApp> = OnceLock::new();
static CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static ACTIVITY: Mutex<Option<GlobalRef>> = Mutex::new(None);

pub(super) fn start(app: AndroidApp) {
    let activity = app.activity_as_ptr();
    // SAFETY: the machine is there as long as the process.
    if let Ok(vm) = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) } {
        let _ = VM.set(vm);
    }
    let _ = APP.set(app);
    with_java(|env| {
        // SAFETY: android-activity keeps the activity's reference, which this does not let go of.
        let activity = unsafe { JObject::from_raw(activity.cast()) };
        hold(env, &activity)
    });
}

/// Android may make the activity anew while the app runs on.
pub(super) fn hold(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    if VM.get().is_none() {
        let _ = VM.set(env.get_java_vm()?);
    }
    if CONTEXT.get().is_none() {
        let context = env.call_method(
            activity,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )?;
        let _ = CONTEXT.set(env.new_global_ref(context.l()?)?);
    }
    *lock(&ACTIVITY) = Some(env.new_global_ref(activity)?);
    Ok(())
}

pub(super) fn let_go(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    let mut held = lock(&ACTIVITY);
    if let Some(now) = held.as_ref()
        && env.is_same_object(now, activity)?
    {
        *held = None;
    }
    Ok(())
}

/// The process's `JavaVM` and a `Context` that is never freed, as `scramble_media::android::set_java` takes them.
pub fn pointers() -> Option<(*mut c_void, *mut c_void)> {
    let context = CONTEXT.get()?.as_obj().as_raw();
    Some((VM.get()?.get_java_vm_pointer().cast(), context.cast()))
}

pub fn with_activity<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Option<T> {
    let activity = lock(&ACTIVITY).clone()?;
    with_java(|env| f(env, activity.as_obj()))
}

pub fn with_context<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<T>) -> Option<T> {
    let context = CONTEXT.get()?;
    with_java(|env| f(env, context.as_obj()))
}

/// Runs `f` on Android's own thread, which most of an activity needs. Says whether there is an activity.
pub fn on_main(f: impl FnOnce(&mut JNIEnv, &JObject) -> Result<()> + Send + 'static) -> bool {
    let Some(app) = APP.get().filter(|_| lock(&ACTIVITY).is_some()) else {
        return false;
    };
    app.run_on_java_main_thread(Box::new(move || {
        with_activity(f);
    }));
    true
}

fn with_java<T>(f: impl FnOnce(&mut JNIEnv) -> Result<T>) -> Option<T> {
    let mut env = VM.get()?.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(64, f);
    told(&mut env, result)
}

/// Says what went wrong in Android's log.
pub(super) fn told<T>(env: &mut JNIEnv, result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error| {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
            eprintln!("scramble-ui: a call to Java: {error}");
        })
        .ok()
}

/// As `f`, but without a word where Java refuses.
pub fn attempt<'a, T>(
    env: &mut JNIEnv<'a>,
    f: impl FnOnce(&mut JNIEnv<'a>) -> Result<T>,
) -> Option<T> {
    let result = f(env);
    if result.is_err() {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// Only the app's own loader finds the app's classes from a thread that Java did not start.
pub fn class<'a>(env: &mut JNIEnv<'a>, context: &JObject, name: &str) -> Result<JClass<'a>> {
    let loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string(name)?;
    let class = env
        .call_method(
            loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    Ok(class.into())
}

/// One of Android's services, by its class, such as `android/view/inputmethod/InputMethodManager`.
pub fn service<'a>(env: &mut JNIEnv<'a>, context: &JObject, name: &str) -> Result<JObject<'a>> {
    let class = env.find_class(name)?;
    env.call_method(
        context,
        "getSystemService",
        "(Ljava/lang/Class;)Ljava/lang/Object;",
        &[JValue::Object(&class)],
    )?
    .l()
}

pub fn strings<'a>(env: &mut JNIEnv<'a>, texts: &[&str]) -> Result<JObject<'a>> {
    let array = env.new_object_array(texts.len() as i32, "java/lang/String", JObject::null())?;
    for (index, text) in texts.iter().enumerate() {
        let text = env.new_string(text)?;
        env.set_object_array_element(&array, index as i32, &text)?;
        env.delete_local_ref(text)?;
    }
    Ok(array.into())
}

/// A string of Java's; `None` for null.
pub fn text(env: &mut JNIEnv, text: JObject) -> Result<Option<String>> {
    if text.is_null() {
        return Ok(None);
    }
    let text = JString::from(text);
    let read = env.get_string(&text)?.into();
    env.delete_local_ref(text)?;
    Ok(Some(read))
}

/// What an object says of itself with `toString`.
pub fn said(env: &mut JNIEnv, object: &JObject) -> Result<Option<String>> {
    if object.is_null() {
        return Ok(None);
    }
    let said = env.call_method(object, "toString", "()Ljava/lang/String;", &[])?;
    let said = said.l()?;
    text(env, said)
}

pub fn uri<'a>(env: &mut JNIEnv<'a>, address: &str) -> Result<JObject<'a>> {
    let address = env.new_string(address)?;
    env.call_static_method(
        "android/net/Uri",
        "parse",
        "(Ljava/lang/String;)Landroid/net/Uri;",
        &[JValue::Object(&address)],
    )?
    .l()
}

pub fn sdk() -> i32 {
    AndroidApp::sdk_version()
}

/// The dots an inch winit began with.
pub(super) fn density() -> Option<i32> {
    APP.get()?.config().density().map(|density| density as i32)
}

/// An app's own preferences, which other apps cannot read.
pub(super) fn preferences<'a>(
    env: &mut JNIEnv<'a>,
    context: &JObject,
    name: &str,
) -> Result<JObject<'a>> {
    let name = env.new_string(name)?;
    env.call_method(
        context,
        "getSharedPreferences",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
        &[JValue::Object(&name), JValue::Int(0)],
    )?
    .l()
}
