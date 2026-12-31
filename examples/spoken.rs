//! A window with the shared controls, for trying screen readers with.

use iced::widget::{checkbox, column, slider, space, text_input, toggler};
use iced::{Element, Fill};
use scramble_ui::button::{self, Kind};
use scramble_ui::spoken::{Meaning, Role, spoken};
use scramble_ui::{Icon, component, dropdown};

#[derive(Default)]
struct App {
    presses: usize,
    name: String,
    secret: String,
    wifi: bool,
    sound: bool,
    volume: u8,
    paper: Option<&'static str>,
    asks: bool,
    row: Option<usize>,
}

#[derive(Debug, Clone)]
enum Message {
    Press,
    Name(String),
    Secret(String),
    Wifi(bool),
    Sound(bool),
    Volume(u8),
    Paper(&'static str),
    Ask(bool),
    Row(usize),
}

fn update(app: &mut App, message: Message) {
    match message {
        Message::Press => app.presses += 1,
        Message::Name(name) => app.name = name,
        Message::Secret(secret) => app.secret = secret,
        Message::Wifi(on) => app.wifi = on,
        Message::Sound(on) => app.sound = on,
        Message::Volume(volume) => app.volume = volume,
        Message::Paper(paper) => app.paper = Some(paper),
        Message::Ask(asks) => app.asks = asks,
        Message::Row(row) => app.row = Some(row),
    }
}

fn view(app: &App) -> Element<'_, Message> {
    let rows = (0..40).map(|row| {
        component::list_row(
            None,
            format!("Row {row}"),
            0.0,
            app.row == Some(row),
            Some(Message::Row(row)),
        )
        .into()
    });
    let page = column![
        component::section("Controls"),
        iced::widget::text(format!("Pressed {} times", app.presses)),
        scramble_ui::row![
            component::tool(Icon::Add, "Add one", Some(Message::Press)),
            component::tool(Icon::Close, "Remove one", None),
            scramble_ui::button(Kind::Filled, "Ask").on_press(Message::Ask(true)),
        ]
        .spacing(8),
        text_input("Your name", &app.name).on_input(Message::Name),
        text_input("Password", &app.secret)
            .secure(true)
            .on_input(Message::Secret),
        checkbox(app.wifi).label("Wi-Fi").on_toggle(Message::Wifi),
        toggler(app.sound).label("Sound").on_toggle(Message::Sound),
        spoken(
            Meaning::new(Role::Slider).label("Volume"),
            slider(0..=10, app.volume, Message::Volume),
        ),
        dropdown::pick(["A4", "Letter"], app.paper, Message::Paper).placeholder("Paper"),
        component::scroll(column(rows).width(Fill)).height(Fill),
        space().height(4),
    ]
    .spacing(8)
    .padding(16);
    if app.asks {
        component::dialog(
            page,
            None,
            "Start over?",
            "This sets everything back.",
            vec![
                button::button(Kind::Text, "Cancel")
                    .on_press(Message::Ask(false))
                    .into(),
            ],
        )
    } else {
        page.into()
    }
}

fn main() -> iced::Result {
    iced::application(App::default, update, view)
        .title("Spoken")
        .window_size([480.0, 720.0])
        .run()
}
