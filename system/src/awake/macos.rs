use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};

use super::Awake;

pub struct Hold(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: any thread may begin and end an activity.
unsafe impl Send for Hold {}
// SAFETY: as above, and nothing else is done with it.
unsafe impl Sync for Hold {}

pub fn hold(what: Awake, _: &str, why: &str) -> Result<Hold, String> {
    let computer = NSActivityOptions::IdleSystemSleepDisabled;
    let options = match what {
        Awake::Screen => computer | NSActivityOptions::IdleDisplaySleepDisabled,
        Awake::Computer => computer,
    };
    let process = NSProcessInfo::processInfo();
    let why = NSString::from_str(why);
    Ok(Hold(process.beginActivityWithOptions_reason(options, &why)))
}

impl Drop for Hold {
    fn drop(&mut self) {
        // SAFETY: the activity is one of this process's, and has not ended yet.
        unsafe { NSProcessInfo::processInfo().endActivity(&self.0) };
    }
}
