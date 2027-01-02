//! The keyboard, the clipboard and Android's menu for text, after iced_android; see LICENSE-iced_android.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use iced::advanced::input_method::{Event as InputMethod, Purpose};
use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Event as Keyboard, Key, Location, Modifiers};
use iced::mouse::Interaction;
use iced::{Event, Point};
use iced_widget::ime_context;
use iced_winit::android::{self as runtime, AndroidApp, Platform};
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{GlobalRef, JObject, JValue};
use jni::sys::{jboolean, jint};

use super::{java, screen};
use crate::mobile::typing::{Press, Typed};
use crate::mobile::{Enter, Typing, lock};

const MANAGER: &str = "android/view/inputmethod/InputMethodManager";
const CLIPBOARD: &str = "android/content/ClipboardManager";
const PASSWORD: i32 = 0x80;
const CORRECTED: i32 = 0x8000;
const NO_SUGGESTIONS: i32 = 0x80000;
const VISIBLE_PASSWORD: i32 = 0x90;
const TEXT: i32 = 1;
const USUAL: i32 = TEXT | CORRECTED;
const LINES: i32 = 0x20000;
const DONE: i32 = 6;
/// No action, and an Enter key that says so.
const LINE: i32 = 1 | 0x4000_0000;
const NO_FULLSCREEN: i32 = 0x0200_0000 | 0x1000_0000;
const FLOATING: i32 = 1;
/// iced has mostly taken a press by then, so its text can be read again.
const SOON: Duration = Duration::from_millis(150);
/// How often to look after that for the new text, which a slow phone draws late.
const LOOKS: u8 = 12;

static VIEW: Mutex<Option<GlobalRef>> = Mutex::new(None);
static MENU: Mutex<Option<GlobalRef>> = Mutex::new(None);
static WANTED: AtomicBool = AtomicBool::new(false);
static TO_SHOW: AtomicBool = AtomicBool::new(false);
static RESTART: Mutex<Option<(Instant, u8)>> = Mutex::new(None);
static KIND: AtomicI32 = AtomicI32::new(USUAL);
/// The text of each open connection, by its number. Android asks for one more as a keyboard app starts, and goes on with the one before.
static TYPED: Mutex<Vec<(i32, Typed)>> = Mutex::new(Vec::new());
static NEWEST: AtomicI32 = AtomicI32::new(0);
/// The text the keyboard was given last.
static GIVEN: Mutex<Option<ime_context::Context>> = Mutex::new(None);

pub fn start(app: AndroidApp) {
    runtime::init(app, Android);
    ime_context::set_menu_handler(show_menu);
}

pub fn set_field(typing: Typing, enter: Option<Enter>) {
    let typing = match typing {
        Typing::Text => 0,
        Typing::Email => TEXT | 0x20,
        Typing::WebAddress => TEXT | 0x10,
        Typing::Number => 2,
        Typing::Decimal => 2 | 0x1000 | 0x2000,
        Typing::Phone => 3,
    };
    let action = match enter {
        None => 0,
        Some(Enter::Go) => 2,
        Some(Enter::Search) => 3,
        Some(Enter::Send) => 4,
        Some(Enter::Next) => 5,
        Some(Enter::Done) => DONE,
        Some(Enter::Line) => LINE,
    };
    ime_context::set_keys(typing, action);
}

struct Android;

impl Platform for Android {
    fn show_keyboard(&self, purpose: Purpose) {
        let kind = match purpose {
            Purpose::Normal => USUAL,
            Purpose::Secure => TEXT | PASSWORD,
            Purpose::Terminal => TEXT | NO_SUGGESTIONS | VISIBLE_PASSWORD,
        };
        KIND.store(kind, Ordering::Relaxed);
        with_view(|env, activity, view| {
            WANTED.store(true, Ordering::Relaxed);
            let yes = [JValue::Bool(1)];
            env.call_method(view, "setFocusable", "(Z)V", &yes)?;
            env.call_method(view, "setFocusableInTouchMode", "(Z)V", &yes)?;
            env.call_method(view, "requestFocus", "()Z", &[])?;
            restart(env, activity, view)?;
            // Android shows it only once the view has the focus.
            TO_SHOW.store(true, Ordering::Relaxed);
            let run = [JValue::Object(view)];
            env.call_method(view, "post", "(Ljava/lang/Runnable;)Z", &run)?;
            Ok(())
        });
    }

