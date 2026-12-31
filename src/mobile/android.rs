#![allow(unsafe_code)]

use std::borrow::Cow;
use std::future::Future;
use std::os::fd::FromRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

use iced::futures::channel::{mpsc, oneshot};
use iced::futures::{FutureExt, Stream};
use iced::{Padding, Subscription};
use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use jni::{JNIEnv, JavaVM};

use super::{Choice, Event, File, Permission, Photos, Screen, lock, send};

pub use iced_android::{AndroidApp, move_to_background, scroll_to_focused};

static APP: OnceLock<AndroidApp> = OnceLock::new();
static CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
static CHOOSING: Mutex<Option<oneshot::Sender<Vec<File>>>> = Mutex::new(None);
static CREATING: Mutex<Option<oneshot::Sender<Vec<File>>>> = Mutex::new(None);
static ASKING: Mutex<Option<oneshot::Sender<bool>>> = Mutex::new(None);
static ACCENT: AtomicI32 = AtomicI32::new(0);
static ACCENT_CHANGES: Mutex<Vec<mpsc::UnboundedSender<Accent>>> = Mutex::new(Vec::new());

type Accent = Option<(u8, u8, u8)>;

/// Call it first in `android_main`, before anything reads the environment or starts a thread.
pub fn start(app: AndroidApp) {
    let _ = APP.set(app.clone());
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
    java::with_activity(|env, activity| {
        let context = env
            .call_method(
                activity,
                "getApplicationContext",
                "()Landroid/content/Context;",
                &[],
            )?
            .l()?;
        let _ = CONTEXT.set(env.new_global_ref(context)?);
        Ok(())
    });
    iced_android::init(app);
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

/// For an app's own calls to Java.
pub mod java {
    use std::ffi::c_void;

    pub use jni;

    use super::*;

    /// The process's `JavaVM` and a `Context` that is never freed, as `scramble_media::android::set_java` takes them.
    pub fn pointers() -> Option<(*mut c_void, *mut c_void)> {
        let context = CONTEXT.get()?.as_obj().as_raw();
        Some((APP.get()?.vm_as_ptr(), context.cast()))
    }

    pub fn with_activity<T>(
        f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let activity = APP.get()?.activity_as_ptr();
        if activity.is_null() {
            return None;
        }
        // SAFETY: android-activity keeps the activity's reference, which this does not let go of.
        let activity = unsafe { JObject::from_raw(activity.cast()) };
        with_java(|env| f(env, &activity))
    }

    pub fn with_context<T>(
        f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
    ) -> Option<T> {
        let context = CONTEXT.get()?;
        with_java(|env| f(env, context.as_obj()))
    }

    fn with_java<T>(f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Option<T> {
        // SAFETY: the machine is there as long as the process.
        let vm = unsafe { JavaVM::from_raw(APP.get()?.vm_as_ptr().cast()) }.ok()?;
        let mut env = vm.attach_current_thread_permanently().ok()?;
        match env.with_local_frame(16, f) {
            Ok(value) => Some(value),
            Err(error) => {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_describe();
                    let _ = env.exception_clear();
                }
                eprintln!("scramble-ui: a call to Java: {error}");
                None
            }
        }
    }

    /// Only the app's own loader finds the app's classes from a thread that Java did not start.
    pub fn class<'a>(
        env: &mut JNIEnv<'a>,
        context: &JObject,
        name: &str,
    ) -> jni::errors::Result<JClass<'a>> {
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

    pub fn strings<'a>(env: &mut JNIEnv<'a>, texts: &[&str]) -> jni::errors::Result<JObject<'a>> {
        let array =
            env.new_object_array(texts.len() as i32, "java/lang/String", JObject::null())?;
        for (index, text) in texts.iter().enumerate() {
            let text = env.new_string(text)?;
            env.set_object_array_element(&array, index as i32, &text)?;
            env.delete_local_ref(text)?;
        }
        Ok(array.into())
    }
}

pub fn insets() -> Subscription<Padding> {
    iced_android::insets().map(Padding::from)
}

