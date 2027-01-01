//! The Updates row in Settings, over the updater in `update`; see docs/UPDATES.md.

mod row;
#[cfg(not(feature = "update"))]
mod store;

pub use row::{Effect, Event, Updater};
pub use scramble_update::{
    App, Error, File, Finished, Install, Kind, MacFormat, Manifest, Notice, Release, Restart,
    Target, detect, finished, run_helper, set_language, start,
};
#[cfg(feature = "update")]
pub use scramble_update::{check, download};
#[cfg(not(feature = "update"))]
pub use store::{check, download};