    fn hide_keyboard(&self) {
        with_view(|env, activity, view| {
            WANTED.store(false, Ordering::Relaxed);
            let manager = java::service(env, activity, MANAGER)?;
            let token = "()Landroid/os/IBinder;";
            let token = env.call_method(view, "getWindowToken", token, &[])?.l()?;
            env.call_method(
                &manager,
                "hideSoftInputFromWindow",
                "(Landroid/os/IBinder;I)Z",
                &[JValue::Object(&token), JValue::Int(0)],
            )?;
            env.call_method(view, "clearFocus", "()V", &[])?;
            env.call_method(view, "setFocusable", "(Z)V", &[JValue::Bool(0)])?;
            Ok(())
        });
    }

    fn read_clipboard(&self) -> Option<String> {
        java::with_activity(|env, activity| {
            let clipboard = java::service(env, activity, CLIPBOARD)?;
            let to_clip = "()Landroid/content/ClipData;";
            let clip = env.call_method(&clipboard, "getPrimaryClip", to_clip, &[])?;
            let clip = clip.l()?;
            if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? == 0 {
                return Ok(None);
            }
            let to_item = "(I)Landroid/content/ClipData$Item;";
            let first = [JValue::Int(0)];
            let item = env.call_method(&clip, "getItemAt", to_item, &first)?.l()?;
            let to_text = "(Landroid/content/Context;)Ljava/lang/CharSequence;";
            let context = [JValue::Object(activity)];
            let text = env.call_method(&item, "coerceToText", to_text, &context)?;
            let text = text.l()?;
            java::said(env, &text)
        })
        .flatten()
    }

    fn write_clipboard(&self, contents: String) {
        java::with_activity(|env, activity| {
            let clipboard = java::service(env, activity, CLIPBOARD)?;
            let label = env.new_string("text")?;
            let contents = env.new_string(contents)?;
            let clip = env
                .call_static_method(
                    "android/content/ClipData",
                    "newPlainText",
                    "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                    &[JValue::Object(&label), JValue::Object(&contents)],
                )?
                .l()?;
            let set = "(Landroid/content/ClipData;)V";
            env.call_method(&clipboard, "setPrimaryClip", set, &[JValue::Object(&clip)])?;
            Ok(())
        });
    }

    fn touch_started(&self) {
        if lock(&MENU).is_some() {
            java::on_main(|env, _| close_menu(env));
        }
    }

    fn show_pointer(&self, interaction: Interaction) {
        java::on_main(move |env, activity| screen::show_pointer(env, activity, interaction));
    }

    /// Android 16 gives each press to the window too, before it tells the activity.
    fn takes_back(&self) -> bool {
        java::sdk() >= 36
    }
}

fn with_view(f: impl FnOnce(&mut JNIEnv, &JObject, &JObject) -> Result<()> + Send + 'static) {
    java::on_main(move |env, activity| {
        let view = lock(&VIEW).clone();
        view.map_or(Ok(()), |view| f(env, activity, view.as_obj()))
    });
}

pub fn attach(env: &mut JNIEnv, activity: &JObject, view: &JObject) -> Result<()> {
    // Android may open the keyboard for a view it can give the focus by itself.
    env.call_method(view, "setFocusable", "(Z)V", &[JValue::Bool(0)])?;
    let size = [JValue::Int(1), JValue::Int(1)];
    let size = env.new_object("android/view/ViewGroup$LayoutParams", "(II)V", &size)?;
    env.call_method(
        activity,
        "addContentView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(view), JValue::Object(&size)],
    )?;
    *lock(&VIEW) = Some(env.new_global_ref(view)?);
    Ok(())
}

fn restart(env: &mut JNIEnv, activity: &JObject, view: &JObject) -> Result<()> {
    let manager = java::service(env, activity, MANAGER)?;
    let view = [JValue::Object(view)];
    env.call_method(&manager, "restartInput", "(Landroid/view/View;)V", &view)?;
    Ok(())
}

/// The field's text changes without the keyboard, which gets it anew once iced has it.
fn restart_soon(env: &mut JNIEnv, view: &JObject) -> Result<()> {
    look_soon(env, view, LOOKS)
}

fn look_soon(env: &mut JNIEnv, view: &JObject, looks: u8) -> Result<()> {
    *lock(&RESTART) = Some((Instant::now() + SOON, looks));
    let wait = JValue::Long(SOON.as_millis() as i64 + 1);
    let run = [JValue::Object(view), wait];
    env.call_method(view, "postDelayed", "(Ljava/lang/Runnable;J)Z", &run)?;
    Ok(())
}

/// A field sets its keys a moment after its text.
fn text_of(context: ime_context::Context) -> ime_context::Context {
    ime_context::Context {
        keys: (0, 0),
        ..context
    }
}

