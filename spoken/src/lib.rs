//! What an interface says to someone who does not see it: every text, button and field on the screen in the order they
//! are read, for a screen reader to tell of and to press.
//!
//! Text, buttons, text fields and the toolkit's other controls are found without help, and a button with only an icon
//! is called what its tooltip says. [`spoken`] says what cannot be seen from the widgets: what a slider is for, that a
//! text is a heading, or what a part an app draws by itself shows.

use iced_core::layout::{self, Layout};
use iced_core::mouse::{self, Cursor};
use iced_core::widget::operation::{Operation, TextInput, focusable, scrollable};
use iced_core::widget::{Id, Tree, tree};
use iced_core::{
    Clipboard, Element, Event, Length, Point, Rectangle, Shell, Size, Vector, Widget, overlay,
    renderer,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    Text,
    Heading,
    Button,
    Field,
    /// A field that holds a secret, whose value is not told.
    Password,
    /// A field of several lines.
    Editor,
    /// Said as soon as it appears, such as what went wrong.
    Alert,
    Checkbox,
    Switch,
    /// One of several, of which one is chosen.
    Radio,
    Tab,
    /// Opens a list to choose from.
    Choice,
    /// A line in an open list or menu.
    Item,
    Slider,
    Progress,
    Picture,
}

impl Role {
    /// Whether it is typed in.
    pub fn is_field(self) -> bool {
        matches!(self, Role::Field | Role::Password | Role::Editor)
    }

    /// Whether it does something when pressed.
    pub fn is_pressed(self) -> bool {
        !matches!(
            self,
            Role::Text
                | Role::Heading
                | Role::Alert
                | Role::Slider
                | Role::Progress
                | Role::Picture
        )
    }
}

/// Where a slider or a progress bar is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

/// One thing on the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// Stays the same for as long as the thing is there.
    pub id: u32,
    pub role: Role,
    pub label: String,
    /// What a field holds or a choice is set to.
    pub value: String,
    /// Where it is on the screen. What a screen reader is given is the part that shows, or a line at
    /// the edge it is beyond.
    pub bounds: Rectangle,
    pub enabled: bool,
    pub selected: Option<bool>,
    pub focused: bool,
    pub level: Option<Level>,
    /// Whether the menu it opens is open.
    pub open: Option<bool>,
}

/// What the person asked of a thing on the screen, by its id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Asked {
    Press(u32),
    Show(u32),
    /// Move a slider up by a step.
    Raise(u32),
    /// Move a slider down by a step.
    Lower(u32),
}

impl Asked {
    /// The id of the thing it is asked of.
    pub fn of(self) -> u32 {
        match self {
            Asked::Press(id) | Asked::Show(id) | Asked::Raise(id) | Asked::Lower(id) => id,
        }
    }
}

/// What [`spoken`] tells of its content.
#[derive(Debug, Clone)]
pub struct Meaning {
    role: Role,
    label: Option<String>,
    value: String,
    enabled: bool,
    selected: Option<bool>,
    level: Option<Level>,
    open: Option<bool>,
    names: Vec<(String, bool)>,
    covers: bool,
    hints: bool,
    /// Whether a widget says this of itself, rather than an app of what it holds.
    own: bool,
}

/// Asks an operation whether it is a [`Listener`].
struct Listening(bool);

/// Tells what a widget at `bounds` is, if a screen reader listens. What the next `traverse` goes into is its content.
pub fn tell_around(
    operation: &mut dyn Operation,
    bounds: Rectangle,
    meaning: impl FnOnce() -> Meaning,
) {
    if is_listening(operation) {
        let mut meaning = meaning();
        meaning.own = true;
        operation.custom(None, bounds, &mut meaning);
    }
}

/// Tells what a widget at `bounds` with nothing inside it is, if a screen reader listens.
pub fn tell(operation: &mut dyn Operation, bounds: Rectangle, meaning: impl FnOnce() -> Meaning) {
    if is_listening(operation) {
        tell_around(operation, bounds, meaning);
        operation.traverse(&mut |_| {});
    }
}

