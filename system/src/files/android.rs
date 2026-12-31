//! Pickers, and files and links from other apps.

use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use futures_channel::oneshot;
use jni::JNIEnv;
use jni::errors::Result as Java;
use jni::objects::{JObject, JValue};

use super::{ANY, Choice, Dialog, File, Kind, Library, Photos, Result, Saved, hand_over, lock};
use crate::android as java;

/// What an activity passes on, from Android's own thread. `ScrambleActivity` does it by itself.
pub mod activity {
    pub use super::{answered, chosen, opened};
}

const PICK: i32 = 0x5c01;
const CREATE: i32 = 0x5c02;
const OK: i32 = -1;
const OPENABLE: &str = "android.intent.category.OPENABLE";
const STREAM: &str = "android.intent.extra.STREAM";
const SEVERAL: &str = "android.intent.extra.ALLOW_MULTIPLE";
const TO_INTENT: &str = "(Ljava/lang/String;)Landroid/content/Intent;";

type Waiting = Mutex<Option<oneshot::Sender<Vec<File>>>>;

static PICKING: Waiting = Mutex::new(None);
static CREATING: Waiting = Mutex::new(None);
/// What was asked for while the person chooses between photos and files.
static CHOICE: Mutex<Option<Wanted>> = Mutex::new(None);

#[derive(Clone)]
struct Wanted {
    photos: Photos,
    types: Vec<String>,
    several: bool,
}

pub async fn files(dialog: Dialog, several: bool) -> Result<Vec<File>> {
    let wanted = |photos| Wanted {
        photos,
        types: types(&dialog.kinds),
        several,
    };
    match dialog.library {
        None => {
            let wanted = wanted(Photos::Both);
            picked(&PICKING, move |env, activity| {
                show_files(env, activity, &wanted)
            })
            .await
        }
        Some(Library::Only(photos)) => {
            let wanted = wanted(photos);
            picked(&PICKING, move |env, activity| {
                show_photos(env, activity, &wanted)
            })
            .await
        }
        Some(Library::Or(photos, ref choice)) => {
            let (wanted, words, dark) = (wanted(photos), choice.clone(), dialog.dark);
            picked(&PICKING, move |env, activity| {
                *lock(&CHOICE) = Some(wanted);
                ask_which(env, activity, &words, dark)
            })
            .await
        }
    }
}

pub async fn folder(_: Dialog) -> Result<Option<PathBuf>> {
    Err("Android gives an app no folder by its path".to_owned())
}

pub async fn save(dialog: Dialog, name: String) -> Result<Option<Saved>> {
    let kinds = dialog.kinds.get(..1).unwrap_or_default();
    let media_type = types(kinds).into_iter().find(|kind| !kind.contains('*'));
    let media_type = media_type.unwrap_or_else(|| "application/octet-stream".to_owned());
    let created = picked(&CREATING, move |env, activity| {
        show_saving(env, activity, &name, &media_type)
    });
    Ok(created.await?.into_iter().next().map(|file| Saved {
        file,
        menus: Dialog::unchanged(dialog.menus),
    }))
}

/// Android filters only by media type, so an extension it has no type for lets every file through.
fn types(kinds: &[Kind]) -> Vec<String> {
    let mut types = Vec::new();
    for kind in kinds {
        if !kind.media_types.is_empty() {
            types.extend(kind.media_types.iter().cloned());
            continue;
        }
        for extension in &kind.extensions {
            let known =
                (extension != ANY).then(|| translate("getMimeTypeFromExtension", extension));
            types.push(known.flatten().unwrap_or_else(|| "*/*".to_owned()));
        }
    }
    if types.is_empty() {
        types.push("*/*".to_owned());
    }
    types
}

/// Opens a `content://` address.
pub fn open(address: &str, write: bool) -> std::io::Result<std::fs::File> {
    let descriptor = java::with_context(|env, context| {
        let resolver = resolver(env, context)?;
        let address = java::uri(env, address)?;
        let mode = env.new_string(if write { "wt" } else { "r" })?;
        java::attempt(env, |env| {
            let file = env
                .call_method(
                    &resolver,
                    "openFileDescriptor",
                    "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;",
                    &[JValue::Object(&address), JValue::Object(&mode)],
                )?
                .l()?;
            env.call_method(&file, "detachFd", "()I", &[])?.i()
        })
        .ok_or(jni::errors::Error::NullPtr("the file"))
    });
    match descriptor {
        // SAFETY: Java let go of the descriptor, which is this file's alone.
        Some(descriptor) if descriptor >= 0 => {
            Ok(unsafe { std::fs::File::from_raw_fd(descriptor) })
        }
        _ => Err(std::io::Error::other("Android did not open the file")),
    }
}

