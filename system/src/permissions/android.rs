use std::sync::{Mutex, MutexGuard, PoisonError};

use futures_channel::oneshot;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JIntArray, JObject, JObjectArray, JValue};

use super::{Permission, State};
use crate::android as java;

const ASK: i32 = 0x5c03;
const GRANTED: i32 = 0;
/// Android does not tell a refusal for good from a question not asked.
const REFUSED: &str = "refused-permissions";
const NOTIFICATIONS: &str = "android.permission.POST_NOTIFICATIONS";

static ASKING: Mutex<Option<oneshot::Sender<()>>> = Mutex::new(None);

fn asking() -> MutexGuard<'static, Option<oneshot::Sender<()>>> {
    ASKING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn name(wanted: Permission) -> &'static str {
    match wanted {
        Permission::Camera => "android.permission.CAMERA",
        Permission::Microphone => "android.permission.RECORD_AUDIO",
        Permission::Notifications => NOTIFICATIONS,
        Permission::Android(name) => name,
    }
}

fn names(wanted: &[Permission]) -> Vec<&'static str> {
    wanted.iter().map(|one| name(*one)).collect()
}

/// Before Android 13 only a switch in the system's settings changes notifications.
fn can_ask(permission: &str) -> bool {
    permission != NOTIFICATIONS || java::sdk() >= 33
}

fn has_notifications(env: &mut JNIEnv, context: &JObject) -> Result<bool> {
    let manager = java::service(env, context, "android/app/NotificationManager")?;
    env.call_method(&manager, "areNotificationsEnabled", "()Z", &[])?
        .z()
}

fn has(env: &mut JNIEnv, context: &JObject, permission: &str) -> Result<bool> {
    if !can_ask(permission) {
        return has_notifications(env, context);
    }
    let permission = env.new_string(permission)?;
    let check = "(Ljava/lang/String;)I";
    let permission = [JValue::Object(&permission)];
    let state = env.call_method(context, "checkSelfPermission", check, &permission)?;
    Ok(state.i()? == GRANTED)
}

fn has_all(env: &mut JNIEnv, context: &JObject, permissions: &[&str]) -> Result<bool> {
    for permission in permissions {
        if !has(env, context, permission)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn refusals<'a>(env: &mut JNIEnv<'a>, context: &JObject) -> Result<JObject<'a>> {
    java::preferences(env, context, REFUSED)
}

pub fn state(wanted: &[Permission]) -> State {
    let permissions = names(wanted);
    java::with_context(|env, context| has_all(env, context, &permissions))
        .filter(|allowed| *allowed)
        .map(|_| State::Allowed)
        .unwrap_or_else(|| missing(&permissions))
}

fn missing(permissions: &[&str]) -> State {
    java::with_activity(|env, activity| {
        let refusals = refusals(env, activity)?;
        for permission in permissions {
            if has(env, activity, permission)? {
                continue;
            }
            if !can_ask(permission) {
                return Ok(State::Refused);
            }
            let name = env.new_string(permission)?;
            let no = JValue::Bool(0);
            let kept = "(Ljava/lang/String;Z)Z";
            let refused = [JValue::Object(&name), no];
            let refused = env.call_method(&refusals, "getBoolean", kept, &refused)?;
            let explain = "(Ljava/lang/String;)Z";
            let name = [JValue::Object(&name)];
            let rationale = "shouldShowRequestPermissionRationale";
            if refused.z()? || env.call_method(activity, rationale, explain, &name)?.z()? {
                return Ok(State::Refused);
            }
        }
        Ok(State::NotAsked)
    })
    .unwrap_or(State::NotAsked)
}

pub async fn ask(wanted: &[Permission]) -> bool {
    let (answer, answered) = oneshot::channel();
    *asking() = Some(answer);
    let permissions = names(wanted);
    let asked = java::on_main(move |env, activity| {
        let mut missing = Vec::new();
        for permission in permissions {
            if can_ask(permission) && !has(env, activity, permission)? {
                missing.push(permission);
            }
        }
        if missing.is_empty() {
            tell();
            return Ok(());
        }
        let permissions = java::strings(env, &missing)?;
        env.call_method(
            activity,
            "requestPermissions",
            "([Ljava/lang/String;I)V",
            &[JValue::Object(&permissions), JValue::Int(ASK)],
        )?;
        Ok(())
    });
    if !asked {
        asking().take();
    }
    let _ = answered.await;
    super::allowed(wanted)
}

fn tell() {
    if let Some(waiting) = asking().take() {
        let _ = waiting.send(());
    }
}

/// For the app's activity.
pub mod activity {
    use super::*;

    /// Its `onRequestPermissionsResult` calls it.
    pub fn answered(
        env: &mut JNIEnv,
        activity: &JObject,
        request: i32,
        permissions: &JObjectArray,
        results: &JIntArray,
    ) -> Result<()> {
        if request != ASK {
            return Ok(());
        }
        let count = env.get_array_length(permissions)?;
        let mut states = vec![0; count as usize];
        env.get_int_array_region(results, 0, &mut states)?;
        let refusals = refusals(env, activity)?;
        let editor = "()Landroid/content/SharedPreferences$Editor;";
        let editor = env.call_method(&refusals, "edit", editor, &[])?.l()?;
        for (index, state) in states.iter().enumerate() {
            let name = env.get_object_array_element(permissions, index as i32)?;
            let refused = JValue::Bool((*state != GRANTED).into());
            env.call_method(
                &editor,
                "putBoolean",
                "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
                &[JValue::Object(&name), refused],
            )?;
        }
        env.call_method(&editor, "apply", "()V", &[])?;
        tell();
        Ok(())
    }
}
