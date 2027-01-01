//! PATCHED: an iPad's mouse and trackpad.

use std::cell::Cell;

use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{class, msg_send, sel, DeclaredClass};
use objc2_foundation::{CGPoint, MainThreadMarker, NSArray, NSNumber};
use objc2_ui_kit::{
    UIEvent, UIEventButtonMask, UIGestureRecognizer, UIGestureRecognizerState,
    UIHoverGestureRecognizer, UIPanGestureRecognizer, UIPinchGestureRecognizer,
    UIRotationGestureRecognizer, UIScrollTypeMask, UITouch, UITouchPhase, UITouchType,
};

use super::keys::to_modifiers;
use super::view::WinitView;
use crate::dpi::{LogicalPosition, PhysicalPosition};
use crate::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use crate::platform_impl::platform::DEVICE_ID;

const BUTTONS: [(UIEventButtonMask, MouseButton); 3] = [
    (UIEventButtonMask::Primary, MouseButton::Left),
    (UIEventButtonMask::Secondary, MouseButton::Right),
    (UIEventButtonMask(4), MouseButton::Middle),
];
/// A press can end the hovering too.
const LEAVES_AFTER: f64 = 0.05;

#[derive(Default)]
pub(super) struct Pointer {
    inside: Cell<bool>,
    hovers: Cell<bool>,
    buttons: Cell<u8>,
}

