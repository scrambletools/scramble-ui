use super::{Done, Failure, Opener, Share};

pub async fn ask(_: &Opener) -> Result<Done, Failure> {
    Err(Failure::NotInstalled)
}

pub fn share(_: &Opener) -> Option<Share> {
    None
}

pub fn take_over(_: &Opener, _: &str) -> bool {
    true
}
