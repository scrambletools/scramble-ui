//! After iced_android; see android/LICENSE-iced_android.

use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation, operate};
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Rectangle, Task, Vector};

const MARGIN: f32 = 16.0;

/// Scrolls the text field typed in into view, as when the keyboard came to cover it.
pub fn scroll_to_focused<T: Send + 'static>() -> Task<T> {
    operate(FindFocused { bounds: None })
}

struct FindFocused {
    bounds: Option<Rectangle>,
}

impl<T: Send + 'static> Operation<T> for FindFocused {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.bounds = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<T> {
        self.bounds.map_or(Outcome::None, |bounds| {
            Outcome::Chain(Box::new(Reveal { bounds }))
        })
    }
}

struct Reveal {
    bounds: Rectangle,
}

impl<T: Send + 'static> Operation<T> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        scrolled: Vector,
        state: &mut dyn Scrollable,
    ) {
        if content.contains(self.bounds.center())
            && let Some(top) = scroll_to(self.bounds, bounds, content, scrolled.y)
        {
            state.scroll_to(AbsoluteOffset {
                x: None,
                y: Some(top),
            });
        }
    }
}

/// How far down to scroll to show `field`, where it does not show already.
fn scroll_to(field: Rectangle, shown: Rectangle, content: Rectangle, scrolled: f32) -> Option<f32> {
    let top = field.y - content.y - MARGIN;
    let bottom = top + field.height + 2.0 * MARGIN;
    let to = if top < scrolled {
        top
    } else if bottom > scrolled + shown.height {
        (bottom - shown.height).min(top)
    } else {
        return None;
    };
    Some(to.max(0.0))
}

#[cfg(test)]
mod tests {
    use iced::{Point, Size};

    use super::*;

    #[test]
    fn a_field_is_scrolled_to_only_as_far_as_it_takes() {
        let at = |y, height| Rectangle::new(Point::new(0.0, y), Size::new(100.0, height));
        let (shown, content) = (at(50.0, 200.0), at(50.0, 1000.0));
        let to = |y, height, scrolled| scroll_to(at(y, height), shown, content, scrolled);
        assert_eq!(to(100.0, 40.0, 0.0), None);
        assert_eq!(to(350.0, 40.0, 0.0), Some(156.0));
        assert_eq!(to(350.0, 40.0, 500.0), Some(284.0));
        assert_eq!(to(50.0, 40.0, 100.0), Some(0.0));
        assert_eq!(to(350.0, 400.0, 0.0), Some(284.0));
    }
}
