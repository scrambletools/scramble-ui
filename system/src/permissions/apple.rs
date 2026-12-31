use std::cell::Cell;
use std::ptr::NonNull;
use std::sync::mpsc::channel;
use std::time::Duration;

use block2::RcBlock;
use futures_channel::oneshot;
use objc2::runtime::Bool;
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_foundation::NSBundle;
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNNotificationSettings, UNUserNotificationCenter,
};

use super::{Permission, State};

pub fn state(wanted: &[Permission]) -> State {
    let states: Vec<_> = wanted.iter().map(|one| state_of(*one)).collect();
    let one_is = |state| states.contains(&state);
    if one_is(State::Refused) {
        State::Refused
    } else if one_is(State::NotAsked) {
        State::NotAsked
    } else {
        State::Allowed
    }
}

fn state_of(wanted: Permission) -> State {
    match (media(wanted), wanted) {
        (Some(media), _) => {
            // SAFETY: a plain question about one of the two media it is for.
            match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
                AVAuthorizationStatus::Authorized => State::Allowed,
                AVAuthorizationStatus::NotDetermined => State::NotAsked,
                _ => State::Refused,
            }
        }
        (None, Permission::Notifications) => notifications(),
        (None, _) => State::Allowed,
    }
}

fn media(wanted: Permission) -> Option<&'static AVMediaType> {
    // SAFETY: constants of the system's.
    unsafe {
        match wanted {
            Permission::Camera => AVMediaTypeVideo,
            Permission::Microphone => AVMediaTypeAudio,
            _ => None,
        }
    }
}

/// A program without a bundle has none, and would end.
fn has_notifications() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

fn notifications() -> State {
    if !has_notifications() {
        return State::Refused;
    }
    let (sender, told) = channel();
    let block = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: the settings last through the call.
        let status = unsafe { settings.as_ref() }.authorizationStatus();
        let _ = sender.send(match status {
            UNAuthorizationStatus::NotDetermined => State::NotAsked,
            UNAuthorizationStatus::Denied => State::Refused,
            _ => State::Allowed,
        });
    });
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.getNotificationSettingsWithCompletionHandler(&block);
    told.recv_timeout(Duration::from_secs(2))
        .unwrap_or(State::NotAsked)
}

pub async fn ask(wanted: &[Permission]) -> bool {
    let mut all = true;
    for one in wanted {
        all &= match state_of(*one) {
            State::Allowed => true,
            State::Refused => false,
            State::NotAsked => question(*one).await.unwrap_or(false),
        };
    }
    all
}

fn question(wanted: Permission) -> oneshot::Receiver<bool> {
    let (answer, answered) = oneshot::channel();
    let answer = Cell::new(Some(answer));
    let tell = move |allowed: Bool| {
        if let Some(answer) = answer.take() {
            let _ = answer.send(allowed.as_bool());
        }
    };
    match media(wanted) {
        // SAFETY: the block holds only what any thread may have.
        Some(media) => unsafe {
            AVCaptureDevice::requestAccessForMediaType_completionHandler(
                media,
                &RcBlock::new(tell),
            );
        },
        None => UNUserNotificationCenter::currentNotificationCenter()
            .requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert
                    | UNAuthorizationOptions::Sound
                    | UNAuthorizationOptions::Badge,
                &RcBlock::new(move |allowed, _| tell(allowed)),
            ),
    }
    answered
}
