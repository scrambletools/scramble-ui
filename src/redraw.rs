//! Draws the windows again from any thread, as when a live picture has come, without building the interface anew.

use std::sync::atomic::{AtomicBool, Ordering};

use iced::Task;
use iced_runtime::{Action, task, window};

use crate::inbox::Inbox;

static ASKED: AtomicBool = AtomicBool::new(false);
static INBOX: Inbox<()> = Inbox::new();

/// Asks for every window to be drawn. What is asked before that happens is drawn with it.
pub fn soon() {
    if !ASKED.swap(true, Ordering::AcqRel) {
        INBOX.send(());
    }
}

/// Does what [`soon`] asks. Return it once from the app's start.
pub fn start<T: Send + 'static>() -> Task<T> {
    Task::run(INBOX.stream(), |()| ()).then(|()| {
        ASKED.store(false, Ordering::Release);
        task::effect(Action::Window(window::Action::RedrawAll))
    })
}

#[cfg(test)]
mod tests {
    use iced::futures::executor::block_on;
    use iced::futures::{FutureExt, StreamExt};

    use super::*;

    #[test]
    fn asking_often_draws_once() {
        soon();
        soon();
        let mut stream = task::into_stream(start::<()>()).expect("a stream");
        let is_draw = |action| matches!(action, Some(Action::Window(window::Action::RedrawAll)));
        assert!(is_draw(block_on(stream.next())));
        assert!(stream.next().now_or_never().is_none());
        soon();
        assert!(is_draw(block_on(stream.next())));
    }
}
