use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::{Answer, Call, Error, PROTOCOL, code};

/// How long a new question's buttons wait, so a click meant for what was there before does not answer it.
pub const READY: Duration = Duration::from_millis(700);

/// The program that calls.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Caller {
    /// What the app keeps once the person allows it.
    pub name: String,
    /// The name to show the person.
    pub shown: String,
    pub version: Option<String>,
}

impl Caller {
    /// The app itself, as a chat in it is, under the name `shown`.
    pub fn own(shown: impl Into<String>) -> Self {
        let shown = shown.into();
        Self {
            name: shown.clone(),
            shown,
            version: None,
        }
    }

    /// The caller that an MCP server passes on.
    pub fn of(params: &Value) -> Self {
        let given = |key: &str| {
            let text = params[key].as_str().map(str::trim);
            text.filter(|text| !text.is_empty()).map(str::to_owned)
        };
        let name = given("name").unwrap_or_else(|| "agent".to_owned());
        Self {
            shown: given("title").unwrap_or_else(|| name.clone()),
            name,
            version: given("version"),
        }
    }
}

/// What the person's settings say.
#[derive(Debug, Clone, Copy)]
pub struct Rules<'a> {
    /// Whether other programs may control the app at all.
    pub on: bool,
    /// The callers the person allowed, by name.
    pub allowed: &'a [String],
}

/// A tool to run.
#[derive(Debug, Clone)]
pub struct Request {
    pub tool: String,
    pub arguments: Value,
    pub answer: Answer,
}

impl Request {
    pub fn new(call: Call, caller: Caller) -> Self {
        let arguments = match &call.params["arguments"] {
            Value::Null => json!({}),
            arguments => arguments.clone(),
        };
        Self {
            tool: call.params["name"].as_str().unwrap_or_default().to_owned(),
            arguments,
            answer: Answer::new(call, caller),
        }
    }

    /// Answers that the app has no tool by this name.
    pub fn unknown(&self) {
        self.answer.send(Err(Error::new(
            code::INVALID_PARAMS,
            format!("there is no tool {}", self.tool),
        )));
    }
}

/// What a call needs from the app.
#[derive(Debug)]
pub enum Heard {
    Nothing,
    /// A new question came up: draw it, and draw again after [`READY`].
    Ask,
    /// List the tools in answer.
    List(Call),
    Run(Request),
    /// Another method, which may be the app's own; see [`Call::unknown`].
    Other(Call),
}

/// The person answered whether a caller may control the app.
#[derive(Debug)]
pub struct Answered {
    pub caller: Caller,
    /// The app keeps the caller's name when it is.
    pub allowed: bool,
    /// What it asked for meanwhile.
    pub run: Vec<Request>,
    /// Another question took this one's place.
    pub asks: bool,
}

/// The person answered whether a tool may run.
#[derive(Debug)]
pub struct Released<T> {
    pub run: Option<(T, Request)>,
    /// Another question took this one's place.
    pub asks: bool,
}

/// A tool that waits for the person to allow it.
#[derive(Debug)]
pub struct Held<W, T> {
    pub window: W,
    pub tool: T,
    pub title: String,
    pub request: Request,
    shown_at: Option<Instant>,
}

impl<W, T> Held<W, T> {
    /// Whether its buttons take clicks yet.
    pub fn is_ready(&self) -> bool {
        ready(self.shown_at)
    }
}

#[derive(Debug)]
struct Prompt {
    caller: Caller,
    waiting: Vec<Call>,
}

/// Who the person let control the app, and what waits for their answer. `W` tells windows apart, and `T` is a tool.
#[derive(Debug)]
pub struct Consent<W, T> {
    app: &'static str,
    about: Value,
    prompts: Vec<Prompt>,
    declined: BTreeSet<String>,
    shown_at: Option<Instant>,
    held: Vec<Held<W, T>>,
}

impl<W: PartialEq + Copy, T> Consent<W, T> {
    /// `app` names the app in answers, and `about` is an object that `ping` answers with.
    pub fn new(app: &'static str, mut about: Value) -> Self {
        about["protocol"] = PROTOCOL.into();
        Self {
            app,
            about,
            prompts: Vec::new(),
            declined: BTreeSet::new(),
            shown_at: None,
            held: Vec::new(),
        }
    }

    pub fn hear(&mut self, call: Call, rules: Rules<'_>) -> Heard {
        match call.method.as_str() {
            "ping" => {
                call.reply(Ok(self.about.clone()));
                Heard::Nothing
            }
            // Listing does nothing, so a caller sees the tools, and hears at its first call that control is off.
            "tools/list" => Heard::List(call),
            _ if !rules.on => {
                call.reply(Err(self.off_error()));
                Heard::Nothing
            }
            "agent/hello" => {
                let caller = Caller::of(&call.params);
                call.reply(Ok(Value::Null));
                self.ask(caller, None, rules)
            }
            "tools/call" => {
                let caller = Caller::of(&call.params["agent"]);
                if rules.allowed.contains(&caller.name) {
                    Heard::Run(Request::new(call, caller))
                } else if self.declined.contains(&caller.name) {
                    call.reply(Err(self.declined_error(&caller)));
                    Heard::Nothing
                } else {
                    self.ask(caller, Some(call), rules)
                }
            }
            _ => Heard::Other(call),
        }
    }

