//! A Mac's menu bar, as `scramble-system` has it, with keys from iced.

use iced::Subscription;
use iced::futures::channel::mpsc;
use iced::keyboard::key::Named;
use iced::keyboard::{self, Modifiers};
pub use scramble_system::menu_bar::*;

/// The ID of each item the person chooses, in place of [`on_chosen`].
pub fn chosen() -> Subscription<String> {
    Subscription::run(|| {
        let (sender, receiver) = mpsc::unbounded();
        on_chosen(move |id| drop(sender.unbounded_send(id.to_owned())));
        receiver
    })
}

/// The key for an item, if a menu can have it.
pub fn key(key: &keyboard::Key, held: Modifiers) -> Option<Key> {
    let key = match key {
        keyboard::Key::Character(text) => {
            let mut characters = text.chars();
            let character = characters.next()?;
            characters.next().is_none().then_some(character)?
        }
        keyboard::Key::Named(named) => named_key(*named)?,
        keyboard::Key::Unidentified => return None,
    };
    Some(Key {
        key: key.to_ascii_lowercase(),
        command: held.logo(),
        shift: held.shift(),
        option: held.alt(),
        control: held.control(),
    })
}

fn named_key(named: Named) -> Option<char> {
    let function = match named {
        Named::ArrowUp => return Some(keys::UP),
        Named::ArrowDown => return Some(keys::DOWN),
        Named::ArrowLeft => return Some(keys::LEFT),
        Named::ArrowRight => return Some(keys::RIGHT),
        Named::Home => return Some(keys::HOME),
        Named::End => return Some(keys::END),
        Named::PageUp => return Some(keys::PAGE_UP),
        Named::PageDown => return Some(keys::PAGE_DOWN),
        Named::Delete => return Some(keys::DELETE),
        Named::Backspace => return Some(keys::BACKSPACE),
        Named::Tab => return Some(keys::TAB),
        Named::Enter => return Some(keys::ENTER),
        Named::Escape => return Some(keys::ESCAPE),
        Named::Space => return Some(' '),
        Named::F1 => 1,
        Named::F2 => 2,
        Named::F3 => 3,
        Named::F4 => 4,
        Named::F5 => 5,
        Named::F6 => 6,
        Named::F7 => 7,
        Named::F8 => 8,
        Named::F9 => 9,
        Named::F10 => 10,
        Named::F11 => 11,
        Named::F12 => 12,
        _ => return None,
    };
    keys::function(function)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_a_menu_can_have() {
        let held = Modifiers::LOGO | Modifiers::SHIFT;
        let made = key(&keyboard::Key::Character("O".into()), held);
        assert_eq!(made, Some(Key::command('o').shift()));
        let none = Modifiers::empty();
        let f5 = key(&keyboard::Key::Named(Named::F5), none);
        assert_eq!(f5, Some(Key::new('\u{F708}')));
        assert_eq!(key(&keyboard::Key::Named(Named::Insert), none), None);
        assert_eq!(key(&keyboard::Key::Character("ab".into()), none), None);
    }
}