fn resolver<'a>(env: &mut JNIEnv<'a>, context: &JObject) -> Java<JObject<'a>> {
    let resolver = "()Landroid/content/ContentResolver;";
    env.call_method(context, "getContentResolver", resolver, &[])?
        .l()
}

/// Android's own decoders know kinds of picture that few others do.
pub fn save_png(file: &File, to: &Path) -> std::io::Result<()> {
    let address = file.address();
    let to = to.to_str().ok_or(std::io::ErrorKind::InvalidFilename)?;
    let saved = java::with_context(|env, context| {
        let address = java::uri(env, &address)?;
        let resolver = resolver(env, context)?;
        Ok(java::attempt(env, |env| {
            let source = env
                .call_static_method(
                    "android/graphics/ImageDecoder",
                    "createSource",
                    "(Landroid/content/ContentResolver;Landroid/net/Uri;)Landroid/graphics/ImageDecoder$Source;",
                    &[JValue::Object(&resolver), JValue::Object(&address)],
                )?
                .l()?;
            let picture = env
                .call_static_method(
                    "android/graphics/ImageDecoder",
                    "decodeBitmap",
                    "(Landroid/graphics/ImageDecoder$Source;)Landroid/graphics/Bitmap;",
                    &[JValue::Object(&source)],
                )?
                .l()?;
            let kind = env
                .get_static_field(
                    "android/graphics/Bitmap$CompressFormat",
                    "PNG",
                    "Landroid/graphics/Bitmap$CompressFormat;",
                )?
                .l()?;
            let to = env.new_string(to)?;
            let to = env.new_object(
                "java/io/FileOutputStream",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&to)],
            )?;
            let saved = java::attempt(env, |env| {
                let to_compress =
                    "(Landroid/graphics/Bitmap$CompressFormat;ILjava/io/OutputStream;)Z";
                let how = [JValue::Object(&kind), JValue::Int(100), JValue::Object(&to)];
                env.call_method(&picture, "compress", to_compress, &how)?.z()
            });
            env.call_method(&to, "close", "()V", &[])?;
            Ok(saved == Some(true))
        })
        .unwrap_or(false))
    });
    if saved == Some(true) {
        Ok(())
    } else {
        Err(std::io::Error::other("Android did not read the picture"))
    }
}

/// Another app may take long to name its files, so call it on no thread that anything waits for.
fn named(address: String) -> File {
    let ask = |env: &mut JNIEnv, context: &JObject| {
        Ok((
            about(env, context, &address),
            media_type(env, context, &address),
        ))
    };
    let (about, media_type) = address
        .starts_with("content://")
        .then(|| java::with_context(ask))
        .flatten()
        .unwrap_or_default();
    let (name, size) = about.unwrap_or_default();
    File {
        path: address.into(),
        name,
        size,
        media_type,
    }
}

fn media_type(env: &mut JNIEnv, context: &JObject, address: &str) -> Option<String> {
    java::attempt(env, |env| {
        let resolver = resolver(env, context)?;
        let address = java::uri(env, address)?;
        let address = [JValue::Object(&address)];
        let to_type = "(Landroid/net/Uri;)Ljava/lang/String;";
        let said = env
            .call_method(&resolver, "getType", to_type, &address)?
            .l()?;
        java::text(env, said)
    })
    .flatten()
}

pub fn extension(media_type: &str) -> Option<String> {
    translate("getExtensionFromMimeType", media_type)
}

fn translate(method: &str, from: &str) -> Option<String> {
    const TYPES: &str = "android/webkit/MimeTypeMap";
    java::with_context(|env, _| {
        let from = env.new_string(from)?;
        let from = [JValue::Object(&from)];
        let types = env.call_static_method(TYPES, "getSingleton", format!("()L{TYPES};"), &[])?;
        let to_text = "(Ljava/lang/String;)Ljava/lang/String;";
        let said = env.call_method(types.l()?, method, to_text, &from)?;
        let said = said.l()?;
        java::text(env, said)
    })
    .flatten()
}

