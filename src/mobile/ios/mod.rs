mod fonts;
mod keyboard;
mod screen;

use iced::Subscription;
use iced::window::Event as Window;

use super::{Event, send};

pub use fonts::{fonts, prefer_languages};
pub use iced_widget::ime_context::{set as set_text, show_menu};
pub use keyboard::set_field;
pub use screen::dress;

/// Call it first in `main`. Info.plist names the class `ScrambleScene` as the scene's delegate.
pub fn start() {
    scramble_system::files::scene::start();
    scramble_system::files::on_opened(|files| send(Event::Opened(files)));
    screen::watch();
    keyboard::start();
}

/// The window tells of its new size also as its bars change.
pub fn window() -> Subscription<Event> {
    iced::event::listen_with(|event, _, _| {
        if let iced::Event::Window(Window::Opened { .. } | Window::Resized(_)) = event {
            screen::changed();
        }
        None
    })
}

/// An iPhone's app has no Back that would leave it.
pub fn move_to_background() {}
