//! What an app asks of the system it runs on, with nothing drawn. See docs/SYSTEM.md.

pub mod atomic;
pub mod folders;
#[cfg(all(feature = "instance", any(unix, windows)))]
pub mod instance;
pub mod package;
pub mod sandbox;
#[cfg(feature = "words")]
pub mod words;

pub use folders::App;
