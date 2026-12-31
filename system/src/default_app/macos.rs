use std::ffi::c_void;

use objc2::rc::Retained;
use objc2_foundation::{NSBundle, NSString};

use super::{Done, Failure, Opener, Share};

type Text = *const c_void;

const EVERY_ROLE: u32 = u32::MAX;

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSSetDefaultRoleHandlerForContentType(kind: Text, role: u32, bundle: Text) -> i32;
    fn LSCopyDefaultRoleHandlerForContentType(kind: Text, role: u32) -> Text;
    fn LSCopyApplicationURLsForBundleIdentifier(
        bundle: Text,
        error: *mut *const c_void,
    ) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
}

fn text(text: &NSString) -> Text {
    std::ptr::from_ref(text).cast()
}

fn bundle() -> Option<Retained<NSString>> {
    NSBundle::mainBundle().bundleIdentifier()
}

pub async fn ask(opener: &Opener) -> Result<Done, Failure> {
    let bundle = bundle().ok_or(Failure::NotInstalled)?;
    let mut error = None;
    let mut asked = false;
    for kind in &opener.content_types {
        match make_default(kind, &bundle) {
            0 => asked = true,
            code => error = Some(code),
        }
    }
    match error {
        Some(code) if !asked => Err(Failure::Other(format!("Launch Services: {code}"))),
        _ => Ok(Done::Asked),
    }
}

pub fn share(opener: &Opener) -> Option<Share> {
    let bundle = bundle()?.to_string();
    Some(Share {
        ours: opened_by(opener, &bundle).count(),
        all: opener.content_types.len(),
    })
}

pub fn take_over(opener: &Opener, old: &str) -> bool {
    let Some(bundle) = bundle().filter(|_| !is_installed(old)) else {
        return false;
    };
    for kind in opened_by(opener, old) {
        make_default(kind, &bundle);
    }
    true
}

fn opened_by<'a>(opener: &'a Opener, bundle: &'a str) -> impl Iterator<Item = &'a str> {
    let kinds = opener.content_types.iter().copied();
    kinds.filter(move |kind| default(kind).is_some_and(|app| app.eq_ignore_ascii_case(bundle)))
}

fn default(kind: &str) -> Option<String> {
    let kind = NSString::from_str(kind);
    // SAFETY: an NSString is a CFString, and what a copy gives is the caller's to release.
    let app: Option<Retained<NSString>> = unsafe {
        let app = LSCopyDefaultRoleHandlerForContentType(text(&kind), EVERY_ROLE);
        Retained::from_raw(app.cast_mut().cast())
    };
    app.map(|app| app.to_string())
}

fn make_default(kind: &str, bundle: &NSString) -> i32 {
    let kind = NSString::from_str(kind);
    // SAFETY: an NSString is a CFString.
    unsafe { LSSetDefaultRoleHandlerForContentType(text(&kind), EVERY_ROLE, text(bundle)) }
}

fn is_installed(bundle: &str) -> bool {
    let bundle = NSString::from_str(bundle);
    // SAFETY: as above. It gives no list at all without such an app.
    unsafe {
        let apps = LSCopyApplicationURLsForBundleIdentifier(text(&bundle), std::ptr::null_mut());
        if !apps.is_null() {
            CFRelease(apps);
        }
        !apps.is_null()
    }
}