/// The file's name and its size.
fn about(
    env: &mut JNIEnv,
    context: &JObject,
    address: &str,
) -> Option<(Option<String>, Option<u64>)> {
    java::attempt(env, |env| {
        let resolver = resolver(env, context)?;
        let address = java::uri(env, address)?;
        let columns = java::strings(env, &["_display_name", "_size"])?;
        let nothing = JObject::null();
        let rows = env
            .call_method(
                &resolver,
                "query",
                "(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;",
                &[
                    JValue::Object(&address),
                    JValue::Object(&columns),
                    JValue::Object(&nothing),
                    JValue::Object(&nothing),
                    JValue::Object(&nothing),
                ],
            )?
            .l()?;
        if rows.is_null() {
            return Ok((None, None));
        }
        let mut found = [None, None];
        if env.call_method(&rows, "moveToFirst", "()Z", &[])?.z()? {
            for (column, found) in columns_of(env, &rows)?.into_iter().zip(&mut found) {
                if column >= 0 {
                    let column = [JValue::Int(column)];
                    let to_text = "(I)Ljava/lang/String;";
                    let said = env.call_method(&rows, "getString", to_text, &column)?.l()?;
                    *found = java::text(env, said)?;
                }
            }
        }
        env.call_method(&rows, "close", "()V", &[])?;
        let [name, size] = found;
        Ok((name, size.and_then(|size| size.parse().ok())))
    })
}

/// An app may leave a column out.
fn columns_of(env: &mut JNIEnv, rows: &JObject) -> Java<[i32; 2]> {
    let mut found = [-1; 2];
    for (name, found) in ["_display_name", "_size"].into_iter().zip(&mut found) {
        let name = env.new_string(name)?;
        let name = [JValue::Object(&name)];
        *found = env
            .call_method(rows, "getColumnIndex", "(Ljava/lang/String;)I", &name)?
            .i()?;
    }
    Ok(found)
}

fn tell(addresses: Vec<String>, to: impl FnOnce(Vec<File>) + Send + 'static) {
    if addresses.is_empty() {
        to(Vec::new());
        return;
    }
    std::thread::spawn(move || to(addresses.into_iter().map(named).collect()));
}

pub fn opened(env: &mut JNIEnv, intent: &JObject) -> Java<()> {
    let action = env.call_method(intent, "getAction", "()Ljava/lang/String;", &[])?;
    let action = action.l()?;
    let mut addresses = match java::text(env, action)?.as_deref() {
        Some("android.intent.action.VIEW") => {
            let data = env.call_method(intent, "getData", "()Landroid/net/Uri;", &[])?;
            let data = data.l()?;
            vec![java::said(env, &data)?]
        }
        Some("android.intent.action.SEND") => {
            let extra = env.new_string(STREAM)?;
            let to_extra = "(Ljava/lang/String;)Landroid/os/Parcelable;";
            let extra = [JValue::Object(&extra)];
            let file = env.call_method(intent, "getParcelableExtra", to_extra, &extra)?;
            let file = file.l()?;
            vec![java::said(env, &file)?]
        }
        Some("android.intent.action.SEND_MULTIPLE") => {
            let extra = env.new_string(STREAM)?;
            let to_list = "(Ljava/lang/String;)Ljava/util/ArrayList;";
            let extra = [JValue::Object(&extra)];
            let list = env.call_method(intent, "getParcelableArrayListExtra", to_list, &extra)?;
            let list = list.l()?;
            let mut addresses = Vec::new();
            if !list.is_null() {
                for index in 0..env.call_method(&list, "size", "()I", &[])?.i()? {
                    let index = [JValue::Int(index)];
                    let file = env.call_method(&list, "get", "(I)Ljava/lang/Object;", &index)?;
                    let file = file.l()?;
                    addresses.push(java::said(env, &file)?);
                    env.delete_local_ref(file)?;
                }
            }
            addresses
        }
        _ => Vec::new(),
    };
    // A file's own path could name one of this app's private files.
    let is_path = |address: &str| {
        address
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
    };
    addresses.retain(|address| address.as_deref().is_some_and(|address| !is_path(address)));
    let addresses: Vec<_> = addresses.into_iter().flatten().collect();
    if !addresses.is_empty() {
        tell(addresses, hand_over);
    }
    Ok(())
}

