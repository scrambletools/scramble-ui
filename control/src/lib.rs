//! How other programs, and a chat in the app, use an app's tools, with nothing drawn. See docs/CONTROL.md.

mod answer;
mod call;
#[cfg(all(feature = "channel", any(unix, windows)))]
pub mod channel;
#[cfg(feature = "chat")]
pub mod chat;
mod consent;
#[cfg(all(
    feature = "mcp",
    any(unix, windows),
    not(any(target_os = "ios", target_os = "android"))
))]
pub mod mcp;
#[cfg(feature = "tools")]
mod tools;

pub use answer::{Answer, Output, Part};
pub use call::{Call, Error, PROTOCOL, code};
pub use consent::{Answered, Caller, Consent, Heard, Held, READY, Released, Request, Rules};
#[cfg(feature = "tools")]
pub use tools::{Hints, Tool};
