//! What fingers do on a page: scroll, fling, pinch, turn, tap and hold.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::touch::{self, Finger};
use iced::{Element, Event, Length, Point, Radians, Rectangle, Size, Theme, Vector, window};

use crate::pinch::{self, Steps, Twist};

const SLOP: f32 = 8.0;
const HOLD: Duration = Duration::from_millis(450);
const DOUBLE_TAP: Duration = Duration::from_millis(300);
const DOUBLE_TAP_REACH: f32 = 30.0;
/// What is left of a fling's speed after a millisecond, as in iOS's own scrolling.
const KEPT_PER_MILLISECOND: f32 = 0.998;
const SLOWEST: f32 = 12.0;
const FASTEST: f32 = 6000.0;
const RECENT: Duration = Duration::from_millis(80);
const MOUSE: Finger = Finger(u64::MAX);

/// Positions are from the corner of the view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    Scroll(Vector),
    Pinch {
        factor: f32,
        /// Clockwise.
        turned: Radians,
        around: Point,
    },
    Tap(Point),
    DoubleTap(Point),
    HoldStart(Point),
    HoldMove(Point),
    /// Fingers that pinched left.
    Pinched,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Doing {
    #[default]
    Nothing,
    Undecided,
    Scrolling,
    Pinching,
    Holding,
}

#[derive(Debug, Default)]
struct State {
    fingers: Vec<(Finger, Point)>,
    doing: Doing,
    start: Option<(Point, Instant)>,
    trail: Vec<(Point, Instant)>,
    fling: Option<(Vector, Instant)>,
    last_tap: Option<(Point, Instant)>,
    /// The way the scroll under way set out: across rather than down.
    across: bool,
    twist: Twist,
    /// A pinch from a trackpad or a host.
    steps: Steps,
}

impl State {
    fn pressed(&mut self, id: Finger, at: Point, now: Instant) {
        let flinging = self.fling.take().is_some();
        self.fingers.retain(|(finger, _)| *finger != id);
        self.fingers.push((id, at));
        self.trail.clear();
        if self.fingers.len() > 1 {
            self.doing = Doing::Pinching;
            self.twist = Twist::default();
        } else {
            self.doing = if flinging {
                Doing::Scrolling
            } else {
                Doing::Undecided
            };
            self.start = Some((at, now));
            self.trail.push((at, now));
        }
    }

    fn moved(&mut self, id: Finger, at: Point, now: Instant) -> Vec<Gesture> {
        let Some(index) = self.fingers.iter().position(|(finger, _)| *finger == id) else {
            return Vec::new();
        };
        let before = self.fingers[index].1;
        match self.doing {
            Doing::Undecided => {
                let Some((start, _)) = self.start else {
                    return Vec::new();
                };
                if start.distance(at) < SLOP {
                    return Vec::new();
                }
                self.doing = Doing::Scrolling;
                self.across = (at.x - start.x).abs() > (at.y - start.y).abs();
                self.fingers[index].1 = at;
                self.trail.push((at, now));
                Vec::new()
            }
            Doing::Scrolling => {
                self.fingers[index].1 = at;
                self.trail.push((at, now));
                self.trail
                    .retain(|(_, when)| now.saturating_duration_since(*when) <= RECENT);
                vec![Gesture::Scroll(before - at)]
            }
            Doing::Pinching if self.fingers.len() > 1 => {
                let (old_middle, from) = self.spread();
                self.fingers[index].1 = at;
                let (middle, to) = self.spread();
                let (factor, turned) = self.twist.step(from, to);
                vec![
                    Gesture::Scroll(old_middle - middle),
                    Gesture::Pinch {
                        factor,
                        turned,
                        around: middle,
                    },
                ]
            }
            Doing::Holding => {
                self.fingers[index].1 = at;
                vec![Gesture::HoldMove(at)]
            }
            _ => Vec::new(),
        }
    }

