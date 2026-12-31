use super::{Permission, State};

pub fn state(wanted: &[Permission]) -> State {
    let states: Vec<State> = wanted.iter().map(|&one| of(one)).collect();
    [State::Refused, State::NotAsked]
        .into_iter()
        .find(|worse| states.contains(worse))
        .unwrap_or(State::Allowed)
}

/// Newer Windows asks by itself, once the app uses what it may not yet.
pub async fn ask(wanted: &[Permission]) -> bool {
    state(wanted) != State::Refused
}

#[cfg(windows)]
fn of(permission: Permission) -> State {
    use windows::Security::Authorization::AppCapabilityAccess::{
        AppCapability, AppCapabilityAccessStatus as Status,
    };

    let name = match permission {
        Permission::Camera => "webcam",
        Permission::Microphone => "microphone",
        Permission::Notifications | Permission::Android(_) => return State::Allowed,
    };
    match AppCapability::Create(&name.into()).and_then(|one| one.CheckAccess()) {
        Ok(Status::DeniedByUser | Status::DeniedBySystem) => State::Refused,
        Ok(Status::UserPromptRequired) => State::NotAsked,
        _ => State::Allowed,
    }
}

#[cfg(target_os = "linux")]
fn of(permission: Permission) -> State {
    match permission {
        Permission::Camera => cameras_in(std::path::Path::new("/dev")),
        _ => State::Allowed,
    }
}

/// Refused only if there are cameras and this account may open none.
#[cfg(target_os = "linux")]
fn cameras_in(devices: &std::path::Path) -> State {
    use rustix::fs::{Access, access};
    use rustix::io::Errno;

    let cameras = std::fs::read_dir(devices)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|device| {
            let name = device.file_name();
            let number = name.to_str().and_then(|name| name.strip_prefix("video"));
            number.is_some_and(|number| number.parse::<u32>().is_ok())
        });
    let mut refused = false;
    for camera in cameras {
        match access(camera.path(), Access::READ_OK | Access::WRITE_OK) {
            Err(Errno::ACCESS | Errno::PERM) => refused = true,
            _ => return State::Allowed,
        }
    }
    if refused {
        State::Refused
    } else {
        State::Allowed
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn of(_: Permission) -> State {
    State::Allowed
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn a_camera_that_this_account_may_not_open_is_refused() {
        if rustix::process::geteuid().is_root() {
            return;
        }
        let devices = tempfile::tempdir().unwrap();
        let add = |name: &str, mode| {
            let path = devices.path().join(name);
            fs::write(&path, "").unwrap();
            fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
        };
        assert_eq!(cameras_in(devices.path()), State::Allowed);
        add("video-other", 0);
        assert_eq!(cameras_in(devices.path()), State::Allowed);
        add("video0", 0);
        add("video1", 0o400);
        assert_eq!(cameras_in(devices.path()), State::Refused);
        add("video10", 0o600);
        assert_eq!(cameras_in(devices.path()), State::Allowed);
    }
}
