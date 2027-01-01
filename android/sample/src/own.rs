//! A text field of the sample's own, which tells the keyboard its text and opens the system's menu.
use std::time::{Duration, Instant};

use iced::advanced::input_method::{Event as Typed, InputMethod, Purpose};
use iced::advanced::text::{self, Alignment, LineHeight, Shaping, Wrapping};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Text, Widget, clipboard};
use iced::advanced::{layout, mouse, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::text_input::Value;
use iced::{Element, Event, Fill, Length, Pixels, Point, Rectangle, Size, Theme};
use iced::{alignment, touch, window};
use scramble_ui::mobile::{self, Edited};

const HEIGHT: f32 = 40.0;
const LONG: Duration = Duration::from_millis(500);

pub struct Own<'a, Message> {
    name: &'a str,
    on_edit: fn(String) -> Message,
}

impl<'a, Message> Own<'a, Message> {
    pub fn new(name: &'a str, on_edit: fn(String) -> Message) -> Self {
        Self { name, on_edit }
    }
}

struct State {
    value: Value,
    start: usize,
    end: usize,
    focused: bool,
    touched: Option<(Instant, Point)>,
}

impl State {
    fn parts(&self) -> [String; 3] {
        let all = self.value.len();
        let part = |from, to| self.value.select(from, to).to_string();
        [
            part(0, self.start),
            part(self.start, self.end),
            part(self.end, all),
        ]
    }

    fn select(&mut self, start: usize, end: usize) {
        (self.start, self.end) = (start, end.min(self.value.len()));
    }

    fn insert(&mut self, text: &str) {
        let text = Value::new(text);
        let caret = self.start + text.len();
        self.value.remove_many(self.start, self.end);
        self.value.insert_many(self.start, text);
        self.select(caret, caret);
    }

    /// Whether it knows the key.
    fn press(&mut self, key: &Key, shift: bool) -> bool {
        let (start, end) = (self.start, self.end);
        let selected = start != end;
        match key {
            Key::Named(Named::Backspace | Named::Delete) if selected => self.insert(""),
            Key::Named(Named::Backspace) if start > 0 => {
                self.start -= 1;
                self.insert("");
            }
            Key::Named(Named::Delete) if end < self.value.len() => {
                self.end += 1;
                self.insert("");
            }
            Key::Named(Named::ArrowRight) if shift => self.select(start, end + 1),
            Key::Named(Named::ArrowRight) if selected => self.select(end, end),
            Key::Named(Named::ArrowRight) => {
                self.select(end, end + 1);
                self.start = self.end;
            }
            Key::Named(Named::ArrowLeft) if selected => self.select(start, start),
            Key::Named(Named::ArrowLeft) => {
                let caret = start.saturating_sub(1);
                self.select(caret, caret);
            }
            _ => return false,
        }
        true
    }

    fn shortcut(&mut self, letter: &str, clipboard: &mut dyn Clipboard) {
        let [_, selected, _] = self.parts();
        match letter {
            "a" => self.select(0, self.value.len()),
            "c" => clipboard.write(clipboard::Kind::Standard, selected),
            "x" => {
                clipboard.write(clipboard::Kind::Standard, selected);
                self.insert("");
            }
            "v" => {
                let pasted = clipboard.read(clipboard::Kind::Standard);
                self.insert(&pasted.unwrap_or_default());
            }
            _ => {}
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Own<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            value: Value::new(""),
            start: 0,
            end: 0,
            focused: false,
            touched: None,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, HEIGHT.into())
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Fill, HEIGHT)
    }

    fn operate(
        &mut self,
        _: &mut Tree,
        layout: Layout<'_>,
        _: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.text(None, layout.bounds(), self.name);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        match event {
            Event::Touch(touch::Event::FingerPressed { position, .. }) => {
                state.focused = bounds.contains(*position);
                state.touched = state.focused.then(|| (Instant::now(), *position));
            }
            Event::Touch(touch::Event::FingerLifted { .. }) => {
                let Some((since, place)) = state.touched.take() else {
                    return;
                };
                let all = state.value.len();
                if since.elapsed() < LONG {
                    state.select(all, all);
                } else {
                    state.select(0, all);
                    mobile::show_edit_menu(place, all > 0);
                }
            }
            Event::Window(window::Event::RedrawRequested(_)) if state.focused => {
                let [before, selected, after] = state.parts();
                mobile::tell_keyboard(Edited {
                    before: &before,
                    selected: &selected,
                    after: &after,
                    whole_graphemes: true,
                });
                shell.request_input_method(&InputMethod::<&str>::Enabled {
                    cursor: bounds,
                    purpose: Purpose::Normal,
                    preedit: None,
                });
                return;
            }
            Event::InputMethod(Typed::Commit(text)) if state.focused => {
                state.insert(text);
                shell.publish((self.on_edit)(state.value.to_string()));
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) if state.focused => {
                if let (Key::Character(letter), true) = (key, modifiers.command()) {
                    state.shortcut(letter, clipboard);
                } else if !state.press(key, modifiers.shift())
                    && let Some(text) = text
                        .as_ref()
                        .filter(|text| !text.contains(char::is_control))
                {
                    state.insert(text);
                }
                shell.publish((self.on_edit)(state.value.to_string()));
            }
            _ => return,
        }
        shell.request_redraw();
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use text::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        let [before, selected, after] = state.parts();
        let content = if !state.focused && state.value.is_empty() {
            self.name.to_owned()
        } else if selected.is_empty() {
            format!("{before}|{after}")
        } else {
            format!("{before}[{selected}]{after}")
        };
        let bounds = layout.bounds();
        renderer.fill_text(
            Text {
                content,
                bounds: bounds.size(),
                size: Pixels(16.0),
                line_height: LineHeight::default(),
                font: renderer.default_font(),
                align_x: Alignment::Left,
                align_y: alignment::Vertical::Center,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::None,
            },
            Point::new(bounds.x, bounds.center_y()),
            style.text_color,
            *viewport,
        );
    }
}

impl<'a, Message: 'a> From<Own<'a, Message>> for Element<'a, Message> {
    fn from(own: Own<'a, Message>) -> Self {
        Element::new(own)
    }
}