pub fn answered(env: &mut JNIEnv, request: i32, result: i32, data: &JObject) -> Java<()> {
    if request != PICK && request != CREATE {
        return Ok(());
    }
    let mut addresses = Vec::new();
    if result == OK && !data.is_null() {
        let clip = env.call_method(data, "getClipData", "()Landroid/content/ClipData;", &[])?;
        let clip = clip.l()?;
        if clip.is_null() {
            let file = env.call_method(data, "getData", "()Landroid/net/Uri;", &[])?;
            let file = file.l()?;
            addresses.extend(java::said(env, &file)?);
        } else {
            for index in 0..env.call_method(&clip, "getItemCount", "()I", &[])?.i()? {
                let to_item = "(I)Landroid/content/ClipData$Item;";
                let index = [JValue::Int(index)];
                let item = env.call_method(&clip, "getItemAt", to_item, &index)?.l()?;
                let file = env.call_method(&item, "getUri", "()Landroid/net/Uri;", &[])?;
                let file = file.l()?;
                addresses.extend(java::said(env, &file)?);
                env.delete_local_ref(file)?;
                env.delete_local_ref(item)?;
            }
        }
    }
    answer(request, addresses);
    Ok(())
}

fn answer(request: i32, addresses: Vec<String>) {
    tell(addresses, move |files| {
        let waiting = if request == PICK { &PICKING } else { &CREATING };
        match lock(waiting).take() {
            Some(waiting) => {
                let _ = waiting.send(files);
            }
            // Android ended the app behind its picker, and started it again with the answer.
            None if request == PICK && !files.is_empty() => hand_over(files),
            None => {}
        }
    });
}

/// Shows a picker with `show`, and waits for its answer.
async fn picked(
    waiting: &'static Waiting,
    show: impl FnOnce(&mut JNIEnv, &JObject) -> Java<()> + Send + 'static,
) -> Result<Vec<File>> {
    let (sender, receiver) = oneshot::channel();
    *lock(waiting) = Some(sender);
    if !java::on_main(show) {
        lock(waiting).take();
        return Err("Android's picker did not open".to_owned());
    }
    Ok(receiver.await.unwrap_or_default())
}

/// The activity hears what is pressed, and passes it to [`chosen`].
fn ask_which(env: &mut JNIEnv, activity: &JObject, words: &Choice, dark: Option<bool>) -> Java<()> {
    const BUILDER: &str = "Landroid/app/AlertDialog$Builder;";
    let dark = match dark {
        Some(dark) => dark,
        None => java::is_dark(env, activity)?,
    };
    let look = if dark {
        "Theme_DeviceDefault_Dialog_Alert"
    } else {
        "Theme_DeviceDefault_Light_Dialog_Alert"
    };
    let look = env.get_static_field("android/R$style", look, "I")?.i()?;
    let dialog = env.new_object(
        "android/app/AlertDialog$Builder",
        "(Landroid/content/Context;I)V",
        &[JValue::Object(activity), JValue::Int(look)],
    )?;
    let items = java::strings(env, &[&words.photos, &words.files])?;
    env.call_method(
        &dialog,
        "setItems",
        format!(
            "([Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;){BUILDER}"
        ),
        &[JValue::Object(&items), JValue::Object(activity)],
    )?;
    let cancel = env.new_string(&words.cancel)?;
    env.call_method(
        &dialog,
        "setNegativeButton",
        format!(
            "(Ljava/lang/CharSequence;Landroid/content/DialogInterface$OnClickListener;){BUILDER}"
        ),
        &[JValue::Object(&cancel), JValue::Object(activity)],
    )?;
    env.call_method(
        &dialog,
        "setOnCancelListener",
        format!("(Landroid/content/DialogInterface$OnCancelListener;){BUILDER}"),
        &[JValue::Object(activity)],
    )?;
    env.call_method(&dialog, "show", "()Landroid/app/AlertDialog;", &[])?;
    Ok(())
}

pub fn chosen(env: &mut JNIEnv, activity: &JObject, choice: i32) -> Java<()> {
    let wanted = lock(&CHOICE).take();
    match (choice, wanted) {
        (0, Some(wanted)) => show_photos(env, activity, &wanted),
        (1, Some(wanted)) => show_files(env, activity, &wanted),
        _ => {
            answer(PICK, Vec::new());
            Ok(())
        }
    }
}

fn show_saving(env: &mut JNIEnv, activity: &JObject, name: &str, media_type: &str) -> Java<()> {
    let picker = java::intent(env, "android.intent.action.CREATE_DOCUMENT")?;
    call(env, &picker, "addCategory", OPENABLE)?;
    call(env, &picker, "setType", media_type)?;
    let extra = env.new_string("android.intent.extra.TITLE")?;
    let name = env.new_string(name)?;
    env.call_method(
        &picker,
        "putExtra",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(&extra), JValue::Object(&name)],
    )?;
    if !shows(env, activity, CREATE, &picker) {
        answer(CREATE, Vec::new());
    }
    Ok(())
}