pub fn dress(screen: Screen) -> bool {
    java::with_activity(|env, activity| {
        env.call_method(
            activity,
            "dress",
            "(ZZZ)V",
            &[
                JValue::Bool(screen.full.into()),
                JValue::Bool(screen.sideways.into()),
                JValue::Bool(screen.dark.into()),
            ],
        )?;
        Ok(())
    })
    .is_some()
}

/// Has Java ask `nativeAwake`, which an activity made later does by itself.
pub fn keep_screen_on() {
    java::with_activity(|env, activity| {
        env.call_method(activity, "keepScreenOn", "()V", &[])?;
        Ok(())
    });
}

pub fn open(address: &str, write: bool) -> std::io::Result<std::fs::File> {
    if !address.starts_with("content://") {
        return if write {
            std::fs::File::create(address)
        } else {
            std::fs::File::open(address)
        };
    }
    let descriptor = java::with_context(|env, context| {
        let class = java::class(env, context, "tools.scramble.ui.Files")?;
        let address = env.new_string(address)?;
        env.call_static_method(
            class,
            "open",
            "(Landroid/content/Context;Ljava/lang/String;Z)I",
            &[
                JValue::Object(context),
                JValue::Object(&address),
                JValue::Bool(write.into()),
            ],
        )?
        .i()
    });
    match descriptor {
        // SAFETY: Java let go of the descriptor, which is this file's alone.
        Some(descriptor) if descriptor >= 0 => {
            Ok(unsafe { std::fs::File::from_raw_fd(descriptor) })
        }
        _ => Err(std::io::Error::other("Android did not open the file")),
    }
}

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    static SCRIPTS: OnceLock<Vec<memmap2::Mmap>> = OnceLock::new();
    let scripts = SCRIPTS.get_or_init(|| {
        let Ok(files) = std::fs::read_dir("/system/fonts") else {
            return Vec::new();
        };
        let mut maps = Vec::new();
        for file in files.flatten() {
            let name = file.file_name();
            let Some(name) = name.to_str().filter(|name| draws_a_script(name)) else {
                continue;
            };
            let Ok(file) = std::fs::File::open(Path::new("/system/fonts").join(name)) else {
                continue;
            };
            // SAFETY: Android's own files do not change while it runs.
            maps.extend(unsafe { memmap2::Mmap::map(&file) });
        }
        maps
    });
    let mut fonts = iced_android::fonts();
    fonts.extend(scripts.iter().map(|map| Cow::Borrowed(&map[..])));
    fonts
}

fn draws_a_script(name: &str) -> bool {
    ["NotoSans", "NotoNaskhArabic"]
        .iter()
        .any(|family| name.starts_with(family))
        && ["-Regular.", "-VF."].iter().any(|kind| name.contains(kind))
        && !name.contains("Symbols")
}

pub fn accent_color() -> Option<(u8, u8, u8)> {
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

pub fn open_link(address: &str) -> Result<(), String> {
    let opened = java::with_activity(|env, activity| {
        let address = env.new_string(address)?;
        env.call_method(
            activity,
            "openLink",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&address)],
        )?;
        Ok(())
    });
    opened.ok_or_else(|| "Android did not open the link".to_owned())
}

type Waiting = Mutex<Option<oneshot::Sender<Vec<File>>>>;

/// Shows a picker with `call`, and waits for its answer.
fn picked<F>(
    waiting: &'static Waiting,
    call: F,
) -> iced::futures::future::BoxFuture<'static, Result<Vec<File>, String>>
where
    F: FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<()>,
{
    let (sender, receiver) = oneshot::channel();
    *lock(waiting) = Some(sender);
    let shown = java::with_activity(call).is_some();
    if !shown {
        lock(waiting).take();
    }
    let answer = receiver.map(move |files| {
        if shown {
            Ok(files.unwrap_or_default())
        } else {
            Err("Android's picker did not open".to_owned())
        }
    });
    answer.boxed()
}

