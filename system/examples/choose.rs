//! `choose one FOLDER`, `choose folder FOLDER` or `choose save FOLDER NAME` says what the person chooses in a dialog. With `over` first, a Mac shows it over a window.

use futures_executor::block_on;
use scramble_system::files::{self, Dialog};

fn main() {
    let said = std::thread::spawn(|| {
        let mut words = std::env::args().skip(1).filter(|word| word != "over");
        let how = words.next().unwrap_or_default();
        let dialog = Dialog::new("Choose for a test")
            .kind("Texts", &["txt"], &["text/plain"])
            .kind("All", &[files::ANY], &[])
            .folder(words.next().map(Into::into));
        let chosen = match how.as_str() {
            "one" => block_on(dialog.one()).map(|file| file.map(|file| file.path)),
            "folder" => block_on(dialog.whole_folder()),
            _ => block_on(dialog.save(&words.next().unwrap_or_default()))
                .map(|saved| saved.map(|saved| saved.file.path)),
        };
        println!("{chosen:?}");
        std::process::exit(0);
    });
    #[cfg(target_os = "macos")]
    run();
    let _ = said.join();
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn run() {
    use objc2::MainThreadOnly;
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    let main = objc2::MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // SAFETY: the window is not closed before the app ends.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            NSRect::new(NSPoint::new(100.0, 100.0), NSSize::new(900.0, 600.0)),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    if std::env::args().any(|word| word == "over") {
        window.makeKeyAndOrderFront(None);
    }
    app.run();
}
