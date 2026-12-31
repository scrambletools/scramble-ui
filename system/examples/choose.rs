//! `choose one FOLDER`, `choose folder FOLDER` or `choose save FOLDER NAME` says what the person chooses in a dialog.

use futures_executor::block_on;
use scramble_system::files::{self, Dialog};

fn main() {
    let said = std::thread::spawn(|| {
        let mut words = std::env::args().skip(1);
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
    objc2_app_kit::NSApplication::sharedApplication(objc2::MainThreadMarker::new().unwrap()).run();
    let _ = said.join();
}
