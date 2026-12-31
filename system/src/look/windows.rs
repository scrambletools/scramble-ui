use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::Sender;

use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RegCloseKey,
    RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

use super::Look;

pub struct Watch(
    #[allow(dead_code)] Option<UISettings>,
    Option<Arc<OwnedHandle>>,
);

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(stop) = &self.1 {
            // SAFETY: the event is open as long as this holds it.
            unsafe { SetEvent(stop.as_raw_handle()) };
        }
    }
}

pub fn read() -> Look {
    let Ok(settings) = UISettings::new() else {
        return Look::default();
    };
    let color = |kind| {
        let color = settings.GetColorValue(kind).ok()?;
        Some([color.R, color.G, color.B])
    };
    Look {
        dark: color(UIColorType::Background)
            .map(|color| color.iter().map(|&part| u32::from(part)).sum::<u32>() < 3 * 128),
        accent: color(UIColorType::Accent),
        text_scale: settings.TextScaleFactor().map_or(1.0, |scale| scale as f32),
        animations: animations(),
    }
}

/// "Animation effects" in Windows' own settings.
fn animations() -> Option<bool> {
    let mut enabled: i32 = 1;
    // SAFETY: Windows writes a BOOL to `enabled`, which lasts through the call.
    let read = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    (read != 0).then_some(enabled != 0)
}

/// Windows stops telling once `UISettings` is gone.
pub fn watch(changed: Sender<()>) -> Watch {
    let animations = watch_animations(changed.clone());
    let Ok(settings) = UISettings::new() else {
        return Watch(None, animations);
    };
    let (colors, sizes) = (changed.clone(), changed);
    let _ = settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
        let _ = colors.send(());
        Ok(())
    }));
    let _ = settings.TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
        let _ = sizes.send(());
        Ok(())
    }));
    Watch(Some(settings), animations)
}

fn event() -> Option<OwnedHandle> {
    // SAFETY: a new event, which is this handle's alone.
    unsafe {
        let event = CreateEventW(null(), 0, 0, null());
        (!event.is_null()).then(|| OwnedHandle::from_raw_handle(event))
    }
}

/// `AnimationsEnabledChanged` stays silent in a desktop app, so this waits where Windows keeps the setting.
fn watch_animations(changed: Sender<()>) -> Option<Arc<OwnedHandle>> {
    let stop = Arc::new(event()?);
    let (stopped, written) = (stop.clone(), event()?);
    let wait = move || {
        let mut key = null_mut();
        let path = windows_sys::w!("Control Panel\\Desktop");
        // SAFETY: the handles are open through the loop, and the key is closed once.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_NOTIFY, &raw mut key) != 0 {
                return;
            }
            let events = [stopped.as_raw_handle(), written.as_raw_handle()];
            let next = || {
                let what = REG_NOTIFY_CHANGE_LAST_SET;
                RegNotifyChangeKeyValue(key, 0, what, written.as_raw_handle(), 1) == 0
                    && WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) == WAIT_OBJECT_0 + 1
            };
            while next() && changed.send(()).is_ok() {}
            RegCloseKey(key);
        }
    };
    let watching = std::thread::Builder::new()
        .name("animations".into())
        .spawn(wait);
    watching.ok().map(|_| stop)
}
