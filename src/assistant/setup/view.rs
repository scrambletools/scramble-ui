use iced::widget::text::Wrapping;
use iced::widget::{container, space, text_input};
use iced::{Center, Element, Fill};
use scramble_control::chat::{
    CONTEXT_SIZES, DEFAULT_CONTEXT, HTTPS_ONLY, ModelInfo, Provider, example_model, key_page,
    server_page,
};

use super::super::known::label;
use super::super::texts::{apart, say, say_of};
use super::{Assistant, Event, Form, Found, Message, Model};
use crate::button::{Kind, Size, button, icon_button};
use crate::component::{Backdrop, section, text_field, tip};
use crate::font::{Type, aligned, styled};
use crate::settings::{error, note, switch_row};
use crate::{Icon, column, dir, dropdown, style};

/// A provider as its menu lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Named(Provider);

impl std::fmt::Display for Named {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&label(self.0))
    }
}

/// How much a model reads at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Context(u32);

impl std::fmt::Display for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let thousands = (self.0 / 1024).to_string();
        f.write_str(&say_of(
            "settings-context-size",
            &[("thousands", &thousands)],
        ))
    }
}

fn contexts<'a>(now: u32, picked: impl Fn(u32) -> Event + 'a) -> Element<'a, Event> {
    dropdown::pick(
        CONTEXT_SIZES.map(Context),
        Some(Context(now)),
        move |size| picked(size.0),
    )
    .size(Size::ExtraSmall)
    .into()
}

fn small<'a>(text: String) -> Element<'a, Event> {
    aligned(styled(text, Type::BodySmall).style(style::on_surface_variant))
}

fn faint<'a>(text: String) -> Element<'a, Event> {
    styled(text, Type::LabelLarge)
        .style(style::on_surface_variant)
        .into()
}

/// What takes the room, with buttons after it.
fn line<'a>(first: Element<'a, Event>, after: Vec<Element<'a, Event>>) -> Element<'a, Event> {
    let first = container(first)
        .width(Fill)
        .align_x(dir::horizontal_start());
    let mut line = crate::line![first].spacing(8).align_y(Center);
    for next in after {
        line = line.push(next);
    }
    line.into()
}

fn text_button<'a>(key: &str, pressed: impl Into<Option<Event>>) -> Element<'a, Event> {
    button(Kind::Text, say(key))
        .on_press_maybe(pressed.into())
        .into()
}

fn field<'a>(
    label: String,
    value: &'a str,
    typed: impl Fn(String) -> Event + 'a,
    entered: Event,
    secret: bool,
) -> Element<'a, Event> {
    let dress = move |input: text_input::TextInput<'a, Event>| {
        input.secure(secret).on_input(typed).on_submit(entered)
    };
    text_field(label, value, Backdrop::ContainerHigh, dress)
}

