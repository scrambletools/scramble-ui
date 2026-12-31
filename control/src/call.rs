use std::sync::{Arc, Mutex, PoisonError, mpsc};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Goes up when requests change in ways a client must know about.
pub const PROTOCOL: u32 = 1;

/// JSON-RPC's error codes, and three of our own.
pub mod code {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
    /// The app went away, or dropped the call without answering.
    pub const NO_ANSWER: i64 = -32000;
    /// Outside control is off in the app's settings.
    pub const OFF: i64 = -32001;
    /// The person did not allow it.
    pub const DECLINED: i64 = -32002;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Error {
    pub code: i64,
    pub message: String,
}

impl Error {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn no_answer() -> Self {
        Self::new(code::NO_ANSWER, "the app did not answer")
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for Error {}

/// A request for the app to carry out and answer, from any thread. Clones answer the same request.
#[derive(Clone)]
pub struct Call {
    pub method: String,
    pub params: Value,
    reply: Arc<Mutex<Option<mpsc::Sender<Event>>>>,
}

enum Event {
    Note(Value),
    Done(Result<Value, Error>),
}

pub(crate) struct Pending(mpsc::Receiver<Event>);

impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("method", &self.method)
            .field("params", &self.params)
            .finish_non_exhaustive()
    }
}

impl Call {
    pub(crate) fn new(method: impl Into<String>, params: Value) -> (Self, Pending) {
        let (sender, receiver) = mpsc::channel();
        let call = Self {
            method: method.into(),
            params,
            reply: Arc::new(Mutex::new(Some(sender))),
        };
        (call, Pending(receiver))
    }

    /// A call the app makes itself. `on_done` hears the answer on another thread; notes are dropped.
    pub fn local(
        method: &str,
        params: Value,
        on_done: impl FnOnce(Result<Value, Error>) + Send + 'static,
    ) -> Self {
        let (call, pending) = Self::new(method, params);
        std::thread::spawn(move || on_done(pending.wait(&mut |_| {})));
        call
    }

    /// Only the first answer counts. A call dropped without one tells the client so.
    pub fn reply(&self, result: Result<Value, Error>) {
        let sender = self
            .reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(sender) = sender {
            let _ = sender.send(Event::Done(result));
        }
    }

    /// Tells the client something before the answer, as a JSON-RPC notification.
    pub fn note(&self, method: &str, params: Value) {
        let reply = self.reply.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(sender) = reply.as_ref() {
            let _ = sender.send(Event::Note(
                json!({ "jsonrpc": "2.0", "method": method, "params": params }),
            ));
        }
    }

    pub fn unknown(&self) {
        self.reply(Err(Error::new(
            code::METHOD_NOT_FOUND,
            format!("there is no method {}", self.method),
        )));
    }
}

impl Pending {
    pub(crate) fn wait(self, on_note: &mut dyn FnMut(Value)) -> Result<Value, Error> {
        loop {
            match self.0.recv() {
                Ok(Event::Note(note)) => on_note(note),
                Ok(Event::Done(outcome)) => return outcome,
                Err(_) => return Err(Error::no_answer()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_local_call_hears_its_answer() {
        let (sender, receiver) = mpsc::channel();
        let answered = sender.clone();
        let call = Call::local("add", json!([1, 2]), move |outcome| {
            answered.send(outcome).unwrap();
        });
        call.note("waiting", Value::Null);
        call.clone().reply(Ok(json!(3)));
        call.reply(Ok(json!(4)));
        assert_eq!(receiver.recv().unwrap(), Ok(json!(3)));
        drop(Call::local("drop", Value::Null, move |outcome| {
            sender.send(outcome).unwrap();
        }));
        assert_eq!(receiver.recv().unwrap(), Err(Error::no_answer()));
    }
}