    fn lifted(&mut self, id: Finger, at: Point, now: Instant) -> Option<Gesture> {
        let known = self.fingers.len();
        self.fingers.retain(|(finger, _)| *finger != id);
        if self.fingers.len() == known {
            return None;
        }
        if let Some((_, left)) = self.fingers.first() {
            if self.fingers.len() > 1 {
                return None;
            }
            self.doing = Doing::Scrolling;
            self.start = Some((*left, now));
            self.trail = vec![(*left, now)];
            return Some(Gesture::Pinched);
        }
        match std::mem::take(&mut self.doing) {
            Doing::Undecided => {
                let again = self.last_tap.take().is_some_and(|(tapped, when)| {
                    now.saturating_duration_since(when) < DOUBLE_TAP
                        && tapped.distance(at) < DOUBLE_TAP_REACH
                });
                if again {
                    return Some(Gesture::DoubleTap(at));
                }
                self.last_tap = Some((at, now));
                Some(Gesture::Tap(at))
            }
            Doing::Scrolling => {
                self.fling = self.speed(now).map(|speed| (speed, now));
                None
            }
            _ => None,
        }
    }

    fn lost(&mut self) -> Option<Gesture> {
        self.fingers.clear();
        self.trail.clear();
        let doing = std::mem::take(&mut self.doing);
        (doing == Doing::Pinching).then_some(Gesture::Pinched)
    }

    /// Where the gesture under way began.
    fn touched(&self) -> Point {
        self.start.map_or(Point::ORIGIN, |(at, _)| at)
    }

    /// The middle of the first two fingers, and the way from the first to the second.
    fn spread(&self) -> (Point, Vector) {
        let (a, b) = (self.fingers[0].1, self.fingers[1].1);
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        (middle, b - a)
    }

    /// Pixels a second to go on scrolling by.
    fn speed(&self, now: Instant) -> Option<Vector> {
        let recent = |when: Instant| now.saturating_duration_since(when) <= RECENT;
        let (first, began) = *self.trail.iter().find(|(_, when)| recent(*when))?;
        let (last, ended) = *self.trail.last()?;
        let seconds = ended.saturating_duration_since(began).as_secs_f32();
        if seconds < 0.004 {
            return None;
        }
        let speed = (first - last) * (1.0 / seconds);
        let speed = Vector::new(
            speed.x.clamp(-FASTEST, FASTEST),
            speed.y.clamp(-FASTEST, FASTEST),
        );
        (speed.x.hypot(speed.y) > SLOWEST * 4.0).then_some(speed)
    }

    fn frame(&mut self, now: Instant) -> Option<Gesture> {
        if self.doing == Doing::Undecided
            && let Some((start, when)) = self.start
            && now.saturating_duration_since(when) >= HOLD
        {
            self.doing = Doing::Holding;
            return Some(Gesture::HoldStart(start));
        }
        let (speed, last) = self.fling?;
        let elapsed = now.saturating_duration_since(last).min(RECENT);
        let slower = speed * KEPT_PER_MILLISECOND.powf(elapsed.as_secs_f32() * 1000.0);
        self.fling = (slower.x.hypot(slower.y) > SLOWEST).then_some((slower, now));
        Some(Gesture::Scroll(speed * elapsed.as_secs_f32()))
    }

    fn hold_due(&self) -> Option<Instant> {
        (self.doing == Doing::Undecided)
            .then_some(self.start)
            .flatten()
            .map(|(_, when)| when + HOLD)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Through {
    /// One finger's scrolling, any way it goes.
    Scrolling,
    /// All scrolling, across or down, for what scrolls inside, and taps as clicks.
    Everything,
}

pub struct Gestures<'a, Message> {
    content: Element<'a, Message>,
    through: Option<Through>,
    on_gesture: Box<dyn Fn(Gesture) -> Message + 'a>,
}

impl<'a, Message> Gestures<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        on_gesture: impl Fn(Gesture) -> Message + 'a,
    ) -> Self {
        Self {
            content: content.into(),
            through: None,
            on_gesture: Box::new(on_gesture),
        }
    }

    /// The content also gets what a mouse can do. It scrolls at once, where a message would take a frame or more.
    pub fn through(mut self, what: Through) -> Self {
        self.through = Some(what);
        self
    }
}