/// Whether an operation is the one that finds what a screen reader is told.
pub fn is_listening(operation: &mut dyn Operation) -> bool {
    let mut listening = Listening(false);
    operation.custom(None, Rectangle::default(), &mut listening);
    listening.0
}

impl Meaning {
    /// One thing of this kind; the text inside is what it is called, unless it is given a [`label`](Self::label).
    pub fn new(role: Role) -> Self {
        Self {
            role,
            label: None,
            value: String::new(),
            enabled: true,
            selected: None,
            level: None,
            open: None,
            names: Vec::new(),
            covers: false,
            hints: false,
            own: false,
        }
    }

    /// One thing of this kind, called `label` if that says anything.
    pub fn of(role: Role, label: Option<&str>) -> Self {
        Self {
            label: label.filter(|label| !label.is_empty()).map(str::to_string),
            ..Self::new(role)
        }
    }

    /// A button that says what its content does not.
    pub fn button(label: impl Into<String>) -> Self {
        Self::new(Role::Button).label(label)
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    /// Where it is, from the least it can be to the most.
    pub fn level(mut self, at: f64, from: f64, to: f64) -> Self {
        self.level = Some(Level { at, from, to });
        self
    }

    /// Whether the menu it opens is open.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// What to call the first control inside that has no text of its own, as a tooltip does.
    pub fn hint(text: impl Into<String>) -> Self {
        Self {
            hints: true,
            ..Self::new(Role::Text).label(text)
        }
    }

    /// Names for the buttons inside, in their order, each with whether it is the one chosen.
    pub fn names(names: Vec<(String, bool)>) -> Self {
        Self {
            names,
            ..Self::new(Role::Text)
        }
    }

    /// Something that only decorates, and is not told of.
    pub fn hidden() -> Self {
        Self::new(Role::Text).label("")
    }

    /// Something in front of all that came before it, such as a dialog, which is then all there is to tell of.
    pub fn covering() -> Self {
        Self {
            covers: true,
            ..Self::new(Role::Text)
        }
    }
}

/// `content` as it is, with its meaning for a screen reader.
pub fn spoken<'a, Message: 'a, Theme: 'a, Renderer: iced_core::Renderer + 'a>(
    meaning: Meaning,
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Element<'a, Message, Theme, Renderer> {
    Element::new(Spoken {
        meaning,
        content: content.into(),
    })
}

/// A text that is the heading of what follows.
pub fn heading<'a, Message: 'a, Theme: 'a, Renderer: iced_core::Renderer + 'a>(
    content: impl Into<Element<'a, Message, Theme, Renderer>>,
) -> Element<'a, Message, Theme, Renderer> {
    spoken(Meaning::new(Role::Heading), content)
}

struct Spoken<'a, Message, Theme, Renderer> {
    meaning: Meaning,
    content: Element<'a, Message, Theme, Renderer>,
}

impl<Message, Theme, Renderer: iced_core::Renderer> Widget<Message, Theme, Renderer>
    for Spoken<'_, Message, Theme, Renderer>
{
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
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
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), &mut self.meaning);
        operation.traverse(&mut |operation| {
            self.content
                .as_widget_mut()
                .operate(tree, layout, renderer, operation)
        });
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        self.content
            .as_widget()
            .draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content
            .as_widget()
            .mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content
            .as_widget_mut()
            .overlay(tree, layout, renderer, viewport, translation)
    }
}

/// A part of the screen that scrolls.
#[derive(Debug, Clone, Copy)]
struct Region {
    bounds: Rectangle,
    within: Option<usize>,
}

/// Where in the interface the listener is.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    region: Option<usize>,
    /// How far everything here has been scrolled.
    moved: Vector,
    /// The thing whose content this is.
    owner: Option<usize>,
    /// Whether the buttons here take their names from the list.
    named: bool,
}

/// What the interface's next `traverse` goes into.
#[derive(Debug, Clone)]
enum Inside {
    Region(usize, Vector),
    Thing(usize),
    Names,
    Hint(String),
}

struct Found {
    said: Said,
    region: Option<usize>,
    takes_text: bool,
    /// Where the control is that this stands for, once that is known.
    control: Option<Rectangle>,
}

