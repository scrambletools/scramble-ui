use std::sync::mpsc::Sender;

use objc2::rc::Retained;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject, NSString};

use super::Look;

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Sender<()>]
    #[name = "ScrambleLookObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(changed:))]
        fn changed(&self, _: &NSNotification) {
            let _ = self.ivars().send(());
        }
    }
);

impl Observer {
    fn new(changed: Sender<()>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(changed);
        // SAFETY: NSObject's plain initializer.
        unsafe { msg_send![super(this), init] }
    }

    fn hear(&self, center: &NSNotificationCenter, name: &NSString) {
        // SAFETY: the observer has this method, and takes itself off before it is gone.
        unsafe { center.addObserver_selector_name_object(self, sel!(changed:), Some(name), None) };
    }
}

pub struct Watch {
    observer: Retained<Observer>,
    centers: Vec<Retained<NSNotificationCenter>>,
}

// SAFETY: the observer only holds a sender, and any thread may take an observer off a center.
unsafe impl Send for Watch {}
// SAFETY: as above, and nothing of it is reached from outside.
unsafe impl Sync for Watch {}

impl Drop for Watch {
    fn drop(&mut self) {
        for center in &self.centers {
            // SAFETY: the observer is an object still.
            unsafe { center.removeObserver(&self.observer) };
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use objc2::runtime::AnyObject;
    use objc2::{ClassType, Message};
    use objc2_app_kit::{
        NSColor, NSColorSpace, NSSystemColorsDidChangeNotification, NSWorkspace,
        NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
    };
    use objc2_foundation::{
        NSDistributedNotificationCenter, NSNotificationSuspensionBehavior, NSUserDefaults,
        ns_string,
    };

    use super::*;

    pub fn read() -> Look {
        let dark = NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("AppleInterfaceStyle"))
            .is_some_and(|style| style.to_string().eq_ignore_ascii_case("dark"));
        let part = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let accent = NSColor::controlAccentColor()
            .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
            .map(|color| {
                [
                    part(color.redComponent()),
                    part(color.greenComponent()),
                    part(color.blueComponent()),
                ]
            });
        let still = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        Look {
            dark: Some(dark),
            accent,
            text_scale: 1.0,
            animations: Some(!still),
        }
    }

    pub fn watch(changed: Sender<()>) -> Watch {
        let observer = Observer::new(changed);
        let to_all = NSDistributedNotificationCenter::defaultCenter();
        for name in [
            ns_string!("AppleInterfaceThemeChangedNotification"),
            ns_string!("AppleColorPreferencesChangedNotification"),
        ] {
            // SAFETY: as in `hear`. An app behind others hears it at once too.
            unsafe {
                to_all.addObserver_selector_name_object_suspensionBehavior(
                    AsRef::<AnyObject>::as_ref(&*observer),
                    sel!(changed:),
                    Some(name),
                    None,
                    NSNotificationSuspensionBehavior::DeliverImmediately,
                );
            }
        }
        let own = NSNotificationCenter::defaultCenter();
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: names the system has.
        unsafe {
            observer.hear(&own, NSSystemColorsDidChangeNotification);
            observer.hear(
                &workspace,
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
            );
        }
        Watch {
            observer,
            centers: vec![to_all.as_super().retain(), own, workspace],
        }
    }
}

#[cfg(target_os = "ios")]
mod system {
    use dispatch2::run_on_main;
    use objc2_ui_kit::{
        UIAccessibilityIsReduceMotionEnabled,
        UIAccessibilityReduceMotionStatusDidChangeNotification,
        UIApplicationDidBecomeActiveNotification, UIContentSizeCategoryDidChangeNotification,
        UIFontMetrics, UIScreen, UITraitEnvironment, UIUserInterfaceStyle,
    };

    use super::*;

    const BODY: f64 = 17.0;

    pub fn read() -> Look {
        run_on_main(|main| {
            #[allow(deprecated)]
            let traits = UIScreen::mainScreen(main).traitCollection();
            Look {
                // SAFETY: only reads a value.
                dark: match unsafe { traits.userInterfaceStyle() } {
                    UIUserInterfaceStyle::Dark => Some(true),
                    UIUserInterfaceStyle::Light => Some(false),
                    _ => None,
                },
                accent: None,
                text_scale: (UIFontMetrics::defaultMetrics().scaledValueForValue(BODY) / BODY)
                    as f32,
                animations: Some(!UIAccessibilityIsReduceMotionEnabled()),
            }
        })
    }

    /// An iPhone tells only views of light and dark. An app comes to the front again once Settings or the Control Center close.
    pub fn watch(changed: Sender<()>) -> Watch {
        let observer = Observer::new(changed);
        let own = NSNotificationCenter::defaultCenter();
        // SAFETY: names the system has.
        unsafe {
            for name in [
                UIApplicationDidBecomeActiveNotification,
                UIContentSizeCategoryDidChangeNotification,
                UIAccessibilityReduceMotionStatusDidChangeNotification,
            ] {
                observer.hear(&own, name);
            }
        }
        Watch {
            observer,
            centers: vec![own],
        }
    }
}

pub use system::{read, watch};
