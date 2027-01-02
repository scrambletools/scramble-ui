use std::collections::BTreeSet;

use iced::widget::text::Wrapping;
use iced::widget::{container, image, markdown, space, text_input};
use iced::{Center, ContentFit, Element, Fill, Theme};

use super::super::setup::Assistant;
use super::super::texts::say;
use super::{Entry, Event, Panel, PanelMessage, Place, State, picture};
use crate::button::{self, Kind, Size, button, icon_button};
use crate::component::{prompt_bar, scroll, tip, tool};
use crate::dropdown::{self, Entry as Item};
use crate::font::{TEXT, Type, aligned, styled};
use crate::mobile::{Enter, Field};
use crate::resize::on_left_edge;
use crate::settings::error;
use crate::{Icon, Scheme, column, dir, enter, icon, labels, row, shape, style};

/// How much of a long thought shows while the model thinks.
const THOUGHT: usize = 600;

impl Panel {
    /// `question` is what the empty field says, such as "Ask about this file".
    pub fn view<'a>(
        &'a self,
        assistant: &'a Assistant,
        question: &str,
        place: Place,
        theme: &Theme,
    ) -> Element<'a, PanelMessage> {
        let header = row![
            crate::spoken::heading(styled(say("title"), Type::TitleLarge)),
            space::horizontal(),
            tool(
                Icon::EditSquare,
                say("new-chat"),
                (!self.entries.is_empty()).then_some(Event::NewChat),
            ),
            tool(Icon::Close, labels::get().close, Some(Event::Close)),
        ]
        .spacing(4)
        .align_y(Center)
        .padding(dir::padding(12.0, 12.0, 4.0, 24.0));

        let mut entries = column![].spacing(12);
        for (at, entry) in self.entries.iter().enumerate() {
            entries = entries.push(entry.view(at, theme));
        }
        let thinks = matches!(
            self.entries.last(),
            Some(Entry::Thought { done: false, .. })
        );
        if self.busy && !self.running && !thinks {
            entries = entries.push(faint(say("thinking"), Type::BodySmall));
        }
        let entries = scroll(container(entries).padding([12, 24]))
            .anchor_bottom()
            .height(Fill);

        let models = container(self.models(assistant));
        let models = models.padding(dir::padding(0.0, 16.0, 16.0, 24.0));
        let panel = column![header, entries, self.field(assistant, question), models];
        let (width, enters): (_, fn(_) -> _) = match place {
            Place::Beside => (self.width.value.into(), enter::from_right),
            Place::Below => (Fill, enter::from_below),
        };
        let panel = container(panel)
            .width(width)
            .height(Fill)
            .style(style::chrome);
        let panel = match place {
            Place::Beside => on_left_edge(panel, Event::Drag),
            Place::Below => panel.into(),
        };
        enters(panel).map(PanelMessage)
    }

    fn field<'a>(&'a self, assistant: &Assistant, question: &str) -> Element<'a, Event> {
        let (glyph, name, pressed) = if self.busy {
            (Icon::Stop, say("stop"), Some(Event::Stop))
        } else {
            let ready = !self.input.trim().is_empty() && !assistant.models().is_empty();
            (Icon::ArrowUpward, say("send"), ready.then_some(Event::Send))
        };
        let send = icon_button(glyph)
            .size(Size::ExtraSmall)
            .on_press_maybe(pressed);
        let input = text_input(question, &self.input)
            .align_x(dir::input_align(&self.input))
            .id(self.input_id.clone())
            .on_input(Event::Input)
            .on_submit(Event::Send);
        let bar = prompt_bar(tip(send, name), input, Fill);
        container(Field::new(bar).enter(Enter::Send))
            .padding(dir::padding(8.0, 16.0, 8.0, 24.0))
            .into()
    }

    /// The model in use, over a menu of them all by who runs them.
    fn models<'a>(&'a self, assistant: &'a Assistant) -> Element<'a, Event> {
        let models = assistant.models();
        let Some(chosen) = self.model(assistant) else {
            let add = button(Kind::Tonal, say("open-settings")).on_press(Event::Settings);
            return column![faint(say("add-model"), Type::BodyMedium), add]
                .spacing(8)
                .into();
        };
        let mut items = Vec::new();
        let mut listed = BTreeSet::new();
        for first in models {
            let server = (&first.provider, &first.address);
            if !listed.insert(server) {
                continue;
            }
            items.push(Item::heading(first.server()));
            for model in models
                .iter()
                .filter(|model| (&model.provider, &model.address) == server)
            {
                let mut name = model.shown_name();
                let same = models.iter().filter(|other| other.shown_name() == name);
                if same.count() > 1 {
                    name = format!("{name} ({})", model.model);
                }
                let item = Item::item(name, Event::Model(model.id.clone()));
                items.push(item.checked(model.id == chosen.id));
            }
        }
        items.push(Item::divider());
        items.push(Item::item(say("add-another"), Event::Settings).icon(Icon::Settings));
        dropdown::menu(chosen.shown_name(), items)
            .detail(chosen.server())
            .text(Type::BodyLarge)
            .size(Size::Medium)
            .width(Fill)
            .open(self.menu_open, Event::Menu)
            .into()
    }
}

