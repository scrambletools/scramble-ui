use iced::Theme;
use scramble_control::Output;

use super::*;
use crate::assistant::setup::tests::with_model;
use crate::assistant::trial::{Tasks, serve};

struct Window;

impl Host for Window {
    fn instructions(&self) -> String {
        "You help with a sample.".to_owned()
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "look".to_owned(),
            description: "Looks.".to_owned(),
            schema: json!({ "type": "object", "properties": {} }),
        }]
    }

    fn title(&self, tool: &str) -> String {
        format!("Title of {tool}")
    }

    fn before_them(&self) -> Option<String> {
        Some("page 3".to_owned())
    }
}

/// Goes on until the panel is idle, or waits for the call that is given back.
fn talk(
    panel: &mut Panel,
    assistant: &Assistant,
    tasks: &mut Tasks<PanelMessage>,
    first: PanelMessage,
) -> Option<Call> {
    let mut message = Some(first);
    while let Some(now) = message {
        let (task, ask) = panel.update(now, assistant, &Window);
        tasks.add(task);
        match ask {
            Some(Ask::Run(call, name)) => {
                assert_eq!(name, "small");
                return Some(call);
            }
            Some(ask) => panic!("{ask:?}"),
            None if !panel.busy => return None,
            None => message = tasks.next(),
        }
    }
    None
}

fn outline(panel: &Panel) -> Vec<String> {
    let line = |entry: &Entry| match entry {
        Entry::User(said) => format!("user {said}"),
        Entry::Thought { text, .. } => format!("thought {text}"),
        Entry::Reply(_) => "reply".to_owned(),
        Entry::Tool {
            title,
            state,
            picture,
            ..
        } => format!("tool {title} {state:?} {}", picture.is_some()),
        Entry::Note(note) => format!("note {note}"),
        Entry::Problem(why) => format!("problem {why}"),
    };
    panel.entries.iter().map(line).collect()
}

#[test]
fn a_chat_runs_the_apps_tools() {
    let folder = tempfile::tempdir().unwrap();
    let call = json!({ "content": "", "tool_calls": [{ "function": { "name": "look", "arguments": { "at": 1 } } }] });
    let (address, asked) = serve(vec![
        json!({ "content": "OK" }),
        call.clone(),
        json!({ "content": "It is **red**." }),
        call,
    ]);
    let assistant = with_model(&folder.path().join("assistant.toml"), &address);
    let mut panel = Panel::default();
    let mut tasks = Tasks::new(Task::none());
    panel.input = " What is this? ".to_owned();
    let send = PanelMessage(Event::Send);
    let call = talk(&mut panel, &assistant, &mut tasks, send.clone()).expect("a call");
    assert_eq!(
        call.params,
        json!({ "name": "look", "arguments": { "at": 1 } })
    );
    let mut png = Vec::new();
    let red = ::image::RgbImage::from_pixel(900, 300, ::image::Rgb([200, 0, 0]));
    let as_png = ::image::ImageFormat::Png;
    red.write_to(&mut std::io::Cursor::new(&mut png), as_png)
        .unwrap();
    let seen = vec![Part::Text("A picture".to_owned()), Part::Png(png)];
    call.reply(Ok(Output::Parts(seen).into_result()));
    let answered = tasks.next().unwrap();
    assert!(talk(&mut panel, &assistant, &mut tasks, answered).is_none());
    assert_eq!(
        outline(&panel),
        [
            "user What is this?",
            "tool Title of look Done true",
            "reply"
        ]
    );
    let theme = Theme::Light;
    let view = panel.view(&assistant, "Ask", Place::Beside, &theme);
    let mut shown = iced_test::simulator(view);
    for text in ["What is this?", "Title of look", "small"] {
        assert!(shown.find(text).is_ok(), "{text} is not shown");
    }
    drop(shown);
    let asked = asked.lock().unwrap().clone();
    let last = asked.last().unwrap()["messages"].as_array().unwrap();
    assert_eq!(last[0]["content"], "You help with a sample.");
    assert_eq!(last[1]["content"], "[page 3]\n\nWhat is this?");
    assert!(last[3].to_string().contains("A picture"), "{}", last[3]);

    // What a tool answers after Stop is not heard.
    panel.input = "And now?".to_owned();
    let call = talk(&mut panel, &assistant, &mut tasks, send).expect("a call");
    let stop = PanelMessage(Event::Stop);
    assert!(talk(&mut panel, &assistant, &mut tasks, stop).is_none());
    call.reply(Ok(json!({ "content": [] })));
    let late = tasks.next().unwrap();
    assert!(talk(&mut panel, &assistant, &mut tasks, late).is_none());
    let shown = outline(&panel);
    assert_eq!(
        shown[3..],
        [
            "user And now?",
            "tool Title of look Failed(\"Stopped.\") false"
        ]
    );
}
