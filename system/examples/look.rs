//! Says how the system looks, now and at each change, for scripts/look.py to read.

fn main() {
    let _following = scramble_system::look::follow(|look| println!("{look:?}"));
    #[cfg(windows)]
    watch();
    wait();
}

#[cfg(windows)]
fn watch() {
    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::UISettings;
    let settings = UISettings::new().unwrap();
    let heard = settings.AnimationsEnabledChanged(&TypedEventHandler::new(|_, _| {
        eprintln!("animations event");
        Ok(())
    }));
    eprintln!("listening: {heard:?}");
    std::thread::spawn(move || {
        let mut last = None;
        loop {
            let now = (
                settings.AnimationsEnabled().ok(),
                UISettings::new().unwrap().AnimationsEnabled().ok(),
            );
            if last != Some(now) {
                eprintln!("UISettings say {now:?}");
                last = Some(now);
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    });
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
