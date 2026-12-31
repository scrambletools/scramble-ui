//! A title, a value and a slider in one line, with the slider below where the line is too short.

use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use iced::{Element, Event, Length, Rectangle, Size, Theme};

const SHORT: f32 = 380.0;
const SLIDER: f32 = 160.0;
const GAP: f32 = 16.0;

pub struct Fold<'a, Message>(pub [Element<'a, Message>; 3]);

impl<Message> Widget<Message, Theme, iced::Renderer> for Fold<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.0.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.0);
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
        let is_short = width < SHORT;
        let [title, value, slider] = &mut self.0;
        let [title_tree, value_tree, slider_tree] = &mut tree.children[..] else {
            return layout::Node::new(Size::ZERO);
        };
        let lay = |part: &mut Element<'_, Message>, tree: &mut Tree, room: f32| {
            let limits = layout::Limits::new(Size::ZERO, Size::new(room, f32::INFINITY));
            part.as_widget_mut().layout(tree, renderer, &limits)
        };
        let long = if is_short { width } else { SLIDER };
        let slider = lay(slider, slider_tree, long);
        let beside = if is_short { 0.0 } else { SLIDER + GAP };
        let value = lay(value, value_tree, width - beside);
        let room = (width - beside - value.size().width - GAP).max(0.0);
        let title = lay(title, title_tree, room);

        let mut line = title.size().height.max(value.size().height);
        if !is_short {
            line = line.max(slider.size().height);
        }
        let middle = |node: &layout::Node| (line - node.size().height) / 2.0;
        let value_x = width - beside - value.size().width;
        let (slider_x, slider_y) = if is_short {
            (0.0, line + GAP / 2.0)
        } else {
            (width - SLIDER, middle(&slider))
        };
        let height = line.max(slider_y + slider.size().height);
        let placed = [
            (0.0, middle(&title), title),
            (value_x, middle(&value), value),
            (slider_x, slider_y, slider),
        ];
        let nodes = placed.map(|(x, y, node)| {
            let x = if crate::dir::mirrored() {
                width - x - node.size().width
            } else {
                x
            };
            node.move_to((x, y))
        });
        layout::Node::with_children(Size::new(width, height), nodes.into())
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
            let parts = self.0.iter_mut().zip(&mut tree.children);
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
        let parts = self.0.iter_mut().zip(&mut tree.children);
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
        let parts = self.0.iter().zip(&tree.children).zip(layout.children());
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
        let parts = self.0.iter().zip(&tree.children).zip(layout.children());
        for ((part, tree), layout) in parts {
            let part = part.as_widget();
            part.draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }
}
