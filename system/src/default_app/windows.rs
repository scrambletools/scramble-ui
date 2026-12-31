use std::path::Path;

use windows_sys::Win32::Foundation::S_OK;
use windows_sys::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
};

use super::{Done, Failure, Opener, Share};
use crate::package;

pub async fn ask(opener: &Opener) -> Result<Done, Failure> {
    let app = match package::app_id() {
        Some(id) => format!("registeredAUMID={}", id.replace('!', "%21")),
        None => format!(
            "registeredAppUser={}",
            opener.registered.replace(' ', "%20")
        ),
    };
    let opened = crate::links::open(format!("ms-settings:defaultapps?{app}")).await;
    opened
        .map(|()| Done::OpenedSettings)
        .map_err(Failure::Other)
}

pub fn share(opener: &Opener) -> Option<Share> {
    let id = package::app_id();
    let program = std::env::current_exe().ok()?;
    let program = program.file_name()?.to_str()?;
    let is_ours = |extension: &&&str| match &id {
        Some(id) => {
            chosen(extension, ASSOCSTR_APPID).is_some_and(|app| app.eq_ignore_ascii_case(id))
        }
        None => chosen(extension, ASSOCSTR_EXECUTABLE).is_some_and(|app| {
            let name = Path::new(&app).file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.eq_ignore_ascii_case(program))
        }),
    };
    Some(Share {
        ours: opener.extensions.iter().filter(is_ours).count(),
        all: opener.extensions.len(),
    })
}

/// Windows knows an app by its program, whose name stays.
pub fn take_over(_: &Opener, _: &str) -> bool {
    true
}

fn chosen(extension: &str, what: i32) -> Option<String> {
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (extension, open) = (wide(&format!(".{extension}")), wide("open"));
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: both texts end in a zero, and `length` is the buffer's.
    let answer = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            what,
            extension.as_ptr(),
            open.as_ptr(),
            buffer.as_mut_ptr(),
            &mut length,
        )
    };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    (answer == S_OK).then(|| String::from_utf16_lossy(&buffer[..end]))
}
