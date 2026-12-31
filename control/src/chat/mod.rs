//! A chat with a language model that calls the app's tools, on a thread of its own.

mod history;
pub mod keys;
mod models;
mod problem;
mod provider;
mod web;

use std::collections::HashMap;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use futures::StreamExt;
use rig_core::DynModel;
use rig_core::completion::message::{
    self, AssistantContent, Message, ToolResultContent, UserContent,
};
use rig_core::completion::{CompletionRequest, ToolDefinition, Usage};
use rig_core::operation::Completion;
use rig_core::streaming::{Item, StreamEvent};
use serde_json::Value;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{Error, Part};
use history::{picture, shorten_old_results, sound, text_of, tool_content, turn_starts};
pub use models::{
    ModelInfo, billing_page, find_server, friendly_name, key_page, list, server_page,
};
pub use problem::Problem;
pub use provider::{CONTEXT_SIZES, DEFAULT_CONTEXT, ModelChoice, Provider, example_model};
pub use web::HTTPS_ONLY;

/// How long [`test`] waits before it tries again after a rate limit.
const RATE_WAIT: Duration = Duration::from_secs(10);

/// The share of the model's context a conversation takes before it is summarized.
const COMPACT_AT: f64 = 0.8;

const COMPACT_PROMPT: &str = "Our conversation is getting too long for you to read at once, so \
    it will be replaced by your summary of it. Write that summary now, for yourself to go on \
    from: what I asked and what you answered, the facts, figures and short quotes you found, \
    the ids of what you made and what each of them is, and anything left to do. Leave out tool \
    output that can be read again, and say where it came from instead. Reply with the summary \
    alone, and call no tools.";

/// A tool the model may call.
#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

impl ToolSpec {
    /// A tool as MCP lists it.
    pub fn of(listed: &Value) -> Self {
        let text = |key: &str| listed[key].as_str().unwrap_or_default().to_owned();
        Self {
            name: text("name"),
            description: text("description"),
            schema: listed["inputSchema"].clone(),
        }
    }
}

/// A tool the model asks the app to run.
#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone)]
pub struct ToolResult {
    /// The [`ToolCall`]'s.
    pub id: String,
    pub content: Vec<Part>,
    pub failed: bool,
}