    fn ask(&mut self, caller: Caller, call: Option<Call>, rules: Rules<'_>) -> Heard {
        if rules.allowed.contains(&caller.name) || self.declined.contains(&caller.name) {
            return Heard::Nothing;
        }
        if let Some(call) = &call {
            let message = format!(
                "Waiting for the user to allow {} to control {app}; {app} asks in its window.",
                caller.shown,
                app = self.app,
            );
            call.note("waiting", json!({ "message": message }));
        }
        if let Some(prompt) = self
            .prompts
            .iter_mut()
            .find(|prompt| prompt.caller.name == caller.name)
        {
            prompt.waiting.extend(call);
            return Heard::Nothing;
        }
        self.prompts.push(Prompt {
            caller,
            waiting: call.into_iter().collect(),
        });
        if self.prompts.len() > 1 {
            return Heard::Nothing;
        }
        self.shown_at = Some(Instant::now());
        Heard::Ask
    }

    /// The caller to ask the person about, and whether the buttons take clicks yet.
    pub fn asks_about(&self) -> Option<(&Caller, bool)> {
        let prompt = self.prompts.first()?;
        Some((&prompt.caller, ready(self.shown_at)))
    }

    /// The person answered about [`Self::asks_about`]'s caller; `None` when it was too soon.
    pub fn answer(&mut self, allow: bool) -> Option<Answered> {
        if self.prompts.is_empty() || !ready(self.shown_at) {
            return None;
        }
        let Prompt { caller, waiting } = self.prompts.remove(0);
        let mut run = Vec::new();
        for call in waiting {
            if allow {
                run.push(Request::new(call, caller.clone()));
            } else {
                call.reply(Err(self.declined_error(&caller)));
            }
        }
        if !allow {
            self.declined.insert(caller.name.clone());
        }
        let asks = !self.prompts.is_empty();
        self.shown_at = asks.then(Instant::now);
        Some(Answered {
            caller,
            allowed: allow,
            run,
            asks,
        })
    }

    /// Holds `tool` until the person allows it in `window`, which `place` names for the caller. Says whether to ask now.
    pub fn hold(
        &mut self,
        window: W,
        place: &str,
        title: impl Into<String>,
        tool: T,
        request: Request,
    ) -> bool {
        let first = self.held(window).is_none();
        request.answer.note(&format!(
            "Waiting for the user to allow {} in {app}'s {place}. Tell them {app} is asking.",
            request.tool,
            app = self.app,
        ));
        self.held.push(Held {
            window,
            tool,
            title: title.into(),
            request,
            shown_at: first.then(Instant::now),
        });
        first
    }

    /// The tool to ask the person about in `window`.
    pub fn held(&self, window: W) -> Option<&Held<W, T>> {
        self.held.iter().find(|held| held.window == window)
    }

    /// The person answered about [`Self::held`]'s tool; `None` when it was too soon.
    pub fn release(&mut self, window: W, allow: bool) -> Option<Released<T>> {
        let index = self.held.iter().position(|held| held.window == window)?;
        if !self.held[index].is_ready() {
            return None;
        }
        let Held { tool, request, .. } = self.held.remove(index);
        let run = if allow {
            Some((tool, request))
        } else {
            let message = format!("The user did not allow {}.", request.tool);
            request
                .answer
                .send(Err(Error::new(code::DECLINED, message)));
            None
        };
        let next = self.held.iter_mut().find(|held| held.window == window);
        let asks = next.is_some();
        if let Some(next) = next {
            next.shown_at = Some(Instant::now());
        }
        Some(Released { run, asks })
    }

    /// The window closed, so what waits in it won't run.
    pub fn closed(&mut self, window: W) {
        self.held.retain(|held| {
            let gone = held.window == window;
            if gone {
                let tool = &held.request.tool;
                let message = format!("The window closed before the user allowed {tool}.");
                let error = Error::new(code::DECLINED, message);
                held.request.answer.send(Err(error));
            }
            !gone
        });
    }

    /// The person turned outside control off.
    pub fn turned_off(&mut self) {
        let error = self.off_error();
        for call in self.prompts.drain(..).flat_map(|prompt| prompt.waiting) {
            call.reply(Err(error.clone()));
        }
        for held in self.held.drain(..) {
            held.request.answer.send(Err(error.clone()));
        }
        self.shown_at = None;
    }

