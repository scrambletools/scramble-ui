//! Parts in one line, the last of them below where the line is too short.

use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

const SHORT: f32 = 380.0;
const SLIDER: f32 = 160.0;
const GAP: f32 = 16.0;
/// What needs more than this beside its buttons stands above them.
const NARROW: f32 = 160.0;

pub struct Fold<'a, Message> {
    parts: Vec<Element<'a, Message>>,
    place: Place,
}

type Place = fn(f32, &mut dyn FnMut(usize, f32) -> Size) -> (f32, Vec<(f32, f32)>);

impl<'a, Message: 'a> Fold<'a, Message> {
    /// A title, a value and a slider.
    pub fn slider(parts: [Element<'a, Message>; 3]) -> Self {
        Self {
            parts: parts.into(),
            place: beside_slider,
        }
    }

    /// What takes the room, and buttons.
    pub fn buttons(first: Element<'a, Message>, buttons: Vec<Element<'a, Message>>) -> Self {
        let mut parts = vec![first];
        if !buttons.is_empty() {
            parts.push(crate::dir::wrapping(buttons, 8.0));
        }
        Self {
            parts,
            place: beside_buttons,
        }
    }
}

/// Lays each part out in the room it gets, and tells the height and where the parts go.
fn beside_slider(width: f32, lay: &mut dyn FnMut(usize, f32) -> Size) -> (f32, Vec<(f32, f32)>) {
    let is_short = width < SHORT;
    let slider = lay(2, if is_short { width } else { SLIDER });
    let beside = if is_short { 0.0 } else { SLIDER + GAP };
    let value = lay(1, width - beside);
    let title = lay(0, (width - beside - value.width - GAP).max(0.0));

    let mut line = title.height.max(value.height);
    if !is_short {
        line = line.max(slider.height);
    }
    let middle = |size: Size| (line - size.height) / 2.0;
    let (slider_x, slider_y) = if is_short {
        (0.0, line + GAP / 2.0)
    } else {
        (width - SLIDER, middle(slider))
    };
    let places = vec![
        (0.0, middle(title)),
        (width - beside - value.width, middle(value)),
        (slider_x, slider_y),
    ];
    (line.max(slider_y + slider.height), places)
}

fn beside_buttons(width: f32, lay: &mut dyn FnMut(usize, f32) -> Size) -> (f32, Vec<(f32, f32)>) {
    let buttons = lay(1, width);
    let gap = if buttons.width > 0.0 { GAP / 2.0 } else { 0.0 };
    let room = (width - buttons.width - gap).max(0.0);
    if room < NARROW && lay(0, f32::INFINITY).width > room {
        let first = lay(0, width);
        let below = first.height + gap / 2.0;
        let places = vec![(0.0, 0.0), (width - buttons.width, below)];
        return (below + buttons.height, places);
    }
    let first = lay(0, room);
    let height = first.height.max(buttons.height);
    let middle = |size: Size| (height - size.height) / 2.0;
    let places = vec![
        (0.0, middle(first)),
        (width - buttons.width, middle(buttons)),
    ];
    (height, places)
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Fold<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let mut nodes = vec![layout::Node::default(); self.parts.len()];
        let (height, places) = (self.place)(width, &mut |at, room| {
            let Some(part) = self.parts.get_mut(at) else {
                return Size::ZERO;
            };
            let limits = layout::Limits::new(Size::ZERO, Size::new(room, f32::INFINITY));
            let tree = &mut tree.children[at];
            nodes[at] = part.as_widget_mut().layout(tree, renderer, &limits);
            nodes[at].size()
        });
        let placed = nodes.into_iter().zip(places).map(|(node, (x, y))| {
            let x = if crate::dir::mirrored() {
                width - x - node.size().width
            } else {
                x
            };
            node.move_to((x, y))
        });
        layout::Node::with_children(Size::new(width, height), placed.collect())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let parts = self.parts.iter_mut().zip(&mut tree.children);
            for ((part, tree), layout) in parts.zip(layout.children()) {
                let part = part.as_widget_mut();
                part.operate(tree, layout, renderer, operation);
            }
        });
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
        let parts = self.parts.iter_mut().zip(&mut tree.children);
        for ((part, tree), layout) in parts.zip(layout.children()) {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        parts
            .map(|((part, tree), layout)| {
                let part = part.as_widget();
                part.mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        for ((part, tree), layout) in parts {
            let part = part.as_widget();
            part.draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Fold<'a, Message>> for Element<'a, Message> {
    fn from(fold: Fold<'a, Message>) -> Self {
        Element::new(fold)
    }
}
