use scramble_control::chat::{ModelChoice, Provider, friendly_name};

use super::Model;
use super::texts::{either, say, say_of};

pub fn label(provider: Provider) -> String {
    match provider {
        Provider::Anthropic => "Anthropic".to_owned(),
        Provider::OpenAi => "OpenAI".to_owned(),
        Provider::Gemini => "Google Gemini".to_owned(),
        Provider::Ollama => "Ollama".to_owned(),
        Provider::OpenAiCompatible => say("settings-compatible"),
    }
}

impl Model {
    pub(super) fn known(&self) -> Option<Provider> {
        Provider::of(&self.provider)
    }

    pub(super) fn choice(&self) -> Option<ModelChoice> {
        Some(ModelChoice {
            provider: self.known()?,
            model: self.model.clone(),
            address: self.address.clone(),
            context: self.context,
            vision: self.vision,
        })
    }

    /// The provider's name for it, else a tidy form of its id.
    pub fn shown_name(&self) -> String {
        match (&self.name, self.known()) {
            (Some(name), _) => name.clone(),
            (None, Some(provider)) => friendly_name(provider, &self.model),
            (None, None) => self.model.clone(),
        }
    }

    /// Who runs it, and on which computer if that is not a provider's.
    pub(super) fn server(&self) -> String {
        let Some(provider) = self.known() else {
            return self.provider.clone();
        };
        let label = label(provider);
        if provider.needs_key() {
            return label;
        }
        match self.address.as_deref().map(host) {
            Some(host) if !is_here(host) => {
                say_of("group-remote", &[("provider", &label), ("host", host)])
            }
            _ => say_of(
                either("group-local", "group-on-device"),
                &[("provider", &label)],
            ),
        }
    }
}

/// The host in an address such as `http://192.168.4.61:11434/v1`.
fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let place = rest.split('/').next().unwrap_or(rest);
    match place.strip_prefix('[') {
        Some(inner) => inner.split(']').next().unwrap_or(inner),
        None => place.split(':').next().unwrap_or(place),
    }
}

fn is_here(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1" | "0.0.0.0") || host.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_elsewhere_show_their_host() {
        assert_eq!(host("http://192.168.4.61:11434"), "192.168.4.61");
        assert_eq!(host("http://localhost:1234/v1"), "localhost");
        assert_eq!(host("http://[::1]:8080/v1"), "::1");
        assert_eq!(host("studio.lan:1234"), "studio.lan");
        assert!(is_here("localhost") && is_here("::1") && is_here("127.0.0.1"));
        assert!(!is_here("192.168.4.61"));
    }
}
