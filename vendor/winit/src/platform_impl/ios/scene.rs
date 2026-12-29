//! Windows in apps with UIKit's scene life cycle, which iOS 27 asks of apps built with its SDK.
//!
//! UIKit shows a window there only once it belongs to a scene. The scene connects after the app
//! has finished launching, by when the event loop has often made its windows, so those are given
//! to the scene as it connects, and later windows to the scene there is.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol};
use objc2_ui_kit::{UIApplication, UICoordinateSpace, UISceneActivationState, UIWindowScene};

use super::window::WinitUIWindow;

thread_local! {
    /// Every window made, as `UIApplication` may leave out those without a scene.
    static WINDOWS: RefCell<Vec<Weak<WinitUIWindow>>> = const { RefCell::new(Vec::new()) };
}

/// Whether a window belongs to no scene, or to one that has disconnected.
fn is_without_scene(window: &WinitUIWindow) -> bool {
    match unsafe { window.windowScene() } {
        Some(scene) => unsafe { scene.activationState() == UISceneActivationState::Unattached },
        None => true,
    }
}

fn attach(window: &WinitUIWindow, scene: &UIWindowScene) {
    unsafe { window.setWindowScene(Some(scene)) };
    // The scene can be smaller than the screen, as with windows on iPad.
    window.setFrame(unsafe { scene.coordinateSpace() }.bounds());
}

/// Remembers a new window, and gives it to the scene already connected, if any.
pub(super) fn add_window(mtm: MainThreadMarker, window: &Retained<WinitUIWindow>) {
    WINDOWS.with(|windows| {
        let mut windows = windows.borrow_mut();
        windows.retain(|window| window.load().is_some());
        windows.push(Weak::from_retained(window));
    });

    if !is_without_scene(window) {
        return;
    }
    let scenes = unsafe { UIApplication::sharedApplication(mtm).connectedScenes() };
    for scene in scenes.iter() {
        if let Some(scene) = window_scene(scene) {
            attach(window, &scene);
            return;
        }
    }
}

/// A scene has connected: `UISceneWillConnectNotification`, whose object is the scene.
pub(super) fn did_connect(_mtm: MainThreadMarker, scene: &NSObject) {
    let Some(scene) = window_scene(scene) else { return };
    // Attaching sends events, on which the app can make windows, so nothing stays borrowed.
    let windows: Vec<_> =
        WINDOWS.with(|windows| windows.borrow().iter().filter_map(Weak::load).collect());
    for window in windows {
        if !is_without_scene(&window) {
            continue;
        }
        attach(&window, &scene);
        if window.isHidden() {
            unsafe { window.makeKeyWindow() };
        } else {
            window.makeKeyAndVisible();
        }
    }
}

/// `scene` as a window scene, which others, such as CarPlay's, are not.
fn window_scene(scene: &NSObject) -> Option<Retained<UIWindowScene>> {
    if !scene.is_kind_of::<UIWindowScene>() {
        return None;
    }
    let scene: *const NSObject = scene;
    // SAFETY: We just checked its class.
    unsafe { Retained::retain(scene.cast::<UIWindowScene>().cast_mut()) }
}
