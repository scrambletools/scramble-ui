//! Draws behind a Mac's title bar, and has menus that act on its field and window.

use iced::widget::{column, operation, space, text_input};
use iced::{Element, Event, Subscription, Task, window};
use scramble_ui::menu_bar::{self, Choice, Item, Menu, System};
use scramble_ui::title_bar;

#[derive(Default)]
struct App {
    text: String,
    window: Option<window::Id>,
}

#[derive(Debug, Clone)]
enum Message {
    Typed(String),
    Window(window::Id, window::Event),
    Height(f32),
    Chosen(String),
}

fn menus() -> Vec<Menu> {
    let edit = [
        (System::Cut, "Cut"),
        (System::Copy, "Copy"),
        (System::Paste, "Paste"),
        (System::SelectAll, "Select All"),
    ];
    vec![
        Menu::new("Title", vec![Choice::new("quit", "Quit").into()]),
        Menu::new(
            "Edit",
            edit.map(|(what, title)| Item::System(what, title.into()))
                .into(),
        ),
        Menu::new(
            "Window",
            vec![
                Choice::new("double", "Double Click").into(),
                Item::System(System::FullScreen, "Full Screen".into()),
            ],
        ),
    ]
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    match message {
        Message::Typed(text) => {
            println!("text {text}");
            app.text = text;
        }
        Message::Window(id, window::Event::Opened { .. }) => {
            app.window = Some(id);
            return Task::batch([
                title_bar::height(id).map(Message::Height),
                operation::focus("field"),
            ]);
        }
        Message::Window(id, window::Event::Resized(size)) => {
            println!("size {} {}", size.width, size.height);
            return title_bar::height(id).map(Message::Height);
        }
        Message::Window(..) => {}
        Message::Height(height) => println!("height {height}"),
        Message::Chosen(id) => {
            println!("chosen {id}");
            match (id.as_str(), app.window) {
                ("double", Some(window)) => return title_bar::double_clicked(window),
                _ => return iced::exit(),
            }
        }
    }
    Task::none()
}

fn view(app: &App) -> Element<'_, Message> {
    let field = text_input("Words", &app.text)
        .id("field")
        .on_input(Message::Typed);
    column![space().height(40), field].into()
}

fn main() -> iced::Result {
    menu_bar::show(&menus());
    iced::application(App::default, update, view)
        .title("Title")
        .window(window::Settings {
            size: (400.0, 200.0).into(),
            #[cfg(target_os = "macos")]
            platform_specific: window::settings::PlatformSpecific {
                title_hidden: true,
                titlebar_transparent: true,
                fullsize_content_view: true,
            },
            ..window::Settings::default()
        })
        .subscription(|_| {
            let windows = iced::event::listen_with(|event, _, id| match event {
                Event::Window(event) => Some(Message::Window(id, event)),
                _ => None,
            });
            Subscription::batch([windows, menu_bar::chosen().map(Message::Chosen)])
        })
        .run()
}
