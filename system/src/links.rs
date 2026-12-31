//! Opens links, files and folders in the app the person has for them. An error is the system's own text, for the app to put in its own words.

use std::path::PathBuf;

type Result = std::result::Result<(), String>;

/// Opens an address, such as `https://` or `mailto:`. One that names a file is refused, as a link can come from anyone.
pub async fn open(address: String) -> Result {
    if !leads_away(&address) {
        return Err(format!("{address} is no link"));
    }
    platform::open(address).await
}

/// Opens a file in its app, or a folder in the file manager. A program may be run.
pub async fn open_path(path: PathBuf) -> Result {
    platform::open_path(path).await
}

/// Shows where a file or a folder lies, in the file manager.
pub async fn show(path: PathBuf) -> Result {
    platform::show(path).await
}

/// Whether it starts with a scheme that names no file. A single letter is a drive.
fn leads_away(address: &str) -> bool {
    let Some((scheme, _)) = address.split_once(':') else {
        return false;
    };
    scheme.len() > 1
        && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
        && !scheme.eq_ignore_ascii_case("file")
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
async fn done(run: impl FnOnce() -> Result + Send + 'static) -> Result {
    let ended = crate::apart(run).await;
    ended.unwrap_or_else(|| Err("the system did not answer".to_owned()))
}

#[cfg(target_os = "linux")]
mod platform {
    use std::ffi::OsStr;
    use std::fs::File;
    use std::process::{Command, Stdio};

    use ashpd::desktop::open_uri::{OpenDirectoryRequest, OpenFileRequest};
    use ashpd::desktop::{Request, ResponseError};
    use ashpd::zbus::block_on;

    use super::*;

    pub async fn open(address: String) -> Result {
        done(move || {
            let uri = ashpd::Uri::parse(&address).map_err(|error| error.to_string())?;
            let asked = block_on(OpenFileRequest::default().send_uri(&uri));
            answered(asked).or_else(|error| without_portal(address.as_ref(), error))
        })
        .await
    }

    pub async fn open_path(path: PathBuf) -> Result {
        done(move || {
            let file = File::open(&path).map_err(|error| error.to_string())?;
            let asked = block_on(OpenFileRequest::default().send_file(&file));
            answered(asked).or_else(|error| without_portal(path.as_ref(), error))
        })
        .await
    }

    pub async fn show(path: PathBuf) -> Result {
        done(move || {
            let file = File::open(&path).map_err(|error| error.to_string())?;
            let asked = block_on(OpenDirectoryRequest::default().send(&file));
            let folder = path.parent().unwrap_or(&path);
            answered(asked).or_else(|error| without_portal(folder.as_ref(), error))
        })
        .await
    }

    /// The person may close the choice of an app, which is no error.
    fn answered(asked: ashpd::Result<Request<()>>) -> Result {
        match asked.and_then(|request| request.response()) {
            Ok(()) | Err(ashpd::Error::Response(ResponseError::Cancelled)) => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Small desktops have no portal.
    fn without_portal(target: &OsStr, error: String) -> Result {
        let started = Command::new("xdg-open")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let mut opener = started.map_err(|_| error)?;
        // It can last as long as the app that it opens.
        let _ = std::thread::Builder::new()
            .name("xdg-open".into())
            .spawn(move || opener.wait());
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::rc::Retained;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSArray, NSString, NSURL};

    use super::*;

    pub async fn open(address: String) -> Result {
        done(move || {
            let url = NSURL::URLWithString(&NSString::from_str(&address))
                .ok_or_else(|| format!("{address} is no link"))?;
            opened(&url)
        })
        .await
    }

    pub async fn open_path(path: PathBuf) -> Result {
        done(move || opened(&*file(&path)?)).await
    }

    pub async fn show(path: PathBuf) -> Result {
        done(move || {
            let files = NSArray::from_retained_slice(&[file(&path)?]);
            NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&files);
            Ok(())
        })
        .await
    }

    fn file(path: &std::path::Path) -> std::result::Result<Retained<NSURL>, String> {
        let name = path.to_str().filter(|_| path.exists());
        let name = name.ok_or_else(|| format!("{} is not there", path.display()))?;
        Ok(NSURL::fileURLWithPath(&NSString::from_str(name)))
    }

    fn opened(url: &NSURL) -> Result {
        if NSWorkspace::sharedWorkspace().openURL(url) {
            Ok(())
        } else {
            Err("no app opens it".to_owned())
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod platform {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::{
        ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use super::*;

    pub async fn open(address: String) -> Result {
        done(move || with_com(|| opened(address.as_ref()))).await
    }

    pub async fn open_path(path: PathBuf) -> Result {
        done(move || {
            let path = whole(path)?;
            with_com(|| opened(path.as_ref()))
        })
        .await
    }

    pub async fn show(path: PathBuf) -> Result {
        done(move || {
            let path = wide(whole(path)?.as_ref());
            with_com(|| {
                // SAFETY: the name ends with a zero, and the item is let go of once.
                let shown = unsafe {
                    let item = ILCreateFromPathW(path.as_ptr());
                    let shown = if item.is_null() {
                        -1
                    } else {
                        SHOpenFolderAndSelectItems(item, 0, null(), 0)
                    };
                    ILFree(item);
                    shown
                };
                if shown < 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                Ok(())
            })
        })
        .await
    }

    /// Explorer has another working folder.
    fn whole(path: PathBuf) -> std::result::Result<PathBuf, String> {
        path.metadata()
            .and_then(|_| std::path::absolute(path))
            .map_err(|error| error.to_string())
    }

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    /// Some apps are opened through COM. The thread is this call's alone.
    fn with_com(run: impl FnOnce() -> Result) -> Result {
        let how = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        // SAFETY: each start that went well is ended once, on the same thread.
        unsafe {
            let started = CoInitializeEx(null(), how) >= 0;
            let result = run();
            if started {
                CoUninitialize();
            }
            result
        }
    }

    fn opened(target: &OsStr) -> Result {
        let target = wide(target);
        // SAFETY: the texts end with a zero and last through the call.
        let code = unsafe {
            ShellExecuteW(
                null_mut(),
                windows_sys::w!("open"),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        // Windows says it so, for programs older than its errors.
        if code as usize > 32 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error().to_string())
        }
    }
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod platform {
    use std::cell::Cell;

    use block2::RcBlock;
    use dispatch2::DispatchQueue;
    use futures_channel::oneshot;
    use objc2::MainThreadMarker;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSDictionary, NSString, NSURL};
    use objc2_ui_kit::UIApplication;

    use super::*;

    const NOT_HERE: &str = "an app on an iPhone opens only links";

    pub async fn open(address: String) -> Result {
        let (sender, opened) = oneshot::channel();
        DispatchQueue::main().exec_async(move || {
            let main = MainThreadMarker::new();
            let url = NSURL::URLWithString(&NSString::from_str(&address));
            let (Some(main), Some(url)) = (main, url) else {
                return;
            };
            let sender = Cell::new(Some(sender));
            let tell = RcBlock::new(move |opened: Bool| {
                if let Some(sender) = sender.take() {
                    let _ = sender.send(opened.as_bool());
                }
            });
            // SAFETY: no options are given.
            unsafe {
                UIApplication::sharedApplication(main).openURL_options_completionHandler(
                    &url,
                    &NSDictionary::new(),
                    Some(&tell),
                );
            }
        });
        match opened.await {
            Ok(true) => Ok(()),
            _ => Err("no app opens it".to_owned()),
        }
    }

    pub async fn open_path(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }

    pub async fn show(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }
}

#[cfg(target_os = "android")]
mod platform {
    use futures_channel::oneshot;
    use jni::objects::JValue;

    use super::*;
    use crate::android as java;

    const NOT_HERE: &str = "an app on Android opens only links";

    pub async fn open(address: String) -> Result {
        let (sender, opened) = oneshot::channel();
        java::on_main(move |env, activity| {
            let intent = java::intent(env, "android.intent.action.VIEW")?;
            let address = java::uri(env, &address)?;
            env.call_method(
                &intent,
                "setData",
                "(Landroid/net/Uri;)Landroid/content/Intent;",
                &[JValue::Object(&address)],
            )?;
            let started = java::attempt(env, |env| {
                env.call_method(
                    activity,
                    "startActivity",
                    "(Landroid/content/Intent;)V",
                    &[JValue::Object(&intent)],
                )
            });
            let _ = sender.send(started.is_some());
            Ok(())
        });
        match opened.await {
            Ok(true) => Ok(()),
            _ => Err("no app opens it".to_owned()),
        }
    }

    pub async fn open_path(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }

    pub async fn show(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }
}

#[cfg(not(any(
    target_os = "android",
    target_os = "ios",
    target_os = "linux",
    target_os = "macos",
    windows
)))]
mod platform {
    use super::*;

    const NOT_HERE: &str = "nothing here opens it";

    pub async fn open(_: String) -> Result {
        Err(NOT_HERE.to_owned())
    }

    pub async fn open_path(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }

    pub async fn show(_: PathBuf) -> Result {
        Err(NOT_HERE.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_never_opens_a_file() {
        for address in [
            "https://example.com/a?b=c",
            "mailto:a@example.com",
            "ms-settings:defaultapps",
            "x-apple.systempreferences:com.apple.preference",
        ] {
            assert!(leads_away(address), "{address}");
        }
        for address in [
            "file:///etc/passwd",
            "FILE:/bin/sh",
            "C:\\Windows\\System32\\calc.exe",
            "calc.exe",
            "/bin/sh",
            "\\\\server\\share\\a.exe",
            "--help",
            " https://example.com",
            "",
        ] {
            assert!(!leads_away(address), "{address}");
        }
    }
}
