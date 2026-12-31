//! The assistant beside a word that its one tool changes: assistant [MODELS]

use std::path::PathBuf;

use iced::widget::{container, responsive};
use iced::{Element, Fill, Subscription, Task, Theme};
use scramble_control::chat::ToolSpec;
use scramble_control::{Call, Output};
use scramble_ui::assistant::{self, App, Ask, Assistant, Host, Panel, PanelMessage, Place};
use scramble_ui::button::{Kind, button};
use scramble_ui::component::scroll;
use scramble_ui::system::secrets::Secrets;
use scramble_ui::{Type, column, font, row, scheme, styled};
use serde_json::json;

const APP: App = App {
    name: "sample",
    secrets: Secrets {
        service: assistant::keychain_service(false),
        key: "sample",
        file: "keys",
    },
    old_secrets: None,
};

struct Sample {
    word: String,
    in_settings: bool,
    assistant: Assistant,
    panel: Panel,
    theme: Theme,
}

#[derive(Debug, Clone)]
enum Message {
    Assistant(assistant::Message),
    Panel(PanelMessage),
    TogglePanel,
    ToggleSettings,
}

/// What the window shows, for the model.
struct Window<'a>(&'a str);

impl Host for Window<'_> {
    fn instructions(&self) -> String {
        "You help with an app that shows one word. Answer briefly.".to_owned()
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "show".to_owned(),
            description: "Shows a word.".to_owned(),
            schema: json!({ "type": "object", "properties": { "word": { "type": "string" } } }),
        }]
    }

    fn title(&self, _: &str) -> String {
        "Show a word".to_owned()
    }

    fn before_them(&self) -> Option<String> {
        Some(format!("the word {}", self.0))
    }
}

impl Sample {
    fn new() -> Self {
        let models = std::env::args_os().nth(1).map(PathBuf::from);
        let dark = std::env::var_os("SAMPLE_DARK").is_some();
        Self {
            word: "Hello".to_owned(),
            in_settings: false,
            assistant: Assistant::new(APP, models.or_else(|| assistant::file(false)), None),
            panel: Panel::default(),
            theme: scheme::theme("sample".to_owned(), scheme::DEFAULT_SEED, dark),
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // An app keeps `self.assistant.used()` in its settings when it changed.
            Message::Assistant(message) => self.assistant.update(message).map(Message::Assistant),
            Message::Panel(message) => {
                let window = Window(&self.word);
                let (task, ask) = self.panel.update(message, &self.assistant, &window);
                let task = task.map(Message::Panel);
                match ask {
                    Some(Ask::Run(call, _)) => self.run_tool(&call),
                    Some(Ask::Use(id)) => self.assistant.choose(id),
                    Some(Ask::Settings) => return task.chain(self.show_settings(true)),
                    Some(Ask::Close) => self.panel.open = false,
                    None => {}
                }
                task
            }
            Message::TogglePanel => {
                self.panel.open = !self.panel.open;
                self.panel.focus()
            }
            Message::ToggleSettings => self.show_settings(!self.in_settings),
        }
    }

    fn show_settings(&mut self, show: bool) -> Task<Message> {
        self.in_settings = show;
        if show {
            self.assistant.shown().map(Message::Assistant)
        } else {
            Task::none()
        }
    }

    fn run_tool(&mut self, call: &Call) {
        if let Some(word) = call.params["arguments"]["word"].as_str() {
            word.clone_into(&mut self.word);
        }
        call.reply(Ok(Output::Text("It is shown.".to_owned()).into_result()));
    }

    fn view(&self) -> Element<'_, Message> {
        responsive(|size| {
            if !self.panel.open {
                self.page()
            } else if size.width < 600.0 {
                self.panel(Place::Below)
            } else {
                row![self.page(), self.panel(Place::Beside)].into()
            }
        })
        .into()
    }

    fn page(&self) -> Element<'_, Message> {
        let buttons = row![
            button(Kind::Text, "Assistant").on_press(Message::TogglePanel),
            button(Kind::Text, "Settings").on_press(Message::ToggleSettings),
        ];
        let page: Element<'_, Message> = if self.in_settings {
            let settings = self.assistant.view().map(Message::Assistant);
            scroll(container(settings).padding(24)).height(Fill).into()
        } else {
            container(styled(self.word.as_str(), Type::DisplaySmall))
                .center(Fill)
                .into()
        };
        column![buttons, page].width(Fill).into()
    }

    fn panel(&self, place: Place) -> Element<'_, Message> {
        let question = "Ask about the word";
        let panel = self
            .panel
            .view(&self.assistant, question, place, &self.theme);
        panel.map(Message::Panel)
    }

    fn subscription(&self) -> Subscription<Message> {
        self.assistant.subscription().map(Message::Assistant)
    }
}

fn main() -> iced::Result {
    if let Ok(language) = std::env::var("SAMPLE_LANG") {
        scramble_ui::set_language(&language);
    }
    iced::application(Sample::new, Sample::update, Sample::view)
        .settings(iced::Settings {
            fonts: font::files().collect(),
            default_font: font::TEXT,
            ..iced::Settings::default()
        })
        .theme(|sample: &Sample| sample.theme.clone())
        .subscription(Sample::subscription)
        .run()
}
