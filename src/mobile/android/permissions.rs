use std::future::Future;
use std::sync::Mutex;

use iced::futures::FutureExt;
use iced::futures::channel::oneshot;
use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JIntArray, JObject, JObjectArray, JValue};

use super::java;
use crate::mobile::{Permission, lock};

const ASK: i32 = 0x5c03;
const GRANTED: i32 = 0;
/// Android does not tell a refusal for good from a question not asked.
const REFUSED: &str = "refused-permissions";

static ASKING: Mutex<Option<oneshot::Sender<bool>>> = Mutex::new(None);

fn has(env: &mut JNIEnv, context: &JObject, permission: &str) -> Result<bool> {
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

pub fn allowed(permissions: &[&str]) -> bool {
    java::with_context(|env, context| has_all(env, context, permissions)).unwrap_or(false)
}

pub fn permission(permissions: &[&str]) -> Permission {
    java::with_activity(|env, activity| {
        if has_all(env, activity, permissions)? {
            return Ok(Permission::Allowed);
        }
        let refusals = refusals(env, activity)?;
        for permission in permissions {
            if has(env, activity, permission)? {
                continue;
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
                return Ok(Permission::Refused);
            }
        }
        Ok(Permission::NotAsked)
    })
    .unwrap_or(Permission::NotAsked)
}

pub fn ask(permissions: &[&str]) -> impl Future<Output = bool> + Send + use<> {
    let (sender, receiver) = oneshot::channel();
    *lock(&ASKING) = Some(sender);
    let permissions: Vec<String> = permissions.iter().map(|&name| name.to_owned()).collect();
    let asked = java::on_main(move |env, activity| {
        let permissions: Vec<&str> = permissions.iter().map(String::as_str).collect();
        if has_all(env, activity, &permissions)? {
            answer(true);
            return Ok(());
        }
        let permissions = java::strings(env, &permissions)?;
        env.call_method(
            activity,
            "requestPermissions",
            "([Ljava/lang/String;I)V",
            &[JValue::Object(&permissions), JValue::Int(ASK)],
        )?;
        Ok(())
    });
    if !asked {
        lock(&ASKING).take();
    }
    receiver.map(|allowed| allowed.unwrap_or(false))
}

fn answer(allowed: bool) {
    if let Some(waiting) = lock(&ASKING).take() {
        let _ = waiting.send(allowed);
    }
}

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
    answer(!states.is_empty() && states.iter().all(|state| *state == GRANTED));
    Ok(())
}