impl Assistant {
    /// The tab of the settings: the models, and adding one.
    pub fn view(&self) -> Element<'_, Message> {
        let mut models = column![note(say("settings-note"))].spacing(8);
        if let Some(wrong) = &self.error {
            models = models.push(error(wrong.clone()));
        }
        if self.models.is_empty() {
            models = models.push(note(say("settings-none")));
        }
        for model in &self.models {
            models = models.push(self.model_row(model));
        }
        let view = column![models, self.adding()].spacing(20);
        Element::from(view).map(Message)
    }

    fn model_row<'a>(&self, model: &'a Model) -> Element<'a, Event> {
        let provider = model.known().map_or_else(|| model.provider.clone(), label);
        let detail = match &model.address {
            Some(address) => format!("{provider} · {address}"),
            None => provider,
        };
        let context: Element<'_, Event> = if model.known().is_some_and(Provider::sets_context) {
            let now = model.context.unwrap_or(DEFAULT_CONTEXT);
            let sizes = contexts(now, |size| Event::ContextOf(model.id.clone(), size));
            tip(sizes, say("settings-context"))
        } else {
            space().into()
        };
        let using = if self.used() == Some(&model.id) {
            faint(say("settings-in-use"))
        } else {
            text_button("settings-use", Event::Use(model.id.clone()))
        };
        // One width, so that the menus before it line up.
        let using = container(using).width(72).align_x(Center).into();
        let remove = icon_button(Icon::Delete).on_press(Event::Remove(model.id.clone()));
        let names = column![
            styled(model.shown_name(), Type::BodyLarge),
            styled(detail, Type::BodyMedium).style(style::on_surface_variant),
        ];
        line(
            names.spacing(2).into(),
            vec![context, using, tip(remove, say("settings-remove"))],
        )
    }

    fn adding(&self) -> Element<'_, Event> {
        let form = &self.form;
        let provider = form.provider;
        let providers = dropdown::pick(
            Provider::ALL.map(Named),
            Some(Named(provider)),
            |Named(provider)| Event::Provider(provider),
        );
        let mut add = column![section(say("settings-add")), providers.width(Fill)].spacing(12);
        let reached = if provider.needs_key() {
            form.key_part()
        } else {
            form.server_part(self.app.name)
        };
        for part in reached {
            add = add.push(part);
        }
        if provider.sets_context() && matches!(form.found, Found::Models(..)) {
            let title = aligned(styled(say("settings-context"), Type::BodyLarge));
            let context = column![
                line(title, vec![contexts(form.context, Event::Context)]),
                small(say("settings-context-note")),
            ];
            add = add.push(context.spacing(4));
        }
        match &form.found {
            Found::Looking => add = add.push(note(say("settings-looking"))),
            Found::Failed(why) => add = add.push(error(why.clone())),
            Found::Models(_, found) if found.is_empty() => {
                let provider = label(provider);
                let none = say_of("settings-found-none", &[("provider", &provider)]);
                add = add.push(note(none));
            }
            Found::Models(address, found) => {
                for info in found {
                    for part in self.found_rows(info, address.as_deref()) {
                        add = add.push(part);
                    }
                }
            }
            Found::Nothing | Found::NoServer => {}
        }
        // A model the provider does not list, by its name.
        let reachable = match &form.found {
            Found::Models(..) => true,
            Found::NoServer | Found::Looking => false,
            Found::Nothing | Found::Failed(_) => {
                !provider.needs_key() || form.key_kept == Some(true)
            }
        };
        if reachable {
            let example = example_model(provider);
            let name = say_of("settings-model", &[("example", example)]);
            let added = Event::Add(form.typed.clone());
            let field = field(name, &form.typed, Event::Typed, added.clone(), false);
            let may = !form.typed.trim().is_empty() && form.may_add();
            let button = text_button("settings-add-button", may.then_some(added));
            add = add.push(line(field, vec![button]));
        }
        match &form.status {
            Some(Ok(done)) => add = add.push(note(done.clone())),
            Some(Err(why)) => add = add.push(error(why.clone())),
            None => {}
        }
        add.into()
    }

    /// A model the provider has, and why it could not be added.
    fn found_rows<'a>(
        &self,
        info: &'a ModelInfo,
        address: Option<&str>,
    ) -> Vec<Element<'a, Event>> {
        let form = &self.form;
        let provider = form.provider;
        // Ollama answers to a name with or without `:latest`.
        let bare = |id: &'a str| id.strip_suffix(":latest").unwrap_or(id);
        let added = self.models.iter().any(|model| {
            model.model.strip_suffix(":latest").unwrap_or(&model.model) == bare(&info.id)
                && model.known() == Some(provider)
                && (model.address.as_deref() == address
                    || model.address.is_none() && address == provider.default_address())
        });
        let local = !provider.needs_key();
        let detail: Vec<String> = [
            (true, None),
            (info.recommended, Some("settings-recommended")),
            (info.tools == Some(false), Some("settings-no-tools")),
            (
                local && info.tools == Some(true),
                Some("settings-uses-tools"),
            ),
            (local && info.vision == Some(true), Some("settings-sees")),
        ]
        .into_iter()
        .filter(|(shown, _)| *shown)
        .map(|(_, key)| key.map_or_else(|| apart(&info.id), say))
        .collect();
        let usable = info.tools != Some(false);
        let button = if added {
            faint(say("settings-added-tag"))
        } else if form.adding.as_deref() == Some(&info.id) {
            faint(say("settings-trying"))
        } else {
            let add = Event::Add(info.id.clone());
            button(Kind::Tonal, say("settings-add-button"))
                .on_press_maybe((usable && form.may_add()).then_some(add))
                .into()
        };
        let name = styled(info.name.clone(), Type::BodyLarge);
        let name = if usable {
            name
        } else {
            name.style(style::on_surface_variant)
        };
        let names = column![name, small(detail.join(" · "))].spacing(2);
        let mut rows = vec![line(names.into(), vec![button])];
        if let Some(failed) = form
            .failed
            .as_ref()
            .filter(|failed| failed.model == info.id)
        {
            let why = styled(failed.why.clone(), Type::BodySmall)
                .style(style::error_text)
                .wrapping(Wrapping::WordOrGlyph);
            let help = failed
                .page
                .map(|page| text_button("settings-fix-it", Event::Open(page)));
            rows.push(line(aligned(why), help.into_iter().collect()));
        }
        rows
    }
}