fn later(env: &mut JNIEnv, view: &JObject) -> Result<()> {
    let context = "()Landroid/content/Context;";
    let context = env.call_method(view, "getContext", context, &[])?.l()?;
    if TO_SHOW.swap(false, Ordering::Relaxed) && WANTED.load(Ordering::Relaxed) {
        let manager = java::service(env, &context, MANAGER)?;
        let how = [JValue::Object(view), JValue::Int(0)];
        env.call_method(&manager, "showSoftInput", "(Landroid/view/View;I)Z", &how)?;
    }
    let due = lock(&RESTART).take_if(|(at, _)| *at <= Instant::now());
    if let Some((_, looks)) = due
        && env.call_method(view, "hasFocus", "()Z", &[])?.z()?
    {
        let drawn = text_of(ime_context::get().unwrap_or_default());
        let changed = lock(&GIVEN).as_ref() != Some(&drawn);
        if changed || looks == LOOKS {
            restart(env, &context, view)?;
        }
        if !changed && looks > 0 {
            look_soon(env, view, looks - 1)?;
        }
    }
    Ok(())
}

fn show_menu(place: Point, selected: bool) {
    with_view(move |env, activity, view| {
        close_menu(env)?;
        restart_soon(env, view)?;
        let scale = screen::scale(env, activity)?;
        let class = java::class(env, activity, "tools.scramble.ui.Keyboard$TextMenu")?;
        let menu = env.new_object(
            class,
            "(Ltools/scramble/ui/Keyboard;ZII)V",
            &[
                JValue::Object(view),
                JValue::Bool(selected.into()),
                JValue::Int((place.x * scale).round() as i32),
                JValue::Int((place.y * scale).round() as i32),
            ],
        )?;
        // Android hides the menu where it lies outside the view that opened it, and this one is the whole window.
        let root = env.call_method(view, "getRootView", "()Landroid/view/View;", &[])?;
        let shown = env
            .call_method(
                root.l()?,
                "startActionMode",
                "(Landroid/view/ActionMode$Callback;I)Landroid/view/ActionMode;",
                &[JValue::Object(&menu), JValue::Int(FLOATING)],
            )?
            .l()?;
        if !shown.is_null() {
            *lock(&MENU) = Some(env.new_global_ref(shown)?);
        }
        Ok(())
    });
}

fn close_menu(env: &mut JNIEnv) -> Result<()> {
    // Android says at once that the menu closed, which also takes the lock.
    let menu = lock(&MENU).take();
    if let Some(menu) = menu {
        env.call_method(menu, "finish", "()V", &[])?;
    }
    Ok(())
}

fn id(env: &mut JNIEnv, kind: &str, name: &str) -> Result<i32> {
    env.get_static_field(format!("android/R${kind}"), name, "I")?
        .i()
}

fn fill(env: &mut JNIEnv, view: &JObject, menu: &JObject, selected: bool) -> Result<()> {
    let context = "()Landroid/content/Context;";
    let context = env.call_method(view, "getContext", context, &[])?.l()?;
    let clipboard = java::service(env, &context, CLIPBOARD)?;
    let filled = env.call_method(&clipboard, "hasPrimaryClip", "()Z", &[])?;
    let filled = filled.z()?;
    let items = [
        ("cut", selected),
        ("copy", selected),
        ("paste", filled),
        ("selectAll", true),
    ];
    for (order, (name, _)) in items.iter().enumerate().filter(|(_, (_, shown))| *shown) {
        let (item, word) = (id(env, "id", name)?, id(env, "string", name)?);
        env.call_method(
            menu,
            "add",
            "(IIII)Landroid/view/MenuItem;",
            &[
                JValue::Int(0),
                JValue::Int(item),
                JValue::Int(order as i32),
                JValue::Int(word),
            ],
        )?;
    }
    Ok(())
}

/// Does what an item of the menu says, by the shortcut iced's fields know.
fn edit(env: &mut JNIEnv, view: &JObject, item: i32) -> Result<bool> {
    let shortcuts = [
        ("cut", "x", Code::KeyX),
        ("copy", "c", Code::KeyC),
        ("paste", "v", Code::KeyV),
        ("selectAll", "a", Code::KeyA),
    ];
    for (name, letter, code) in shortcuts {
        if id(env, "id", name)? == item {
            press(Key::Character(letter.into()), code, Modifiers::CTRL);
            if name != "copy" {
                restart_soon(env, view)?;
            }
            return Ok(true);
        }
    }
    Ok(false)
}

