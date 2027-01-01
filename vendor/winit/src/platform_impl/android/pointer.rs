//! PATCHED: a mouse and a touchpad. Android shows a touchpad's gestures as fingers on the screen.

use std::time::{Duration, Instant};

use android_activity::input::{Axis, MotionAction, MotionEvent, Pointer as Spot, Source, ToolType};

use crate::dpi::PhysicalPosition;
use crate::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};

const PRIMARY: u32 = 1;
const BUTTONS: [(u32, MouseButton); 3] =
    [(PRIMARY, MouseButton::Left), (2, MouseButton::Right), (4, MouseButton::Middle)];
/// A press ends the hovering too, just before it comes.
const PRESS_FOLLOWS: Duration = Duration::from_millis(50);

pub fn is_pointer(event: &MotionEvent<'_>) -> bool {
    let mouse = u32::from(Source::Mouse);
    u32::from(event.source()) & mouse == mouse
}

pub fn is_hover(event: &MotionEvent<'_>) -> bool {
    matches!(
        event.action(),
        MotionAction::HoverEnter | MotionAction::HoverMove | MotionAction::HoverExit
    )
}

#[derive(Default)]
pub struct Pointer {
    inside: bool,
    leaves: Option<Instant>,
    buttons: u32,
    gesture: Option<Gesture>,
}

#[derive(Clone, Copy)]
struct Gesture {
    fingers: Fingers,
    moved: bool,
}

#[derive(Clone, Copy, PartialEq)]
struct Fingers {
    count: usize,
    middle: PhysicalPosition<f64>,
    /// From the first finger to the second.
    across: (f64, f64),
}

impl Fingers {
    fn of(spots: &[PhysicalPosition<f64>]) -> Self {
        let count = spots.len().max(1) as f64;
        let (x, y) = spots.iter().fold((0.0, 0.0), |(x, y), spot| (x + spot.x, y + spot.y));
        let across = match spots {
            [one, two] => (two.x - one.x, two.y - one.y),
            _ => (0.0, 0.0),
        };
        Self { count: spots.len(), middle: PhysicalPosition::new(x / count, y / count), across }
    }
}