/// Goes through an interface and notes what is on it.
#[derive(Default)]
pub struct Listener {
    found: Vec<Found>,
    regions: Vec<Region>,
    here: Place,
    next: Option<Inside>,
    names: std::collections::VecDeque<(String, bool)>,
    /// The latest thing that can have the focus, which a button is known by.
    focusable: Option<(Rectangle, bool)>,
    field: Option<usize>,
    /// The latest control, which may have more to say of itself.
    latest: Option<usize>,
}

/// Text without the icons in it, which are characters of a font's own.
fn readable(text: &str) -> String {
    let icon =
        |character: char| matches!(character, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10ffff}');
    text.chars()
        .filter(|character| !icon(*character))
        .collect::<String>()
        .trim()
        .to_string()
}

impl Listener {
    fn add(&mut self, role: Role, bounds: Rectangle, label: Option<String>) -> usize {
        self.found.push(Found {
            takes_text: label.is_none(),
            said: Said {
                id: 0,
                role,
                label: label.unwrap_or_default(),
                value: String::new(),
                bounds: bounds - self.here.moved,
                enabled: true,
                selected: None,
                focused: false,
                level: None,
                open: None,
            },
            region: self.here.region,
            control: None,
        });
        self.found.len() - 1
    }

    /// The control at `bounds`: the one already known there, the thing it is all of, or a new one.
    fn control(&mut self, role: Role, bounds: Rectangle) -> usize {
        let bounds = bounds - self.here.moved;
        let known = self
            .latest
            .filter(|latest| self.found[*latest].control == Some(bounds))
            .or(self
                .here
                .owner
                .filter(|owner| self.found[*owner].control.is_none()));
        let index = known.unwrap_or_else(|| {
            let index = self.add(role, bounds + self.here.moved, None);
            if self.here.named
                && role == Role::Button
                && let Some((name, selected)) = self.names.pop_front()
            {
                let found = &mut self.found[index];
                found.said.label = name;
                found.said.selected = Some(selected);
                found.takes_text = false;
            }
            index
        });
        let found = &mut self.found[index];
        found.control = Some(bounds);
        found.said.bounds = bounds;
        self.latest = Some(index);
        index
    }

    /// What was found, without the things that have nothing to say.
    pub fn finish(self) -> Heard {
        let found = self
            .found
            .into_iter()
            .filter(|found| !found.said.label.is_empty() || found.is_control());
        let (said, regions_of) = found.map(|found| (found.said, found.region)).unzip();
        Heard {
            said,
            regions_of,
            regions: self.regions,
        }
    }
}

