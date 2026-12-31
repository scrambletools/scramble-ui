//! A window's chat with a model. The model's tool calls run one at a time through the app.

mod picture;
#[cfg(test)]
mod tests;
mod view;

use std::collections::VecDeque;

use iced::Task;
use iced::futures::channel::{mpsc, oneshot};
use iced::widget::{Id, image, markdown, operation};
use scramble_control::chat::{self, Chat, ModelChoice, ToolCall, ToolResult, ToolSpec};
use scramble_control::{Call, Error, Part, code};
use serde_json::{Value, json};

use super::setup::Assistant;
use super::texts::{problem, say, say_of};
use super::{Model, on_thread};
use crate::desktop::open_uri;
use crate::resize::{Drag, Width};

/// What the panel asks the app about the window it is in.
pub trait Host {
    /// What the model is told of the app, its tools and the window.
    fn instructions(&self) -> String;

    fn tools(&self) -> Vec<ToolSpec>;

    /// What the panel calls a tool.
    fn title(&self, tool: &str) -> String;

    /// What the person has before them, which the model is told with their message.
    fn before_them(&self) -> Option<String> {
        None
    }
}

/// What the app is to do.
#[derive(Debug)]
pub enum Ask {
    /// Run the tool that this `tools/call` names, for the model of this name.
    Run(Call, String),
    /// [`Assistant::choose`] the model with this id, and keep it in the settings.
    Use(String),
    /// Open the settings at the assistant's tab.
    Settings,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// On the window's right.
    Beside,
    /// From the window's bottom, over its width, as on a phone.
    Below,
}

#[derive(Debug, Clone)]
pub struct PanelMessage(Event);

#[derive(Debug, Clone)]
enum Event {
    Input(String),
    Send,
    Stop,
    NewChat,
    Model(String),
    Menu(bool),
    /// The key of the model with this id, for the chat of this number.
    Key(u64, String, Result<Option<String>, String>),
    Chat(u64, chat::Event),
    /// What a tool answered, in the chat and the turn of these numbers.
    Tool(u64, u64, ToolResult, Option<image::Handle>),
    Link(String),
    Unfold(usize),
    Settings,
    Close,
    Drag(Drag),
    Nothing,
}

enum Entry {
    User(String),
    Thought {
        text: String,
        done: bool,
        open: bool,
    },
    Reply(Box<markdown::Content>),
    Tool {
        id: String,
        title: String,
        state: State,
        picture: Option<image::Handle>,
    },
    Note(String),
    Problem(String),
}

/// The id of the line that shows the chat being summarized.
const COMPACTING: &str = "compacting";

#[derive(Debug, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    Done,
    Failed(String),
}

/// Keep it while it is closed, so that the chat goes on.
pub struct Panel {
    pub open: bool,
    menu_open: bool,
    input_id: Id,
    entries: Vec<Entry>,
    input: String,
    chat: Option<Chat>,
    /// The chat's model, by its id.
    model: Option<String>,
    /// The model as the chat knows it.
    told: Option<ModelChoice>,
    /// Counts the chats, so that an old one is not heard.
    number: u64,
    /// Counts the turns stopped, so that their tools' answers are dropped.
    turn: u64,
    busy: bool,
    /// What the person said that waits for the model's key.
    unsent: Option<String>,
    calls: VecDeque<ToolCall>,
    results: Vec<ToolResult>,
    running: bool,
    width: Width,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            open: false,
            menu_open: false,
            input_id: Id::unique(),
            entries: Vec::new(),
            input: String::new(),
            chat: None,
            model: None,
            told: None,
            number: 0,
            turn: 0,
            busy: false,
            unsent: None,
            calls: VecDeque::new(),
            results: Vec::new(),
            running: false,
            width: Width::new(380.0, 320.0, 640.0),
        }
    }
}

/// What goes on after a message.
type Then = (Task<PanelMessage>, Option<Ask>);

fn nothing() -> Then {
    (Task::none(), None)
}