impl Pointer {
    pub fn wait(&self) -> Option<Duration> {
        self.leaves.map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub fn leave(&mut self) -> Option<WindowEvent> {
        if self.leaves.map_or(true, |at| Instant::now() < at) {
            return None;
        }
        self.leaves = None;
        self.inside = false;
        Some(WindowEvent::CursorLeft { device_id: DeviceId::dummy() })
    }

    pub fn follow(&mut self, event: &MotionEvent<'_>) -> Vec<WindowEvent> {
        let device_id = DeviceId(super::DeviceId(event.device_id()));
        let action = event.action();
        let place = |spot: &Spot<'_>| PhysicalPosition::new(spot.x() as f64, spot.y() as f64);
        let first = event.pointer_at_index(0);
        let buttons = event.button_state().0;
        let mut told = Vec::new();

        self.leaves = None;
        match action {
            MotionAction::HoverExit => self.leaves = Some(Instant::now() + PRESS_FOLLOWS),
            MotionAction::Down if first.tool_type() == ToolType::Finger && buttons == 0 => {
                self.point(device_id, place(&first), &mut told);
                self.gesture =
                    Some(Gesture { fingers: Fingers::of(&[place(&first)]), moved: false });
            },
            MotionAction::PointerDown
            | MotionAction::PointerUp
            | MotionAction::Move
            | MotionAction::Up
            | MotionAction::Cancel
                if self.gesture.is_some() =>
            {
                let gone = (action == MotionAction::PointerUp).then(|| event.pointer_index());
                let spots: Vec<_> = event
                    .pointers()
                    .filter(|spot| Some(spot.pointer_index()) != gone)
                    .map(|spot| place(&spot))
                    .collect();
                self.gesture(device_id, action, Fingers::of(&spots), &mut told);
            },
            MotionAction::Scroll => {
                self.point(device_id, place(&first), &mut told);
                let (x, y) = (first.axis_value(Axis::Hscroll), first.axis_value(Axis::Vscroll));
                told.push(WindowEvent::MouseWheel {
                    device_id,
                    delta: MouseScrollDelta::LineDelta(-x, y),
                    phase: TouchPhase::Moved,
                });
            },
            MotionAction::Up | MotionAction::Cancel => {
                self.point(device_id, place(&first), &mut told);
                self.press(device_id, 0, &mut told);
            },
            _ => {
                self.point(device_id, place(&first), &mut told);
                let pressed = match action {
                    MotionAction::Down if buttons == 0 => PRIMARY,
                    MotionAction::Move if buttons == 0 => self.buttons,
                    _ => buttons,
                };
                self.press(device_id, pressed, &mut told);
            },
        }
        told
    }

    fn point(
        &mut self,
        device_id: DeviceId,
        position: PhysicalPosition<f64>,
        told: &mut Vec<WindowEvent>,
    ) {
        if !std::mem::replace(&mut self.inside, true) {
            told.push(WindowEvent::CursorEntered { device_id });
        }
        told.push(WindowEvent::CursorMoved { device_id, position });
    }

    fn press(&mut self, device_id: DeviceId, buttons: u32, told: &mut Vec<WindowEvent>) {
        let changed = std::mem::replace(&mut self.buttons, buttons) ^ buttons;
        for (bit, button) in BUTTONS {
            if changed & bit != 0 {
                let state = if buttons & bit != 0 {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                };
                told.push(WindowEvent::MouseInput { device_id, state, button });
            }
        }
    }

    fn gesture(
        &mut self,
        device_id: DeviceId,
        action: MotionAction,
        now: Fingers,
        told: &mut Vec<WindowEvent>,
    ) {
        let Some(before) = self.gesture else { return };
        let fingers = before.fingers;
        self.gesture = Some(Gesture { fingers: now, moved: before.moved || now.count > 1 });
        match action {
            MotionAction::Move if now.count == fingers.count && now != fingers => {
                let phase = if before.moved { TouchPhase::Moved } else { TouchPhase::Started };
                self.gesture = Some(Gesture { fingers: now, moved: true });
                told.extend(moves(device_id, phase, fingers, now));
            },
            MotionAction::Up | MotionAction::Cancel => {
                self.gesture = None;
                if before.moved {
                    told.push(WindowEvent::MouseWheel {
                        device_id,
                        delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0)),
                        phase: TouchPhase::Ended,
                    });
                } else if action == MotionAction::Up {
                    self.press(device_id, PRIMARY, told);
                    self.press(device_id, 0, told);
                }
            },
            _ => {},
        }
    }
}

fn moves(
    device_id: DeviceId,
    phase: TouchPhase,
    before: Fingers,
    now: Fingers,
) -> impl Iterator<Item = WindowEvent> {
    let (x, y) = (now.middle.x - before.middle.x, now.middle.y - before.middle.y);
    // Three fingers or more are for the system.
    let wheel = (now.count < 3 && (x, y) != (0.0, 0.0)).then(|| WindowEvent::MouseWheel {
        device_id,
        delta: MouseScrollDelta::PixelDelta(PhysicalPosition::new(x, y)),
        phase,
    });
    let length = |(x, y): (f64, f64)| x.hypot(y);
    let spread = length(now.across) / length(before.across);
    let pinch = (spread.is_finite() && spread > 0.0 && spread != 1.0)
        .then(|| WindowEvent::PinchGesture { device_id, delta: spread - 1.0, phase });
    let way = |(x, y): (f64, f64)| y.atan2(x).to_degrees();
    let turned = (way(now.across) - way(before.across) + 540.0).rem_euclid(360.0) - 180.0;
    let turn = (turned != 0.0).then(|| WindowEvent::RotationGesture {
        device_id,
        delta: -turned as f32,
        phase,
    });
    [wheel, pinch, turn].into_iter().flatten()
}
