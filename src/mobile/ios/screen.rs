use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::Mutex;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use iced::Padding;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, msg_send};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName, NSValue};
use objc2_ui_kit::{
    NSValueUIGeometryExtensions, UIApplication, UIApplicationWillResignActiveNotification,
    UIDevice, UIInterfaceOrientation, UIInterfaceOrientationMask, UIKeyboardFrameEndUserInfoKey,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification, UIStatusBarStyle,
    UIUserInterfaceIdiom, UIWindow,
};

use crate::mobile::{Event, Screen, insets, lock, send, send_insets};

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

thread_local! {
    /// How much of the window's bottom the keyboard covers.
    static KEYBOARD: Cell<f32> = const { Cell::new(0.0) };
    static TURNED: Cell<Option<u8>> = const { Cell::new(None) };
    /// The look the bars have, and whether the status bar has no room.
    static NOW: Cell<Option<(Screen, bool)>> = const { Cell::new(None) };
}

fn window(main: MainThreadMarker) -> Option<Retained<UIWindow>> {
    #[allow(deprecated)]
    let windows = UIApplication::sharedApplication(main).windows();
    windows
        .iter()
        .find(|window| window.class().name().to_bytes() == b"WinitUIWindow")
}

pub fn on_main(run: impl FnOnce(&UIWindow, MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        if let Some(window) = window(main) {
            run(&window, main);
        }
    });
}

fn hear(name: &NSNotificationName, told: impl Fn(&NSNotification) + 'static) {
    let told = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: UIKit's notification lasts through the call.
        told(unsafe { notification.as_ref() });
    });
    // SAFETY: UIKit posts these on the main thread, and the center keeps the block as long as the app runs.
    let _ = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            None,
            &told,
        )
    };
}

pub fn watch() {
    // SAFETY: names the system has.
    let (changes, hides, leaves) = unsafe {
        (
            UIKeyboardWillChangeFrameNotification,
            UIKeyboardWillHideNotification,
            UIApplicationWillResignActiveNotification,
        )
    };
    hear(changes, |notification| {
        KEYBOARD.set(covered(notification).unwrap_or(0.0));
        changed();
    });
    hear(hides, |_| {
        KEYBOARD.set(0.0);
        changed();
    });
    hear(leaves, |_| send(Event::Leaving));
}

fn covered(notification: &NSNotification) -> Option<f32> {
    let window = window(MainThreadMarker::new()?)?;
    let info = notification.userInfo()?;
    // SAFETY: the system's own key.
    let frame = info.objectForKey(unsafe { UIKeyboardFrameEndUserInfoKey })?;
    let frame = frame.downcast::<NSValue>().ok()?;
    // SAFETY: UIKit gives a rectangle under this key.
    let frame = window.convertRect_fromWindow(unsafe { frame.CGRectValue() }, None);
    let bounds = window.bounds();
    // An iPad's small floating keyboard covers no whole edge.
    let whole = frame.size.width >= bounds.size.width * 0.9;
    let over = bounds.origin.y + bounds.size.height - frame.origin.y;
    whole.then_some(over.clamp(0.0, bounds.size.height) as f32)
}

pub fn dress(screen: Screen) -> bool {
    *lock(&SCREEN) = Some(screen);
    on_main(dress_now);
    true
}

pub fn changed() {
    on_main(|window, main| {
        dress_now(window, main);
        let mut room = room(window, main);
        room.bottom = room.bottom.max(KEYBOARD.get());
        if insets() != room {
            send_insets(room);
        }
        if let Some(turned) = turned(window)
            && TURNED.replace(Some(turned)) != Some(turned)
        {
            send(Event::Turned(turned));
        }
    });
}

fn turned(window: &UIWindow) -> Option<u8> {
    #[allow(deprecated)]
    let way = window.windowScene()?.interfaceOrientation();
    match way {
        UIInterfaceOrientation::Portrait => Some(0),
        UIInterfaceOrientation::LandscapeRight => Some(1),
        UIInterfaceOrientation::PortraitUpsideDown => Some(2),
        UIInterfaceOrientation::LandscapeLeft => Some(3),
        _ => None,
    }
}

fn is_phone(main: MainThreadMarker) -> bool {
    UIDevice::currentDevice(main).userInterfaceIdiom() == UIUserInterfaceIdiom::Phone
}

fn is_sideways(window: &UIWindow) -> bool {
    let size = window.bounds().size;
    size.width > size.height
}

fn room(window: &UIWindow, main: MainThreadMarker) -> Padding {
    let room = window.safeAreaInsets();
    let room = Padding {
        top: room.top as f32,
        right: room.right as f32,
        bottom: room.bottom as f32,
        left: room.left as f32,
    };
    if is_phone(main) {
        as_held(room, is_sideways(window))
    } else {
        room
    }
}

/// UIKit keeps giving the room for the way the iPhone was first held, so it is turned here.
fn as_held(room: Padding, sideways: bool) -> Padding {
    const HOME: (f32, f32) = (34.0, 21.0);
    let beside = room.left > 0.0 && room.right > 0.0;
    if sideways && !beside {
        // An iPhone with a home button keeps no room on its side.
        let camera = if room.bottom > 0.0 { room.top } else { 0.0 };
        Padding {
            top: 0.0,
            right: camera,
            bottom: if room.bottom > 0.0 { HOME.1 } else { 0.0 },
            left: camera,
        }
    } else if !sideways && beside {
        Padding {
            top: room.left,
            right: 0.0,
            bottom: HOME.0,
            left: 0.0,
        }
    } else {
        room
    }
}

fn dress_now(window: &UIWindow, main: MainThreadMarker) {
    let Some(screen) = *lock(&SCREEN) else {
        return;
    };
    // An iPhone on its side leaves the status bar no room.
    let bare = is_sideways(window) && is_phone(main);
    if NOW.get() == Some((screen, bare)) {
        return;
    }
    let Some(controller) = window.rootViewController() else {
        return;
    };
    NOW.set(Some((screen, bare)));
    let style = if screen.dark {
        UIStatusBarStyle::LightContent
    } else {
        UIStatusBarStyle::DarkContent
    };
    let ways = if screen.sideways {
        UIInterfaceOrientationMask::Landscape
    } else {
        UIInterfaceOrientationMask::All
    };
    // SAFETY: setters of the copy of winit in vendor/, with the types it gives them.
    unsafe {
        let _: () = msg_send![&*controller, setPrefersStatusBarHidden: screen.full || bare];
        let _: () = msg_send![&*controller, setPrefersHomeIndicatorAutoHidden: screen.full];
        let _: () = msg_send![&*controller, setPreferredStatusBarStyle: style];
        let _: () = msg_send![&*controller, setSupportedInterfaceOrientations: ways];
    }
    controller.setNeedsStatusBarAppearanceUpdate();
    controller.setNeedsUpdateOfHomeIndicatorAutoHidden();
    controller.setNeedsUpdateOfSupportedInterfaceOrientations();
}
