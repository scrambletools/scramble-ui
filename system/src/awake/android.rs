use std::sync::atomic::{AtomicUsize, Ordering};

use jni::JNIEnv;
use jni::errors::Result as Java;
use jni::objects::{JObject, JValue};

use super::Awake;
use crate::android as java;

const KEEP_SCREEN_ON: i32 = 0x80;

static HOLDS: AtomicUsize = AtomicUsize::new(0);

pub struct Hold(());

pub fn hold(what: Awake, _: &str, _: &str) -> Result<Hold, String> {
    if what == Awake::Computer {
        return Err("an app has no such hold here".to_owned());
    }
    HOLDS.fetch_add(1, Ordering::SeqCst);
    java::on_main(activity::created);
    Ok(Hold(()))
}

impl Drop for Hold {
    fn drop(&mut self) {
        HOLDS.fetch_sub(1, Ordering::SeqCst);
        java::on_main(activity::created);
    }
}

/// For the app's activity.
pub mod activity {
    use super::*;

    /// Its `onCreate` calls it, as each new window begins without the hold.
    pub fn created(env: &mut JNIEnv, activity: &JObject) -> Java<()> {
        let window = env.call_method(activity, "getWindow", "()Landroid/view/Window;", &[])?;
        let held = HOLDS.load(Ordering::SeqCst) > 0;
        let change = if held { "addFlags" } else { "clearFlags" };
        env.call_method(&window.l()?, change, "(I)V", &[JValue::Int(KEEP_SCREEN_ON)])?;
        Ok(())
    }
}
