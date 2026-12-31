use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Power::{
    POWER_REQUEST_TYPE, PowerCreateRequest, PowerRequestDisplayRequired,
    PowerRequestSystemRequired, PowerSetRequest,
};
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

use super::Awake;

const VERSION: u32 = 0;

pub struct Hold(HANDLE);

// SAFETY: any thread may close the handle.
unsafe impl Send for Hold {}
// SAFETY: as above, and nothing else is done with it.
unsafe impl Sync for Hold {}

pub fn hold(what: Awake, _: &str, why: &str) -> Result<Hold, String> {
    let failed = || std::io::Error::last_os_error().to_string();
    let mut why: Vec<u16> = why.encode_utf16().chain([0]).collect();
    let reason = REASON_CONTEXT {
        Version: VERSION,
        Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
        Reason: REASON_CONTEXT_0 {
            SimpleReasonString: why.as_mut_ptr(),
        },
    };
    // SAFETY: the system copies the text during the call.
    let handle = unsafe { PowerCreateRequest(&raw const reason) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(failed());
    }
    let hold = Hold(handle);
    let kinds: &[POWER_REQUEST_TYPE] = match what {
        Awake::Screen => &[PowerRequestDisplayRequired, PowerRequestSystemRequired],
        Awake::Computer => &[PowerRequestSystemRequired],
    };
    for kind in kinds {
        // SAFETY: the handle is the one made above.
        if unsafe { PowerSetRequest(handle, *kind) } == 0 {
            return Err(failed());
        }
    }
    Ok(hold)
}

impl Drop for Hold {
    fn drop(&mut self) {
        // SAFETY: the handle is still open, and closing it ends what it asked for.
        unsafe { CloseHandle(self.0) };
    }
}
