//! The models an app may use, and adding one.

#[cfg(test)]
pub(super) mod tests;
mod view;

use std::path::PathBuf;

use iced::{Subscription, Task};
use scramble_control::chat::{
    self, DEFAULT_CONTEXT, ModelInfo, Problem, Provider, billing_page, friendly_name, key_page,
};

use super::keys::App;
use super::known::label;
use super::texts::{problem, say, say_of};
use super::{Model, adopt, change, changes, load, on_thread, unused_id};
use crate::desktop::open_uri;

/// An app's models, for its panels, and the tab of its settings that adds them.
pub struct Assistant {
    pub(super) app: App,
    file: Option<PathBuf>,
    models: Vec<Model>,
    used: Option<String>,
    form: Form,
    /// The shared file could not be read or written.
    error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Message(Event);

#[derive(Debug, Clone)]
enum Event {
    Loaded(Result<Vec<Model>, String>),
    Provider(Provider),
    Key(String),
    UseKey,
    ChangeKey,
    Agree(bool),
    Address(String),
    OtherAddress,
    Search,
    /// The provider's key, asked for by the search of this number.
    KeyFound(u64, Result<Option<String>, String>),
    Searched(u64, Search),
    Typed(String),
    Add(String),
    Tried(Box<Model>, Result<(), Problem>),
    /// How much the model being added reads at once.
    Context(u32),
    ContextOf(String, u32),
    Use(String),
    Remove(String),
    KeysChanged(Result<(), String>),
    Open(&'static str),
    Nothing,
}

#[derive(Debug, Clone)]
struct Search {
    /// Where a server answered.
    address: Option<String>,
    /// The key that was typed for it.
    key: Option<String>,
    models: Result<Vec<ModelInfo>, Problem>,
}

#[derive(Debug, Clone, Default)]
enum Found {
    #[default]
    Nothing,
    Looking,
    Models(Option<String>, Vec<ModelInfo>),
    NoServer,
    Failed(String),
}

/// Why a model was not added, and a page that helps.
#[derive(Debug, Clone)]
struct Failure {
    model: String,
    why: String,
    page: Option<&'static str>,
}

/// The model being added.
#[derive(Debug, Clone)]
struct Form {
    provider: Provider,
    key: String,
    /// Whether the keychain has the provider's key; `None` until it answers.
    key_kept: Option<bool>,
    changing_key: bool,
    address: String,
    other_address: bool,
    found: Found,
    typed: String,
    context: u32,
    /// The model being tried.
    adding: Option<String>,
    failed: Option<Failure>,
    status: Option<Result<String, String>>,
    /// The person lets the app send what a provider's models need.
    agreed: bool,
    /// Counts the searches, so that an old one's answer is dropped.
    search: u64,
}

impl Form {
    fn new(provider: Provider) -> Self {
        Self {
            provider,
            key: String::new(),
            key_kept: None,
            changing_key: false,
            address: String::new(),
            other_address: false,
            found: Found::Nothing,
            typed: String::new(),
            context: DEFAULT_CONTEXT,
            adding: None,
            failed: None,
            status: None,
            agreed: false,
            search: 0,
        }
    }

    fn asks_for_key(&self) -> bool {
        self.provider.needs_key() && (self.key_kept == Some(false) || self.changing_key)
    }

    fn may_add(&self) -> bool {
        self.adding.is_none() && (self.agreed || !self.provider.needs_key())
    }