impl Form {
    fn key_part(&self) -> Vec<Element<'_, Event>> {
        let label = label(self.provider);
        let of = [("provider", label.as_str())];
        let mut parts = vec![switch_row(
            say_of("settings-agree", &of),
            say_of("settings-agree-note", &of),
            self.agreed,
            Event::Agree,
        )];
        if self.asks_for_key() {
            let key = field(
                say("settings-key"),
                &self.key,
                Event::Key,
                Event::UseKey,
                true,
            );
            let go = button(Kind::Filled, say("settings-use-key")).on_press(Event::UseKey);
            parts.push(line(key, vec![go.into()]));
            if let Some(page) = key_page(self.provider) {
                let get = text_button("settings-get-key", Event::Open(page));
                parts.push(line(small(say_of("settings-key-where", &of)), vec![get]));
            }
        } else if self.key_kept == Some(true) {
            let change = text_button("settings-change-key", Event::ChangeKey);
            parts.push(line(note(say_of("settings-key-kept", &of)), vec![change]));
        }
        parts
    }

    fn server_part(&self, app: &str) -> Vec<Element<'_, Event>> {
        let label = label(self.provider);
        let of = ("provider", label.as_str());
        let looking = matches!(self.found, Found::Looking);
        let found = looking || matches!(self.found, Found::Models(..));
        // A server found at the usual address needs no field.
        let shows_field = !found || !self.address.is_empty() || self.other_address;
        let mut parts = Vec::new();
        match &self.found {
            Found::Models(Some(address), _) => {
                let bare = address
                    .split_once("://")
                    .map_or(&**address, |(_, rest)| rest);
                let at = small(say_of("settings-found-at", &[of, ("address", bare)]));
                let buttons = if shows_field {
                    Vec::new()
                } else {
                    vec![
                        text_button("settings-other-address", Event::OtherAddress),
                        text_button("settings-look-again", Event::Search),
                    ]
                };
                parts.push(line(at, buttons));
            }
            Found::NoServer => {
                let values = [of, ("app", app)];
                parts.push(note(if HTTPS_ONLY {
                    say_of("settings-https", &values)
                } else {
                    say_of("settings-no-server", &values)
                }));
                if let Some(page) = server_page(self.provider) {
                    let get = button(Kind::Tonal, say_of("settings-get-server", &[of]));
                    parts.push(get.on_press(Event::Open(page)).into());
                }
            }
            _ => {}
        }
        if shows_field {
            let example = self.provider.example_address().unwrap_or_default();
            let name = say_of("settings-address", &[("example", example)]);
            let field = field(name, &self.address, Event::Address, Event::Search, false);
            let look = text_button("settings-look-again", (!looking).then_some(Event::Search));
            parts.push(line(field, vec![look]));
        }
        parts
    }
}
