# scramble-control

How other programs, and a chat in the app, use an app's tools. It draws nothing and has no iced in it: the app shows the questions and settings its own way.

```toml
scramble-control = { git = "https://github.com/scrambletools/scramble-ui", rev = "…", features = ["channel", "mcp", "tools", "chat"] }
```

| Feature | Gives |
| --- | --- |
| | `Consent`, which asks the person before a program controls the app or a tool runs, with `Call`, `Request`, `Answer` and `Output` |
| `channel` | `channel::serve` and `channel::Client`: JSON-RPC on a socket or named pipe that only the person can use |
| `mcp` | `mcp::run`: an MCP server on stdin and stdout that passes calls on to the running app, and starts it when needed |
| `tools` | `Tool`: a tool with its schema made from a Rust type |
| `chat` | `chat::Chat`: a conversation with a model of Anthropic, OpenAI, Google, Ollama or a compatible server, with its models, keys and problems |

A phone has no `mcp`. `scramble-control` needs `scramble-system` for `channel` and `mcp`.

## Tools

```rust
#[derive(Deserialize, JsonSchema)]
struct Rotate {
    /// Degrees, clockwise.
    by: f32,
}

Tool::new("rotate_page", "Rotate the page", Kind::Change, "Turns the page in front.", |app: &mut App, input: Rotate, answer| {
    let task = app.rotate(input.by);
    answer.send(Ok(Output::Text("Turned.".into())));
    task
})
```

`Tool<App, Kind, Next>` leaves two things to the app: `Kind` says what a tool does, such as whether to ask first, and `Next` is what running one gives back, such as a `Task`. A tool may answer later, from any thread: keep a clone of `answer`. `answer.share("Page 3 of 9", 0.3)` tells the caller how far it is. `tool.listed(hints, asks)` is the tool as MCP lists it.

## Calls from other programs

```rust
channel::serve(channel::Address::of(&APP)?, move |call| { let _ = sender.send(call); })?;
```

The app takes each call to its own thread and gives it to its `Consent<Window, Tool>`:

```rust
let rules = Rules { on: settings.control, allowed: &settings.allowed };
match self.consent.hear(call, rules) {
    Heard::Ask => { /* show `asks_about()`, and draw again after READY */ }
    Heard::List(call) => call.reply(Ok(json!({ "tools": listed }))),
    Heard::Run(request) => { /* run it, or `hold` it until the person allows it */ }
    Heard::Other(call) => call.unknown(),
    Heard::Nothing => {}
}
```

`answer(true)` gives the caller's name to keep in the settings and the calls that waited. `hold` and `release` do the same for one tool in one window. The buttons of a new question do nothing until `READY` has passed, so a click meant for something else can't answer it. Tell it when a window closes (`closed`) or the person turns control off (`turned_off`).

In `main`, before any window:

```rust
if std::env::args().any(|word| word == "--mcp") {
    return mcp::run(&APP, env!("CARGO_PKG_VERSION"), INSTRUCTIONS);
}
```

In the Mac App Store's sandbox the system starts the app, as a sandboxed program may not start another.

## A chat in the app

```rust
let chat = Chat::start(choice, key, instructions, tools.iter().map(|tool| ToolSpec::of(&tool.listed(hints, None))).collect(), on_event)?;
chat.say("Turn the page");
```

`on_event` hears `Event::ToolCalls`. The app makes each one a `Call::local`, runs it as any other, and gives all answers to `chat.results` with `ToolResult::of`. Long conversations are summarized before the model's context is full. `list` and `find_server` fill the settings, `test` tries a choice, and a `Problem` says what to tell the person.

Each provider's key goes to `scramble_system::secrets`, see SYSTEM.md. On Android a server may do without https only in the person's own network, which is checked by the number that its name leads to. `needs_https` tells when to ask for an address with https. On every system a server can send its visitors only to itself.

`SCRAMBLE_CHAT_LOG` names a file that gets a line with the sizes and times of each request.
