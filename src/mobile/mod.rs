//! What a phone or tablet's system does for an app: files, pickers, links, bars, permissions and secrets.
//! Everything here is there on every system, and does nothing or fails off Android; see docs/ANDROID.md.

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod android;
mod field;
mod file;
mod focus;
#[cfg(not(target_os = "android"))]
mod other;
#[cfg(any(target_os = "android", test))]
mod typing;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use iced::futures::{Stream, stream};
use iced::{Padding, Subscription};

#[cfg(target_os = "android")]
use android as platform;
#[cfg(target_os = "android")]
pub use android::{AndroidApp, accent_changes, java, start};
#[cfg(not(target_os = "android"))]
use other as platform;

pub use field::{Enter, Field, Typing};
pub use file::File;
pub use focus::scroll_to_focused;
pub use platform::{
    accent_color, allowed, animations_enabled, ask, create_file, fonts, move_to_background,
    open_link, permission, pick_files, pick_photos, pick_photos_or_files,
};

pub const CAMERA: &str = "android.permission.CAMERA";
pub const MICROPHONE: &str = "android.permission.RECORD_AUDIO";
pub const NOTIFICATIONS: &str = "android.permission.POST_NOTIFICATIONS";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Allowed,
    /// The person said no. After a second no, Android no longer shows the question, and only its settings change it.
    Refused,
    NotAsked,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Photos {
    Pictures,
    Videos,
    Both,
}

/// The words in the choice between photos and files.
#[derive(Debug, Clone, Copy)]
pub struct Choice<'a> {
    pub photos: &'a str,
    pub files: &'a str,
    pub cancel: &'a str,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Screen {
    /// Without the system's bars.
    pub full: bool,
    pub sideways: bool,
    /// The app is dark behind the bars, which gives them light icons.
    pub dark: bool,
}

/// Secrets kept encrypted by a key that never leaves the system's keystore. An app must not change its names, or it loses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Secrets {
    /// The name of the key in the keystore.
    pub key: &'static str,
    /// The name of the preferences that hold the encrypted secrets.
    pub file: &'static str,
}

impl Secrets {
    pub fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        platform::secrets::set(self, name, secret)
    }

    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        platform::secrets::get(self, name)
    }

    pub fn delete(&self, name: &str) -> Result<(), String> {
        platform::secrets::delete(self, name)
    }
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
static AWAKE: AtomicUsize = AtomicUsize::new(0);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn send(event: Event) {
    let mut queue = lock(&QUEUE);
    queue.events.push_back(event);
    if let Some(waker) = queue.waker.take() {
        waker.wake();
    }
}

/// Only the last of several in a row matters.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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
    Subscription::run(queued)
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

/// The screen stays on until every one of these is dropped.
#[derive(Debug)]
#[must_use]
pub struct Awake(());

pub fn keep_awake() -> Awake {
    if AWAKE.fetch_add(1, Ordering::SeqCst) == 0 {
        platform::keep_screen_on();
    }
    Awake(())
}

#[cfg(target_os = "android")]
fn is_awake() -> bool {
    AWAKE.load(Ordering::SeqCst) > 0
}

impl Drop for Awake {
    fn drop(&mut self) {
        if AWAKE.fetch_sub(1, Ordering::SeqCst) == 1 {
            platform::keep_screen_on();
        }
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
