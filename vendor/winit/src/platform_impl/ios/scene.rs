//! UIKit shows a window only in a scene, which connects after winit has often made its windows.

use std::cell::RefCell;

use objc2::rc::{Retained, Weak};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol};
use objc2_ui_kit::{UIApplication, UICoordinateSpace, UISceneActivationState, UIWindowScene};

use super::window::WinitUIWindow;

thread_local! {
    /// `UIApplication` may leave out windows without a scene.
    static WINDOWS: RefCell<Vec<Weak<WinitUIWindow>>> = const { RefCell::new(Vec::new()) };
}

fn is_without_scene(window: &WinitUIWindow) -> bool {
    match unsafe { window.windowScene() } {
        Some(scene) => unsafe { scene.activationState() == UISceneActivationState::Unattached },
        None => true,
    }
}

fn attach(window: &WinitUIWindow, scene: &UIWindowScene) {
    unsafe { window.setWindowScene(Some(scene)) };
    window.setFrame(unsafe { scene.coordinateSpace() }.bounds());
}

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

fn window_scene(scene: &NSObject) -> Option<Retained<UIWindowScene>> {
    if !scene.is_kind_of::<UIWindowScene>() {
        return None;
    }
    let scene: *const NSObject = scene;
    // SAFETY: We just checked its class.
    unsafe { Retained::retain(scene.cast::<UIWindowScene>().cast_mut()) }
}
