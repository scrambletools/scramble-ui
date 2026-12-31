//! Access the clipboard.

use crate::core::clipboard::Kind;
use std::sync::Arc;
use winit::window::{Window, WindowId};

/// A buffer for short-term storage and transfer within and between
/// applications.
pub struct Clipboard {
    state: State,
}

enum State {
    Connected {
        clipboard: window_clipboard::Clipboard,
        // Held until drop to satisfy the safety invariants of
        // `window_clipboard::Clipboard`.
        //
        // Note that the field ordering is load-bearing.
        #[allow(dead_code)]
        window: Arc<Window>,
    },
    Unavailable,
}

impl Clipboard {
    /// Creates a new [`Clipboard`] for the given window.
    pub fn connect(window: Arc<Window>) -> Clipboard {
        // SAFETY: The window handle will stay alive throughout the entire
        // lifetime of the `window_clipboard::Clipboard` because we hold
        // the `Arc<Window>` together with `State`, and enum variant fields
        // get dropped in declaration order.
        #[allow(unsafe_code)]
        let clipboard =
            unsafe { window_clipboard::Clipboard::connect(&window) };

        let state = match clipboard {
            Ok(clipboard) => State::Connected { clipboard, window },
            Err(_) => State::Unavailable,
        };

        Clipboard { state }
    }

    /// Creates a new [`Clipboard`] that isn't associated with a window.
    /// This clipboard will never contain a copied value.
    pub fn unconnected() -> Clipboard {
        Clipboard {
            state: State::Unavailable,
        }
    }

    /// Reads the current content of the [`Clipboard`] as text.
    pub fn read(&self, kind: Kind) -> Option<String> {
        // ANDROID: `window_clipboard` has no Android backend; the app's Java side has the clipboard.
        #[cfg(target_os = "android")]
        if let Some(platform) = crate::android::platform() {
            return match kind {
                Kind::Standard => platform.read_clipboard(),
                Kind::Primary => None,
            };
        }

        // iOS: `window_clipboard` has no backend for it either.
        #[cfg(target_os = "ios")]
        #[allow(unsafe_code)]
        if kind == Kind::Standard {
            // SAFETY: iced reads the clipboard on the main thread.
            return unsafe {
                objc2_ui_kit::UIPasteboard::generalPasteboard().string()
            }
            .map(|text| text.to_string());
        }

        match &self.state {
            State::Connected { clipboard, .. } => match kind {
                Kind::Standard => clipboard.read().ok(),
                Kind::Primary => clipboard.read_primary().and_then(Result::ok),
            },
            State::Unavailable => None,
        }
    }

    /// Writes the given text contents to the [`Clipboard`].
    pub fn write(&mut self, kind: Kind, contents: String) {
        // ANDROID: see `read`.
        #[cfg(target_os = "android")]
        if let Some(platform) = crate::android::platform() {
            if kind == Kind::Standard {
                platform.write_clipboard(contents);
            }

            return;
        }

        #[cfg(target_os = "ios")]
        #[allow(unsafe_code)]
        if kind == Kind::Standard {
            let contents = objc2_foundation::NSString::from_str(&contents);
            // SAFETY: as in `read`.
            unsafe {
                objc2_ui_kit::UIPasteboard::generalPasteboard()
                    .setString(Some(&contents));
            }
            return;
        }

        match &mut self.state {
            State::Connected { clipboard, .. } => {
                let result = match kind {
                    Kind::Standard => clipboard.write(contents),
                    Kind::Primary => {
                        clipboard.write_primary(contents).unwrap_or(Ok(()))
                    }
                };

                match result {
                    Ok(()) => {}
                    Err(error) => {
                        log::warn!("error writing to clipboard: {error}");
                    }
                }
            }
            State::Unavailable => {}
        }
    }

    /// Returns the identifier of the window used to create the [`Clipboard`], if any.
    pub fn window_id(&self) -> Option<WindowId> {
        match &self.state {
            State::Connected { window, .. } => Some(window.id()),
            State::Unavailable => None,
        }
    }
}

impl crate::core::Clipboard for Clipboard {
    fn read(&self, kind: Kind) -> Option<String> {
        self.read(kind)
    }

    fn write(&mut self, kind: Kind, contents: String) {
        self.write(kind, contents);
    }
}
