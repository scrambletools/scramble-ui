use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, GetSystemMetrics, MSG, PostThreadMessageW, SM_CXSMICON,
    TranslateMessage, WM_APP,
};

use super::{Chosen, Icon, Item, Tell};

/// The icon belongs to a thread of its own, which reads its messages.
pub struct Shown {
    icons: Option<Sender<Icon>>,
    thread: u32,
    gone: Receiver<()>,
}

impl Shown {
    pub fn new(icon: Icon, tell: Tell) -> Result<Self, String> {
        let (icons, changes) = channel();
        let (sender, began) = channel();
        let (going, gone) = channel();
        std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                run(&icon, &tell, &changes, &sender);
                drop::<Sender<()>>(going);
            })
            .map_err(|error| error.to_string())?;
        let thread = began.recv().map_err(|error| error.to_string())??;
        Ok(Self {
            icons: Some(icons),
            thread,
            gone,
        })
    }

    pub fn change(&self, icon: Icon) {
        if let Some(icons) = &self.icons {
            let _ = icons.send(icon);
            self.wake();
        }
    }

    fn wake(&self) {
        // SAFETY: a message without a pointer, to a thread that may have ended.
        unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.icons = None;
        self.wake();
        // An icon left by a program that ended stays until the pointer passes it. Its thread may wait for the app.
        // SAFETY: a plain question.
        if self.thread != unsafe { GetCurrentThreadId() } {
            let _ = self.gone.recv_timeout(Duration::from_secs(1));
        }
    }
}

fn run(icon: &Icon, tell: &Tell, changes: &Receiver<Icon>, began: &Sender<Result<u32, String>>) {
    let built = TrayIconBuilder::new()
        .with_id(&icon.id)
        .with_menu_on_left_click(false)
        .build();
    let tray = match built {
        Ok(tray) => tray,
        Err(error) => {
            let _ = began.send(Err(error.to_string()));
            return;
        }
    };
    dress(&tray, icon);
    // SAFETY: a plain question.
    let _ = began.send(Ok(unsafe { GetCurrentThreadId() }));
    // SAFETY: the message is filled in before it is read. Zero ends the loop, and less is an error.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: as above.
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        for event in MenuEvent::receiver().try_iter() {
            tell(Chosen::Item(event.id.0));
        }
        for event in TrayIconEvent::receiver().try_iter() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                tell(Chosen::Icon);
            }
        }
        loop {
            match changes.try_recv() {
                Ok(icon) => dress(&tray, &icon),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
    }
}

fn dress(tray: &TrayIcon, icon: &Icon) {
    // SAFETY: a plain question.
    let wanted = unsafe { GetSystemMetrics(SM_CXSMICON) }.unsigned_abs();
    let fits = |width: u32| (width < wanted, width.abs_diff(wanted));
    let picture = icon.pictures.iter().min_by_key(|one| fits(one.width));
    let picture = picture.and_then(|picture| {
        tray_icon::Icon::from_rgba(picture.pixels.clone(), picture.width, picture.height).ok()
    });
    let _ = tray.set_icon(picture);
    let tip = if icon.tip.is_empty() {
        &icon.title
    } else {
        &icon.tip
    };
    let _ = tray.set_tooltip(Some(tip));
    tray.set_menu(menu(&icon.menu).map(|menu| Box::new(menu) as _));
}

fn menu(items: &[Item]) -> Option<Menu> {
    if items.is_empty() {
        return None;
    }
    let menu = Menu::new();
    for item in items {
        let _ = match item {
            Item::Line => menu.append(&PredefinedMenuItem::separator()),
            // One "&" alone underlines the next letter.
            Item::Choice { id, label, enabled } => {
                let label = label.replace('&', "&&");
                menu.append(&MenuItem::with_id(id.as_str(), label, *enabled, None))
            }
        };
    }
    Some(menu)
}

pub fn available() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows_sys::core::w;

    use super::*;

    #[test]
    fn the_icon_is_gone_once_dropped() {
        // SAFETY: plain questions.
        let there = || !unsafe { FindWindowW(w!("tray_icon_app"), std::ptr::null()) }.is_null();
        for _ in 0..20 {
            let shown = Shown::new(Icon::default(), Box::new(|_| ())).unwrap();
            assert!(there());
            drop(shown);
            assert!(!there());
        }
    }
}
