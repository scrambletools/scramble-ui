use super::{Icon, Tell};

pub struct Shown;

impl Shown {
    pub fn new(_: Icon, _: Tell) -> Result<Self, String> {
        Err("there is no tray here".to_owned())
    }

    pub fn change(&self, _: Icon) {}
}

pub fn available() -> bool {
    false
}
