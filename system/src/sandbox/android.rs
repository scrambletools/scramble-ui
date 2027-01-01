use std::path::{Path, PathBuf};

use jni::objects::JValue;

use crate::android as java;

const READ: i32 = 1;
const WRITE: i32 = 2;
const GRANTED: i32 = 0;

fn lent(path: &str) -> bool {
    path.starts_with("content://")
}

/// Calls a method of Android's that takes an address and what may be done with it.
fn permission(method: &str, address: &str, flags: i32) -> bool {
    let done = java::with_context(|env, context| {
        let to_resolver = "()Landroid/content/ContentResolver;";
        let resolver = env.call_method(context, "getContentResolver", to_resolver, &[])?;
        let resolver = resolver.l()?;
        let address = java::uri(env, address)?;
        let what = [JValue::Object(&address), JValue::Int(flags)];
        let done = java::attempt(env, |env| {
            env.call_method(&resolver, method, "(Landroid/net/Uri;I)V", &what)
        });
        Ok(done.is_some())
    });
    done == Some(true)
}

fn may_read(address: &str) -> bool {
    let answer = java::with_context(|env, context| {
        let address = java::uri(env, address)?;
        let what = [JValue::Object(&address), JValue::Int(READ)];
        let method = "checkCallingOrSelfUriPermission";
        let answer = env.call_method(context, method, "(Landroid/net/Uri;I)I", &what);
        answer?.i()
    });
    answer == Some(GRANTED)
}

pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
    let address = path.to_str()?;
    let keeps = |flags| permission("takePersistableUriPermission", address, flags);
    let kept = if lent(address) {
        keeps(READ | WRITE) || keeps(READ)
    } else {
        path.exists()
    };
    kept.then(|| address.into())
}

pub fn regain(bookmark: &[u8]) -> Option<PathBuf> {
    let address = std::str::from_utf8(bookmark).ok()?;
    let path = PathBuf::from(address);
    let there = if lent(address) {
        may_read(address)
    } else {
        path.exists()
    };
    there.then_some(path)
}

pub fn let_go(bookmark: &[u8]) {
    if let Some(address) = std::str::from_utf8(bookmark).ok().filter(|it| lent(it)) {
        permission("releasePersistableUriPermission", address, READ | WRITE);
    }
}