/// Calls a method of an intent that takes a text.
fn call(env: &mut JNIEnv, intent: &JObject, method: &str, text: &str) -> Java<()> {
    let text = env.new_string(text)?;
    env.call_method(intent, method, TO_INTENT, &[JValue::Object(&text)])?;
    Ok(())
}

fn put_several(env: &mut JNIEnv, intent: &JObject, several: bool) -> Java<()> {
    let name = env.new_string(SEVERAL)?;
    env.call_method(
        intent,
        "putExtra",
        "(Ljava/lang/String;Z)Landroid/content/Intent;",
        &[JValue::Object(&name), JValue::Bool(several.into())],
    )?;
    Ok(())
}

/// Not every device has every picker.
fn shows(env: &mut JNIEnv, activity: &JObject, request: i32, picker: &JObject) -> bool {
    java::attempt(env, |env| {
        env.call_method(
            activity,
            "startActivityForResult",
            "(Landroid/content/Intent;I)V",
            &[JValue::Object(picker), JValue::Int(request)],
        )
    })
    .is_some()
}

fn show_files(env: &mut JNIEnv, activity: &JObject, wanted: &Wanted) -> Java<()> {
    let picker = java::intent(env, "android.intent.action.OPEN_DOCUMENT")?;
    call(env, &picker, "addCategory", OPENABLE)?;
    call(env, &picker, "setType", "*/*")?;
    let types: Vec<&str> = wanted.types.iter().map(String::as_str).collect();
    let types = java::strings(env, &types)?;
    let name = env.new_string("android.intent.extra.MIME_TYPES")?;
    env.call_method(
        &picker,
        "putExtra",
        "(Ljava/lang/String;[Ljava/lang/String;)Landroid/content/Intent;",
        &[JValue::Object(&name), JValue::Object(&types)],
    )?;
    put_several(env, &picker, wanted.several)?;
    if !shows(env, activity, PICK, &picker) {
        answer(PICK, Vec::new());
    }
    Ok(())
}

fn show_photos(env: &mut JNIEnv, activity: &JObject, wanted: &Wanted) -> Java<()> {
    let kind = match wanted.photos {
        Photos::Pictures => Some("image/*"),
        Photos::Videos => Some("video/*"),
        Photos::Both => None,
    };
    if has_photo_picker(env)? {
        let picker = java::intent(env, "android.provider.action.PICK_IMAGES")?;
        if let Some(kind) = kind {
            call(env, &picker, "setType", kind)?;
        }
        if wanted.several {
            let store = "android/provider/MediaStore";
            let most = env.call_static_method(store, "getPickImagesMaxLimit", "()I", &[])?;
            let name = env.new_string("android.provider.extra.PICK_IMAGES_MAX")?;
            env.call_method(
                &picker,
                "putExtra",
                "(Ljava/lang/String;I)Landroid/content/Intent;",
                &[JValue::Object(&name), JValue::Int(most.i()?)],
            )?;
        }
        if shows(env, activity, PICK, &picker) {
            return Ok(());
        }
    }
    if let Some(kind) = kind {
        let picker = java::intent(env, "android.intent.action.PICK")?;
        let library = if wanted.photos == Photos::Videos {
            "content://media/external/video/media"
        } else {
            "content://media/external/images/media"
        };
        let library = java::uri(env, library)?;
        let kind = env.new_string(kind)?;
        env.call_method(
            &picker,
            "setDataAndType",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(&library), JValue::Object(&kind)],
        )?;
        put_several(env, &picker, wanted.several)?;
        if shows(env, activity, PICK, &picker) {
            return Ok(());
        }
    }
    let types = kind.map_or(vec!["image/*", "video/*"], |kind| vec![kind]);
    let files = Wanted {
        types: types.into_iter().map(str::to_owned).collect(),
        ..wanted.clone()
    };
    show_files(env, activity, &files)
}

/// From Android 13, and on older ones that Google has updated.
fn has_photo_picker(env: &mut JNIEnv) -> Java<bool> {
    match java::sdk() {
        33.. => Ok(true),
        30..33 => {
            let extensions = "android/os/ext/SdkExtensions";
            let of = [JValue::Int(30)];
            let version = env.call_static_method(extensions, "getExtensionVersion", "(I)I", &of)?;
            Ok(version.i()? >= 2)
        }
        _ => Ok(false),
    }
}