fn media_type(photos: Photos) -> &'static str {
    match photos {
        Photos::Pictures => "image/*",
        Photos::Videos => "video/*",
        Photos::Both => "*/*",
    }
}

pub fn pick_files(
    types: &[&str],
    several: bool,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    picked(&CHOOSING, |env, activity| {
        let types = java::strings(env, types)?;
        env.call_method(
            activity,
            "pickFiles",
            "([Ljava/lang/String;Z)V",
            &[JValue::Object(&types), JValue::Bool(several.into())],
        )?;
        Ok(())
    })
}

pub fn pick_photos(
    photos: Photos,
    several: bool,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    picked(&CHOOSING, |env, activity| {
        let photos = env.new_string(media_type(photos))?;
        env.call_method(
            activity,
            "pickPhotos",
            "(Ljava/lang/String;Z)V",
            &[JValue::Object(&photos), JValue::Bool(several.into())],
        )?;
        Ok(())
    })
}

pub fn pick_photos_or_files(
    photos: Photos,
    types: &[&str],
    several: bool,
    choice: Choice<'_>,
) -> impl Future<Output = Result<Vec<File>, String>> + Send + use<> {
    picked(&CHOOSING, |env, activity| {
        let photos = env.new_string(media_type(photos))?;
        let types = java::strings(env, types)?;
        let words = java::strings(env, &[choice.photos, choice.files, choice.cancel])?;
        env.call_method(
            activity,
            "pickPhotosOrFiles",
            "(Ljava/lang/String;[Ljava/lang/String;Z[Ljava/lang/String;)V",
            &[
                JValue::Object(&photos),
                JValue::Object(&types),
                JValue::Bool(several.into()),
                JValue::Object(&words),
            ],
        )?;
        Ok(())
    })
}

pub fn create_file(
    name: &str,
    media_type: &str,
) -> impl Future<Output = Result<Option<File>, String>> + Send + use<> {
    let created = picked(&CREATING, |env, activity| {
        let name = env.new_string(name)?;
        let media_type = env.new_string(media_type)?;
        env.call_method(
            activity,
            "createFile",
            "(Ljava/lang/String;Ljava/lang/String;)V",
            &[JValue::Object(&name), JValue::Object(&media_type)],
        )?;
        Ok(())
    });
    created.map(|files| files.map(|files| files.into_iter().next()))
}

pub fn allowed(permissions: &[&str]) -> bool {
    java::with_activity(|env, activity| {
        let permissions = java::strings(env, permissions)?;
        env.call_method(
            activity,
            "allowed",
            "([Ljava/lang/String;)Z",
            &[JValue::Object(&permissions)],
        )?
        .z()
    })
    .unwrap_or(false)
}

pub fn permission(permissions: &[&str]) -> Permission {
    let state = java::with_activity(|env, activity| {
        let permissions = java::strings(env, permissions)?;
        env.call_method(
            activity,
            "permission",
            "([Ljava/lang/String;)I",
            &[JValue::Object(&permissions)],
        )?
        .i()
    });
    match state {
        Some(0) => Permission::Allowed,
        Some(1) => Permission::Refused,
        _ => Permission::NotAsked,
    }
}

pub fn ask(permissions: &[&str]) -> impl Future<Output = bool> + Send + use<> {
    let (sender, receiver) = oneshot::channel();
    *lock(&ASKING) = Some(sender);
    let asked = java::with_activity(|env, activity| {
        let permissions = java::strings(env, permissions)?;
        env.call_method(
            activity,
            "ask",
            "([Ljava/lang/String;)V",
            &[JValue::Object(&permissions)],
        )?;
        Ok(())
    });
    if asked.is_none() {
        lock(&ASKING).take();
    }
    receiver.map(|allowed| allowed.unwrap_or(false))
}

pub mod secrets {
    use super::*;
    use crate::mobile::Secrets;

    const CLASS: &str = "tools.scramble.ui.Secrets";

