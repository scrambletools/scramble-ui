//! XInput 2.4's pinches on a trackpad, which `x11_dl` does not have.

use std::os::raw::{c_double, c_int, c_ulong};

use x11_dl::xinput2::{XIGroupState, XIModifierState};
use x11_dl::xlib::{Display, Time, Window};

pub const PINCH_BEGIN: c_int = 27;
pub const PINCH_UPDATE: c_int = 28;
pub const PINCH_END: c_int = 29;
pub const PINCHES: u32 = 1 << PINCH_BEGIN | 1 << PINCH_UPDATE | 1 << PINCH_END;
pub const CANCELLED: c_int = 1;

/// `XIGesturePinchEvent` of `X11/extensions/XInput2.h`.
#[repr(C)]
pub struct Pinch {
    pub _type: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: *mut Display,
    pub extension: c_int,
    pub evtype: c_int,
    pub time: Time,
    pub deviceid: c_int,
    pub sourceid: c_int,
    pub fingers: c_int,
    pub root: Window,
    pub event: Window,
    pub child: Window,
    pub root_x: c_double,
    pub root_y: c_double,
    pub event_x: c_double,
    pub event_y: c_double,
    pub delta_x: c_double,
    pub delta_y: c_double,
    pub delta_unaccel_x: c_double,
    pub delta_unaccel_y: c_double,
    /// From where the fingers began.
    pub scale: c_double,
    /// From the event before, in degrees clockwise.
    pub delta_angle: c_double,
    pub flags: c_int,
    pub mods: XIModifierState,
    pub group: XIGroupState,
}
