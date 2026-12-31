use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jni::JNIEnv;
use jni::errors::Result;
use jni::objects::{JObject, JValue};

use super::Look;
use crate::android as java;

const NIGHT_MASK: i32 = 0x30;
const NIGHT: i32 = 0x20;

static LISTENING: Mutex<Vec<(usize, Sender<()>)>> = Mutex::new(Vec::new());
static NEXT: AtomicUsize = AtomicUsize::new(0);

pub struct Watch(usize);

fn listening() -> MutexGuard<'static, Vec<(usize, Sender<()>)>> {
    LISTENING.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Watch {
    fn drop(&mut self) {
        listening().retain(|(number, _)| *number != self.0);
    }
}

pub fn read() -> Look {
    java::with_activity(ask)
        .or_else(|| java::with_context(ask))
        .unwrap_or_default()
}

fn ask(env: &mut JNIEnv, context: &JObject) -> Result<Look> {
    let config = java::configuration(env, context)?;
    let night = env.get_field(&config, "uiMode", "I")?.i()? & NIGHT_MASK;
    let scale = env.get_field(&config, "fontScale", "F")?.f()?;
    let animator = "android/animation/ValueAnimator";
    let animations = env.call_static_method(animator, "areAnimatorsEnabled", "()Z", &[])?;
    Ok(Look {
        dark: Some(night == NIGHT),
        accent: accent(env, context)?,
        text_scale: scale,
        animations: Some(animations.z()?),
    })
}

/// Android has one from version 12 on.
fn accent(env: &mut JNIEnv, context: &JObject) -> Result<Option<[u8; 3]>> {
    if java::sdk() < 31 {
        return Ok(None);
    }
    let name = env.get_static_field("android/R$color", "system_accent1_500", "I")?;
    let color = env.call_method(context, "getColor", "(I)I", &[JValue::Int(name.i()?)])?;
    let [_, red, green, blue] = color.i()?.to_be_bytes();
    Ok(Some([red, green, blue]))
}

pub fn watch(changed: Sender<()>) -> Watch {
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    listening().push((number, changed));
    Watch(number)
}

/// The activity calls it as its configuration changes and as it comes to the front, which `ScrambleActivity` does by itself.
pub fn changed() {
    for (_, changed) in listening().iter() {
        let _ = changed.send(());
    }
}
