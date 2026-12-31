# The assistant

`scramble_ui::assistant` is a chat with a language model beside a window's content, and the tab of the settings where the person adds models. The app says what its tools are, runs them, and keeps which model it uses. Everything else is here, with its texts in 38 languages.

A model added in one app is there in the others. The models are in one file, `scramble/assistant.toml` in the config folder, and their API keys are in the system's store of secrets.

`examples/assistant.rs` is a whole app with one tool:

```
cargo run --example assistant --features assistant -- models.toml
```

## Set up

```toml
scramble-ui = { git = "https://github.com/scrambletools/scramble-ui", rev = "…", features = ["assistant"] }
scramble-control = { git = "https://github.com/scrambletools/scramble-ui", rev = "…", features = ["chat"] }
```

The feature is off by default, because it brings `scramble-control`'s chat and a picture decoder. Without it, the module still has the file of models: `Model`, `load`, `change`, `changes` and `adopt`.

```rust
use scramble_ui::assistant::{self, App, Assistant};
use scramble_ui::system::secrets::Secrets;

const APP: App = App {
    name: "sample",
    secrets: Secrets { service: assistant::keychain_service(PRODUCTION), key: "sample", file: "keys" },
    old_secrets: None,
};

scramble_ui::set_language("pt-BR");
let assistant = Assistant::new(APP, assistant::file(PRODUCTION), settings.assistant_model.clone());
```

- `set_language` is for the texts that come with the kit, the updater's too. Call it whenever the app's language changes. Texts from right to left also need `dir::set_right_to_left`, as the rest of the kit does.
- On Android, where apps can't share a file, give one in the app's own folder in place of `assistant::file`.
- An app that kept keys under a name of its own before gives that as `old_secrets`. They are found there and moved. `Assistant::adopt` takes models the app kept in its own settings, with their keys.

## The settings

```rust
Assistant(assistant::Message),

self.assistant.view().map(Message::Assistant)

Message::Assistant(message) => {
    let task = self.assistant.update(message).map(Message::Assistant);
    self.keep_the_model();
    task
}

self.assistant.subscription().map(Message::Assistant)
```

`view` is the content of a tab; the app puts it in its settings dialog. Give the task of `Assistant::shown` back as the tab comes up, so that it looks for a server. The subscription hears what another app changes in the models.

`used` is the id of the model in use. The app keeps it in its own settings, so compare the two after each message:

```rust
if self.settings.assistant_model.as_deref() != self.assistant.used() {
    self.settings.assistant_model = self.assistant.used().map(str::to_owned);
    self.save_settings();
}
```

A model is added only after it has answered. Nothing is sent to a provider on the internet before the person allows it with a switch.

## The panel

Each window has its own `Panel`, which keeps its chat while it is closed.

```rust
Panel(window::Id, PanelMessage),

let panel = window.panel.view(&self.assistant, "Ask about this file", place, &theme);

Message::Panel(id, message) => {
    let host = Window { app: self, id };
    let (task, ask) = panel.update(message, &self.assistant, &host);
    match ask {
        Some(Ask::Run(call, model)) => self.run_tool(id, call, model),
        Some(Ask::Use(model)) => self.assistant.choose(model),
        Some(Ask::Settings) => self.open_settings(),
        Some(Ask::Close) => panel.open = false,
        None => {}
    }
    task.map(move |message| Message::Panel(id, message))
}
```

`Place::Beside` is for a wide window, on its right, and the person can drag its edge. `Place::Below` covers a phone's window from below. `panel.width()` is how much room it takes beside. After opening it, `panel.focus()` puts the cursor in its field.

The app answers four questions about the window as a `Host`:

| | |
| --- | --- |
| `instructions` | What the model is told of the app and its tools |
| `tools` | The tools, as a list of `ToolSpec` |
| `title` | What the panel calls a tool, in the person's language |
| `before_them` | What the person has before them, such as a page and what they selected, which goes with their message |

## Running a tool

`Ask::Run` has a `scramble_control::Call` for `tools/call`, the same as one that comes over the control channel, so one function runs both. Its arguments are in `call.params["arguments"]`, where the app adds which window it is. Answer with `call.reply`, at once or later. A picture in the answer shows in the panel. The model's tools run one at a time.

After Stop or a new chat the panel drops the answer of a tool that still runs.
