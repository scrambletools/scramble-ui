//! An app's texts in the person's language, from `i18n/<language>/<app>.ftl`, which stay in the app. See docs/SYSTEM.md.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::{Mutex, PoisonError};

use fluent_syntax::ast::{self, Entry, Expression, InlineExpression, Pattern, PatternElement};
use i18n_embed::fluent::FluentLanguageLoader;
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{I18nAssets, LanguageLoader};

pub use i18n_embed;

type Files = dyn I18nAssets + Send + Sync;

pub struct Words {
    loader: FluentLanguageLoader,
    files: &'static Files,
    file: String,
    source: LanguageIdentifier,
}

/// Texts a library has built in with `include_str!`, each with its path, such as `de/kit.ftl`.
pub struct BuiltIn(pub &'static [(&'static str, &'static str)]);

impl I18nAssets for BuiltIn {
    fn get_files(&self, path: &str) -> Vec<Cow<'_, [u8]>> {
        let found = self.0.iter().filter(|(name, _)| *name == path);
        found
            .map(|(_, text)| Cow::Borrowed(text.as_bytes()))
            .collect()
    }

    fn filenames_iter(&self) -> Box<dyn Iterator<Item = String> + '_> {
        Box::new(self.0.iter().map(|(name, _)| (*name).to_owned()))
    }
}

/// A language an app is shown in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    /// Such as `he` or `pt-BR`.
    pub tag: String,
    pub right_to_left: bool,
}

impl Words {
    /// The texts in `<language>/<file>.ftl`. What a language lacks comes from `source`, the one they are written in.
    pub fn new(files: &'static Files, file: &str, source: &str) -> Self {
        let source: LanguageIdentifier = source.parse().expect("a language tag such as \"en\"");
        let words = Self {
            loader: FluentLanguageLoader::new(file, source.clone()),
            files,
            file: file.to_owned(),
            source,
        };
        words.show(&[]);
        words
    }

    /// Shows the first language in `wanted` that there are texts for, else the source.
    pub fn show(&self, wanted: &[String]) -> Language {
        if let Err(error) = i18n_embed::select(&self.loader, self.files, &with_aliases(wanted)) {
            eprintln!("{}: texts that do not load: {error}", self.file);
        }
        let shown = self.shown();
        // Marks keep a Latin name's order inside a sentence that reads from the right; others need none.
        self.loader.set_use_isolating(shown.right_to_left);
        shown
    }

    pub fn shown(&self) -> Language {
        let tag = self.loader.current_language().to_string();
        Language {
            right_to_left: right_to_left(&tag),
            tag,
        }
    }

    /// Each language there are texts for, and its own name for itself, which is its text `language-name`.
    pub fn languages(&self) -> Vec<(String, String)> {
        let languages = self.loader.available_languages(self.files);
        let mut languages: Vec<_> = languages
            .unwrap_or_default()
            .into_iter()
            .map(|language| (language.to_string(), self.named(&[language])))
            .collect();
        languages.sort();
        languages
    }

    /// The name of the language [`Words::show`] would show for these.
    pub fn name_of(&self, wanted: &[String]) -> String {
        self.named(&with_aliases(wanted))
    }

    fn named(&self, languages: &[LanguageIdentifier]) -> String {
        let loader = FluentLanguageLoader::new(&self.file, self.source.clone());
        let _ = i18n_embed::select(&loader, self.files, languages);
        loader.get("language-name")
    }

    /// What is wrong with the texts, for an app's test to find empty: what does not parse, what is there twice, and
    /// what the source has no such text or value for.
    pub fn problems(&self) -> Vec<String> {
        let ending = format!("/{}.ftl", self.file);
        let mut problems = Vec::new();
        let mut texts = BTreeMap::new();
        for name in self.files.filenames_iter() {
            let Some(language) = name.strip_suffix(&ending) else {
                continue;
            };
            for bytes in self.files.get_files(&name) {
                match std::str::from_utf8(&bytes) {
                    Ok(text) => {
                        let (values, wrong) = read(text);
                        problems.extend(wrong.into_iter().map(|wrong| format!("{name}: {wrong}")));
                        texts.insert(language.to_owned(), values);
                    }
                    Err(error) => problems.push(format!("{name}: {error}")),
                }
            }
        }
        let Some(source) = texts.remove(&self.source.to_string()) else {
            problems.push(format!("{}{ending} is missing", self.source));
            return problems;
        };
        for (language, texts) in &texts {
            for (key, values) in texts {
                let Some(known) = source.get(key) else {
                    problems.push(format!("{language}{ending}: the source has no {key}"));
                    continue;
                };
                for value in values.difference(known) {
                    problems.push(format!("{language}{ending}: {key} has no value ${value}"));
                }
            }
        }
        problems
    }
}

