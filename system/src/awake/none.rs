use super::Awake;

pub struct Hold;

pub fn hold(_: Awake, _: &str, _: &str) -> Result<Hold, String> {
    Err("nothing keeps this system awake".to_owned())
}
