use super::{Permission, State};

pub fn state(_: &[Permission]) -> State {
    State::Allowed
}

pub async fn ask(_: &[Permission]) -> bool {
    true
}