impl Operation for Listener {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let before = self.here;
        let start = self.found.len();
        self.latest = None;
        let next = self.next.take();
        match next {
            Some(Inside::Region(region, moved)) => {
                self.here.region = Some(region);
                self.here.moved += moved;
            }
            Some(Inside::Thing(owner)) => self.here.owner = Some(owner),
            Some(Inside::Names) => self.here.named = true,
            _ => {}
        }
        operate(self);
        if let Some(Inside::Hint(hint)) = next {
            let first = (start..self.found.len())
                .find(|index| self.found[*index].is_control())
                .or(before.owner);
            if let Some(index) = first.filter(|index| self.found[*index].said.label.is_empty()) {
                self.found[index].said.label = hint;
            }
        }
        self.here = before;
        self.latest = None;
        self.next = None;
    }

    fn container(&mut self, _id: Option<&Id>, bounds: Rectangle) {
        self.next = None;
        // The toolkit's buttons say that they can have the focus, and then that they hold something.
        let Some((_, focused)) = self.focusable.take().filter(|(at, _)| *at == bounds) else {
            return;
        };
        let button = self.control(Role::Button, bounds);
        self.found[button].said.focused |= focused;
        self.next = Some(Inside::Thing(button));
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        _content: Rectangle,
        moved: Vector,
        _state: &mut dyn scrollable::Scrollable,
    ) {
        self.regions.push(Region {
            bounds: bounds - self.here.moved,
            within: self.here.region,
        });
        self.next = Some(Inside::Region(self.regions.len() - 1, moved));
    }

    fn focusable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        state: &mut dyn focusable::Focusable,
    ) {
        // A text field says that it is one just before it says this.
        match self.field.take() {
            Some(field) => self.found[field].said.focused = state.is_focused(),
            None => self.focusable = Some((bounds, state.is_focused())),
        }
    }

    fn text_input(&mut self, _id: Option<&Id>, bounds: Rectangle, _state: &mut dyn TextInput) {
        // Inside a thing that says what it is for, the field is that thing.
        let field = self.control(Role::Field, bounds);
        let said = &mut self.found[field].said;
        if !said.role.is_field() {
            said.role = Role::Field;
        }
        self.field = Some(field);
    }

    fn text(&mut self, _id: Option<&Id>, bounds: Rectangle, text: &str) {
        let text = readable(text);
        if text.is_empty() {
            return;
        }
        match self.here.owner {
            Some(owner) => {
                let Found {
                    said, takes_text, ..
                } = &mut self.found[owner];
                if *takes_text {
                    if !said.label.is_empty() {
                        said.label.push(' ');
                    }
                    said.label.push_str(&text);
                }
            }
            None => {
                self.add(Role::Text, bounds, Some(text));
            }
        }
    }

    fn custom(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if let Some(listening) = state.downcast_mut::<Listening>() {
            listening.0 = true;
            return;
        }
        let Some(meaning) = state.downcast_ref::<Meaning>() else {
            return;
        };
        if meaning.covers {
            self.found.clear();
            self.latest = None;
            return;
        }
        if !meaning.names.is_empty() {
            self.names = meaning.names.iter().cloned().collect();
            self.next = Some(Inside::Names);
            return;
        }
        if meaning.hints {
            self.next = meaning.label.clone().map(Inside::Hint);
            return;
        }
        let thing = match self.here.owner {
            _ if meaning.own => self.control(meaning.role, bounds),
            Some(owner) if self.found[owner].control.is_none() => owner,
            Some(_) if !meaning.is_control() => return,
            _ => self.add(meaning.role, bounds, None),
        };
        self.found[thing].take(meaning);
        if meaning.own
            && let Some((_, focused)) = self.focusable.take_if(|(at, _)| *at == bounds)
        {
            self.found[thing].said.focused |= focused;
        }
        self.next = Some(Inside::Thing(thing));
    }
}

impl Meaning {
    fn is_control(&self) -> bool {
        self.role.is_pressed() || self.level.is_some()
    }
}

impl Found {
    fn is_control(&self) -> bool {
        self.said.role.is_pressed() || self.said.level.is_some()
    }

    /// Adds what is meant to what is known, where the outermost meaning goes first.
    fn take(&mut self, meaning: &Meaning) {
        if matches!(self.said.role, Role::Text | Role::Button | Role::Field) {
            self.said.role = meaning.role;
        }
        if self.takes_text
            && let Some(label) = &meaning.label
        {
            self.said.label.clone_from(label);
            self.takes_text = false;
        }
        if self.said.value.is_empty() {
            self.said.value.clone_from(&meaning.value);
        }
        self.said.enabled &= meaning.enabled;
        self.said.selected = self.said.selected.or(meaning.selected);
        self.said.level = self.said.level.or(meaning.level);
        self.said.open = self.said.open.or(meaning.open);
    }
}

/// Collects the text in a part of an interface.
#[derive(Default)]
pub struct Words(String);

impl Words {
    pub fn finish(self) -> String {
        self.0
    }
}

impl Operation for Words {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn text(&mut self, _id: Option<&Id>, _bounds: Rectangle, text: &str) {
        let text = readable(text);
        if !self.0.is_empty() && !text.is_empty() {
            self.0.push(' ');
        }
        self.0.push_str(&text);
    }
}

/// What is on the screen, and which parts of it scroll.
#[derive(Default)]
pub struct Heard {
    pub said: Vec<Said>,
    regions_of: Vec<Option<usize>>,
    regions: Vec<Region>,
}

