#[cfg(target_os = "ios")]
use keyring_core as keyring;

use super::Secrets;

fn entry(place: &Secrets, name: &str) -> keyring::Result<keyring::Entry> {
    #[cfg(target_os = "ios")]
    if keyring::get_default_store().is_none() {
        keyring::set_default_store(apple_native_keyring_store::protected::Store::new()?);
    }
    keyring::Entry::new(place.service, name)
}

fn unless_none<T>(result: keyring::Result<T>) -> Result<Option<T>, String> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub fn set(place: &Secrets, name: &str, secret: &str) -> Result<(), String> {
    entry(place, name)
        .and_then(|entry| entry.set_password(secret))
        .map_err(|error| error.to_string())
}

pub fn get(place: &Secrets, name: &str) -> Result<Option<String>, String> {
    unless_none(entry(place, name).and_then(|entry| entry.get_password()))
}

pub fn delete(place: &Secrets, name: &str) -> Result<(), String> {
    unless_none(entry(place, name).and_then(|entry| entry.delete_credential())).map(drop)
}