fn started(env: &mut JNIEnv, info: &JObject, text: &JObject) -> Result<i32> {
    let context = ime_context::get().unwrap_or_default();
    *lock(&GIVEN) = Some(text_of(context.clone()));
    let typed = Typed::new(
        &context.before,
        &context.selected,
        &context.after,
        context.deletes_graphemes,
    );
    let (start, end) = typed.selection();
    let words = env.new_string(typed.text())?;
    let sequence = "(Ljava/lang/CharSequence;)Landroid/text/Editable;";
    env.call_method(text, "append", sequence, &[JValue::Object(&words)])?;
    env.call_static_method(
        "android/text/Selection",
        "setSelection",
        "(Landroid/text/Spannable;II)V",
        &[JValue::Object(text), JValue::Int(start), JValue::Int(end)],
    )?;
    let (typing, action) = context.keys;
    let kind = match KIND.load(Ordering::Relaxed) {
        USUAL if typing != 0 => typing,
        kind => kind,
    };
    let action = match action {
        0 if context.breaks_lines => LINE,
        0 => DONE,
        action => action,
    };
    let lines = action == LINE && kind & 0xf == TEXT;
    let kind = if lines { kind | LINES } else { kind };
    for (name, value) in [
        ("inputType", kind),
        ("imeOptions", action | NO_FULLSCREEN),
        ("initialSelStart", start),
        ("initialSelEnd", end),
    ] {
        env.set_field(info, name, "I", JValue::Int(value))?;
    }
    if java::sdk() >= 30 {
        let words = [JValue::Object(&words)];
        let sequence = "(Ljava/lang/CharSequence;)V";
        env.call_method(info, "setInitialSurroundingText", sequence, &words)?;
    }
    let number = NEWEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    lock(&TYPED).push((number, typed));
    Ok(number)
}

/// Android ends the connection in use once the newest takes its place.
fn ended(number: i32) {
    let newest = NEWEST.load(Ordering::Relaxed);
    lock(&TYPED).retain(|(one, _)| *one != number && *one == newest);
}

fn selection(env: &mut JNIEnv, text: &JObject) -> Result<(i32, i32)> {
    let mut of = |name| {
        let text = [JValue::Object(text)];
        let sequence = "(Ljava/lang/CharSequence;)I";
        env.call_static_method("android/text/Selection", name, sequence, &text)?
            .i()
    };
    let (start, end) = (of("getSelectionStart")?, of("getSelectionEnd")?);
    Ok((start.min(end).max(0), start.max(end).max(0)))
}

fn typed(env: &mut JNIEnv, view: &JObject, number: i32, text: &JObject) -> Result<()> {
    let words = java::said(env, text)?.unwrap_or_default();
    let (start, end) = selection(env, text)?;
    let (changed, presses) = {
        let mut open = lock(&TYPED);
        let Some((_, typed)) = open.iter_mut().find(|(one, _)| *one == number) else {
            return Ok(());
        };
        (typed.text() != words, typed.follow(&words, start, end))
    };
    if !presses.is_empty() {
        // From here on the keyboard is ahead of what iced has drawn.
        lock(&RESTART).take_if(|(_, looks)| *looks < LOOKS);
    }
    if changed {
        close_menu(env)?;
    }
    for next in presses {
        match next {
            Press::Backspace => press_named(Named::Backspace, Code::Backspace, Modifiers::empty()),
            Press::Delete => press_named(Named::Delete, Code::Delete, Modifiers::empty()),
            Press::Left => press_named(Named::ArrowLeft, Code::ArrowLeft, Modifiers::empty()),
            Press::Right => press_named(Named::ArrowRight, Code::ArrowRight, Modifiers::empty()),
            Press::Select => press_named(Named::ArrowRight, Code::ArrowRight, Modifiers::SHIFT),
            Press::Commit(text) => {
                runtime::send_event(Event::InputMethod(InputMethod::Commit(text)));
            }
        }
    }
    tell_selection(env, view, text, start, end)
}

/// Keyboards wait to be told where the cursor went.
fn tell_selection(
    env: &mut JNIEnv,
    view: &JObject,
    text: &JObject,
    start: i32,
    end: i32,
) -> Result<()> {
    let mut composing = |name| {
        let text = [JValue::Object(text)];
        let connection = "android/view/inputmethod/BaseInputConnection";
        env.call_static_method(connection, name, "(Landroid/text/Spannable;)I", &text)?
            .i()
    };
    let (from, to) = (
        composing("getComposingSpanStart")?,
        composing("getComposingSpanEnd")?,
    );
    let context = "()Landroid/content/Context;";
    let context = env.call_method(view, "getContext", context, &[])?.l()?;
    let manager = java::service(env, &context, MANAGER)?;
    env.call_method(
        &manager,
        "updateSelection",
        "(Landroid/view/View;IIII)V",
        &[
            JValue::Object(view),
            JValue::Int(start),
            JValue::Int(end),
            JValue::Int(from),
            JValue::Int(to),
        ],
    )?;
    Ok(())
}