impl Panel {
    /// Goes to the field. On a phone that brings up the keyboard, which covers the chat.
    pub fn focus<T: Send + 'static>(&self) -> Task<T> {
        operation::focus(self.input_id.clone())
    }

    /// How wide it is beside the window's content.
    pub fn width(&self) -> f32 {
        self.width.value
    }

    pub fn update(
        &mut self,
        message: PanelMessage,
        assistant: &Assistant,
        host: &impl Host,
    ) -> (Task<PanelMessage>, Option<Ask>) {
        match message.0 {
            Event::Input(text) => self.input = text,
            Event::Send => return (self.send(assistant, host), None),
            Event::Stop => self.stop(),
            Event::NewChat => {
                *self = Self {
                    open: self.open,
                    input_id: self.input_id.clone(),
                    model: self.model.take(),
                    number: self.number + 1,
                    width: self.width,
                    ..Self::default()
                };
                return (self.focus(), None);
            }
            Event::Menu(open) => self.menu_open = open,
            Event::Model(id) => {
                self.menu_open = false;
                let before = self.model(assistant).map(|model| model.id.clone());
                self.model = Some(id.clone());
                if before.as_ref() != Some(&id) {
                    return (self.switch(assistant), Some(Ask::Use(id)));
                }
            }
            Event::Key(number, id, key) if number == self.number => {
                return (self.talk(&id, key, assistant, host), None);
            }
            Event::Chat(number, event) if number == self.number => {
                return self.heard(event, assistant, host);
            }
            Event::Tool(number, turn, result, picture)
                if (number, turn) == (self.number, self.turn) =>
            {
                return self.answered(result, picture, assistant);
            }
            Event::Key(..) | Event::Chat(..) | Event::Tool(..) | Event::Nothing => {}
            Event::Unfold(at) => {
                if let Some(Entry::Thought { open, .. }) = self.entries.get_mut(at) {
                    *open = !*open;
                }
            }
            Event::Link(address) => {
                let opened = Task::perform(open_uri(address), |_| PanelMessage(Event::Nothing));
                return (opened, None);
            }
            Event::Settings => return (Task::none(), Some(Ask::Settings)),
            Event::Close => return (Task::none(), Some(Ask::Close)),
            Event::Drag(drag) => self.width.drag_left_edge(drag),
        }
        nothing()
    }

    fn model<'a>(&self, assistant: &'a Assistant) -> Option<&'a Model> {
        assistant.model(self.model.as_deref())
    }

    fn send(&mut self, assistant: &Assistant, host: &impl Host) -> Task<PanelMessage> {
        let said = self.input.trim().to_owned();
        let Some(model) = self
            .model(assistant)
            .filter(|_| !said.is_empty() && !self.busy)
        else {
            return Task::none();
        };
        self.input.clear();
        self.busy = true;
        self.model = Some(model.id.clone());
        self.entries.push(Entry::User(said.clone()));
        let said = match host.before_them() {
            Some(before) => format!("[{before}]\n\n{said}"),
            None => said,
        };
        if let Some(chat) = &self.chat
            && self.told == model.choice()
        {
            chat.say(said);
            return Task::none();
        }
        self.unsent = Some(said);
        self.find_key(model, assistant)
    }

    fn switch(&mut self, assistant: &Assistant) -> Task<PanelMessage> {
        let Some(model) = self.model(assistant).filter(|_| self.chat.is_some()) else {
            return Task::none();
        };
        let name = model.shown_name();
        let note = say_of("switched", &[("model", &name)]);
        self.entries.push(Entry::Note(note));
        self.find_key(model, assistant)
    }

    fn find_key(&self, model: &Model, assistant: &Assistant) -> Task<PanelMessage> {
        let (app, number) = (assistant.app, self.number);
        let (id, model) = (model.id.clone(), model.clone());
        Task::perform(on_thread(move || app.key_of(&model)), move |key| {
            let key = key.unwrap_or_else(|| Err("The keychain stopped.".to_owned()));
            PanelMessage(Event::Key(number, id, key))
        })
    }

    /// Starts the chat, or goes on with another model, and says what waited for the key.
    fn talk(
        &mut self,
        id: &str,
        key: Result<Option<String>, String>,
        assistant: &Assistant,
        host: &impl Host,
    ) -> Task<PanelMessage> {
        let said = self.unsent.take();
        if said.is_none() && self.chat.is_none() {
            return Task::none();
        }
        match key.and_then(|key| self.connect(id, key, assistant, host)) {
            Ok(events) => {
                if let (Some(chat), Some(said)) = (&self.chat, said) {
                    chat.say(said);
                }
                events
            }
            Err(error) => {
                self.busy &= said.is_none();
                self.entries.push(Entry::Problem(error));
                Task::none()
            }
        }
    }

    fn connect(
        &mut self,
        id: &str,
        key: Option<String>,
        assistant: &Assistant,
        host: &impl Host,
    ) -> Result<Task<PanelMessage>, String> {
        let model = assistant.models().iter().find(|model| model.id == id);
        let choice = model
            .and_then(Model::choice)
            .ok_or_else(|| say("no-model"))?;
        self.told = Some(choice.clone());
        if let Some(chat) = &self.chat {
            chat.set_model(choice, key);
            return Ok(Task::none());
        }
        let (tell, heard) = mpsc::unbounded();
        let tell = move |event| {
            let _ = tell.unbounded_send(event);
        };
        let chat = Chat::start(choice, key, host.instructions(), host.tools(), tell)?;
        self.chat = Some(chat);
        let number = self.number;
        Ok(Task::run(heard, move |event| {
            PanelMessage(Event::Chat(number, event))
        }))
    }

    fn stop(&mut self) {
        if let Some(chat) = &self.chat {
            chat.stop();
        }
        self.turn += 1;
        self.calls.clear();
        self.results.clear();
        self.running = false;
        self.unsent = None;
        self.busy = false;
        for entry in &mut self.entries {
            if let Entry::Tool { state, .. } = entry
                && matches!(state, State::Waiting | State::Running)
            {
                *state = State::Failed(say("stopped"));
            }
        }
    }

    fn heard(&mut self, event: chat::Event, assistant: &Assistant, host: &impl Host) -> Then {
        if let chat::Event::Reasoning(more) = &event {
            match self.entries.last_mut() {
                Some(Entry::Thought {
                    text, done: false, ..
                }) => text.push_str(more),
                _ => self.entries.push(Entry::Thought {
                    text: more.trim_start().to_owned(),
                    done: false,
                    open: false,
                }),
            }
            return nothing();
        }
        if let Some(Entry::Thought { done, .. }) = self.entries.last_mut() {
            *done = true;
        }
        match event {
            chat::Event::Reasoning(_) => {}
            chat::Event::Text(more) => match self.entries.last_mut() {
                Some(Entry::Reply(reply)) => reply.push_str(&more),
                _ => {
                    let reply = markdown::Content::parse(&more);
                    self.entries.push(Entry::Reply(Box::new(reply)));
                }
            },
            chat::Event::ToolCalls(calls) => {
                let shown = calls.iter().map(|call| Entry::Tool {
                    id: call.id.clone(),
                    title: host.title(&call.name),
                    state: State::Waiting,
                    picture: None,
                });
                self.entries.extend(shown);
                self.calls.extend(calls);
                return self.next_call(assistant);
            }
            chat::Event::Done | chat::Event::Stopped => self.busy = false,
            chat::Event::Compacting => self.entries.push(Entry::Tool {
                id: COMPACTING.to_owned(),
                title: say("compacting"),
                state: State::Running,
                picture: None,
            }),
            chat::Event::Compacted => {
                self.compacted(say_of("compacted", &[("model", &self.name(assistant))]));
            }
            // A summary that did not come leaves old results out instead.
            chat::Event::Shortened => {
                self.compacted(say_of("shortened", &[("model", &self.name(assistant))]));
            }
            chat::Event::Failed(why) => {
                self.busy = false;
                let why = match &self.told {
                    Some(told) => problem(&why, told.provider, &told.model, assistant.app.name),
                    None => format!("{why:?}"),
                };
                self.entries.push(Entry::Problem(why));
            }
        }
        nothing()
    }

    fn name(&self, assistant: &Assistant) -> String {
        self.model(assistant)
            .map_or_else(|| say("title"), Model::shown_name)
    }

    fn compacted(&mut self, note: String) {
        if let Some((state, _)) = self.tool(COMPACTING) {
            *state = State::Done;
        }
        self.entries.push(Entry::Note(note));
    }

    fn tool(&mut self, call: &str) -> Option<(&mut State, &mut Option<image::Handle>)> {
        self.entries.iter_mut().rev().find_map(|entry| match entry {
            Entry::Tool {
                id, state, picture, ..
            } if id == call => Some((state, picture)),
            _ => None,
        })
    }

    /// Runs the next tool call, or sends the model the results once there is none.
    fn next_call(&mut self, assistant: &Assistant) -> Then {
        if self.running {
            return nothing();
        }
        let Some(ToolCall {
            id,
            name,
            arguments,
        }) = self.calls.pop_front()
        else {
            if let Some(chat) = self.chat.as_ref().filter(|_| !self.results.is_empty()) {
                chat.results(std::mem::take(&mut self.results));
            }
            return nothing();
        };
        self.running = true;
        if let Some((state, _)) = self.tool(&id) {
            *state = State::Running;
        }
        let arguments = Some(arguments).filter(Value::is_object);
        let arguments = arguments.unwrap_or_else(|| json!({}));
        let (done, waiting) = oneshot::channel();
        let call = json!({ "name": name, "arguments": arguments });
        let call = Call::local("tools/call", call, move |answer| {
            let _ = done.send(answer);
        });
        let answered = async move {
            let lost = |_| Err(Error::new(code::INTERNAL_ERROR, "The tool did not answer."));
            let result = ToolResult::of(id, waiting.await.unwrap_or_else(lost));
            let picture = result.content.iter().find_map(picture::of);
            (result, picture)
        };
        let (number, turn) = (self.number, self.turn);
        let answered = Task::perform(answered, move |(result, picture)| {
            PanelMessage(Event::Tool(number, turn, result, picture))
        });
        (answered, Some(Ask::Run(call, self.name(assistant))))
    }

    fn answered(
        &mut self,
        result: ToolResult,
        shown: Option<image::Handle>,
        assistant: &Assistant,
    ) -> Then {
        self.running = false;
        if let Some((state, picture)) = self.tool(&result.id) {
            let text = result.content.iter().find_map(|part| match part {
                Part::Text(text) => Some(text.clone()),
                _ => None,
            });
            *state = if result.failed {
                State::Failed(text.unwrap_or_default())
            } else {
                State::Done
            };
            *picture = shown;
        }
        self.results.push(result);
        self.next_call(assistant)
    }
}