    fn off_error(&self) -> Error {
        let message = format!("Outside control is off in {}'s Settings.", self.app);
        Error::new(code::OFF, message)
    }

    fn declined_error(&self, caller: &Caller) -> Error {
        let (shown, app) = (&caller.shown, self.app);
        let message = format!("The user did not allow {shown} to control {app}.");
        Error::new(code::DECLINED, message)
    }
}

fn ready(shown_at: Option<Instant>) -> bool {
    shown_at.is_some_and(|shown| shown.elapsed() >= READY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::Pending;

    type Sample = Consent<u8, &'static str>;

    fn sample() -> Sample {
        Consent::new("sample", json!({ "version": "1.0" }))
    }

    fn call(caller: &str) -> (Call, Pending) {
        let params = json!({ "agent": { "name": caller, "title": "" }, "name": "draw" });
        Call::new("tools/call", params)
    }

    fn rules(allowed: &[String]) -> Rules<'_> {
        Rules { on: true, allowed }
    }

    fn wait(consent: &mut Sample) {
        let long_ago = Instant::now().checked_sub(READY);
        consent.shown_at = long_ago;
        for held in &mut consent.held {
            held.shown_at = held.shown_at.and(long_ago);
        }
    }

    fn code_of(pending: Pending) -> i64 {
        pending.wait(&mut |_| {}).unwrap_err().code
    }

    #[test]
    fn a_new_caller_waits_for_the_person() {
        let mut consent = sample();
        let (first, _answer) = call("one");
        let (second, _answer) = call("one");
        assert!(matches!(consent.hear(first, rules(&[])), Heard::Ask));
        assert!(matches!(consent.hear(second, rules(&[])), Heard::Nothing));
        let (other, refused) = call("two");
        assert!(matches!(consent.hear(other, rules(&[])), Heard::Nothing));
        assert!(consent.answer(true).is_none(), "too soon");
        wait(&mut consent);
        assert_eq!(consent.asks_about().unwrap().0.shown, "one");
        let answered = consent.answer(true).unwrap();
        assert_eq!((answered.run.len(), answered.asks), (2, true));
        assert_eq!(answered.run[0].tool, "draw");
        assert!(consent.answer(false).is_none(), "the next one waits too");
        wait(&mut consent);
        assert!(!consent.answer(false).unwrap().asks);
        assert_eq!(code_of(refused), code::DECLINED);
        let (again, refused) = call("two");
        assert!(matches!(consent.hear(again, rules(&[])), Heard::Nothing));
        assert_eq!(code_of(refused), code::DECLINED);
        let (again, _answer) = call("one");
        let allowed = [answered.caller.name];
        assert!(matches!(
            consent.hear(again, rules(&allowed)),
            Heard::Run(_)
        ));
    }

    #[test]
    fn a_tool_waits_in_its_window() {
        let mut consent = sample();
        let held = |consent: &mut Sample, window| {
            let (call, pending) = call("one");
            let request = Request::new(call, Caller::own("One"));
            let first = consent.hold(window, "window 1", "Draw", "tool", request);
            (first, pending)
        };
        let (first, _kept) = held(&mut consent, 1);
        let (second, refused) = held(&mut consent, 1);
        let (other, closed) = held(&mut consent, 2);
        assert_eq!((first, second, other), (true, false, true));
        assert!(consent.release(1, true).is_none(), "too soon");
        wait(&mut consent);
        let released = consent.release(1, true).unwrap();
        assert_eq!(released.run.unwrap().0, "tool");
        assert!(released.asks);
        wait(&mut consent);
        assert!(consent.release(1, false).unwrap().run.is_none());
        assert_eq!(code_of(refused), code::DECLINED);
        consent.closed(2);
        assert!(consent.held(2).is_none());
        assert_eq!(code_of(closed), code::DECLINED);
    }

    #[test]
    fn turned_off_everything_hears_so() {
        let mut consent = sample();
        let (asked, waiting) = call("one");
        consent.hear(asked, rules(&[]));
        let (call, held) = call("two");
        let request = Request::new(call, Caller::own("Two"));
        consent.hold(1, "window 1", "Draw", "tool", request);
        consent.turned_off();
        assert_eq!(code_of(waiting), code::OFF);
        assert_eq!(code_of(held), code::OFF);
        assert!(consent.asks_about().is_none());
        let off = Rules {
            on: false,
            allowed: &[],
        };
        let (list, _answer) = Call::new("tools/list", Value::Null);
        assert!(matches!(consent.hear(list, off), Heard::List(_)));
        let (ping, answer) = Call::new("ping", Value::Null);
        consent.hear(ping, off);
        let about = json!({ "version": "1.0", "protocol": PROTOCOL });
        assert_eq!(answer.wait(&mut |_| {}), Ok(about));
    }
}