/// A keyboard's Backspace pressed as a key.
fn erased(env: &mut JNIEnv, text: &JObject) -> Result<bool> {
    let (mut start, end) = selection(env, text)?;
    if end == 0 {
        return Ok(false);
    }
    if start == end {
        let back = [JValue::Object(text), JValue::Int(end), JValue::Int(-1)];
        let sequence = "(Ljava/lang/CharSequence;II)I";
        let place =
            env.call_static_method("java/lang/Character", "offsetByCodePoints", sequence, &back)?;
        start = place.i()?;
    }
    let range = [JValue::Int(start), JValue::Int(end)];
    env.call_method(text, "delete", "(II)Landroid/text/Editable;", &range)?;
    Ok(true)
}

/// After Enter the field may hold anything, so the keyboard begins with nothing until it is asked again.
fn entered(env: &mut JNIEnv, view: &JObject, number: i32, text: &JObject) -> Result<()> {
    typed(env, view, number, text)?;
    press_named(Named::Enter, Code::Enter, Modifiers::empty());
    for (_, typed) in lock(&TYPED).iter_mut().filter(|(one, _)| *one == number) {
        *typed = Typed::default();
    }
    env.call_method(text, "clear", "()V", &[])?;
    tell_selection(env, view, text, 0, 0)?;
    restart_soon(env, view)
}

pub fn back() {
    // The same key as winit has for the button.
    press_named(Named::BrowserBack, Code::BrowserBack, Modifiers::empty());
}

fn press_named(named: Named, code: Code, modifiers: Modifiers) {
    press(Key::Named(named), code, modifiers);
}

/// iced's fields learn of Ctrl and Shift from different events, so there are both.
fn press(key: Key, code: Code, modifiers: Modifiers) {
    let send = |event| runtime::send_event(Event::Keyboard(event));
    let physical_key = Physical::Code(code);
    let text = matches!(key, Key::Named(Named::Enter)).then(|| "\r".into());
    if !modifiers.is_empty() {
        send(Keyboard::ModifiersChanged(modifiers));
    }
    send(Keyboard::KeyPressed {
        key: key.clone(),
        modified_key: key.clone(),
        physical_key,
        location: Location::Standard,
        modifiers,
        text,
        repeat: false,
    });
    send(Keyboard::KeyReleased {
        key: key.clone(),
        modified_key: key,
        physical_key,
        location: Location::Standard,
        modifiers,
    });
    if !modifiers.is_empty() {
        send(Keyboard::ModifiersChanged(Modifiers::empty()));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_started(
    mut env: JNIEnv,
    _: JObject,
    info: JObject,
    text: JObject,
) -> jint {
    let result = started(&mut env, &info, &text);
    java::told(&mut env, result).unwrap_or_default()
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_ended(_: JNIEnv, _: JObject, number: jint) {
    ended(number);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_typed(
    mut env: JNIEnv,
    view: JObject,
    number: jint,
    text: JObject,
) {
    let result = typed(&mut env, &view, number, &text);
    java::told(&mut env, result);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_erased(
    mut env: JNIEnv,
    _: JObject,
    text: JObject,
) -> jboolean {
    let result = erased(&mut env, &text);
    java::told(&mut env, result).unwrap_or(false).into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_entered(
    mut env: JNIEnv,
    view: JObject,
    number: jint,
    text: JObject,
) {
    let result = entered(&mut env, &view, number, &text);
    java::told(&mut env, result);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_edit(
    mut env: JNIEnv,
    view: JObject,
    item: jint,
) -> jboolean {
    let result = edit(&mut env, &view, item);
    java::told(&mut env, result).unwrap_or(false).into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_later(mut env: JNIEnv, view: JObject) {
    let result = later(&mut env, &view);
    java::told(&mut env, result);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_fill(
    mut env: JNIEnv,
    view: JObject,
    menu: JObject,
    selected: jboolean,
) {
    let result = fill(&mut env, &view, &menu, selected != 0);
    java::told(&mut env, result);
}

#[unsafe(no_mangle)]
extern "system" fn Java_tools_scramble_ui_Keyboard_closed(env: JNIEnv, _: JObject, menu: JObject) {
    lock(&MENU).take_if(|now| env.is_same_object(now, &menu).unwrap_or(false));
}
