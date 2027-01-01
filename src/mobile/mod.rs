//! What a phone or tablet's system does for an app: files from other apps, bars and the keyboard.
//! Everything here is there on every system, and does nothing on a desktop; see docs/ANDROID.md and docs/IPHONE.md.

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod android;
mod field;
mod focus;
#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod ios;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod other;
#[cfg(any(target_os = "android", test))]
mod typing;

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use iced::futures::{Stream, stream};
use iced::{Padding, Point, Subscription};

#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_os = "android")]
pub use android::{AndroidApp, java, start};
#[cfg(target_os = "ios")]
use ios as platform;
#[cfg(target_os = "ios")]
pub use ios::start;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use other as platform;

pub use field::{Enter, Field, Typing};
pub use focus::scroll_to_focused;
pub use platform::{fonts, move_to_background, prefer_languages};
pub use scramble_system::files::File;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Files and links another app handed over, also those that started this app.
    Opened(Vec<File>),
    /// The room the system's bars, the camera's cutout and the keyboard take.
    Insets(Padding),
    /// How far the screen is turned from its natural way up, in quarters.
    Turned(u8),
    /// Another app comes to the front, and the system may end this one without a word.
    Leaving,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Screen {
    /// Without the system's bars.
    pub full: bool,
    pub sideways: bool,
    /// The app is dark behind the bars, which gives them light icons.
    pub dark: bool,
}

struct Queue {
    events: VecDeque<Event>,
    waker: Option<Waker>,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    events: VecDeque::new(),
    waker: None,
});
static INSETS: Mutex<Padding> = Mutex::new(Padding::ZERO);
static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
fn send(event: Event) {
    let mut queue = lock(&QUEUE);
    queue.events.push_back(event);
    if let Some(waker) = queue.waker.take() {
        waker.wake();
    }
}

/// Only the last of several in a row matters.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
fn send_insets(insets: Padding) {
    *lock(&INSETS) = insets;
    lock(&QUEUE)
        .events
        .pop_back_if(|last| matches!(last, Event::Insets(_)));
    send(Event::Insets(insets));
}

fn queued() -> impl Stream<Item = Event> {
    stream::poll_fn(|context| {
        let mut queue = lock(&QUEUE);
        match queue.events.pop_front() {
            Some(event) => Poll::Ready(Some(event)),
            None => {
                queue.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    })
}

/// What happens is kept until the app listens. Listen in one place only.
pub fn events() -> Subscription<Event> {
    Subscription::batch([Subscription::run(queued), platform::window()])
}

/// The text in a field with the focus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Edited<'a> {
    /// What is before the caret or the selection.
    pub before: &'a str,
    pub selected: &'a str,
    pub after: &'a str,
    /// Backspace and Delete take a whole 👍🏽, and not only its color.
    pub whole_graphemes: bool,
}

/// For a text field of an app's own: call it each time before the field requests the input method.
pub fn tell_keyboard(edited: Edited<'_>) {
    platform::set_text(
        edited.before,
        edited.selected,
        edited.after,
        edited.whole_graphemes,
    );
}

/// For a text field of an app's own: Cut, Copy, Paste and Select all at a place in the window.
/// What is chosen comes to the field as Ctrl with X, C, V or A.
pub fn show_edit_menu(place: Point, selected: bool) {
    platform::show_menu(place, selected);
}

/// The last [`Event::Insets`].
pub fn insets() -> Padding {
    *lock(&INSETS)
}

/// Call it whenever the app's look may have changed: only a change reaches the system.
pub fn dress(screen: Screen) {
    let mut now = lock(&SCREEN);
    if *now != Some(screen) && platform::dress(screen) {
        *now = Some(screen);
    }
}

#[cfg(test)]
mod tests {
    use iced::futures::{FutureExt, StreamExt};

    use super::*;

    #[test]
    fn events_wait_for_the_app_and_outlive_a_listener() {
        send(Event::Leaving);
        send(Event::Turned(1));
        let mut first = Box::pin(queued());
        assert_eq!(first.next().now_or_never(), Some(Some(Event::Leaving)));
        drop(first);
        let mut second = Box::pin(queued());
        assert_eq!(second.next().now_or_never(), Some(Some(Event::Turned(1))));
        assert_eq!(second.next().now_or_never(), None);
        send_insets(Padding::new(1.0));
        send_insets(Padding::new(2.0));
        let last = Some(Event::Insets(Padding::new(2.0)));
        assert_eq!(second.next().now_or_never(), Some(last));
        assert_eq!(second.next().now_or_never(), None);
        assert_eq!(insets(), Padding::new(2.0));
        let waiting = std::thread::spawn(move || iced::futures::executor::block_on(second.next()));
        std::thread::sleep(std::time::Duration::from_millis(50));
        send(Event::Turned(2));
        assert_eq!(waiting.join().unwrap(), Some(Event::Turned(2)));
    }
}
