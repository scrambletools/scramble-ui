//! Two fingers that pinch, on a screen, on a trackpad, or as a host tells of them.
//!
//! iced has no event for a pinch, so each step goes as a scroll by next to nothing, to what is
//! under the pointer like any other event.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, mouse, overlay, renderer};
use iced::touch::{self, Finger};
use iced::{Element, Event, Length, Point, Rectangle, Size, Theme, Vector, window};

/// A scroll by this much is a step by a factor of 1; the vendored iced_winit has the same.
const STEP: f32 = 1.0 / (1u128 << 100) as f32;
const MOST: f32 = 100.0;
/// How long after its last step a pinch without fingers has ended.
const PAUSE: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pinch {
    /// The change since the step before; 2 is twice as large.
    pub factor: f32,
    /// The middle of the fingers, from the area's own corner.
    pub around: Point,
    /// How far the middle moved since the step before.
    pub moved: Vector,
}

/// A step of a pinch, to give to the interface with the cursor at the middle of the fingers.
pub fn event(factor: f32) -> Event {
    let factor = if factor.is_finite() && factor > 0.0 {
        factor.clamp(1.0 / MOST, MOST)
    } else {
        1.0
    };
    let delta = mouse::ScrollDelta::Pixels {
        x: 0.0,
        y: factor * STEP,
    };
    Event::Mouse(mouse::Event::WheelScrolled { delta })
}

/// How much the event is a step of a pinch by, if it is one.
pub fn factor(event: &Event) -> Option<f32> {
    match event {
        Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels { x: 0.0, y },
        }) if *y > 0.0 && *y < 2.0 * MOST * STEP => Some(y / STEP),
        _ => None,
    }
}

/// Tells of the pinches over `content`, which gets everything else as before.
pub fn area<'a, Message>(content: impl Into<Element<'a, Message>>) -> Area<'a, Message> {
    Area {
        content: content.into(),
        on_pinch: None,
        on_end: None,
    }
}

pub struct Area<'a, Message> {
    content: Element<'a, Message>,
    on_pinch: Option<Box<dyn Fn(Pinch) -> Message + 'a>>,
    on_end: Option<Box<dyn Fn() -> Message + 'a>>,
}

impl<'a, Message> Area<'a, Message> {
    pub fn on_pinch(mut self, on_pinch: impl Fn(Pinch) -> Message + 'a) -> Self {
        self.on_pinch = Some(Box::new(on_pinch));
        self
    }

    pub fn on_end(mut self, message: Message) -> Self
    where
        Message: Clone + 'a,
    {
        self.on_end = Some(Box::new(move || message.clone()));
        self
    }
}

/// What becomes of a finger's event.
#[derive(Debug, PartialEq)]
enum Finds {
    /// It is the content's.
    Nothing,
    /// A second finger landed, so the content loses the first.
    Second(Finger),
    Step(f32, Point),
    Ends,
    /// It belongs to a pinch that says nothing new.
    Kept,
}

#[derive(Debug, Default)]
struct State {
    fingers: Vec<(Finger, Point)>,
    /// The content lost its finger, and hears of none until all are gone.
    taken: bool,
    steps: Steps,
}

/// The steps of the pinch under way.
#[derive(Debug, Default)]
pub(crate) struct Steps {
    /// The middle at the step before, and when that was.
    last: Option<(Point, Instant)>,
    told: bool,
}

impl Steps {
    pub(crate) fn step(&mut self, factor: f32, middle: Point, bounds: Rectangle) -> Pinch {
        let before = self.last.replace((middle, Instant::now()));
        self.told = true;
        Pinch {
            factor,
            around: middle - Vector::new(bounds.x, bounds.y),
            moved: before.map_or(Vector::ZERO, |(before, _)| middle - before),
        }
    }

    /// When a pinch without fingers ends, if there is one.
    pub(crate) fn due(&self) -> Option<Instant> {
        self.last.map(|(_, when)| when + PAUSE)
    }

    /// Whether there was a pinch that anyone was told of.
    pub(crate) fn end(&mut self) -> bool {
        self.last = None;
        std::mem::take(&mut self.told)
    }
}