impl WinitView {
    /// Fingers stay with the touches.
    pub(super) fn follow_pointer(&self) {
        let mtm = MainThreadMarker::from(self);
        let add = |recognizer: &UIGestureRecognizer, touches: &NSArray<NSNumber>| unsafe {
            recognizer.setAllowedTouchTypes(touches);
            recognizer.setCancelsTouchesInView(false);
            recognizer.setDelaysTouchesEnded(false);
            recognizer.setDelegate(Some(ProtocolObject::from_ref(self)));
            self.addGestureRecognizer(recognizer);
        };
        let pointer = NSArray::from_id_slice(&[NSNumber::new_isize(UITouchType::IndirectPointer.0)]);
        let none = NSArray::new();
        unsafe {
            add(
                &UIHoverGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(self),
                    Some(sel!(hoverOfPointer:)),
                ),
                &pointer,
            );
            for (name, touches) in [(sel!(plainHover:), None), (sel!(pointerHover:), Some(&pointer))] {
                let hover =
                    UIHoverGestureRecognizer::initWithTarget_action(mtm.alloc(), Some(self), Some(name));
                if let Some(touches) = touches {
                    hover.setAllowedTouchTypes(touches);
                }
                self.addGestureRecognizer(&hover);
            }
            let scroll = UIPanGestureRecognizer::initWithTarget_action(
                mtm.alloc(),
                Some(self),
                Some(sel!(scrollOfPointer:)),
            );
            scroll.setAllowedScrollTypesMask(UIScrollTypeMask::All);
            add(&scroll, &none);
            add(
                &UIPinchGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(self),
                    Some(sel!(pinchOfPointer:)),
                ),
                &none,
            );
            add(
                &UIRotationGestureRecognizer::initWithTarget_action(
                    mtm.alloc(),
                    Some(self),
                    Some(sel!(turnOfPointer:)),
                ),
                &none,
            );
        }
    }

    pub(super) fn hover(&self, recognizer: &UIHoverGestureRecognizer) {
        super::keys::trial(&format!("our hover {:?}", recognizer.state()));
        let hovers = self.follow(recognizer) != TouchPhase::Ended;
        if hovers {
            self.point(unsafe { recognizer.locationInView(Some(self)) });
        }
        self.ivars().pointer.hovers.set(hovers);
        self.leave_unless_used();
    }

    pub(super) fn click(&self, touch: &UITouch, event: Option<&UIEvent>) {
        let pointer = &self.ivars().pointer;
        self.point(touch.locationInView(None));
        let held = match touch.phase() {
            UITouchPhase::Ended | UITouchPhase::Cancelled => 0,
            phase => match event.map_or(0, |event| unsafe { event.buttonMask() }.0 as u8) {
                0 if phase == UITouchPhase::Began => UIEventButtonMask::Primary.0 as u8,
                0 => pointer.buttons.get(),
                held => held,
            },
        };
        let changed = pointer.buttons.replace(held) ^ held;
        self.tell(BUTTONS.iter().filter_map(|(bit, button)| {
            let bit = bit.0 as u8;
            (changed & bit != 0).then(|| WindowEvent::MouseInput {
                device_id: DEVICE_ID,
                state: if held & bit != 0 { ElementState::Pressed } else { ElementState::Released },
                button: *button,
            })
        }));
        self.leave_unless_used();
    }

    pub(super) fn scroll(&self, recognizer: &UIPanGestureRecognizer) {
        let moved = recognizer.translationInView(Some(self));
        let place = unsafe { recognizer.locationInView(Some(self)) };
        // The place moves with the scrolling, though the pointer doesn't.
        self.enter(CGPoint::new(place.x - moved.x, place.y - moved.y));
        let phase = self.follow(recognizer);
        recognizer.setTranslation_inView(CGPoint::new(0.0, 0.0), Some(self));
        self.tell([WindowEvent::MouseWheel {
            device_id: DEVICE_ID,
            delta: MouseScrollDelta::PixelDelta(self.physical(moved)),
            phase,
        }]);
        self.leave_unless_used();
    }

    pub(super) fn pinch(&self, recognizer: &UIPinchGestureRecognizer) {
        self.enter(unsafe { recognizer.locationInView(Some(self)) });
        let phase = self.follow(recognizer);
        let delta = recognizer.scale() - 1.0;
        unsafe { recognizer.setScale(1.0) };
        self.tell([WindowEvent::PinchGesture { device_id: DEVICE_ID, delta, phase }]);
        self.leave_unless_used();
    }

    pub(super) fn turn(&self, recognizer: &UIRotationGestureRecognizer) {
        self.enter(unsafe { recognizer.locationInView(Some(self)) });
        let phase = self.follow(recognizer);
        let delta = -recognizer.rotation().to_degrees() as f32;
        unsafe { recognizer.setRotation(0.0) };
        self.tell([WindowEvent::RotationGesture { device_id: DEVICE_ID, delta, phase }]);
        self.leave_unless_used();
    }

    fn follow(&self, recognizer: &UIGestureRecognizer) -> TouchPhase {
        self.hold(to_modifiers(unsafe { recognizer.modifierFlags() }));
        match recognizer.state() {
            UIGestureRecognizerState::Began => TouchPhase::Started,
            UIGestureRecognizerState::Changed => TouchPhase::Moved,
            _ => TouchPhase::Ended,
        }
    }

    /// Where the pointer is, unless that is known.
    fn enter(&self, place: CGPoint) {
        if !self.ivars().pointer.inside.get() {
            self.point(place);
        }
    }

    fn point(&self, place: CGPoint) {
        self.call_off(sel!(leaveOfPointer));
        if !self.ivars().pointer.inside.replace(true) {
            self.tell([WindowEvent::CursorEntered { device_id: DEVICE_ID }]);
        }
        let position = self.physical(place);
        self.tell([WindowEvent::CursorMoved { device_id: DEVICE_ID, position }]);
    }

    fn leave_unless_used(&self) {
        let pointer = &self.ivars().pointer;
        if !pointer.hovers.get() && pointer.buttons.get() == 0 {
            self.call_off(sel!(leaveOfPointer));
            self.call_after(sel!(leaveOfPointer), LEAVES_AFTER);
        }
    }

    pub(super) fn leave(&self) {
        if self.ivars().pointer.inside.replace(false) {
            self.tell([WindowEvent::CursorLeft { device_id: DEVICE_ID }]);
        }
    }

    fn physical(&self, place: CGPoint) -> PhysicalPosition<f64> {
        LogicalPosition::new(place.x as f64, place.y as f64)
            .to_physical(self.contentScaleFactor() as f64)
    }

    pub(super) fn call_after(&self, action: Sel, seconds: f64) {
        let none: Option<&AnyObject> = None;
        // SAFETY: each such method of the view takes nothing.
        unsafe {
            let _: () =
                msg_send![self, performSelector: action, withObject: none, afterDelay: seconds];
        }
    }

    pub(super) fn call_off(&self, action: Sel) {
        let none: Option<&AnyObject> = None;
        unsafe {
            let _: () = msg_send![
                class!(NSObject),
                cancelPreviousPerformRequestsWithTarget: self,
                selector: action,
                object: none,
            ];
        }
    }
}
