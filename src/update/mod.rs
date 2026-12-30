//! The Updates row in Settings, over the updater in `update`; see docs/UPDATES.md.

mod row;

pub use row::{Effect, Event, Updater};
pub use scramble_update::{
    App, Error, File, Finished, Install, Kind, MacFormat, Manifest, Notice, Release, Restart,
    Target, check, detect, download, finished, run_helper, set_language, start,
};
