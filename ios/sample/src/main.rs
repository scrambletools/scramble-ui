#[cfg(target_os = "ios")]
#[path = "../../../android/sample/src/lib.rs"]
mod sample;

fn main() {
    #[cfg(target_os = "ios")]
    sample::main();
}

/// Hands the app a page as iOS does for a link of the web, which a simulator keeps for Safari.
#[cfg(target_os = "ios")]
fn open_page() {
    use objc2::{AnyThread, MainThreadMarker, msg_send};
    use objc2_foundation::{NSString, NSURL, NSUserActivity, NSUserActivityTypeBrowsingWeb};
    use objc2_ui_kit::UIApplication;

    let main = MainThreadMarker::new().expect("iced updates an app on its first thread");
    let app = UIApplication::sharedApplication(main);
    let page = NSUserActivity::initWithActivityType(
        NSUserActivity::alloc(),
        // SAFETY: a constant of the system.
        unsafe { NSUserActivityTypeBrowsingWeb },
    );
    page.setWebpageURL(
        NSURL::URLWithString(&NSString::from_str("https://scramble.tools/call?1")).as_deref(),
    );
    let scene = app
        .connectedScenes()
        .anyObject()
        .expect("the app's own scene");
    let delegate = scene.delegate().expect("what start made known");
    // SAFETY: the method of the delegate's protocol, with its arguments.
    unsafe { msg_send![&*delegate, scene: &*scene, continueUserActivity: &*page] }
}
