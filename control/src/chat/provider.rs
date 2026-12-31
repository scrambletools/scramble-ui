use rig_core::DynModel;
use rig_core::operation::Completion;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::web::HTTPS_ONLY;

macro_rules! connected {
    ($config:expr, $address:expr) => {{
        let mut config = $config;
        if let Some(address) = $address {
            config.base_url = address.to_owned();
        }
        config.connect($crate::chat::web::client())
    }};
}
pub(super) use connected;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    Anthropic,
    OpenAi,
    Gemini,
    Ollama,
    /// Any server that speaks OpenAI's Chat Completions.
    OpenAiCompatible,
}

impl Provider {
    pub const ALL: [Provider; 5] = [
        Provider::Anthropic,
        Provider::OpenAi,
        Provider::Gemini,
        Provider::Ollama,
        Provider::OpenAiCompatible,
    ];

    /// Its name in settings.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::OpenAi => "open-ai",
            Provider::Gemini => "gemini",
            Provider::Ollama => "ollama",
            Provider::OpenAiCompatible => "open-ai-compatible",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// The others refuse a picture in a tool's result.
    pub(super) fn takes_pictures_in_results(self) -> bool {
        self.needs_key()
    }

    pub(super) fn hears(self) -> bool {
        self == Provider::Gemini
    }

    pub fn needs_key(self) -> bool {
        matches!(
            self,
            Provider::Anthropic | Provider::OpenAi | Provider::Gemini
        )
    }

    /// Whether the server takes its context's size from the app.
    pub fn sets_context(self) -> bool {
        self == Provider::Ollama
    }

    pub fn needs_address(self) -> bool {
        matches!(self, Provider::Ollama | Provider::OpenAiCompatible)
    }

    pub fn default_address(self) -> Option<&'static str> {
        match self {
            Provider::Ollama => Some("http://localhost:11434"),
            Provider::OpenAiCompatible => Some("http://localhost:8080/v1"),
            _ => None,
        }
    }

    pub fn example_address(self) -> Option<&'static str> {
        match self.default_address() {
            Some(_) if HTTPS_ONLY => Some("https://ai.example.com"),
            usual => usual,
        }
    }
}

/// A model to chat with. Its key is kept apart, in `scramble_system::secrets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ModelChoice {
    pub provider: Provider,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// How many tokens a local model reads at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u32>,
    /// `Some(false)` for one that can't see pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
}

/// Ollama's own 4,096 has no room for an app's tools.
pub const DEFAULT_CONTEXT: u32 = 32_768;

/// Within the limit of every model on offer.
const ANTHROPIC_REPLY: u64 = 8_192;

/// The sizes to offer in settings.
pub const CONTEXT_SIZES: [u32; 6] = [8_192, 16_384, 32_768, 65_536, 131_072, 262_144];

impl ModelChoice {
    /// Anthropic needs a limit in each request, and rig knows it for older models only.
    pub(super) fn max_tokens(&self) -> Option<u64> {
        let known = rig_core::providers::anthropic::ANTHROPIC.default_max_tokens(self.model.trim());
        (self.provider == Provider::Anthropic && known.is_none()).then_some(ANTHROPIC_REPLY)
    }

    /// The context in tokens, where the app knows it.
    pub(super) fn context(&self) -> Option<u64> {
        let default = match self.provider {
            Provider::Ollama | Provider::OpenAiCompatible => Some(DEFAULT_CONTEXT),
            _ => None,
        };
        self.context.or(default).map(u64::from)
    }

    pub(super) fn request_params(&self) -> Option<Value> {
        match self.provider {
            Provider::Ollama => Some(serde_json::json!({
                "num_ctx": self.context.unwrap_or(DEFAULT_CONTEXT),
            })),
            _ => None,
        }
    }