impl State {
    fn finger(&mut self, touch: touch::Event, cursor: mouse::Cursor, bounds: Rectangle) -> Finds {
        let quiet = if self.taken {
            Finds::Kept
        } else {
            Finds::Nothing
        };
        // Only the cursor counts how far the content is scrolled.
        match touch {
            touch::Event::FingerPressed { id, .. } => {
                let Some(at) = cursor.position_over(bounds) else {
                    return Finds::Nothing;
                };
                self.fingers.retain(|(finger, _)| *finger != id);
                self.fingers.push((id, at));
                if self.fingers.len() != 2 {
                    return quiet;
                }
                self.steps = Steps {
                    last: self.spread().map(|(middle, _)| (middle, Instant::now())),
                    told: false,
                };
                if std::mem::replace(&mut self.taken, true) {
                    Finds::Kept
                } else {
                    Finds::Second(self.fingers[0].0)
                }
            }
            touch::Event::FingerMoved { id, .. } => {
                let before = self.spread();
                let finger = self.fingers.iter_mut().find(|(finger, _)| *finger == id);
                let Some((_, place)) = finger else {
                    return Finds::Nothing;
                };
                *place = cursor.land().position().unwrap_or(*place);
                match (before, self.spread()) {
                    (Some((old, from)), Some((middle, to))) if (old, from) != (middle, to) => {
                        let factor = if from > 1.0 && to > 1.0 {
                            to / from
                        } else {
                            1.0
                        };
                        Finds::Step(factor, middle)
                    }
                    _ => quiet,
                }
            }
            touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. } => {
                let place = self.fingers.iter().position(|(finger, _)| *finger == id);
                let Some(place) = place else {
                    return Finds::Nothing;
                };
                let pinched = self.fingers.len() > 1 && place < 2;
                self.fingers.remove(place);
                self.taken &= !self.fingers.is_empty();
                if pinched { Finds::Ends } else { quiet }
            }
        }
    }

    /// The middle of the first two fingers and how far apart they are.
    fn spread(&self) -> Option<(Point, f32)> {
        let [(_, a), (_, b), ..] = self.fingers[..] else {
            return None;
        };
        let middle = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        Some((middle, a.distance(b)))
    }

    fn due(&self) -> Option<Instant> {
        self.steps.due().filter(|_| self.fingers.len() < 2)
    }
}

