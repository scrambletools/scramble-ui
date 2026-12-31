//! Two fingers that pinch and turn on a trackpad.

use std::sync::Mutex;

use sctk::compositor::SurfaceData;
use sctk::globals::GlobalData;
use sctk::reexports::client::globals::{BindError, GlobalList};
use sctk::reexports::client::protocol::wl_pointer::WlPointer;
use sctk::reexports::client::{delegate_dispatch, Connection, Dispatch, Proxy, QueueHandle};
use sctk::reexports::protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::{
    Event, ZwpPointerGesturePinchV1,
};
use sctk::reexports::protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1;

use crate::event::{TouchPhase, WindowEvent};
use crate::platform_impl::wayland::state::WinitState;
use crate::platform_impl::wayland::{self, DeviceId, WindowId};

#[derive(Debug)]
pub struct GesturesState {
    manager: ZwpPointerGesturesV1,
}

impl GesturesState {
    pub fn new(
        globals: &GlobalList,
        queue_handle: &QueueHandle<WinitState>,
    ) -> Result<Self, BindError> {
        let manager = globals.bind(queue_handle, 1..=1, GlobalData)?;
        Ok(Self { manager })
    }

    pub fn pinch(
        &self,
        pointer: &WlPointer,
        queue_handle: &QueueHandle<WinitState>,
    ) -> ZwpPointerGesturePinchV1 {
        self.manager.get_pinch_gesture(pointer, queue_handle, PinchData::default())
    }
}

/// The window under the pinch, and how large it was at the step before.
#[derive(Debug, Default)]
pub struct PinchData(Mutex<Option<(WindowId, f64)>>);

impl Dispatch<ZwpPointerGesturesV1, GlobalData, WinitState> for GesturesState {
    fn event(
        _state: &mut WinitState,
        _proxy: &ZwpPointerGesturesV1,
        _event: <ZwpPointerGesturesV1 as Proxy>::Event,
        _data: &GlobalData,
        _conn: &Connection,
        _qhandle: &QueueHandle<WinitState>,
    ) {
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, PinchData, WinitState> for GesturesState {
    fn event(
        state: &mut WinitState,
        _proxy: &ZwpPointerGesturePinchV1,
        event: Event,
        data: &PinchData,
        _conn: &Connection,
        _qhandle: &QueueHandle<WinitState>,
    ) {
        let mut under_way = data.0.lock().unwrap();
        let (window, phase, delta, turned) = match event {
            Event::Begin { surface, fingers: 2, .. } => {
                let parent = surface.data::<SurfaceData>().and_then(|data| data.parent_surface());
                let window = wayland::make_wid(parent.unwrap_or(&surface));
                *under_way = Some((window, 1.0));
                (window, TouchPhase::Started, 0.0, 0.0)
            },
            Event::Update { scale, rotation, .. } => {
                let Some((window, before)) = under_way.as_mut().filter(|_| scale > 0.0) else {
                    return;
                };
                let delta = scale / std::mem::replace(before, scale) - 1.0;
                (*window, TouchPhase::Moved, delta, rotation)
            },
            Event::End { cancelled, .. } => {
                let Some((window, _)) = under_way.take() else {
                    return;
                };
                let phase = if cancelled == 0 { TouchPhase::Ended } else { TouchPhase::Cancelled };
                (window, phase, 0.0, 0.0)
            },
            _ => return,
        };
        let device_id = crate::event::DeviceId(crate::platform_impl::DeviceId::Wayland(DeviceId));
        state
            .events_sink
            .push_window_event(WindowEvent::PinchGesture { device_id, delta, phase }, window);
        // Wayland turns clockwise, and winit the other way.
        let delta = -turned as f32;
        state
            .events_sink
            .push_window_event(WindowEvent::RotationGesture { device_id, delta, phase }, window);
    }
}

delegate_dispatch!(WinitState: [ZwpPointerGesturesV1: GlobalData] => GesturesState);
delegate_dispatch!(WinitState: [ZwpPointerGesturePinchV1: PinchData] => GesturesState);
