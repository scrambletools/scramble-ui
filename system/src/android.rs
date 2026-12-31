//! The way to Java, for this crate and for an app's own calls. An activity of any kind says that it is made and gone.

use std::ffi::{c_int, c_void};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

pub use jni;

use jni::errors::Result;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

type Job = Box<dyn FnOnce() + Send>;

static VM: OnceLock<JavaVM> = OnceLock::new();
static CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static ACTIVITY: Mutex<Option<GlobalRef>> = Mutex::new(None);
static TO_DO: Mutex<Vec<Job>> = Mutex::new(Vec::new());
/// What wakes Android's own thread.
static BELL: OnceLock<c_int> = OnceLock::new();

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For an app whose own code can begin before [`created`].
///
/// # Safety
/// `vm` must be the process's `JavaVM`, and `activity` a reference to its activity.
pub unsafe fn start(vm: *mut c_void, activity: *mut c_void) {
    // SAFETY: the machine is there as long as the process.
    if let Ok(vm) = unsafe { JavaVM::from_raw(vm.cast()) } {
        let _ = VM.set(vm);
    }
    with_java(|env| {
        // SAFETY: the reference is the caller's, which this does not let go of.
        let activity = unsafe { JObject::from_raw(activity.cast()) };
        hold(env, &activity)
    });
}

/// An activity's `onCreate` calls it, on Android's own thread. Android may make the activity anew while the app runs on.
pub fn created(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
    hold(env, activity)?;
    looper::listen();
    Ok(())
}

fn hold(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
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

/// An activity's `onDestroy` calls it.
pub fn gone(env: &mut JNIEnv, activity: &JObject) -> Result<()> {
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
    if lock(&ACTIVITY).is_none() {
        return false;
    }
    lock(&TO_DO).push(Box::new(move || {
        with_activity(f);
    }));
    looper::ring();
    true
}

mod looper {
    use super::*;

    const INPUT: c_int = 1;
    const TO_A_CALLBACK: c_int = -2;

    type Callback = unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int;

    #[link(name = "android")]
    unsafe extern "C" {
        fn ALooper_forThread() -> *mut c_void;
        fn ALooper_addFd(
            looper: *mut c_void,
            fd: c_int,
            ident: c_int,
            events: c_int,
            callback: Option<Callback>,
            data: *mut c_void,
        ) -> c_int;
    }

    /// The thread it is called on runs what [`on_main`] is given, from now on.
    pub fn listen() {
        if BELL.get().is_some() {
            return;
        }
        // SAFETY: Android's own thread has a looper as long as the process, and the bell stays open as long.
        let bell = unsafe {
            let bell = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
            let looper = ALooper_forThread();
            let nothing = std::ptr::null_mut();
            if bell < 0
                || looper.is_null()
                || ALooper_addFd(looper, bell, TO_A_CALLBACK, INPUT, Some(rung), nothing) != 1
            {
                eprintln!("scramble-system: this is not Android's own thread");
                return;
            }
            bell
        };
        let _ = BELL.set(bell);
        ring();
    }

    pub fn ring() {
        if let Some(bell) = BELL.get() {
            // SAFETY: a bell takes a count of eight bytes.
            unsafe { libc::write(*bell, (&raw const ONE).cast(), size_of::<u64>()) };
        }
    }

    static ONE: u64 = 1;

    unsafe extern "C" fn rung(bell: c_int, _: c_int, _: *mut c_void) -> c_int {
        let mut count = 0u64;
        // SAFETY: a bell gives a count of eight bytes.
        unsafe { libc::read(bell, (&raw mut count).cast(), size_of::<u64>()) };
        let jobs = std::mem::take(&mut *lock(&TO_DO));
        for job in jobs {
            // An unwinding panic may not pass into Android's code.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
        1
    }
}

fn with_java<T>(f: impl FnOnce(&mut JNIEnv) -> Result<T>) -> Option<T> {
    let mut env = VM.get()?.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(64, f);
    told(&mut env, result)
}

/// Says what went wrong in Android's log.
pub fn told<T>(env: &mut JNIEnv, result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error| {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
            eprintln!("scramble-system: a call to Java: {error}");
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

pub fn intent<'a>(env: &mut JNIEnv<'a>, action: &str) -> Result<JObject<'a>> {
    let action = env.new_string(action)?;
    env.new_object(
        "android/content/Intent",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&action)],
    )
}

/// The version of Android's interface, such as 35 for Android 15.
pub fn sdk() -> i32 {
    static SDK: OnceLock<i32> = OnceLock::new();
    *SDK.get_or_init(|| {
        let mut text = [0u8; libc::PROP_VALUE_MAX as usize];
        // SAFETY: Android writes no more than that, and ends it with a zero.
        let length = unsafe {
            libc::__system_property_get(c"ro.build.version.sdk".as_ptr(), text.as_mut_ptr().cast())
        };
        let text = text.get(..length.max(0) as usize).unwrap_or_default();
        std::str::from_utf8(text)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(0)
    })
}

/// How the device is set now: `android.content.res.Configuration`.
pub fn configuration<'a>(env: &mut JNIEnv<'a>, context: &JObject) -> Result<JObject<'a>> {
    let resources = "()Landroid/content/res/Resources;";
    let resources = env.call_method(context, "getResources", resources, &[])?;
    let config = "()Landroid/content/res/Configuration;";
    env.call_method(resources.l()?, "getConfiguration", config, &[])?
        .l()
}

pub(crate) fn is_dark(env: &mut JNIEnv, context: &JObject) -> Result<bool> {
    const NIGHT_MASK: i32 = 0x30;
    const NIGHT: i32 = 0x20;
    let config = configuration(env, context)?;
    Ok(env.get_field(&config, "uiMode", "I")?.i()? & NIGHT_MASK == NIGHT)
}

/// An app's own preferences, which other apps cannot read.
pub fn preferences<'a>(env: &mut JNIEnv<'a>, context: &JObject, name: &str) -> Result<JObject<'a>> {
    let name = env.new_string(name)?;
    env.call_method(
        context,
        "getSharedPreferences",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
        &[JValue::Object(&name), JValue::Int(0)],
    )?
    .l()
}
