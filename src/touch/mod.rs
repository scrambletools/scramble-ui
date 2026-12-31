//! Fingers on a screen: what they do on a page, and what is only pointed at while one is there.

mod fingertip;
mod gestures;

pub use fingertip::Fingertip;
pub use gestures::{Gesture, Gestures, Through};
