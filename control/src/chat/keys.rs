//! API keys: in the system's keychain, and on Android wherever the app says.

pub use kept::*;

#[cfg(not(target_os = "android"))]
mod kept {
    #[cfg(target_os = "ios")]
    use keyring_core as keyring;

    fn entry(service: &str, id: &str) -> Result<keyring::Entry, String> {
        #[cfg(target_os = "ios")]
        if keyring::get_default_store().is_none() {
            let store = apple_native_keyring_store::protected::Store::new()
                .map_err(|error| error.to_string())?;
            keyring::set_default_store(store);
        }
        keyring::Entry::new(service, id).map_err(|error| error.to_string())
    }

    pub fn set(service: &str, id: &str, key: &str) -> Result<(), String> {
        entry(service, id)?
            .set_password(key)
            .map_err(|error| error.to_string())
    }

    pub fn get(service: &str, id: &str) -> Result<Option<String>, String> {
        match entry(service, id)?.get_password() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn delete(service: &str, id: &str) -> Result<(), String> {
        match entry(service, id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(target_os = "android")]
mod kept {
    use std::sync::OnceLock;

    pub trait Store: Send + Sync {
        fn set(&self, name: &str, key: &str) -> Result<(), String>;
        fn get(&self, name: &str) -> Result<Option<String>, String>;
        fn delete(&self, name: &str) -> Result<(), String>;
    }

    static STORE: OnceLock<Box<dyn Store>> = OnceLock::new();

    pub fn keep_in(store: Box<dyn Store>) {
        let _ = STORE.set(store);
    }

    fn store() -> Result<&'static dyn Store, String> {
        STORE
            .get()
            .map(Box::as_ref)
            .ok_or_else(|| "there is nowhere to keep keys".to_owned())
    }

    fn name(service: &str, id: &str) -> String {
        format!("{service}/{id}")
    }

    pub fn set(service: &str, id: &str, key: &str) -> Result<(), String> {
        store()?.set(&name(service, id), key)
    }

    pub fn get(service: &str, id: &str) -> Result<Option<String>, String> {
        store()?.get(&name(service, id))
    }

    pub fn delete(service: &str, id: &str) -> Result<(), String> {
        store()?.delete(&name(service, id))
    }
}
