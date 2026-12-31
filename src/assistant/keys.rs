use scramble_control::chat::Provider;
use scramble_system::secrets::Secrets;

use super::Model;

/// The app the assistant is in.
#[derive(Debug, Clone, Copy)]
pub struct App {
    /// As the texts call it.
    pub name: &'static str,
    /// Where the keys are. The service is [`super::keychain_service`]'s.
    pub secrets: Secrets,
    /// Where an app that had keys before it shared them kept them.
    pub old_secrets: Option<Secrets>,
}

/// A provider has one key, and each compatible server its own.
fn name(provider: Provider, address: Option<&str>) -> String {
    match (provider, address) {
        (Provider::OpenAiCompatible, Some(address)) => format!("{}@{address}", provider.id()),
        _ => provider.id().to_owned(),
    }
}

/// Each may wait for the person to unlock the keychain.
impl App {
    fn places(&self) -> impl Iterator<Item = Secrets> {
        [Some(self.secrets), self.old_secrets].into_iter().flatten()
    }

    pub(super) fn kept(&self, provider: Provider) -> Result<Option<String>, String> {
        self.secrets.get(&name(provider, None))
    }

    pub(super) fn keep(&self, provider: Provider, key: &str) -> Result<(), String> {
        self.secrets.set(&name(provider, None), key)
    }

    /// The key of the model's provider, else one kept for the model alone.
    pub(super) fn key_of(&self, model: &Model) -> Result<Option<String>, String> {
        let provider = model.known();
        if provider == Some(Provider::Ollama) {
            return Ok(None);
        }
        let shared = provider.map(|provider| name(provider, model.address.as_deref()));
        let find = || {
            for place in self.places() {
                for name in shared.iter().chain([&model.id]) {
                    if let Some(key) = place.get(name)? {
                        return Ok(Some(key));
                    }
                }
            }
            Ok(None)
        };
        match find() {
            Err(_) if provider.is_some_and(|provider| !provider.needs_key()) => Ok(None),
            found => found,
        }
    }

    /// Forgets the model's own key, and its provider's unless another model needs it.
    pub(super) fn forget(&self, model: &Model, needed: bool) -> Result<(), String> {
        if model.known() == Some(Provider::Ollama) {
            return Ok(());
        }
        let shared = model
            .known()
            .filter(|_| !needed)
            .map(|provider| name(provider, model.address.as_deref()));
        for place in self.places() {
            for name in shared.iter().chain([&model.id]) {
                place.delete(name)?;
            }
        }
        Ok(())
    }

    /// Moves the keys of models the app kept in its own settings. `ids` has each one's id and the id it has now.
    pub(super) fn move_keys(
        &self,
        own: &[Model],
        ids: Vec<(String, String)>,
    ) -> Result<(), String> {
        let Some(old) = self.old_secrets else {
            return Ok(());
        };
        let mut moves = ids;
        for model in own {
            if let Some(provider) = model.known() {
                let name = name(provider, model.address.as_deref());
                moves.push((name.clone(), name));
            }
        }
        moves.sort();
        moves.dedup();
        for (from, to) in moves {
            let Some(key) = old.get(&from)? else {
                continue;
            };
            if self.secrets.get(&to)?.is_none() {
                self.secrets.set(&to, &key)?;
            }
            old.delete(&from)?;
        }
        Ok(())
    }
}
