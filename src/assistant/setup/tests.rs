use std::path::Path;

use super::*;
use crate::assistant::trial::{APP, Tasks, serve};

fn settle(assistant: &mut Assistant, task: Task<Message>) {
    let mut tasks = Tasks::new(task);
    while let Some(message) = tasks.next() {
        tasks.add(assistant.update(message));
    }
}

/// An assistant with the server's model added.
pub fn with_model(file: &Path, address: &str) -> Assistant {
    let mut assistant = Assistant::new(APP, Some(file.to_owned()), None);
    let _ = assistant.update(Message(Event::Address(address.to_owned())));
    for event in [Event::Search, Event::Add("small:latest".to_owned())] {
        let task = assistant.update(Message(event));
        settle(&mut assistant, task);
    }
    assistant
}

#[test]
fn a_model_is_found_tried_added_and_removed() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("assistant.toml");
    let (address, asked) = serve(Vec::new());
    let mut assistant = with_model(&file, &address);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(assistant.used(), Some("ollama-small:latest"));
    let [model] = load(&file).unwrap().try_into().unwrap();
    assert_eq!(
        (model.shown_name(), model.vision),
        ("small".to_owned(), Some(false))
    );
    assert_eq!(model.address, Some(address));
    assert_eq!(assistant.models(), std::slice::from_ref(&model));

    // Another app sees it, and keeps to the model it uses.
    let again = Assistant::new(APP, Some(file.clone()), Some("gone".to_owned()));
    assert_eq!(again.model(again.used()), Some(&model));

    let remove = assistant.update(Message(Event::Remove(model.id.clone())));
    settle(&mut assistant, remove);
    assert_eq!((assistant.models(), assistant.used()), (&[][..], None));
    assert_eq!(load(&file).unwrap(), []);
}

#[test]
fn a_file_that_cant_be_read_loses_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("assistant.toml");
    std::fs::write(&file, "models = 1").unwrap();
    let assistant = Assistant::new(APP, Some(file.clone()), Some("kept".to_owned()));
    assert_eq!(assistant.used(), Some("kept"));
    assert!(assistant.error.is_some());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "models = 1");
}

fn found_here(width: f32) -> (iced::Rectangle, iced::Rectangle) {
    let mut assistant = Assistant::new(APP, None, None);
    let address = "http://localhost:1234".to_owned();
    assistant.form = Form::new(Provider::OpenAiCompatible);
    assistant.form.found = Found::Models(Some(address), Vec::new());
    let size = iced::Size::new(width, 800.0);
    let settings = iced::Settings {
        fonts: crate::font::files().collect(),
        default_font: crate::font::TEXT,
        ..iced::Settings::default()
    };
    let view = assistant.view();
    let mut shown = iced_test::Simulator::with_size(settings, size, view);
    let said = "OpenAI-compatible server is running at localhost:1234.";
    let text = shown.find(said).expect("the address is shown");
    let button = shown.find("Look again").expect("the button is shown");
    (text.bounds(), button.bounds())
}

#[test]
fn a_phones_buttons_are_below_the_text() {
    let (text, button) = found_here(342.0);
    assert!(text.width > 250.0, "{text:?}");
    assert!(button.y >= text.y + text.height, "{button:?}");
    let (text, button) = found_here(600.0);
    assert!(
        (text.center_y() - button.center_y()).abs() < 2.0,
        "{text:?} {button:?}"
    );
    assert!(button.x > text.x + text.width);
}
