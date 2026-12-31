//! Says how the system looks, now and at each change, for scripts/system.py to read.

fn main() {
    let _following = scramble_system::look::follow(|look| println!("{look:?}"));
    wait();
}

/// AppKit follows the accent color only in an app that runs.
#[cfg(target_os = "macos")]
fn wait() {
    let main = objc2::MainThreadMarker::new().unwrap();
    objc2_app_kit::NSApplication::sharedApplication(main).run();
}

#[cfg(not(target_os = "macos"))]
fn wait() {
    loop {
        std::thread::park();
    }
}
