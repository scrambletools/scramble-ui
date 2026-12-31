//! The assistant: a chat with a language model beside the window's content, and the models it talks to, which the
//! Scramble Tools apps share. Set up in one app, a model is there in the others. Which one an app uses is the app's own
//! setting. The chat and its settings are the feature `assistant`; see docs/ASSISTANT.md.
//!
//! The models are in `scramble/assistant.toml` in the config folder: under `$XDG_CONFIG_HOME` (`~/.config`) on Linux,
//! `%APPDATA%` on Windows and `~/Library/Application Support` on macOS and iOS. Development builds use
//! `assistant-dev.toml` beside it, so they never disturb installed apps. Each model's API key is in the system's
//! keychain under [`keychain_service`].

#[cfg(feature = "assistant")]
mod keys;
#[cfg(feature = "assistant")]
mod known;
mod models;
#[cfg(feature = "assistant")]
mod panel;
#[cfg(feature = "assistant")]
mod setup;
#[cfg(feature = "assistant")]
mod texts;
#[cfg(all(test, feature = "assistant"))]
mod trial;

pub use models::{Model, adopt, change, changes, file, keychain_service, load, unused_id};

#[cfg(feature = "assistant")]
pub use self::{
    keys::App,
    panel::{Ask, Host, Panel, PanelMessage, Place},
    setup::{Assistant, Message},
};
#[cfg(feature = "assistant")]
pub(crate) use texts::set_language;

/// Does `work` on a thread of its own; nothing if it ended early.
#[cfg(feature = "assistant")]
async fn on_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (done, waiting) = iced::futures::channel::oneshot::channel();
    let thread = std::thread::Builder::new().name("assistant".into());
    let started = thread.spawn(move || done.send(work()));
    started.ok()?;
    waiting.await.ok()
}