impl ToolResult {
    /// What a [`crate::Call`] was answered with.
    pub fn of(id: impl Into<String>, answered: Result<Value, Error>) -> Self {
        let (content, failed) = match answered {
            Ok(result) => (
                Part::all_of(&result),
                result["isError"].as_bool().unwrap_or(false),
            ),
            Err(error) => (vec![Part::Text(error.message)], true),
        };
        Self {
            id: id.into(),
            content,
            failed,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    /// More of the reply.
    Text(String),
    /// More of what the model thinks before it replies.
    Reasoning(String),
    /// Tools to run; the chat waits for [`Chat::results`].
    ToolCalls(Vec<ToolCall>),
    Done,
    /// The turn failed; the chat can go on.
    Failed(Problem),
    /// The model summarizes the earlier part before it answers, as its context is nearly full.
    Compacting,
    Compacted,
    /// Long results of the earlier part were left out to fit the model's context.
    Shortened,
    Stopped,
}

enum Command {
    Say(String),
    Results(Vec<ToolResult>),
    Model(ModelChoice, Option<String>),
    Stop,
}

/// A conversation with a model. Dropping it ends it.
pub struct Chat {
    commands: UnboundedSender<Command>,
    stop: Arc<Notify>,
}

impl Chat {
    /// `on_event` hears everything the chat says, on the chat's thread.
    pub fn start(
        choice: ModelChoice,
        key: Option<String>,
        instructions: String,
        tools: Vec<ToolSpec>,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Chat, String> {
        let (commands, receiver) = unbounded_channel();
        let (started, ready) = mpsc::channel();
        let stop = Arc::new(Notify::new());
        let stopping = stop.clone();
        let tools = tools.into_iter().map(|tool| ToolDefinition {
            name: tool.name,
            description: tool.description,
            parameters: tool.schema,
        });
        let tools = tools.collect();
        let begin = move || {
            let runtime = runtime()?;
            let conversation = Conversation {
                model: choice.connect(key.as_deref())?,
                choice,
                last_input: 0,
                instructions,
                tools,
                history: Vec::new(),
                waiting: HashMap::new(),
            };
            Ok((runtime, conversation))
        };
        std::thread::Builder::new()
            .name("chat".into())
            .spawn(move || match begin() {
                Ok((runtime, conversation)) => {
                    let _ = started.send(Ok(()));
                    runtime.block_on(conversation.run(receiver, stopping, on_event));
                }
                Err(error) => {
                    let _ = started.send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        ready
            .recv()
            .unwrap_or_else(|_| Err("The chat stopped.".to_owned()))?;
        Ok(Chat { commands, stop })
    }

    /// Goes on with another model from the next turn, and keeps the conversation.
    pub fn set_model(&self, choice: ModelChoice, key: Option<String>) {
        let _ = self.commands.send(Command::Model(choice, key));
    }

    /// Stops the turn, and the tools it waits for.
    pub fn stop(&self) {
        self.stop.notify_waiters();
        let _ = self.commands.send(Command::Stop);
    }

    pub fn say(&self, text: impl Into<String>) {
        let _ = self.commands.send(Command::Say(text.into()));
    }

    /// The results of the last [`Event::ToolCalls`].
    pub fn results(&self, results: Vec<ToolResult>) {
        let _ = self.commands.send(Command::Results(results));
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    runtime.map_err(|error| error.to_string())
}

impl ModelChoice {
    fn fit(&self, mut request: CompletionRequest) -> CompletionRequest {
        if let Some(params) = self.request_params() {
            request = request.additional_params(params);
        }
        if let Some(tokens) = self.max_tokens() {
            request = request.max_tokens(tokens);
        }
        request
    }

    fn sees(&self) -> bool {
        self.vision != Some(false)
    }
}

/// Sends the model one short message, to check its name, address and key. Blocks.
pub fn test(choice: &ModelChoice, key: Option<&str>) -> Result<(), Problem> {
    let model = choice.connect(key).map_err(Problem::Other)?;
    let request = choice.fit(CompletionRequest::new(Message::user("Reply with OK.")));
    runtime().map_err(Problem::Other)?.block_on(async move {
        let mut again = true;
        loop {
            let Err(error) = model.call(request.clone()).await else {
                return Ok(());
            };
            match Problem::of(&error) {
                // A new account's first requests often meet a limit that lifts within seconds.
                Problem::RateLimited(_) if again => {
                    again = false;
                    tokio::time::sleep(RATE_WAIT).await;
                }
                problem => return Err(problem),
            }
        }
    })
}

struct Conversation {
    model: DynModel<Completion>,
    choice: ModelChoice,
    /// How many tokens the last request took.
    last_input: u64,
    instructions: String,
    tools: Vec<ToolDefinition>,
    history: Vec<Message>,
    waiting: HashMap<String, message::ToolCall>,
}

impl Conversation {
    async fn run(
        mut self,
        mut commands: UnboundedReceiver<Command>,
        stop: Arc<Notify>,
        on_event: impl Fn(Event),
    ) {
        while let Some(command) = commands.recv().await {
            match command {
                Command::Say(text) => {
                    self.answer_waiting();
                    let stopped = self.nearly_full()
                        && tokio::select! {
                            () = self.compact(&on_event) => false,
                            () = stop.notified() => true,
                        };
                    self.history.push(Message::user(text));
                    if stopped {
                        on_event(Event::Stopped);
                        continue;
                    }
                }
                Command::Stop => {
                    self.answer_waiting();
                    continue;
                }
                Command::Model(choice, key) => {
                    match choice.connect(key.as_deref()) {
                        Ok(model) => {
                            self.model = model;
                            self.choice = choice;
                            self.forget_reasoning();
                        }
                        Err(error) => on_event(Event::Failed(Problem::Other(error))),
                    }
                    continue;
                }
                Command::Results(results) => {
                    if !self.take(results) {
                        continue;
                    }
                }
            }
            tokio::select! {
                () = self.turn(&on_event) => {}
                () = stop.notified() => on_event(Event::Stopped),
            }
        }
    }

    /// Whether any of `results` was waited for.
    fn take(&mut self, results: Vec<ToolResult>) -> bool {
        let sees = self.choice.sees();
        let pictures_follow = sees && !self.choice.provider.takes_pictures_in_results();
        let hears = self.choice.provider.hears();
        let (mut pictures, mut sounds) = (Vec::new(), Vec::new());
        let mut content = Vec::new();
        for mut result in results {
            let Some(call) = self.waiting.remove(&result.id) else {
                continue;
            };
            for part in &mut result.content {
                let kind = if pictures_follow && let Some(image) = picture(part) {
                    pictures.push(UserContent::Image(image));
                    "picture"
                } else if hears && let Part::Wav(wav) = part {
                    sounds.push(UserContent::Audio(sound(wav)));
                    "sound"
                } else {
                    continue;
                };
                let place = format!("(The {kind} is in the message after the tool results.)");
                *part = Part::Text(place);
            }
            let result = tool_content(result, sees);
            content.push(UserContent::tool_result(
                call.id,
                call.function.name,
                result,
            ));
        }
        if content.is_empty() {
            return false;
        }
        for (what, parts) in [("pictures", pictures), ("sound", sounds)] {
            if !parts.is_empty() {
                content.push(UserContent::text(format!("The {what} the tools gave:")));
                content.extend(parts);
            }
        }
        self.history.push(Message::User { content });
        true
    }

    /// Every call needs a result before the next message.
    fn answer_waiting(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let stopped = || vec![ToolResultContent::text("The user stopped this.")];
        let results = self
            .waiting
            .drain()
            .map(|(_, call)| UserContent::tool_result(call.id, call.function.name, stopped()));
        let content = results.collect();
        self.history.push(Message::User { content });
    }

    /// Adds a line for each request to the file that `SCRAMBLE_CHAT_LOG` names.
    fn log(&self, usage: &Usage, took: Duration, calls: &[message::ToolCall], summary: bool) {
        use std::io::Write;
        let Some(path) = std::env::var_os("SCRAMBLE_CHAT_LOG") else {
            return;
        };
        let line = serde_json::json!({
            "instructions": self.instructions.len(),
            "tools": serde_json::to_string(&self.tools).map_or(0, |tools| tools.len()),
            "messages": self.history.len(),
            "input_tokens": usage.input_tokens,
            "cached_tokens": usage.cached_input_tokens,
            "cache_written_tokens": usage.cache_creation_input_tokens,
            "output_tokens": usage.output_tokens,
            "seconds": (took.as_secs_f64() * 10.0).round() / 10.0,
            "calls": calls.iter().map(|call| call.function.name.to_string()).collect::<Vec<_>>(),
            "summary": summary,
        });
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    /// Only the model that wrote it can read it.
    fn forget_reasoning(&mut self) {
        self.history.retain_mut(|message| {
            let Message::Assistant { content, .. } = message else {
                return true;
            };
            content.retain(|part| !matches!(part, AssistantContent::Reasoning(_)));
            !content.is_empty()
        });
    }

    async fn turn(&mut self, on_event: &impl Fn(Event)) {
        let mut shortened = false;
        loop {
            match self.attempt(on_event).await {
                Ok(()) => return,
                Err(Problem::ContextTooSmall)
                    if !shortened && shorten_old_results(&mut self.history, 1) =>
                {
                    shortened = true;
                    on_event(Event::Shortened);
                }
                Err(problem) => {
                    on_event(Event::Failed(problem));
                    return;
                }
            }
        }
    }

    async fn attempt(&mut self, on_event: &impl Fn(Event)) -> Result<(), Problem> {
        let Some((last, earlier)) = self.history.split_last() else {
            return Ok(());
        };
        let request = CompletionRequest::new(last.clone())
            .messages(earlier.to_vec())
            .preamble(self.instructions.clone())
            .tools(self.tools.clone());
        let request = self.choice.fit(request);
        let started = Instant::now();
        let mut stream = self
            .model
            .stream(request)
            .map_err(|error| Problem::of(&error))?;
        while let Some(item) = stream.next().await {
            match item.map_err(|error| Problem::of(&error))? {
                Item::Event(StreamEvent::Text { text, .. }) => on_event(Event::Text(text)),
                Item::Event(StreamEvent::Reasoning { text, .. }) => {
                    on_event(Event::Reasoning(text));
                }
                _ => {}
            }
        }
        let response = stream.finish().await.map_err(|error| Problem::of(&error))?;
        let calls: Vec<message::ToolCall> = response.tool_calls().cloned().collect();
        self.log(&response.usage, started.elapsed(), &calls, false);
        self.last_input = response.usage.input_tokens.unwrap_or(0);
        self.history.push(Message::Assistant {
            id: None,
            content: response.choice.clone(),
        });
        if calls.is_empty() {
            on_event(Event::Done);
            return Ok(());
        }
        let asked = calls
            .into_iter()
            .enumerate()
            .map(|(index, call)| {
                let id = format!("call-{}-{index}", self.history.len());
                let asked = ToolCall {
                    id: id.clone(),
                    name: call.function.name.to_string(),
                    arguments: call.function.arguments.clone(),
                };
                self.waiting.insert(id, call);
                asked
            })
            .collect();
        on_event(Event::ToolCalls(asked));
        Ok(())
    }

    fn nearly_full(&self) -> bool {
        self.choice
            .context()
            .is_some_and(|context| self.last_input as f64 > context as f64 * COMPACT_AT)
    }

    /// Puts the model's summary in the place of all but the last turn.
    async fn compact(&mut self, on_event: &impl Fn(Event)) {
        let Some(boundary) = turn_starts(&self.history)
            .last()
            .copied()
            .filter(|&at| at > 0)
        else {
            return;
        };
        on_event(Event::Compacting);
        // With the same tools and instructions, the provider reads most of it from its cache.
        let request = CompletionRequest::new(Message::user(COMPACT_PROMPT))
            .messages(self.history[..boundary].to_vec())
            .preamble(self.instructions.clone())
            .tools(self.tools.clone());
        let request = self.choice.fit(request);
        let started = Instant::now();
        let summary = match self.model.call(request).await {
            Ok(response) => {
                self.log(&response.usage, started.elapsed(), &[], true);
                text_of(&response.choice)
            }
            Err(_) => String::new(),
        };
        if summary.trim().is_empty() {
            if shorten_old_results(&mut self.history, 1) {
                on_event(Event::Shortened);
            }
            return;
        }
        let mut kept = self.history.split_off(boundary);
        if let Some(Message::User { content }) = kept.first_mut() {
            content.insert(
                0,
                UserContent::text(format!(
                    "(Our conversation before this was too long to keep, so here is your \
                     summary of it.)\n\n{}",
                    summary.trim()
                )),
            );
        }
        self.history = kept;
        self.last_input = 0;
        on_event(Event::Compacted);
    }
}
