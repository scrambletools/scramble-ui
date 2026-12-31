//! The MCP server with a sample app that it starts. SAMPLE_PROGRAM names another copy of this program to try.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use scramble_control::{Consent, Heard, Hints, Output, Request, Rules, Tool, channel, mcp};
use scramble_system::App;
use serde::Deserialize;
use serde_json::{Value, json};

const APP: App = App::new("sample", false);

type SampleTool = Tool<u32, (), bool>;

#[derive(Deserialize, schemars::JsonSchema)]
struct By {
    by: u32,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct Nothing {}

fn tools() -> Vec<SampleTool> {
    vec![
        Tool::new("add", "Add", (), "Adds.", |total, by: By, answer| {
            answer.share("Half way", 0.5);
            *total += by.by;
            answer.send(Ok(Output::Json(json!({ "total": *total }))));
            false
        }),
        Tool::new("quit", "Quit", (), "Quits.", |_, _: Nothing, answer| {
            answer.send(Ok(Output::Text("Bye.".into())));
            true
        }),
    ]
}

fn app() {
    let tools = tools();
    let mut total = 0;
    let mut consent = Consent::<(), ()>::new("sample", json!({}));
    let (sender, calls) = mpsc::channel();
    let address = channel::Address::of(&APP).unwrap();
    channel::serve(address, move |call| sender.send(call).unwrap()).unwrap();
    let mut allowed = Vec::new();
    while let Ok(call) = calls.recv_timeout(Duration::from_secs(60)) {
        let rules = Rules {
            on: true,
            allowed: &allowed,
        };
        let run = match consent.hear(call, rules) {
            Heard::List(call) => {
                let hints = Hints::default();
                let listed: Vec<_> = tools.iter().map(|tool| tool.listed(hints, None)).collect();
                call.reply(Ok(json!({ "tools": listed })));
                Vec::new()
            }
            Heard::Ask => {
                std::thread::sleep(scramble_control::READY);
                let answered = consent.answer(true).unwrap();
                allowed.push(answered.caller.name);
                answered.run
            }
            Heard::Run(request) => vec![request],
            Heard::Other(call) => {
                call.unknown();
                Vec::new()
            }
            Heard::Nothing => Vec::new(),
        };
        for request in run {
            let Request {
                tool,
                arguments,
                answer,
            } = &request;
            let Some(tool) = tools.iter().find(|known| known.name == tool) else {
                request.unknown();
                continue;
            };
            if tool.start(&mut total, arguments.clone(), answer) == Some(true) {
                std::thread::sleep(Duration::from_millis(500));
                return;
            }
        }
    }
}

struct Server {
    process: Child,
    input: ChildStdin,
    lines: Receiver<Value>,
}

impl Server {
    fn start(folder: &std::path::Path) -> Self {
        let own = std::env::current_exe().unwrap().into_os_string();
        let program = std::env::var_os("SAMPLE_PROGRAM").unwrap_or(own);
        let mut process = Command::new(program)
            .arg("--mcp")
            .env("SAMPLE_APP", "1")
            .env("XDG_RUNTIME_DIR", folder)
            .env("TMPDIR", folder)
            .env("USERNAME", folder.file_name().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = sender.send(serde_json::from_str(&line).unwrap());
            }
        });
        Self {
            input: process.stdin.take().unwrap(),
            process,
            lines,
        }
    }

    fn send(&mut self, message: Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    fn hear(&self) -> Value {
        self.lines.recv_timeout(Duration::from_secs(25)).unwrap()
    }

    fn ask(&mut self, id: u32, method: &str, params: Value) -> Value {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        self.hear()
    }
}

fn main() {
    let bundled = std::env::current_exe()
        .is_ok_and(|program| program.to_string_lossy().contains(".app/Contents"));
    if std::env::args().any(|word| word == "--mcp") {
        return mcp::run(&APP, "1.2.3", "Adds numbers.").unwrap();
    }
    if bundled || std::env::var_os("SAMPLE_APP").is_some() {
        return app();
    }
    let folder = tempfile::tempdir().unwrap();
    let mut server = Server::start(folder.path());
    let hello = json!({
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": { "name": "tester", "version": "1" },
    });
    let started = server.ask(1, "initialize", hello);
    assert_eq!(
        started["result"]["serverInfo"]["name"], "sample",
        "{started}"
    );
    assert_eq!(started["result"]["instructions"], "Adds numbers.");
    server.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let listed = server.ask(2, "tools/list", json!({}));
    assert_eq!(listed["result"]["tools"][0]["name"], "add", "{listed}");
    let schema = &listed["result"]["tools"][0]["inputSchema"];
    assert_eq!(schema["properties"]["by"], json!({ "type": "integer" }));

    let add = json!({ "name": "add", "arguments": { "by": 2 }, "_meta": { "progressToken": 7 } });
    let mut heard = server.ask(3, "tools/call", add);
    let mut progress = Vec::new();
    while heard["method"] == "notifications/progress" {
        progress.push(heard["params"]["message"].as_str().unwrap().to_owned());
        heard = server.hear();
    }
    assert_eq!(progress.last().unwrap(), "Half way");
    assert_eq!(heard["result"]["structuredContent"]["total"], 2, "{heard}");

    let wrong = server.ask(4, "tools/call", json!({ "name": "add", "arguments": {} }));
    assert_eq!(wrong["result"]["isError"], true, "{wrong}");
    let none = server.ask(5, "tools/call", json!({ "name": "fly" }));
    assert_eq!(none["result"]["isError"], true, "{none}");
    let bye = server.ask(6, "tools/call", json!({ "name": "quit" }));
    assert_eq!(bye["result"]["content"][0]["text"], "Bye.", "{bye}");

    let Server {
        mut process,
        input,
        lines,
    } = server;
    drop(input);
    assert!(process.wait().unwrap().success());
    let closed = lines.recv_timeout(Duration::from_secs(5));
    assert_eq!(
        closed,
        Err(mpsc::RecvTimeoutError::Disconnected),
        "a pipe stays open"
    );
    println!("the MCP server starts the app, asks, lists, runs and ends");
}