impl<Message> Area<'_, Message> {
    fn end(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        if state.steps.end()
            && let Some(on_end) = &self.on_end
        {
            shell.publish(on_end());
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Area<'_, Message> {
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

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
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
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let landed = matches!(event, Event::Touch(touch::Event::FingerPressed { .. }));
        if state.due().is_some_and(|due| landed || now >= due) {
            self.end(state, shell);
        }
        let inner = &mut tree.children[0];
        let content = self.content.as_widget_mut();
        let mut give = |event: &Event, cursor, shell: &mut Shell<'_, Message>| {
            content.update(
                inner, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        };

        let step = match event {
            Event::Touch(touch) => match state.finger(*touch, cursor, bounds) {
                Finds::Nothing => {
                    give(event, cursor, shell);
                    return;
                }
                Finds::Second(id) => {
                    let position = state.fingers[0].1;
                    let lost = Event::Touch(touch::Event::FingerLost { id, position });
                    give(&lost, cursor.levitate(), shell);
                    shell.capture_event();
                    return;
                }
                Finds::Step(factor, middle) => {
                    // An area within this one comes first, as it does with a pinch from elsewhere.
                    let mut messages = Vec::new();
                    let mut own = Shell::new(&mut messages);
                    let at = mouse::Cursor::Available(middle);
                    give(&self::event(factor), at, &mut own);
                    let taken = own.is_event_captured();
                    shell.merge(own, |message| message);
                    shell.capture_event();
                    (!taken).then_some((factor, middle))
                }
                Finds::Ends => {
                    self.end(state, shell);
                    shell.capture_event();
                    return;
                }
                Finds::Kept => {
                    shell.capture_event();
                    return;
                }
            },
            _ => {
                give(event, cursor, shell);
                factor(event)
                    .filter(|_| !shell.is_event_captured())
                    .zip(cursor.position_over(bounds))
            }
        };
        if let Some((factor, middle)) = step
            && let Some(on_pinch) = &self.on_pinch
        {
            shell.publish(on_pinch(state.steps.step(factor, middle, bounds)));
            shell.capture_event();
        }
        if let Some(due) = state.due() {
            shell.request_redraw_at(window::RedrawRequest::At(due));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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

impl<'a, Message: 'a> From<Area<'a, Message>> for Element<'a, Message> {
    fn from(area: Area<'a, Message>) -> Self {
        Element::new(area)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::{button, column, opaque, scrollable, space, stack};
    use iced::{Settings, keyboard};
    use iced_test::Simulator;

    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Told {
        Outer(Pinch),
        Inner(Pinch),
        End,
        Press,
    }

    const SIZE: Size = Size::new(400.0, 300.0);

    fn simulator<'a>(content: impl Into<Element<'a, Told>>) -> Simulator<'a, Told> {
        Simulator::with_size(Settings::default(), SIZE, content)
    }

    fn pinch(ui: &mut Simulator<'_, Told>, by: f32, x: f32, y: f32) {
        ui.point_at(Point::new(x, y));
        let _ = ui.simulate([event(by)]);
    }

    fn touch(
        ui: &mut Simulator<'_, Told>,
        touch: impl Fn(Finger, Point) -> touch::Event,
        id: u64,
        x: f32,
        y: f32,
    ) {
        let at = Point::new(x, y);
        ui.point_at(at);
        let _ = ui.simulate([Event::Touch(touch(Finger(id), at))]);
    }

    fn press(id: Finger, position: Point) -> touch::Event {
        touch::Event::FingerPressed { id, position }
    }

    fn drag(id: Finger, position: Point) -> touch::Event {
        touch::Event::FingerMoved { id, position }
    }

    fn lift(id: Finger, position: Point) -> touch::Event {
        touch::Event::FingerLifted { id, position }
    }

    fn told(ui: Simulator<'_, Told>) -> Vec<Told> {
        ui.into_messages().collect()
    }

    fn step(factor: f32, around: (f32, f32), moved: (f32, f32)) -> Pinch {
        Pinch {
            factor,
            around: around.into(),
            moved: Vector::new(moved.0, moved.1),
        }
    }

    fn wheel(y: f32) -> Event {
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y };
        Event::Mouse(mouse::Event::WheelScrolled { delta })
    }

    #[test]
    fn only_a_pinch_is_read_as_one() {
        for by in [0.01, 0.5, 1.0, 1.02, 2.0, 100.0] {
            assert_eq!(factor(&event(by)), Some(by));
        }
        assert_eq!(factor(&event(1000.0)), Some(100.0));
        for by in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(factor(&event(by)), Some(1.0));
        }
        for y in [0.0, 0.001, -0.001, 40.0, -40.0] {
            assert_eq!(factor(&wheel(y)), None);
        }
        let lines = mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
        assert_eq!(
            factor(&Event::Mouse(mouse::Event::WheelScrolled { delta: lines })),
            None
        );
    }

    #[test]
    fn a_hosts_pinch_is_told_from_the_areas_corner_and_ends_by_itself() {
        let page = column![
            space().height(100),
            area(space().width(400).height(200))
                .on_pinch(Told::Outer)
                .on_end(Told::End)
        ];
        let mut ui = simulator(page);
        pinch(&mut ui, 2.0, 50.0, 50.0);
        pinch(&mut ui, 1.5, 50.0, 150.0);
        pinch(&mut ui, 1.0, 60.0, 155.0);
        let redraw = |at| Event::Window(window::Event::RedrawRequested(at));
        let _ = ui.simulate([redraw(Instant::now())]);
        let _ = ui.simulate([redraw(Instant::now() + PAUSE)]);
        let _ = ui.simulate([redraw(Instant::now() + PAUSE * 2)]);
        pinch(&mut ui, 0.5, 10.0, 110.0);
        assert_eq!(
            told(ui),
            [
                Told::Outer(step(1.5, (50.0, 50.0), (0.0, 0.0))),
                Told::Outer(step(1.0, (60.0, 55.0), (10.0, 5.0))),
                Told::End,
                Told::Outer(step(0.5, (10.0, 10.0), (0.0, 0.0))),
            ]
        );
    }

    #[test]
    fn two_fingers_pinch_and_press_nothing() {
        let content = button(space().width(400).height(300))
            .padding(0)
            .on_press(Told::Press);
        let mut ui = simulator(area(content).on_pinch(Told::Outer).on_end(Told::End));
        touch(&mut ui, press, 1, 100.0, 100.0);
        touch(&mut ui, press, 2, 200.0, 100.0);
        touch(&mut ui, drag, 2, 300.0, 100.0);
        touch(&mut ui, drag, 1, 100.0, 100.0);
        touch(&mut ui, lift, 2, 300.0, 100.0);
        touch(&mut ui, drag, 1, 150.0, 100.0);
        touch(&mut ui, lift, 1, 150.0, 100.0);
        touch(&mut ui, press, 3, 50.0, 50.0);
        touch(&mut ui, lift, 3, 50.0, 50.0);
        assert_eq!(
            told(ui),
            [
                Told::Outer(step(2.0, (200.0, 100.0), (50.0, 0.0))),
                Told::End,
                Told::Press,
            ]
        );
    }

    #[test]
    fn the_innermost_area_takes_the_pinch() {
        let inner = area(space().width(200).height(300)).on_pinch(Told::Inner);
        let mut ui = simulator(
            area(iced::widget::row![inner, space().width(200).height(300)]).on_pinch(Told::Outer),
        );
        pinch(&mut ui, 2.0, 100.0, 100.0);
        pinch(&mut ui, 2.0, 300.0, 100.0);
        touch(&mut ui, press, 1, 50.0, 100.0);
        touch(&mut ui, press, 2, 60.0, 100.0);
        touch(&mut ui, drag, 2, 70.0, 100.0);
        assert_eq!(
            told(ui),
            [
                Told::Inner(step(2.0, (100.0, 100.0), (0.0, 0.0))),
                Told::Outer(step(2.0, (300.0, 100.0), (0.0, 0.0))),
                Told::Inner(step(2.0, (60.0, 100.0), (0.0, 0.0))),
            ]
        );
    }

    #[test]
    fn a_dialog_keeps_a_pinch_from_what_lies_under_it() {
        let under = area(space().width(400).height(300)).on_pinch(Told::Outer);
        let dialog = opaque(space().width(100).height(100));
        let mut ui = simulator(stack![under, dialog]);
        pinch(&mut ui, 2.0, 50.0, 50.0);
        pinch(&mut ui, 2.0, 200.0, 200.0);
        assert_eq!(
            told(ui),
            [Told::Outer(step(2.0, (200.0, 200.0), (0.0, 0.0)))]
        );
    }

    #[test]
    fn a_scrolled_list_lets_a_pinch_through_and_stays() {
        let inner = area(space().width(400).height(1000)).on_pinch(Told::Outer);
        let mut ui = simulator(scrollable(inner).width(400).height(300));
        ui.point_at(Point::new(100.0, 100.0));
        let _ = ui.simulate([wheel(-40.0)]);
        pinch(&mut ui, 2.0, 100.0, 100.0);
        pinch(&mut ui, 2.0, 100.0, 100.0);
        touch(&mut ui, press, 1, 100.0, 100.0);
        touch(&mut ui, press, 2, 100.0, 200.0);
        touch(&mut ui, drag, 2, 100.0, 250.0);
        assert_eq!(
            told(ui),
            [
                Told::Outer(step(2.0, (100.0, 140.0), (0.0, 0.0))),
                Told::Outer(step(2.0, (100.0, 140.0), (0.0, 0.0))),
                Told::Outer(step(1.5, (100.0, 215.0), (0.0, 25.0))),
            ]
        );
    }

    #[test]
    fn a_pinch_over_a_list_alone_does_not_hold_the_wheel() {
        let mut ui = simulator(
            scrollable(space().width(400).height(1000))
                .width(400)
                .height(300),
        );
        ui.point_at(Point::new(100.0, 100.0));
        let statuses = ui.simulate([event(2.0)]);
        assert_eq!(statuses, [iced::event::Status::Ignored]);
        let _ = ui.simulate([Event::Keyboard(keyboard::Event::ModifiersChanged(
            Default::default(),
        ))]);
    }

    #[test]
    fn a_trackpads_pinch_is_read_the_same() {
        use iced_winit::winit::event::{DeviceId, TouchPhase, WindowEvent};
        let read = |delta, phase| {
            let pinch = WindowEvent::PinchGesture {
                device_id: DeviceId::dummy(),
                delta,
                phase,
            };
            let event = iced_winit::conversion::window_event(pinch, 2.0, Default::default());
            event.and_then(|event| factor(&event))
        };
        assert_eq!(read(0.25, TouchPhase::Moved), Some(1.25));
        assert_eq!(read(-0.5, TouchPhase::Moved), Some(0.5));
        assert_eq!(read(-3.0, TouchPhase::Moved), Some(0.01));
        assert_eq!(read(0.0, TouchPhase::Ended), None);
    }
}