/// For `fl!`, which takes i18n-embed's own loader.
impl Deref for Words {
    type Target = FluentLanguageLoader;

    fn deref(&self) -> &FluentLanguageLoader {
        &self.loader
    }
}

/// The languages to show an app in, most wanted first: an environment variable's, for trying translations, then the
/// one chosen in the app, then the system's.
pub fn wanted(variable: &str, chosen: Option<&str>) -> Vec<String> {
    std::env::var(variable)
        .ok()
        .into_iter()
        .chain(chosen.map(str::to_owned))
        .chain(system())
        .collect()
}

/// The languages the person reads, as the system has them.
pub fn system() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// Whether a language is written from the right.
pub fn right_to_left(tag: &str) -> bool {
    let Ok(language) = tag.parse::<LanguageIdentifier>() else {
        return false;
    };
    match language.script {
        Some(script) => matches!(script.as_str(), "Arab" | "Hebr" | "Thaa" | "Nkoo" | "Syrc"),
        None => matches!(
            language.language.as_str(),
            "ar" | "ckb" | "dv" | "fa" | "he" | "ps" | "sd" | "ug" | "ur" | "yi"
        ),
    }
}

/// Text that must outlive the view that shows it, such as a placeholder iced borrows. Each is kept once.
pub fn lasting(text: String) -> &'static str {
    static KEPT: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = kept.get(text.as_str()) {
        return found;
    }
    let text: &'static str = text.leak();
    kept.insert(text);
    text
}

/// Systems call Norwegian `no`, and its texts are under `nb`.
fn with_aliases(tags: &[String]) -> Vec<LanguageIdentifier> {
    let mut languages = Vec::new();
    for tag in tags {
        let Ok(language) = tag.parse::<LanguageIdentifier>() else {
            continue;
        };
        let mut bokmal = language.clone();
        languages.push(language);
        if bokmal.language.as_str() == "no" {
            bokmal.language = "nb".parse().expect("a language");
            languages.push(bokmal);
        }
    }
    languages
}

/// Each text's key with the values it places, and what is wrong with the file.
fn read(text: &str) -> (BTreeMap<String, BTreeSet<String>>, Vec<String>) {
    let mut wrong = Vec::new();
    let file = fluent_syntax::parser::parse(text).unwrap_or_else(|(file, errors)| {
        for error in errors {
            let line = text[..error.pos.start].matches('\n').count() + 1;
            wrong.push(format!("line {line}: {error}"));
        }
        file
    });
    let mut texts = BTreeMap::new();
    for entry in &file.body {
        let Entry::Message(message) = entry else {
            continue;
        };
        let mut values = BTreeSet::new();
        for pattern in message
            .value
            .iter()
            .chain(message.attributes.iter().map(|attribute| &attribute.value))
        {
            in_pattern(pattern, &mut values);
        }
        if texts.insert(message.id.name.to_owned(), values).is_some() {
            wrong.push(format!("{} is there twice", message.id.name));
        }
    }
    (texts, wrong)
}

fn in_pattern(pattern: &Pattern<&str>, values: &mut BTreeSet<String>) {
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            in_expression(expression, values);
        }
    }
}

fn in_expression(expression: &Expression<&str>, values: &mut BTreeSet<String>) {
    match expression {
        Expression::Select { selector, variants } => {
            in_inline(selector, values);
            for variant in variants {
                in_pattern(&variant.value, values);
            }
        }
        Expression::Inline(inline) => in_inline(inline, values),
    }
}