    pub(super) fn connect(&self, key: Option<&str>) -> Result<DynModel<Completion>, String> {
        use rig_core::providers::{anthropic, gemini, ollama, openai};
        let key = key.unwrap_or_default().to_owned();
        if self.provider.needs_key() && key.trim().is_empty() {
            return Err("This model needs an API key.".to_owned());
        }
        let model = self.model.trim();
        if model.is_empty() {
            return Err("Give the model's name.".to_owned());
        }
        let given = self.address.as_deref().map(str::trim);
        let address = given
            .filter(|address| !address.is_empty())
            .or(self.provider.default_address());
        Ok(match self.provider {
            Provider::Anthropic => {
                let client = connected!(anthropic::AnthropicConfig::new(key), address);
                let mut model = client.completion(model);
                // The others cache the start of a request without being asked.
                model.wire = model.wire.with_automatic_caching();
                model.erase()
            }
            Provider::OpenAi => {
                let client = connected!(openai::OpenAIConfig::new(key), address);
                client.completion(model).erase()
            }
            Provider::Gemini => {
                let client = connected!(gemini::GeminiConfig::new(key), address);
                client.completion(model).erase()
            }
            Provider::Ollama => {
                let client = connected!(ollama::OllamaConfig::new(), address);
                client.completion(model).erase()
            }
            Provider::OpenAiCompatible => {
                let client = connected!(openai::OpenAIConfig::new(key), address);
                client.chat(model).erase()
            }
        })
    }
}

/// A model to suggest for each provider.
pub fn example_model(provider: Provider) -> &'static str {
    match provider {
        Provider::Anthropic => rig_core::providers::anthropic::CLAUDE_SONNET_5_5,
        Provider::OpenAi => rig_core::providers::openai::GPT_5_6,
        Provider::Gemini => "gemini-3.8-flash",
        Provider::Ollama => "qwen3.8",
        Provider::OpenAiCompatible => "local-model",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_the_names_in_settings() {
        for provider in Provider::ALL {
            assert_eq!(serde_json::to_value(provider).unwrap(), provider.id());
            assert_eq!(Provider::of(provider.id()), Some(provider));
        }
    }

    #[test]
    fn choices_round_trip_through_settings() {
        let choice = ModelChoice {
            provider: Provider::Ollama,
            model: "qwen3.8".to_owned(),
            address: Some("http://localhost:11434".to_owned()),
            context: None,
            vision: None,
        };
        let text = serde_json::to_string(&choice).unwrap();
        assert!(text.contains("\"ollama\""), "{text}");
        assert_eq!(serde_json::from_str::<ModelChoice>(&text).unwrap(), choice);
    }

    #[test]
    fn cloud_models_need_a_key_and_a_name() {
        let choice = |model: &str| ModelChoice {
            provider: Provider::Anthropic,
            model: model.to_owned(),
            address: None,
            context: None,
            vision: None,
        };
        assert!(choice("claude").connect(None).is_err());
        assert!(choice("").connect(Some("key")).is_err());
        assert!(choice("claude").connect(Some("key")).is_ok());
    }

    #[test]
    fn only_ollama_gets_a_context_size() {
        let mut choice = ModelChoice {
            provider: Provider::Ollama,
            model: "qwen3.8".to_owned(),
            address: None,
            context: None,
            vision: None,
        };
        assert_eq!(
            choice.request_params(),
            Some(serde_json::json!({ "num_ctx": DEFAULT_CONTEXT }))
        );
        choice.context = Some(131_072);
        assert_eq!(
            choice.request_params(),
            Some(serde_json::json!({ "num_ctx": 131_072 }))
        );
        choice.provider = Provider::OpenAiCompatible;
        assert_eq!(choice.request_params(), None);
    }

    #[test]
    fn only_a_known_context_is_counted() {
        let choice = |provider, context| ModelChoice {
            provider,
            model: "m".to_owned(),
            address: None,
            context,
            vision: None,
        };
        assert_eq!(
            choice(Provider::Ollama, None).context(),
            Some(u64::from(DEFAULT_CONTEXT))
        );
        assert_eq!(choice(Provider::Anthropic, None).context(), None);
        assert_eq!(choice(Provider::OpenAi, Some(9_000)).context(), Some(9_000));
    }
}