    pub fn set(place: &Secrets, name: &str, secret: &str) -> Result<(), String> {
        java::with_context(|env, context| {
            let class = java::class(env, context, CLASS)?;
            let texts = java::strings(env, &[place.key, place.file, name, secret])?;
            env.call_static_method(
                class,
                "set",
                "(Landroid/content/Context;[Ljava/lang/String;)V",
                &[JValue::Object(context), JValue::Object(&texts)],
            )?;
            Ok(())
        })
        .ok_or_else(|| "Android did not keep the secret".to_owned())
    }

    pub fn get(place: &Secrets, name: &str) -> Result<Option<String>, String> {
        java::with_context(|env, context| {
            let class = java::class(env, context, CLASS)?;
            let texts = java::strings(env, &[place.key, place.file, name])?;
            let secret = env
                .call_static_method(
                    class,
                    "get",
                    "(Landroid/content/Context;[Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(context), JValue::Object(&texts)],
                )?
                .l()?;
            if secret.is_null() {
                return Ok(None);
            }
            Ok(Some(env.get_string(&secret.into())?.into()))
        })
        .ok_or_else(|| "Android did not give the secret back".to_owned())
    }

    pub fn delete(place: &Secrets, name: &str) -> Result<(), String> {
        java::with_context(|env, context| {
            let class = java::class(env, context, CLASS)?;
            let texts = java::strings(env, &[place.key, place.file, name])?;
            env.call_static_method(
                class,
                "delete",
                "(Landroid/content/Context;[Ljava/lang/String;)V",
                &[JValue::Object(context), JValue::Object(&texts)],
            )?;
            Ok(())
        })
        .ok_or_else(|| "Android did not remove the secret".to_owned())
    }
}

/// Java gives each file as its address and then its name.
fn files(env: &mut JNIEnv, pairs: &JObjectArray) -> Vec<File> {
    let count = env.get_array_length(pairs).unwrap_or(0);
    let mut text = |index| {
        let text = JString::from(env.get_object_array_element(pairs, index).ok()?);
        let read = (!text.is_null()).then(|| env.get_string(&text).ok().map(String::from));
        let _ = env.delete_local_ref(text);
        read.flatten()
    };
    (0..count / 2)
        .filter_map(|file| {
            let address = text(file * 2)?;
            let name = text(file * 2 + 1);
            Some(File { address, name })
        })
        .collect()
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativePicked(
    mut env: JNIEnv,
    _: JClass,
    pairs: JObjectArray,
) {
    let files = files(&mut env, &pairs);
    match lock(&CHOOSING).take() {
        Some(waiting) => {
            let _ = waiting.send(files);
        }
        // Android ended the app behind its picker, and started it again with the answer.
        None if !files.is_empty() => send(Event::Opened(files)),
        None => {}
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeCreated(
    mut env: JNIEnv,
    _: JClass,
    pairs: JObjectArray,
) {
    let files = files(&mut env, &pairs);
    if let Some(waiting) = lock(&CREATING).take() {
        let _ = waiting.send(files);
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeOpened(
    mut env: JNIEnv,
    _: JClass,
    pairs: JObjectArray,
) {
    let files = files(&mut env, &pairs);
    if !files.is_empty() {
        send(Event::Opened(files));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeAnswered(
    _: JNIEnv,
    _: JClass,
    allowed: jni::sys::jboolean,
) {
    if let Some(waiting) = lock(&ASKING).take() {
        let _ = waiting.send(allowed != 0);
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeTurned(
    _: JNIEnv,
    _: JClass,
    quarters: i32,
) {
    send(Event::Turned(quarters.rem_euclid(4) as u8));
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeLeaving(_: JNIEnv, _: JClass) {
    send(Event::Leaving);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeAccent(
    _: JNIEnv,
    _: JClass,
    color: i32,
) {
    if ACCENT.swap(color, Ordering::Relaxed) != color {
        let now = accent_color();
        lock(&ACCENT_CHANGES).retain(|changes| changes.unbounded_send(now).is_ok());
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_ScrambleActivity_nativeAwake(
    _: JNIEnv,
    _: JClass,
) -> jni::sys::jboolean {
    super::is_awake().into()
}