impl Heard {
    /// Gives each thing the id it had, going by what it says, and else by its kind and place, as for a button whose
    /// words change while it works.
    pub fn recognize(&mut self, before: &[Said], next_id: &mut u32) {
        let mut left: Vec<&Said> = before.iter().collect();
        let mut take = |matches: &dyn Fn(&Said) -> bool| {
            left.iter()
                .position(|old| matches(old))
                .map(|found| left.remove(found).id)
        };
        let same: Vec<Option<u32>> = self
            .said
            .iter()
            .map(|new| take(&|old| old.role == new.role && old.label == new.label))
            .collect();
        for (new, same) in self.said.iter_mut().zip(same) {
            let place = new.bounds.position();
            let known = same.or_else(|| {
                take(&|old| old.role == new.role && old.bounds.position().distance(place) < 1.0)
            });
            new.id = known.unwrap_or_else(|| {
                *next_id += 1;
                *next_id
            });
        }
    }

    /// Where a thing shows: the part of it that is not scrolled out of sight, or, where none of it shows, a line at the
    /// edge nearest to it, so that a screen reader still comes past it and can ask for it to be shown.
    pub fn placed(&self, index: usize, screen: Size) -> Rectangle {
        let mut bounds = self.said[index].bounds;
        let mut region = self.regions_of[index];
        while let Some(around) = region.map(|region| self.regions[region]) {
            bounds = squeezed(bounds, around.bounds);
            region = around.within;
        }
        squeezed(bounds, Rectangle::with_size(screen))
    }

    /// The middle of the part of a thing that shows, if any does.
    pub fn middle(&self, id: u32, screen: Size) -> Option<Point> {
        let index = self.said.iter().position(|said| said.id == id)?;
        let mut shown = self.said[index]
            .bounds
            .intersection(&Rectangle::with_size(screen))?;
        let mut region = self.regions_of[index];
        while let Some(around) = region.map(|region| self.regions[region]) {
            shown = shown.intersection(&around.bounds)?;
            region = around.within;
        }
        Some(shown.center())
    }

    /// The scrolling that brings a thing into sight, if any is needed.
    pub fn reveal(&self, id: u32) -> Option<Reveal> {
        let index = self.said.iter().position(|said| said.id == id)?;
        let mut bounds = self.said[index].bounds;
        let mut region = self.regions_of[index];
        let mut moves = Vec::new();
        while let Some(at) = region {
            let around = self.regions[at];
            let (top, bottom) = (
                around.bounds.y + MARGIN,
                around.bounds.y + around.bounds.height - MARGIN,
            );
            // The top wins where the whole does not fit.
            let down = if bounds.y < top || bounds.height > bottom - top {
                bounds.y - top
            } else {
                (bounds.y + bounds.height - bottom).max(0.0)
            };
            if down.abs() >= 1.0 {
                moves.push((at, down));
                bounds.y -= down;
            }
            region = around.within;
        }
        (!moves.is_empty()).then_some(Reveal { moves, seen: 0 })
    }
}

/// The part of one rectangle inside another, or a line at its nearest edge.
fn squeezed(inner: Rectangle, around: Rectangle) -> Rectangle {
    let span = |from: f32, length: f32, low: f32, room: f32| {
        let start = from.min(low + room - 1.0).max(low);
        let end = (from + length).min(low + room).max(start + 1.0);
        (start, end - start)
    };
    let (x, width) = span(inner.x, inner.width, around.x, around.width);
    let (y, height) = span(inner.y, inner.height, around.y, around.height);
    Rectangle {
        x,
        y,
        width,
        height,
    }
}

/// The room left between a thing scrolled into sight and the edge.
const MARGIN: f32 = 12.0;

/// Scrolls parts of the interface, each known by which one it is in the order they are found.
pub struct Reveal {
    moves: Vec<(usize, f32)>,
    seen: usize,
}

impl Operation for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _moved: Vector,
        state: &mut dyn scrollable::Scrollable,
    ) {
        if let Some((_, down)) = self.moves.iter().find(|(region, _)| *region == self.seen) {
            state.scroll_by(
                scrollable::AbsoluteOffset { x: 0.0, y: *down },
                bounds,
                content,
            );
        }
        self.seen += 1;
    }
}
