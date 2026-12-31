//! Says what two fingers do over its window, for trying trackpads and touch screens with.

use iced::mouse::{self, ScrollDelta};
use iced::widget::{center, text};
use iced::{Element, Event, Subscription};
use scramble_ui::pinch::{self, Pinch};

struct App {
    size: f32,
    turned: f32,
}

#[derive(Debug, Clone)]
enum Message {
    Pinch(Pinch),
    End,
    Event(Event),
}

fn update(app: &mut App, message: Message) {
    match message {
        Message::Pinch(pinch) => {
            app.size *= pinch.factor;
            app.turned += pinch.turned.0.to_degrees();
        }
        Message::End => println!("size {:.2} turned {:.0}", app.size, app.turned),
        Message::Event(event) => {
            if let Event::Mouse(mouse::Event::WheelScrolled { delta }) = &event
                && pinch::read(&event).is_none()
            {
                match delta {
                    ScrollDelta::Lines { y, .. } => println!("lines {y}"),
                    ScrollDelta::Pixels { y, .. } => println!("pixels {y}"),
                }
            }
        }
    }
}

fn view(app: &App) -> Element<'_, Message> {
    let shown = format!("{:.0}%, {:.0}°", app.size * 100.0, app.turned);
    pinch::area(center(text(shown).size(40)))
        .on_pinch(Message::Pinch)
        .on_end(Message::End)
        .into()
}

fn main() -> iced::Result {
    let app = || App {
        size: 1.0,
        turned: 0.0,
    };
    iced::application(app, update, view)
        .title("Pinch")
        .window_size((400.0, 300.0))
        .subscription(|_| -> Subscription<Message> { iced::event::listen().map(Message::Event) })
        .run()
}