fn faint<'a>(text: String, size: Type) -> Element<'a, Event> {
    aligned(
        styled(text, size)
            .style(style::on_surface_variant)
            .wrapping(Wrapping::WordOrGlyph),
    )
}

impl Entry {
    fn view<'a>(&'a self, at: usize, theme: &Theme) -> Element<'a, Event> {
        match self {
            Entry::Thought { text, done, open } => thought(text, *done, *open, at),
            Entry::User(said) => {
                let said = styled(&**said, Type::BodyMedium).wrapping(Wrapping::WordOrGlyph);
                container(container(said).padding([8, 12]).style(bubble))
                    .width(Fill)
                    .align_x(dir::horizontal_end())
                    .into()
            }
            Entry::Reply(reply) => {
                markdown::view(reply.items(), markdown_settings(theme)).map(Event::Link)
            }
            Entry::Tool {
                title,
                state,
                picture,
                ..
            } => tool_line(title, state, picture.as_ref()),
            Entry::Note(note) => faint(note.clone(), Type::BodySmall),
            Entry::Problem(why) => error(why.clone()),
        }
    }
}

/// Folded away once the model replies.
fn thought(text: &str, done: bool, open: bool, at: usize) -> Element<'_, Event> {
    let shown = open || !done;
    let glyph = if shown {
        Icon::ExpandLess
    } else {
        Icon::ExpandMore
    };
    let name = say(if done { "thoughts" } else { "thinking" });
    let header = row![
        icon(glyph, 16.0).style(style::on_surface_variant),
        styled(name, Type::LabelMedium).style(style::on_surface_variant),
    ];
    let header = button::custom(Kind::Row, header.spacing(6).align_y(Center));
    let mut lines = column![header.height(28.0).on_press(Event::Unfold(at))].spacing(4);
    if shown {
        let text = if done { text } else { tail(text, THOUGHT) };
        let text = faint(text.trim().to_owned(), Type::BodySmall);
        lines = lines.push(container(text).padding(dir::padding(0.0, 0.0, 0.0, 22.0)));
    }
    lines.into()
}

fn tool_line<'a>(
    title: &'a str,
    state: &State,
    shown: Option<&image::Handle>,
) -> Element<'a, Event> {
    let failed = matches!(state, State::Failed(_));
    let color = if failed {
        style::error_text
    } else {
        style::on_surface_variant
    };
    let glyph = match state {
        State::Waiting | State::Running => Icon::Circle,
        State::Done => Icon::Check,
        State::Failed(_) => Icon::Error,
    };
    let title = styled(title, Type::LabelLarge).style(style::on_surface_variant);
    let title = row![icon(glyph, 16.0).style(color), aligned(title)];
    let mut line = column![title.spacing(8).align_y(Center)].spacing(6);
    let note = match state {
        State::Running => Some(say("running")),
        State::Failed(why) => Some(why.clone()),
        State::Waiting | State::Done => None,
    };
    if let Some(note) = note {
        let note = styled(note, Type::BodySmall).style(color);
        line = line.push(aligned(note.wrapping(Wrapping::WordOrGlyph)));
    }
    if let Some(shown) = shown {
        line = line.push(image(shown.clone()).content_fit(ContentFit::ScaleDown));
    }
    container(line).max_width(picture::WIDTH).into()
}

fn bubble(theme: &Theme) -> container::Style {
    let scheme = Scheme::of(theme);
    container::Style {
        background: Some(scheme.surface_container_highest.into()),
        text_color: Some(scheme.on_surface),
        border: iced::border::rounded(shape::LARGE),
        ..container::Style::default()
    }
}

fn markdown_settings(theme: &Theme) -> markdown::Settings {
    let scheme = Scheme::of(theme);
    let style = markdown::Style {
        font: TEXT,
        inline_code_highlight: iced::advanced::text::Highlight {
            background: scheme.surface_container_highest.into(),
            border: iced::border::rounded(shape::EXTRA_SMALL),
        },
        inline_code_color: scheme.on_surface,
        link_color: scheme.primary,
        ..markdown::Style::from(theme)
    };
    markdown::Settings::with_text_size(14.0, style)
}

/// The last `chars` characters of `text`, from a word's start.
fn tail(text: &str, chars: usize) -> &str {
    let count = text.chars().count();
    if count <= chars {
        return text;
    }
    let from = text.char_indices().nth(count - chars);
    let rest = &text[from.map_or(0, |(at, _)| at)..];
    rest.find(char::is_whitespace)
        .map_or(rest, |space| &rest[space..])
}
