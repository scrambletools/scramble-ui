use std::collections::HashMap;
use std::sync::LazyLock;

use scramble_control::chat::{Problem, Provider};
use scramble_system::words::{BuiltIn, Words};

use super::known::label;

macro_rules! texts {
    ($($tag:literal),* $(,)?) => {
        &[$((
            concat!($tag, "/assistant.ftl"),
            include_str!(concat!("../../i18n/", $tag, "/assistant.ftl")),
        )),*]
    };
}

static TEXTS: BuiltIn = BuiltIn(texts![
    "ar", "bn", "ca", "cs", "da", "de", "el", "en", "en-GB", "es", "fa", "fi", "fr", "he", "hi",
    "hu", "id", "it", "ja", "ko", "ms", "nb", "nl", "pl", "pt-BR", "pt-PT", "ro", "ru", "sv", "sw",
    "ta", "th", "tr", "uk", "ur", "vi", "zh-CN", "zh-TW",
]);

static WORDS: LazyLock<Words> = LazyLock::new(|| Words::new(&TEXTS, "assistant", "en"));

pub fn set_language(tag: &str) {
    WORDS.show(&[tag.to_owned()]);
}

pub(super) fn say(key: &str) -> String {
    WORDS.get(key)
}

pub(super) fn say_of(key: &str, values: &[(&str, &str)]) -> String {
    WORDS.get_args(key, values.iter().copied().collect::<HashMap<_, _>>())
}

/// The text for a computer, or the one for a phone or tablet.
pub(super) fn either(computer: &'static str, phone: &'static str) -> &'static str {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        phone
    } else {
        computer
    }
}

/// A name that leaves the text around it in the reading direction.
pub(super) fn apart(name: &str) -> String {
    if crate::dir::rtl() {
        format!("\u{2068}{name}\u{2069}")
    } else {
        name.to_owned()
    }
}

/// Why `model` of `provider` did not answer the app called `app`.
pub(super) fn problem(why: &Problem, provider: Provider, model: &str, app: &str) -> String {
    let label = label(provider);
    let provider = ("provider", label.as_str());
    let model = ("model", model);
    match why {
        Problem::ContextTooSmall => say_of("problem-context", &[model]),
        Problem::Key => say_of("problem-key", &[provider]),
        Problem::RateLimited(said) if matches!(said.trim(), "" | "{}") => {
            say_of("problem-rate", &[provider])
        }
        Problem::RateLimited(said) => say_of("problem-rate-said", &[provider, ("message", said)]),
        Problem::NoCredit => say_of("problem-credit", &[provider]),
        Problem::NoSuchModel => say_of("problem-model", &[provider, model]),
        Problem::Unavailable => say_of("problem-unavailable", &[provider]),
        Problem::Unreachable => say_of("problem-unreachable", &[provider, ("app", app)]),
        Problem::Refused => say_of("problem-refused", &[model]),
        Problem::Other(said) => say_of("problem-other", &[model, ("message", said)]),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_translations_fit() {
        assert_eq!(WORDS.problems(), Vec::<String>::new());
    }

    #[test]
    fn a_phone_is_not_called_a_computer() {
        let of = [("provider", "Ollama"), ("app", "sample")];
        for (tag, _) in TEXTS.0 {
            let words = Words::new(&TEXTS, "assistant", "en");
            words.show(&[tag.split('/').next().unwrap().to_owned()]);
            let text = |key| words.get_args(key, HashMap::from(of));
            for (computer, phone) in [
                ("group-local", "group-on-device"),
                ("settings-none", "settings-none-phone"),
                ("settings-no-server", "settings-no-server-phone"),
            ] {
                assert_ne!(text(computer), text(phone), "{tag}");
            }
            assert!(text("settings-no-server-phone").contains("Ollama"), "{tag}");
        }
        for key in ["group-on-device", "settings-no-server-phone"] {
            assert!(!say_of(key, &of).contains("this computer"), "{key}");
        }
    }

    #[test]
    fn every_text_is_there_and_shown() {
        let code = [
            include_str!("known.rs"),
            include_str!("panel/mod.rs"),
            include_str!("panel/view.rs"),
            include_str!("setup/mod.rs"),
            include_str!("setup/view.rs"),
            include_str!("texts.rs")
                .split("#[cfg(test)]")
                .next()
                .unwrap(),
        ]
        .concat();
        let english = include_str!("../../i18n/en/assistant.ftl");
        let texts = english.lines().filter_map(|line| line.split_once(" = "));
        let texts: BTreeSet<_> = texts.map(|(key, _)| key).collect();
        for key in &texts {
            assert!(code.contains(&format!("\"{key}\"")), "{key} is not shown");
        }
        for start in ["say(", "say_of(", "text_button("] {
            let after = code.split(start).skip(1).map(str::trim_start);
            for key in after.filter_map(|rest| rest.strip_prefix('"')?.split('"').next()) {
                assert!(texts.contains(key), "there is no {key}");
            }
        }
    }
}
