//! What other threads tell the app, kept until it listens.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use iced::futures::{Stream, stream};

/// Keep it in a `static`, send to it from any thread, and listen with `Subscription::run(|| INBOX.stream())`.
pub struct Inbox<T>(Mutex<Queue<T>>);

struct Queue<T> {
    waiting: VecDeque<T>,
    listener: Option<Waker>,
}

impl<T> Inbox<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(Queue {
            waiting: VecDeque::new(),
            listener: None,
        }))
    }

    fn queue(&self) -> MutexGuard<'_, Queue<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn send(&self, what: T) {
        let mut queue = self.queue();
        queue.waiting.push_back(what);
        let listener = queue.listener.take();
        drop(queue);
        if let Some(listener) = listener {
            listener.wake();
        }
    }

    /// All that was sent, in order. Listen in one place only.
    pub fn stream(&self) -> impl Stream<Item = T> + '_ {
        stream::poll_fn(|context| {
            let mut queue = self.queue();
            match queue.waiting.pop_front() {
                Some(what) => Poll::Ready(Some(what)),
                None => {
                    queue.listener = Some(context.waker().clone());
                    Poll::Pending
                }
            }
        })
    }
}

impl<T> Default for Inbox<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use iced::futures::StreamExt;
    use iced::futures::executor::block_on;

    use super::*;

    #[test]
    fn a_listener_hears_what_came_before_and_from_other_threads() {
        static INBOX: Inbox<u8> = Inbox::new();
        INBOX.send(1);
        let sending = std::thread::spawn(|| {
            for what in 2..=50 {
                std::thread::yield_now();
                INBOX.send(what);
            }
        });
        let heard: Vec<u8> = block_on(INBOX.stream().take(50).collect());
        assert_eq!(heard, (1..=50).collect::<Vec<_>>());
        sending.join().unwrap();
    }
}
