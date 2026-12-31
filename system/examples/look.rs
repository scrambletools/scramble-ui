//! Says how the system looks, now and at each change, for scripts/look.py to read.

fn main() {
    let _following = scramble_system::look::follow(|look| println!("{look:?}"));
    wait();
}

#[cfg(target_os = "macos")]
fn wait() {
    objc2_foundation::NSRunLoop::mainRunLoop().run();
}

#[cfg(not(target_os = "macos"))]
fn wait() {
    loop {
        std::thread::park();
    }
}