fn in_inline(inline: &InlineExpression<&str>, values: &mut BTreeSet<String>) {
    let mut within = |arguments: &ast::CallArguments<&str>| {
        let named = arguments.named.iter().map(|argument| &argument.value);
        for inline in arguments.positional.iter().chain(named) {
            in_inline(inline, values);
        }
    };
    match inline {
        InlineExpression::FunctionReference { arguments, .. } => within(arguments),
        InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => within(arguments),
        InlineExpression::VariableReference { id } => {
            values.insert(id.name.to_owned());
        }
        InlineExpression::Placeable { expression } => in_expression(expression, values),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    static GOOD: BuiltIn = BuiltIn(&[
        (
            "en/app.ftl",
            "language-name = English\nhello = Hello, { $name }\nonly-source = Source",
        ),
        (
            "nb/app.ftl",
            "language-name = Norsk\nhello = Hei, { $name }",
        ),
        (
            "pt-BR/app.ftl",
            "language-name = Português\nhello = Olá, { $name }",
        ),
        (
            "he/app.ftl",
            "language-name = עברית\nhello = שלום, { $name }",
        ),
        (
            "ms/app.ftl",
            "language-name = Melayu\nhello = Helo, { $name }",
        ),
    ]);

    fn tags(tags: &[&str]) -> Vec<String> {
        tags.iter().map(|&tag| tag.to_owned()).collect()
    }

    #[test]
    fn the_first_language_there_are_texts_for_is_shown() {
        let words = Words::new(&GOOD, "app", "en");
        let hello = || words.get_args("hello", HashMap::from([("name", "Ada")]));
        assert_eq!(hello(), "Hello, Ada");
        for (wanted, shown, text) in [
            (&["en-US"][..], "en", "Hello, Ada"),
            (&["pt-BR", "en"], "pt-BR", "Olá, Ada"),
            (&["no"], "nb", "Hei, Ada"),
            (&["no-NO"], "nb", "Hei, Ada"),
            (&["C", "ja", "nb"], "nb", "Hei, Ada"),
            (&["ja"], "en", "Hello, Ada"),
            (&["ms"], "ms", "Helo, Ada"),
            (&["he-IL"], "he", "שלום, \u{2068}Ada\u{2069}"),
            (&["en"], "en", "Hello, Ada"),
        ] {
            let language = words.show(&tags(wanted));
            assert_eq!(language, words.shown());
            assert_eq!((language.tag.as_str(), hello().as_str()), (shown, text));
            assert_eq!(language.right_to_left, shown == "he");
            assert_eq!(words.get("only-source"), "Source");
        }
    }

    #[test]
    fn each_language_says_its_own_name() {
        let words = Words::new(&GOOD, "app", "en");
        let languages = words.languages();
        assert_eq!(languages.len(), 5);
        assert!(languages.contains(&("he".into(), "עברית".into())));
        assert_eq!(words.name_of(&tags(&["no"])), "Norsk");
        assert_eq!(words.name_of(&[]), "English");
        assert_eq!(words.shown().tag, "en");
    }

    #[test]
    fn problems_are_found() {
        assert!(Words::new(&GOOD, "app", "en").problems().is_empty());
        static BAD: BuiltIn = BuiltIn(&[
            (
                "en/app.ftl",
                "a = { $one }\nb = { $n ->\n    *[other] { NUMBER($two) }\n }",
            ),
            (
                "de/app.ftl",
                "a = { $one } { $other }\na = again\nc = none\nd =",
            ),
            ("de/other.ftl", "z ="),
            ("fr/app.ftl", "b = { $n ->\n    *[other] { $two }\n }"),
        ]);
        let problems = Words::new(&BAD, "app", "en").problems();
        for wanted in [
            "de/app.ftl: line 4:",
            "de/app.ftl: a is there twice",
            "de/app.ftl: the source has no c",
        ] {
            assert!(
                problems.iter().any(|problem| problem.starts_with(wanted)),
                "{wanted} in {problems:#?}"
            );
        }
        assert_eq!(problems.len(), 3, "{problems:#?}");
    }

    #[test]
    fn languages_from_the_right_are_known() {
        for tag in ["ar", "he-IL", "fa", "ur-PK", "az-Arab", "ckb"] {
            assert!(right_to_left(tag), "{tag}");
        }
        for tag in ["en", "ms", "az", "ar-Latn", "nonsense tag"] {
            assert!(!right_to_left(tag), "{tag}");
        }
    }

    #[test]
    fn a_lasting_text_is_kept_once() {
        let first = lasting("kept".to_owned());
        assert!(std::ptr::eq(first, lasting("kept".to_owned())));
    }
}