    fn typed_address(&self) -> Option<String> {
        Some(self.address.trim().to_owned()).filter(|address| !address.is_empty())
    }
}

/// A phone runs no server.
const FIRST: Provider = if cfg!(any(target_os = "android", target_os = "ios")) {
    Provider::Anthropic
} else {
    Provider::Ollama
};

fn off_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    event: impl FnOnce(Option<T>) -> Event + Send + 'static,
) -> Task<Message> {
    Task::perform(on_thread(work), |done| Message(event(done)))
}

fn stopped() -> String {
    "The keychain stopped.".to_owned()
}

fn list(provider: Provider, key: Option<String>, typed: bool, search: u64) -> Task<Message> {
    off_thread(
        move || Search {
            address: None,
            models: chat::list(provider, key.as_deref(), None),
            key: key.filter(|_| typed),
        },
        move |found| searched(search, found),
    )
}

fn searched(search: u64, found: Option<Search>) -> Event {
    let stopped = || Search {
        address: None,
        key: None,
        models: Err(Problem::Other("The search stopped.".to_owned())),
    };
    Event::Searched(search, found.unwrap_or_else(stopped))
}

impl Assistant {
    /// The models in `file`, from [`super::file`], of which the app uses the one with the id `used`.
    pub fn new(app: App, file: Option<PathBuf>, used: Option<String>) -> Self {
        let loaded = file.as_deref().map_or(Ok(Vec::new()), load);
        let (models, error) = match loaded {
            Ok(models) => (models, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        Self {
            app,
            file,
            models,
            used,
            form: Form::new(FIRST),
            error,
        }
    }

    pub fn models(&self) -> &[Model] {
        &self.models
    }

    /// The id of the model in use, which the app keeps in its settings. It may change with each message.
    pub fn used(&self) -> Option<&str> {
        self.used.as_deref()
    }

    pub fn choose(&mut self, id: impl Into<String>) {
        self.used = Some(id.into());
    }

    /// Moves models the app kept in its own settings to where the apps share them, with their keys.
    pub fn adopt(&mut self, own: Vec<Model>) -> Result<Task<Message>, String> {
        let Some(file) = self.file.as_deref().filter(|_| !own.is_empty()) else {
            return Ok(Task::none());
        };
        let ids = adopt(file, own.clone())?;
        self.models = load(file)?;
        if let Some(used) = &mut self.used
            && let Some((_, id)) = ids.iter().find(|(old, _)| old == used)
        {
            id.clone_into(used);
        }
        self.keep_used();
        let app = self.app;
        Ok(off_thread(
            move || app.move_keys(&own, ids),
            |moved| Event::KeysChanged(moved.unwrap_or_else(|| Err(stopped()))),
        ))
    }

    /// What another app changes in the models.
    pub fn subscription(&self) -> Subscription<Message> {
        self.file.clone().map_or_else(Subscription::none, |file| {
            Subscription::run_with(file, |file| changes(file.clone()))
                .map(|models| Message(Event::Loaded(models)))
        })
    }

    /// Looks for models to add. Call it as the tab comes up.
    pub fn shown(&mut self) -> Task<Message> {
        if matches!(self.form.found, Found::Nothing) && self.form.key_kept.is_none() {
            self.search()
        } else {
            Task::none()
        }
    }

    /// The model with this id, else the one in use.
    pub(super) fn model(&self, id: Option<&str>) -> Option<&Model> {
        let find = |id: &str| self.models.iter().find(|model| model.id == id);
        id.and_then(find)
            .or_else(|| self.used().and_then(find))
            .or_else(|| self.models.first())
    }

    fn change<T>(&mut self, edit: impl FnOnce(&mut Vec<Model>) -> T) -> Option<T> {
        match change(self.file.as_deref()?, edit) {
            Ok((models, given)) => {
                self.models = models;
                self.error = None;
                Some(given)
            }
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    fn keep_used(&mut self) {
        self.used = self.model(None).map(|model| model.id.clone());
    }

    fn search(&mut self) -> Task<Message> {
        let form = &mut self.form;
        form.search += 1;
        form.status = None;
        let (search, provider, app) = (form.search, form.provider, self.app);
        if provider.needs_key() {
            let key = form.key.trim();
            if form.asks_for_key() && !key.is_empty() {
                let key = key.to_owned();
                form.found = Found::Looking;
                return list(provider, Some(key), true, search);
            }
            form.key_kept = None;
            form.found = Found::Nothing;
            return off_thread(
                move || app.kept(provider),
                move |key| Event::KeyFound(search, key.unwrap_or_else(|| Err(stopped()))),
            );
        }
        form.found = Found::Looking;
        let address = form.typed_address();
        off_thread(
            move || {
                let address = chat::find_server(provider, address.as_deref());
                let models = match &address {
                    Some(address) => chat::list(provider, None, Some(address)),
                    None => Err(Problem::Unreachable),
                };
                Search {
                    address,
                    key: None,
                    models,
                }
            },
            move |found| searched(search, found),
        )
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let form = &mut self.form;
        match message.0 {
            Event::Loaded(Ok(models)) => {
                self.models = models;
                self.error = None;
                self.keep_used();
            }
            Event::Loaded(Err(error)) => self.error = Some(error),
            Event::Provider(provider) => {
                let known = |model: &Model| model.known() == Some(provider);
                *form = Form {
                    agreed: self.models.iter().any(known),
                    search: form.search,
                    ..Form::new(provider)
                };
                return self.search();
            }
            Event::Key(key) => form.key = key,
            Event::UseKey => {
                if form.key.trim().is_empty() {
                    form.status = Some(Err(say("settings-key-needed")));
                } else {
                    return self.search();
                }
            }
            Event::ChangeKey => {
                form.changing_key = true;
                form.key.clear();
                form.found = Found::Nothing;
            }
            Event::Agree(agreed) => form.agreed = agreed,
            Event::Address(address) => form.address = address,
            Event::OtherAddress => form.other_address = true,
            Event::Search => return self.search(),
            Event::KeyFound(search, key) if search == form.search => match key {
                Ok(Some(key)) => {
                    form.key_kept = Some(true);
                    form.found = Found::Looking;
                    return list(form.provider, Some(key), false, search);
                }
                Ok(None) => form.key_kept = Some(false),
                Err(error) => {
                    form.key_kept = Some(false);
                    form.status = Some(Err(say_of("settings-key-failed", &[("error", &error)])));
                }
            },
            Event::Searched(search, found) if search == form.search => return self.found(found),
            Event::KeyFound(..) | Event::Searched(..) => {}
            Event::Typed(name) => form.typed = name,
            Event::Add(id) => return self.add(id.trim()),
            Event::Tried(model, result) => self.tried(*model, result),
            Event::Context(context) => form.context = context,
            Event::ContextOf(id, context) => {
                self.change(|models| {
                    for model in models.iter_mut().filter(|model| model.id == id) {
                        model.context = Some(context);
                    }
                });
            }
            Event::Use(id) => self.used = Some(id),
            Event::Remove(id) => return self.remove(&id),
            Event::KeysChanged(Err(error)) => {
                form.status = Some(Err(say_of("settings-key-failed", &[("error", &error)])));
            }
            Event::Open(page) => {
                return Task::perform(open_uri(page.to_owned()), |_| Message(Event::Nothing));
            }
            Event::KeysChanged(Ok(())) | Event::Nothing => {}
        }
        Task::none()
    }

    fn found(&mut self, search: Search) -> Task<Message> {
        let (app, form) = (self.app, &mut self.form);
        let provider = form.provider;
        // An address that did not answer goes.
        if let (Ok(_), Some(found), Some(typed)) =
            (&search.models, &search.address, form.typed_address())
            && typed.trim_end_matches('/') != found
        {
            form.address.clear();
        }
        form.found = match search.models {
            Ok(models) => Found::Models(search.address, models),
            Err(Problem::Unreachable) if !provider.needs_key() => Found::NoServer,
            Err(Problem::Key) => {
                let provider = label(provider);
                Found::Failed(say_of("settings-key-refused", &[("provider", &provider)]))
            }
            Err(why) => Found::Failed(problem(&why, provider, &label(provider), app.name)),
        };
        // A key is kept once it has worked.
        if let (Some(key), Found::Models(..)) = (search.key, &form.found) {
            form.key_kept = Some(true);
            form.changing_key = false;
            form.key.clear();
            return off_thread(
                move || app.keep(provider, &key),
                |kept| Event::KeysChanged(kept.unwrap_or_else(|| Err(stopped()))),
            );
        }
        Task::none()
    }

    /// Tries the model called `id`, which adds it if it answers.
    fn add(&mut self, id: &str) -> Task<Message> {
        let (app, form) = (self.app, &mut self.form);
        if id.is_empty() || !form.may_add() {
            return Task::none();
        }
        let provider = form.provider;
        let (address, info) = match &form.found {
            Found::Models(address, models) => (
                address.clone(),
                models.iter().find(|model| model.id == id).cloned(),
            ),
            _ => (form.typed_address(), None),
        };
        let usual = provider.default_address();
        let model = Model {
            id: format!("{}-{id}", provider.id()),
            provider: provider.id().to_owned(),
            model: id.to_owned(),
            address: address.filter(|address| Some(address.as_str()) != usual),
            context: provider.sets_context().then_some(form.context),
            vision: info.as_ref().and_then(|info| info.vision),
            name: info
                .map(|info| info.name)
                .filter(|name| *name != friendly_name(provider, id)),
            other: toml::Table::new(),
        };
        form.adding = Some(id.to_owned());
        form.failed = None;
        form.status = None;
        let tried = model.clone();
        off_thread(
            move || {
                let key = app.key_of(&tried).map_err(Problem::Other)?;
                let choice = tried.choice().ok_or(Problem::NoSuchModel)?;
                chat::test(&choice, key.as_deref())
            },
            move |result| {
                let stopped = || Err(Problem::Other("The test stopped.".to_owned()));
                Event::Tried(Box::new(model), result.unwrap_or_else(stopped))
            },
        )
    }

    fn tried(&mut self, model: Model, result: Result<(), Problem>) {
        let (app, form) = (self.app, &mut self.form);
        form.adding = None;
        if let Err(why) = result {
            let provider = model.known().unwrap_or(form.provider);
            let page = match why {
                Problem::NoCredit => billing_page(provider),
                Problem::Key => key_page(provider),
                _ => None,
            };
            let why = problem(&why, provider, &model.model, app.name);
            let listed = matches!(&form.found, Found::Models(_, models)
                if models.iter().any(|info| info.id == model.model));
            if listed {
                form.failed = Some(Failure {
                    model: model.model,
                    why,
                    page,
                });
            } else {
                form.status = Some(Err(why));
            }
            return;
        }
        let name = model.shown_name();
        let added = self.change(|models| {
            let id = unused_id(models, &model.id);
            models.push(Model { id, ..model });
        });
        if added.is_some() {
            self.form.typed.clear();
            self.form.status = Some(Ok(say_of("settings-added", &[("model", &name)])));
            self.keep_used();
        }
    }

    fn remove(&mut self, id: &str) -> Task<Message> {
        let removed = self.change(|models| {
            let at = models.iter().position(|model| model.id == id)?;
            let removed = models.remove(at);
            let needed = models.iter().any(|model| {
                model.provider == removed.provider && model.address == removed.address
            });
            Some((removed, needed))
        });
        let Some((removed, needed)) = removed.flatten() else {
            return Task::none();
        };
        self.keep_used();
        let app = self.app;
        off_thread(
            move || app.forget(&removed, needed),
            |forgotten| Event::KeysChanged(forgotten.unwrap_or_else(|| Err(stopped()))),
        )
    }
}
