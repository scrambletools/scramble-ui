use std::sync::atomic::{AtomicUsize, Ordering};

use dispatch2::DispatchQueue;
use objc2::MainThreadMarker;
use objc2_ui_kit::UIApplication;

use super::Awake;

static HOLDS: AtomicUsize = AtomicUsize::new(0);

pub struct Hold(());

pub fn hold(what: Awake, _: &str, _: &str) -> Result<Hold, String> {
    if what == Awake::Computer {
        return Err("an app has no such hold here".to_owned());
    }
    HOLDS.fetch_add(1, Ordering::SeqCst);
    dress();
    Ok(Hold(()))
}

impl Drop for Hold {
    fn drop(&mut self) {
        HOLDS.fetch_sub(1, Ordering::SeqCst);
        dress();
    }
}

fn dress() {
    DispatchQueue::main().exec_async(|| {
        if let Some(main) = MainThreadMarker::new() {
            let held = HOLDS.load(Ordering::SeqCst) > 0;
            UIApplication::sharedApplication(main).setIdleTimerDisabled(held);
        }
    });
}
