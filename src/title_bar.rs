//! A Mac's title bar, for windows that draw behind a transparent one. Elsewhere it has no height and does nothing.

use iced::{Task, window};

/// What the window keeps above the area it lays content out in. It is zero in full screen, where the bar slides in over the content, so ask again when the window's size changes.
pub fn height(id: window::Id) -> Task<f32> {
    window::run(id, |window| {
        #[cfg(target_os = "macos")]
        return mac::height(window);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            0.0
        }
    })
}

/// Does what the person has a double click on a title bar do. The system does so itself only for clicks it receives, and those on the content under a transparent bar go to the app.
pub fn double_clicked<T: Send + 'static>(id: window::Id) -> Task<T> {
    window::run(id, |window| {
        #[cfg(target_os = "macos")]
        mac::double_clicked(window);
        #[cfg(not(target_os = "macos"))]
        let _ = window;
    })
    .discard()
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac {
    use iced::window::Window;
    use iced::window::raw_window_handle::RawWindowHandle;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSView, NSWindow};
    use objc2_foundation::{NSUserDefaults, ns_string};

    fn native(window: &dyn Window) -> Option<Retained<NSWindow>> {
        let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the window is open and lends its content view, on the main thread.
        unsafe { handle.ns_view.cast::<NSView>().as_ref() }.window()
    }

    pub fn height(window: &dyn Window) -> f32 {
        native(window).map_or(0.0, |window| {
            let content = window.contentLayoutRect();
            (window.frame().size.height - content.size.height).max(0.0) as f32
        })
    }

    pub fn double_clicked(window: &dyn Window) {
        let Some(window) = native(window) else {
            return;
        };
        let settings = NSUserDefaults::standardUserDefaults();
        let action = settings.stringForKey(ns_string!("AppleActionOnDoubleClick"));
        match action.map(|action| action.to_string()).as_deref() {
            Some("Minimize") => window.performMiniaturize(None),
            Some("None") => {}
            None if settings.boolForKey(ns_string!("AppleMiniaturizeOnDoubleClick")) => {
                window.performMiniaturize(None);
            }
            _ => window.performZoom(None),
        }
    }
}
