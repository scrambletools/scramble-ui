//! What the tests of the assistant share.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use iced::Task;
use iced::futures::executor::block_on;
use iced::futures::stream::{BoxStream, SelectAll, StreamExt};
use iced_runtime::{Action, task};
use scramble_system::secrets::Secrets;
use serde_json::{Value, json};

use super::App;

pub const APP: App = App {
    name: "sample",
    secrets: Secrets {
        service: "sample-test",
        key: "sample",
        file: "keys",
    },
    old_secrets: None,
};

/// A server as Ollama's, which gives `replies` in turn to a chat. It keeps what it was asked.
pub fn serve(replies: Vec<Value>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let chats = asked.clone();
    std::thread::spawn(move || {
        let mut replies = replies.into_iter();
        for mut stream in listener.incoming().map_while(Result::ok) {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = reader.by_ref().lines().map_while(Result::ok);
            let path = lines.next().unwrap_or_default();
            let length = lines
                .take_while(|line| !line.is_empty())
                .filter_map(|line| {
                    line.to_lowercase()
                        .strip_prefix("content-length:")?
                        .trim()
                        .parse()
                        .ok()
                })
                .last();
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let reply = if path.contains("/api/tags") {
                json!({ "models": [{ "name": "small:latest" }, { "name": "deaf" }] })
            } else if path.contains("/api/show") {
                let deaf = String::from_utf8_lossy(&body).contains("deaf");
                json!({ "capabilities": if deaf { ["completion", ""] } else { ["completion", "tools"] } })
            } else {
                chats
                    .lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body).unwrap());
                let mut message = replies.next().unwrap_or_else(|| json!({ "content": "OK" }));
                message["role"] = "assistant".into();
                json!({
                    "model": "small", "created_at": "2026-01-01T00:00:00Z", "message": message,
                    "done": true, "done_reason": "stop", "prompt_eval_count": 9, "eval_count": 9,
                })
            };
            let reply = format!("{reply}\n");
            let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close";
            let _ = write!(
                stream,
                "{head}\r\nContent-Length: {}\r\n\r\n{reply}",
                reply.len()
            );
        }
    });
    (address, asked)
}

/// Does what iced does with tasks.
pub struct Tasks<T>(SelectAll<BoxStream<'static, Action<T>>>);

impl<T: 'static> Tasks<T> {
    pub fn new(task: Task<T>) -> Self {
        let mut tasks = Self(SelectAll::new());
        tasks.add(task);
        tasks
    }

    pub fn add(&mut self, task: Task<T>) {
        self.0.extend(task::into_stream(task));
    }

    pub fn next(&mut self) -> Option<T> {
        loop {
            if let Action::Output(message) = block_on(self.0.next())? {
                return Some(message);
            }
        }
    }
}