/// What a mouse at the point would have done, where one can do the same.
fn mouse_events(
    gesture: Gesture,
    through: Through,
    touched: Point,
    across: bool,
) -> Option<(Point, Vec<Event>)> {
    let button = mouse::Button::Left;
    let (at, events) = match gesture {
        Gesture::Tap(at) | Gesture::DoubleTap(at) if through == Through::Everything => (
            at,
            vec![
                mouse::Event::ButtonPressed(button),
                mouse::Event::ButtonReleased(button),
            ],
        ),
        Gesture::Scroll(by) => {
            let (x, y) = match through {
                Through::Scrolling => (-by.x, -by.y),
                Through::Everything if across => (-by.x, 0.0),
                Through::Everything => (0.0, -by.y),
            };
            let delta = mouse::ScrollDelta::Pixels { x, y };
            (touched, vec![mouse::Event::WheelScrolled { delta }])
        }
        _ => return None,
    };
    Some((at, events.into_iter().map(Event::Mouse).collect()))
}

/// A finger, or the mouse's button as one, where the cursor is: only that counts how far the content is scrolled.
fn finger(event: &Event, cursor: mouse::Cursor) -> Option<touch::Event> {
    let at = cursor.land().position();
    match event {
        Event::Touch(touch) => {
            let mut touch = *touch;
            let (touch::Event::FingerPressed { position, .. }
            | touch::Event::FingerMoved { position, .. }
            | touch::Event::FingerLifted { position, .. }
            | touch::Event::FingerLost { position, .. }) = &mut touch;
            *position = at.unwrap_or(*position);
            Some(touch)
        }
        Event::Mouse(mouse) => {
            let position = at?;
            match mouse {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    Some(touch::Event::FingerPressed {
                        id: MOUSE,
                        position,
                    })
                }
                mouse::Event::CursorMoved { .. } => Some(touch::Event::FingerMoved {
                    id: MOUSE,
                    position,
                }),
                mouse::Event::ButtonReleased(mouse::Button::Left) => {
                    Some(touch::Event::FingerLifted {
                        id: MOUSE,
                        position,
                    })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Gestures<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let inside = |point: Point| Point::new(point.x - bounds.x, point.y - bounds.y);
        let now = Instant::now();
        if state.steps.due().is_some_and(|due| now >= due) && state.steps.end() {
            shell.publish((self.on_gesture)(Gesture::Pinched));
        }
        let content = self.content.as_widget_mut();
        let inner = &mut tree.children[0];
        let through = self.through;
        let mut act = |gesture, state: &State, shell: &mut Shell<'_, Message>| {
            let through = through
                .filter(|what| *what == Through::Everything || state.doing != Doing::Pinching);
            let Some((at, events)) =
                through.and_then(|what| mouse_events(gesture, what, state.touched(), state.across))
            else {
                shell.publish((self.on_gesture)(gesture));
                return;
            };
            let cursor = mouse::Cursor::Available(Point::new(at.x + bounds.x, at.y + bounds.y));
            for event in &events {
                // Each event is on its own: one taken must not hide the next.
                let mut messages = Vec::new();
                let mut own = Shell::new(&mut messages);
                content.update(
                    inner, event, layout, cursor, renderer, clipboard, &mut own, viewport,
                );
                shell.merge(own, |message| message);
            }
            shell.request_redraw();
        };
        if let Some(touch) = finger(event, cursor) {
            let gestures = match touch {
                touch::Event::FingerPressed { id, position } => {
                    if !cursor.is_over(bounds) {
                        return;
                    }
                    state.pressed(id, inside(position), now);
                    Vec::new()
                }
                touch::Event::FingerMoved { id, position } => {
                    state.moved(id, inside(position), now)
                }
                touch::Event::FingerLifted { id, position } => state
                    .lifted(id, inside(position), now)
                    .into_iter()
                    .collect(),
                touch::Event::FingerLost { .. } => state.lost().into_iter().collect(),
            };
            for gesture in gestures {
                act(gesture, state, shell);
            }
            if let Some(due) = state.hold_due() {
                shell.request_redraw_at(window::RedrawRequest::At(due));
            }
            if state.fling.is_some() {
                shell.request_redraw();
            }
            return;
        }
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            if let Some(gesture) = state.frame(now) {
                act(gesture, state, shell);
            }
            if state.fling.is_some() {
                shell.request_redraw();
            } else if let Some(due) = state.hold_due() {
                shell.request_redraw_at(window::RedrawRequest::At(due));
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let state = tree.state.downcast_mut::<State>();
        let step = pinch::read(event)
            .filter(|_| !shell.is_event_captured())
            .zip(cursor.position_over(bounds));
        if let Some(((factor, turned), middle)) = step {
            let pinch = state.steps.step(factor, turned, middle, bounds);
            if pinch.moved != Vector::ZERO {
                shell.publish((self.on_gesture)(Gesture::Scroll(-pinch.moved)));
            }
            shell.publish((self.on_gesture)(Gesture::Pinch {
                factor,
                turned,
                around: pinch.around,
            }));
            shell.capture_event();
        }
        if let Some(due) = state.steps.due() {
            shell.request_redraw_at(window::RedrawRequest::At(due));
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Gestures<'a, Message>> for Element<'a, Message> {
    fn from(gestures: Gestures<'a, Message>) -> Self {
        Element::new(gestures)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Finger = Finger(1);
    const B: Finger = Finger(2);

    fn after(start: Instant, milliseconds: u64) -> Instant {
        start + Duration::from_millis(milliseconds)
    }

    #[test]
    fn a_quick_touch_is_a_tap_and_two_are_a_double_tap() {
        let start = Instant::now();
        let mut state = State::default();
        let at = Point::new(50.0, 60.0);
        state.pressed(A, at, start);
        assert_eq!(
            state.lifted(A, at, after(start, 40)),
            Some(Gesture::Tap(at))
        );
        state.pressed(A, at, after(start, 120));
        assert_eq!(
            state.lifted(A, at, after(start, 160)),
            Some(Gesture::DoubleTap(at))
        );
    }

    #[test]
    fn a_drag_scrolls_against_the_finger_and_flings_on() {
        let start = Instant::now();
        let mut state = State::default();
        state.pressed(A, Point::new(0.0, 300.0), start);
        let mut scrolled = 0.0;
        for step in 1..=10 {
            let at = Point::new(0.0, 300.0 - 20.0 * step as f32);
            for gesture in state.moved(A, at, after(start, 10 * step)) {
                let Gesture::Scroll(by) = gesture else {
                    panic!("{gesture:?}");
                };
                scrolled += by.y;
            }
        }
        assert_eq!(scrolled, 180.0);
        assert_eq!(
            state.lifted(A, Point::new(0.0, 100.0), after(start, 101)),
            None
        );
        let mut now = after(start, 101);
        let mut flung = 0.0;
        while state.fling.is_some() {
            now += Duration::from_millis(8);
            if let Some(Gesture::Scroll(by)) = state.frame(now) {
                flung += by.y;
            }
        }
        assert!((900.0..1100.0).contains(&flung), "{flung}");
    }

    #[test]
    fn resting_before_lifting_does_not_fling() {
        let start = Instant::now();
        let mut state = State::default();
        state.pressed(A, Point::ORIGIN, start);
        state.moved(A, Point::new(0.0, 50.0), after(start, 20));
        state.moved(A, Point::new(0.0, 90.0), after(start, 40));
        state.lifted(A, Point::new(0.0, 90.0), after(start, 400));
        assert!(state.fling.is_none());
    }

    #[test]
    fn two_fingers_zoom_around_their_middle() {
        let start = Instant::now();
        let mut state = State::default();
        state.pressed(A, Point::new(100.0, 100.0), start);
        state.pressed(B, Point::new(200.0, 100.0), start);
        let gestures = state.moved(B, Point::new(300.0, 100.0), after(start, 10));
        assert_eq!(
            gestures[1],
            Gesture::Pinch {
                factor: 2.0,
                turned: Radians(0.0),
                around: Point::new(200.0, 100.0)
            }
        );
        let gestures = state.moved(B, Point::new(100.0, 300.0), after(start, 15));
        let Gesture::Pinch { factor, turned, .. } = gestures[1] else {
            panic!("{gestures:?}");
        };
        assert_eq!(factor, 1.0);
        assert!((turned.0.to_degrees() - 85.0).abs() < 0.01, "{turned:?}");
        state.lifted(B, Point::new(300.0, 100.0), after(start, 20));
        assert_eq!(
            state.lifted(A, Point::new(100.0, 100.0), after(start, 30)),
            None
        );
    }

    #[test]
    fn a_still_finger_holds() {
        let start = Instant::now();
        let mut state = State::default();
        let at = Point::new(10.0, 10.0);
        state.pressed(A, at, start);
        assert_eq!(state.frame(after(start, 100)), None);
        assert_eq!(state.frame(after(start, 460)), Some(Gesture::HoldStart(at)));
        let to = Point::new(40.0, 10.0);
        assert_eq!(
            state.moved(A, to, after(start, 500)),
            vec![Gesture::HoldMove(to)]
        );
        assert_eq!(state.lifted(A, to, after(start, 520)), None);
    }

    #[test]
    fn a_trackpads_pinch_is_a_gesture_too() {
        let content = Gestures::new(iced::widget::space().width(200).height(200), |gesture| {
            gesture
        });
        let mut ui = iced_test::simulator(content);
        for x in [50.0, 60.0] {
            ui.point_at(Point::new(x, 50.0));
            let _ = ui.simulate([pinch::step(2.0, 0.5)]);
        }
        std::thread::sleep(Duration::from_millis(200));
        let redraw = window::Event::RedrawRequested(Instant::now());
        let _ = ui.simulate([Event::Window(redraw)]);
        let pinch = |x| Gesture::Pinch {
            factor: 2.0,
            turned: Radians(0.5),
            around: Point::new(x, 50.0),
        };
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [
                pinch(50.0),
                Gesture::Scroll(Vector::new(-10.0, 0.0)),
                pinch(60.0),
                Gesture::Pinched,
            ]
        );
    }

    #[test]
    fn fingers_are_found_where_the_page_is_scrolled() {
        let content = Gestures::new(iced::widget::space().width(200).height(900), |gesture| {
            gesture
        });
        let mut ui = iced_test::simulator(iced::widget::scrollable(content).height(200));
        let at = Point::new(50.0, 50.0);
        ui.point_at(at);
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -300.0 };
        let _ = ui.simulate([Event::Mouse(mouse::Event::WheelScrolled { delta })]);
        let _ = ui.simulate([
            Event::Touch(touch::Event::FingerPressed {
                id: A,
                position: at,
            }),
            Event::Touch(touch::Event::FingerLifted {
                id: A,
                position: at,
            }),
        ]);
        assert_eq!(
            ui.into_messages().collect::<Vec<_>>(),
            [Gesture::Tap(Point::new(50.0, 350.0))]
        );
    }

    #[test]
    fn what_is_scrolled_through_goes_one_way() {
        let now = Instant::now();
        let mut state = State::default();
        state.pressed(A, Point::new(100.0, 100.0), now);
        state.moved(A, Point::new(80.0, 104.0), after(now, 10));
        let moved = state.moved(A, Point::new(60.0, 110.0), after(now, 20));
        assert!(state.across);
        let (at, events) =
            mouse_events(moved[0], Through::Everything, state.touched(), state.across).unwrap();
        assert_eq!(at, Point::new(100.0, 100.0));
        let delta = mouse::ScrollDelta::Pixels { x: -20.0, y: 0.0 };
        assert_eq!(
            events,
            [Event::Mouse(mouse::Event::WheelScrolled { delta })]
        );
    }
}
