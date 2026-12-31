use std::sync::mpsc::Sender;

use super::Look;

pub struct Watch;

pub fn read() -> Look {
    Look::default()
}

pub fn watch(_: Sender<()>) -> Watch {
    Watch
}
