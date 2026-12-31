//! What an app asks of the system it runs on, with nothing drawn. See docs/SYSTEM.md.

#[cfg(all(target_os = "android", feature = "java"))]
#[allow(unsafe_code)]
pub mod android;
pub mod atomic;
#[cfg(feature = "awake")]
pub mod awake;
#[cfg(feature = "default-app")]
pub mod default_app;
#[cfg(feature = "files")]
pub mod files;
pub mod folders;
#[cfg(all(feature = "instance", any(unix, windows)))]
pub mod instance;
#[cfg(feature = "links")]
pub mod links;
#[cfg(feature = "look")]
pub mod look;
#[cfg(feature = "menu-bar")]
pub mod menu_bar;
pub mod package;
#[cfg(feature = "permissions")]
pub mod permissions;
#[cfg(feature = "process")]
pub mod process;
pub mod sandbox;
#[cfg(feature = "secrets")]
pub mod secrets;
#[cfg(feature = "settings")]
pub mod settings;
#[cfg(feature = "tray")]
pub mod tray;
#[cfg(feature = "words")]
pub mod words;

pub use folders::App;

/// Runs what may wait for the system on a thread of its own.
#[cfg(any(feature = "files", feature = "links", feature = "look"))]
#[allow(dead_code)]
fn apart<T: Send + 'static>(
    run: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> + Send + 'static {
    let (sender, receiver) = futures_channel::oneshot::channel();
    let started = std::thread::Builder::new()
        .name("system".into())
        .spawn(move || drop(sender.send(run())));
    async move {
        started.ok()?;
        receiver.await.ok()
    }
}
