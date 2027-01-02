//! An editor shows text where the finished text has it.

use std::ops::Range;

use iced::advanced::graphics::text::{Editor, Paragraph, cosmic_text::Buffer};
use iced::advanced::text::editor::{Action, Edit, Motion, Selection};
use iced::advanced::text::highlighter::PlainText;
use iced::advanced::text::{
    Alignment, Editor as _, Highlighter as _, LineHeight, Paragraph as _, Shaping, Text, Wrapping,
};
use iced::advanced::{mouse, renderer};
use iced::widget::{container, text, text_editor};
use iced::{Color, Element, Event, Font, Pixels, Point, Rectangle, Size, Theme, alignment, window};
use iced_test::core::renderer::Headless;
use iced_test::runtime::user_interface::{Cache, UserInterface};

const WIDTH: f32 = 150.0;
const TEXT: &str = "AVATAR To Wave fi office, Yo. This is a note that wraps\nTwo\n\nThree";
const HEBREW: &str = "שלום עולם";
const SIDES: [Alignment; 3] = [Alignment::Left, Alignment::Center, Alignment::Right];

fn glyphs(buffer: &Buffer) -> Vec<(usize, u16, f32, f32)> {
    let runs = buffer.layout_runs();
    runs.flat_map(|run| {
        let (line, y) = (run.line_i, run.line_y);
        run.glyphs
            .iter()
            .map(move |glyph| (line, glyph.glyph_id, glyph.x, y))
    })
    .collect()
}

fn finished(content: &str, align_x: Alignment) -> Paragraph {
    Paragraph::with_text(Text {
        content,
        bounds: Size::new(WIDTH, f32::INFINITY),
        size: Pixels(16.0),
        line_height: LineHeight::Relative(1.2),
        font: Font::DEFAULT,
        align_x,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::WordOrGlyph,
    })
}

struct Typing {
    editor: Editor,
    align: Alignment,
    width: f32,
}

impl Typing {
    fn new(align: Alignment) -> Self {
        let mut typing = Self {
            editor: Editor::with_text(""),
            align,
            width: WIDTH,
        };
        typing.update();
        typing
    }

    fn update(&mut self) {
        self.editor.align(self.align);
        self.editor.update(
            Size::new(self.width, 1000.0),
            Font::DEFAULT,
            Pixels(16.0),
            LineHeight::Relative(1.2),
            Wrapping::WordOrGlyph,
            &mut PlainText::new(&()),
        );
    }

    fn perform(&mut self, action: Action) {
        self.editor.perform(action);
        self.update();
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            self.perform(Action::Edit(match letter {
                '\n' => Edit::Enter,
                letter => Edit::Insert(letter),
            }));
        }
    }

    fn caret(&self) -> Point {
        match self.editor.selection() {
            Selection::Caret(at) => at,
            Selection::Range(_) => panic!("a selection"),
        }
    }

    fn span(&self, line: usize) -> Range<f32> {
        let runs = self.editor.buffer().layout_runs();
        let glyphs = runs
            .filter(|run| run.line_i == line)
            .flat_map(|run| run.glyphs);
        glyphs.fold(f32::MAX..0.0, |span, glyph| {
            span.start.min(glyph.x)..span.end.max(glyph.x + glyph.w)
        })
    }
}

fn near(one: f32, other: f32) -> bool {
    (one - other).abs() < 1.01
}

#[test]
fn typed_text_sits_where_the_finished_text_does() {
    for align in SIDES {
        let mut typing = Typing::new(align);
        typing.write(TEXT);
        let mut pasted = Typing::new(align);
        pasted.perform(Action::Edit(Edit::Paste(TEXT.to_owned().into())));
        assert_eq!(
            glyphs(typing.editor.buffer()),
            glyphs(pasted.editor.buffer())
        );

        // A paragraph is laid out as wide as its widest line.
        let paragraph = finished(TEXT, align);
        let spare = WIDTH - paragraph.min_width();
        let shift = match align {
            Alignment::Center => spare / 2.0,
            Alignment::Right => spare,
            _ => 0.0,
        };
        let (typed, done) = (glyphs(typing.editor.buffer()), glyphs(paragraph.buffer()));
        assert_eq!(typed.len(), done.len());
        for (typed, done) in typed.iter().zip(done) {
            assert_eq!((typed.0, typed.1), (done.0, done.1));
            assert!((typed.2 - done.2 - shift).abs() < 0.01, "{align:?}");
            assert!((typed.3 - done.3).abs() < 0.01, "{align:?}");
        }
    }
}

#[test]
fn without_an_alignment_nothing_changes() {
    for content in [TEXT, HEBREW] {
        let mut aligned = Typing::new(Alignment::Center);
        aligned.write(content);
        aligned.align = Alignment::Default;
        aligned.update();
        let mut plain = Editor::with_text(content);
        plain.update(
            Size::new(WIDTH, 1000.0),
            Font::DEFAULT,
            Pixels(16.0),
            LineHeight::Relative(1.2),
            Wrapping::WordOrGlyph,
            &mut PlainText::new(&()),
        );
        assert_eq!(glyphs(aligned.editor.buffer()), glyphs(plain.buffer()));
    }
}

#[test]
fn the_caret_of_an_empty_line_is_where_its_text_goes() {
    for (align, x) in [
        (Alignment::Default, 0.0),
        (Alignment::Left, 0.0),
        (Alignment::Center, WIDTH / 2.0),
        (Alignment::Right, WIDTH),
    ] {
        let mut typing = Typing::new(align);
        assert!(near(typing.caret().x, x), "{align:?}");
        typing.write("one\n");
        assert!(near(typing.caret().x, x), "{align:?}");
        typing.write("two");
        assert!(near(typing.caret().x, typing.span(1).end), "{align:?}");
        typing.perform(Action::Move(Motion::Home));
        assert!(near(typing.caret().x, typing.span(1).start), "{align:?}");
    }
}

#[test]
fn right_to_left_text_goes_to_the_side_the_app_says() {
    let span = |align| {
        let mut typing = Typing::new(align);
        typing.write(HEBREW);
        typing.span(0)
    };
    assert!(near(span(Alignment::Default).end, WIDTH));
    assert!(near(span(Alignment::Right).end, WIDTH));
    assert!(near(span(Alignment::Left).start, 0.0));
    let middle = span(Alignment::Center);
    assert!(near(middle.start + middle.end, WIDTH));
}

#[test]
fn spaces_a_wrapped_line_ends_in_leave_it_in_its_place() {
    let first = |align, content: &str| {
        let mut typing = Typing::new(align);
        typing.write(content);
        let mut runs = typing.editor.buffer().layout_runs();
        let run = runs.next().unwrap();
        assert!(runs.next().is_some(), "{content:?} does not wrap");
        let letters = run
            .glyphs
            .iter()
            .filter(|glyph| !run.text[glyph.start..glyph.end].trim().is_empty());
        letters.map(|glyph| glyph.x).collect::<Vec<_>>()
    };
    for (one, other) in [
        ("one two", "three four five".replace(' ', "")),
        (HEBREW, HEBREW.replace(' ', "").repeat(2)),
    ] {
        for align in SIDES {
            let expected = first(align, &format!("{one} {other}"));
            for spaces in 2..5 {
                let found = first(align, &format!("{one}{}{other}", " ".repeat(spaces)));
                assert_eq!(found.len(), expected.len());
                for (found, expected) in found.iter().zip(&expected) {
                    assert!(
                        (found - expected).abs() < 0.01,
                        "{align:?} {spaces}: {found} {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_click_goes_to_the_character_under_it() {
    for align in SIDES {
        let mut typing = Typing::new(align);
        typing.write("one\ntwo\n\nlonger");
        for line in [0, 1, 3] {
            let (span, y) = (typing.span(line), line as f32 * 19.2 + 5.0);
            typing.perform(Action::Click(Point::new(span.start + 1.0, y)));
            assert!(near(typing.caret().x, span.start), "{align:?}");
            typing.perform(Action::Click(Point::new(span.end + 20.0, y)));
            assert!(near(typing.caret().x, span.end), "{align:?}");
            assert!(near(typing.caret().y, line as f32 * 19.2));
        }
    }
}

#[test]
fn up_and_down_keep_their_place_in_aligned_text() {
    for align in SIDES {
        let mut typing = Typing::new(align);
        typing.write("a much longer line\nmm\n\na much longer line");
        typing.perform(Action::Click(Point::new(60.0, 5.0)));
        let start = typing.caret();
        for _ in 0..8 {
            typing.perform(Action::Move(Motion::Down));
        }
        let end = typing.caret();
        assert!(end.y > start.y);
        for _ in 0..8 {
            typing.perform(Action::Move(Motion::Up));
        }
        assert_eq!(typing.editor.cursor().position.line, 0, "{align:?}");
        typing.perform(Action::Click(Point::new(60.0, 5.0)));
        typing.perform(Action::Move(Motion::Down));
        let from = typing.caret();
        typing.perform(Action::Move(Motion::Down));
        typing.perform(Action::Move(Motion::Up));
        assert!(near(typing.caret().x, from.x), "{align:?}");
        typing.perform(Action::Select(Motion::Down));
        assert!(typing.editor.copy().is_some());
    }
}

#[test]
fn an_endless_width_has_no_side() {
    let mut typing = Typing::new(Alignment::Right);
    typing.width = f32::INFINITY;
    typing.update();
    typing.write("one");
    assert!(near(typing.span(0).start, 0.0));
}

fn ink(view: Element<'_, ()>) -> Vec<Option<(usize, usize)>> {
    const SIZE: Size<u32> = Size::new(200, 120);
    let mut renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
        Font::DEFAULT,
        16.0.into(),
        Some("tiny-skia"),
    ))
    .expect("a renderer");
    let size = Size::new(SIZE.width as f32, SIZE.height as f32);
    let mut interface: UserInterface<'_, (), Theme, iced::Renderer> =
        UserInterface::build(view, size, Cache::default(), &mut renderer);
    let now = Event::Window(window::Event::RedrawRequested(std::time::Instant::now()));
    let cursor = mouse::Cursor::Unavailable;
    let mut clipboard = iced::advanced::clipboard::Null;
    let _ = interface.update(&[now], cursor, &mut renderer, &mut clipboard, &mut vec![]);
    let style = renderer::Style {
        text_color: Color::BLACK,
    };
    interface.draw(&mut renderer, &Theme::Light, &style, cursor);
    let shown = renderer.screenshot(SIZE, 1.0, Color::WHITE);
    let rows = shown.as_chunks::<4>().0.chunks(SIZE.width as usize);
    rows.map(|row| {
        let dark = |pixel: &[u8; 4]| pixel[0] < 200;
        let first = row.iter().position(dark)?;
        Some((first, row.iter().rposition(dark)?))
    })
    .collect()
}

#[test]
fn the_widget_draws_it_as_the_finished_text() {
    for align in SIDES {
        let content = text_editor::Content::with_text("Some text that wraps\n\nend");
        let empty = text_editor::Content::new();
        let plain = |_: &Theme, _| text_editor::Style {
            background: Color::WHITE.into(),
            border: iced::Border::default(),
            placeholder: Color::BLACK,
            value: Color::BLACK,
            selection: Color::BLACK,
        };
        let editor = |content, placeholder| {
            text_editor(content)
                .placeholder(placeholder)
                .width(WIDTH)
                .padding(0)
                .align_x(align)
                .style(plain)
        };
        let words = "Some text that wraps\n\nend";
        let finished = || {
            text(words)
                .width(WIDTH)
                .align_x(align)
                .shaping(Shaping::Advanced)
        };
        let done = ink(container(finished()).into());
        assert!(done.iter().flatten().count() > 20);
        // An empty editor is one line tall, whatever its placeholder.
        for (view, rows) in [(editor(&content, ""), 120), (editor(&empty, words), 20)] {
            let typed = ink(container(view).into());
            for (row, (typed, done)) in typed.iter().zip(&done).enumerate().take(rows) {
                let apart = match (typed, done) {
                    (Some(typed), Some(done)) => {
                        typed.0.abs_diff(done.0).max(typed.1.abs_diff(done.1))
                    }
                    (None, None) => 0,
                    _ => usize::MAX,
                };
                assert!(apart <= 1, "{align:?}, row {row}: {typed:?} {done:?}");
            }
        }
    }
}

#[test]
fn a_selection_covers_the_text_it_holds() {
    for align in SIDES {
        let mut typing = Typing::new(align);
        typing.write("one\ntwo");
        typing.perform(Action::SelectAll);
        let Selection::Range(regions) = typing.editor.selection() else {
            panic!("no selection");
        };
        let inside = |region: &Rectangle| region.x >= 0.0 && region.x + region.width < WIDTH + 1.0;
        assert!(regions.iter().all(inside), "{align:?}");
        assert!(near(regions[0].x, typing.span(0).start), "{align:?}");
        assert!(near(regions[1].x, typing.span(1).start), "{align:?}");
    }
}

mod widget {
    use super::*;
    use iced::advanced::{InputMethod, input_method};
    use iced::widget::text_editor::{Content, TextEditor};
    use iced_test::runtime::user_interface::State;

    const SIZE: Size<u32> = Size::new(300, 120);

    /// An editor on a screen, which keeps its state while its view changes.
    struct Screen {
        renderer: iced::Renderer,
        cache: Cache,
        content: Content,
        caret: Rectangle,
        boxed: bool,
    }

    type View<'a, H> = TextEditor<'a, H, Action>;

    /// Lets a closure take and give a view of any lifetime.
    fn look<H: iced::advanced::text::Highlighter, L>(look: L) -> L
    where
        L: for<'a> Fn(View<'a, PlainText>) -> View<'a, H>,
    {
        look
    }

    impl Screen {
        fn new(text: &str) -> Self {
            let renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
                Font::DEFAULT,
                16.0.into(),
                Some("tiny-skia"),
            ))
            .expect("a renderer");
            Self {
                renderer,
                cache: Cache::default(),
                content: Content::with_text(text),
                caret: Rectangle::default(),
                boxed: false,
            }
        }

        /// The darkness of each pixel after `events`, without the caret, which blinks.
        fn show<H: iced::advanced::text::Highlighter>(
            &mut self,
            look: impl for<'a> Fn(View<'a, PlainText>) -> View<'a, H>,
            events: &[Event],
        ) -> Vec<u8> {
            let size = Size::new(SIZE.width as f32, SIZE.height as f32);
            let at = mouse::Cursor::Available(Point::new(1.0, 1.0));
            for event in events {
                let mut actions = Vec::new();
                let view = look(
                    text_editor(&self.content)
                        .on_action(|action| action)
                        .padding(0)
                        .style(plain),
                );
                let cache = std::mem::take(&mut self.cache);
                let mut interface: UserInterface<'_, Action, Theme, iced::Renderer> =
                    UserInterface::build(view, size, cache, &mut self.renderer);
                let mut clipboard = iced::advanced::clipboard::Null;
                let (state, _) = interface.update(
                    std::slice::from_ref(event),
                    at,
                    &mut self.renderer,
                    &mut clipboard,
                    &mut actions,
                );
                assert!(!matches!(state, State::Outdated));
                self.cache = interface.into_cache();
                for action in actions {
                    self.content.perform(action);
                }
            }
            let view = look(
                text_editor(&self.content)
                    .on_action(|action| action)
                    .padding(0)
                    .style(plain),
            );
            let cache = std::mem::take(&mut self.cache);
            let mut interface: UserInterface<'_, Action, Theme, iced::Renderer> =
                UserInterface::build(view, size, cache, &mut self.renderer);
            let late = std::time::Instant::now() + std::time::Duration::from_millis(600);
            let (state, _) = interface.update(
                &[Event::Window(window::Event::RedrawRequested(late))],
                at,
                &mut self.renderer,
                &mut iced::advanced::clipboard::Null,
                &mut vec![],
            );
            if let State::Updated {
                input_method:
                    InputMethod::Enabled {
                        cursor, preedit, ..
                    },
                ..
            } = state
            {
                self.caret = cursor;
                self.boxed = preedit.is_some_and(|preedit| !preedit.content.is_empty());
            }
            let style = renderer::Style {
                text_color: Color::BLACK,
            };
            interface.draw(&mut self.renderer, &Theme::Light, &style, at);
            self.cache = interface.into_cache();
            let shown = self.renderer.screenshot(SIZE, 1.0, Color::WHITE);
            shown
                .as_chunks::<4>()
                .0
                .iter()
                .map(|[red, ..]| 255 - red)
                .collect()
        }
    }

    fn plain(_: &Theme, _: text_editor::Status) -> text_editor::Style {
        text_editor::Style {
            background: Color::WHITE.into(),
            border: iced::Border::default(),
            placeholder: Color::BLACK,
            value: Color::BLACK,
            selection: Color::from_rgb(0.9, 0.9, 0.9),
        }
    }

    fn compose(text: &str, chosen: Option<Range<usize>>) -> Event {
        Event::InputMethod(input_method::Event::Preedit(text.to_owned(), chosen))
    }

    fn click() -> [Event; 2] {
        [
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]
    }

    /// The rows and columns where the second picture is darker, and whether it is lighter anywhere.
    fn added(before: &[u8], after: &[u8]) -> (Vec<(usize, usize)>, bool) {
        let width = SIZE.width as usize;
        let pairs = || before.iter().zip(after).enumerate();
        let darker = pairs().filter(|(_, (before, after))| **after > before.saturating_add(20));
        (
            darker.map(|(at, _)| (at / width, at % width)).collect(),
            pairs().any(|(_, (before, after))| *before > after.saturating_add(20)),
        )
    }

    #[test]
    fn composed_text_shows_as_it_will_when_it_is_done() {
        for align in SIDES {
            let look = look(|editor| editor.width(150).align_x(align).compose_in_place(true));
            let mut screen = Screen::new("one two\nthree");
            screen.show(look, &click());
            let composing = screen.show(look, &[compose("zzz", Some(3..3))]);
            assert!(!screen.boxed);
            assert_eq!(screen.content.text(), "one two\nthree");
            let caret = screen.caret;
            let done = screen.show(
                look,
                &[
                    compose("", None),
                    Event::InputMethod(input_method::Event::Commit("zzz".to_owned())),
                ],
            );
            assert_eq!(screen.content.text(), "zzzone two\nthree");
            assert_eq!(screen.caret, caret, "{align:?}");
            let (underline, lighter) = added(&done, &composing);
            assert!(!lighter && !underline.is_empty(), "{align:?}");
            let rows: Vec<_> = underline.iter().map(|(row, _)| *row).collect();
            assert!(rows.iter().max().unwrap() - rows.iter().min().unwrap() <= 1);
        }
    }

    #[test]
    fn composed_text_takes_the_place_of_the_selection() {
        let look = look(|editor| editor.width(150).compose_in_place(true));
        let mut screen = Screen::new("one two\nthree\nfour");
        screen.show(look, &click());
        screen.content.perform(Action::Select(Motion::Down));
        screen.content.perform(Action::Select(Motion::Down));
        let composing = screen.show(look, &[compose("zz", None)]);
        let mut done = Screen::new("zzfour");
        let done = done.show(look, &[]);
        assert!(!added(&done, &composing).1);
        assert_eq!(screen.content.text(), "one two\nthree\nfour");
        let stopped = screen.show(look, &[Event::InputMethod(input_method::Event::Closed)]);
        assert!(added(&composing, &stopped).0.len() > 50);
    }

    #[test]
    fn composed_text_stays_in_its_box_unless_the_app_asks() {
        let look = look(|editor| editor.width(150));
        let mut screen = Screen::new("one");
        let before = screen.show(look, &click());
        let after = screen.show(look, &[compose("zzz", Some(3..3))]);
        assert!(screen.boxed);
        assert_eq!(before, after);
    }

    #[derive(Debug)]
    struct Words(usize);

    /// Highlights the words that begin with an "u".
    impl iced::advanced::text::Highlighter for Words {
        type Settings = ();
        type Highlight = bool;
        type Iterator<'a> = std::vec::IntoIter<(Range<usize>, bool)>;

        fn new((): &()) -> Self {
            Self(0)
        }

        fn update(&mut self, (): &()) {}

        fn change_line(&mut self, line: usize) {
            self.0 = self.0.min(line);
        }

        fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
            self.0 += 1;
            let words = line.split_whitespace().map(|word| {
                let start = word.as_ptr() as usize - line.as_ptr() as usize;
                (start..start + word.len(), word.starts_with('u'))
            });
            words.collect::<Vec<_>>().into_iter()
        }

        fn current_line(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn what_the_app_picks_is_underlined() {
        let bare = look(|editor| {
            editor
                .width(150)
                .compose_in_place(true)
                .highlight_with::<Words>((), |_, _| Default::default())
        });
        let lined = self::look(|editor| bare(editor).underline(|under| *under));
        let mut screen = Screen::new("one\nxx under");
        let without = screen.show(bare, &click());
        let with = screen.show(lined, &[]);
        let (underline, lighter) = added(&without, &with);
        assert!(!lighter && !underline.is_empty());
        let top = underline.iter().map(|(row, _)| *row).min().unwrap();
        let left = underline.iter().map(|(_, column)| *column).min().unwrap();
        assert!(top > 30 && left > 15, "{top} {left}");

        // It stays under its word as the text before it changes.
        let moved = screen.show(lined, &[compose("aaa", None)]);
        let moved_bare = screen.show(bare, &[]);
        let (moved, _) = added(&moved_bare, &moved);
        assert_eq!(moved, underline);
        screen.show(lined, &[compose("", None)]);
        screen.content.perform(Action::Edit(Edit::Enter));
        let (with, without) = (screen.show(lined, &[]), screen.show(bare, &[]));
        let (lower, _) = added(&without, &with);
        assert_eq!(lower.len(), underline.len());
        assert!(lower[0].0 > underline[0].0 + 15);
    }

    fn width(
        screen: &mut Screen,
        look: impl for<'a> Fn(View<'a, PlainText>) -> View<'a, PlainText>,
    ) -> f32 {
        let filled = self::look(move |editor| {
            look(editor).style(|_, _| text_editor::Style {
                background: Color::BLACK.into(),
                ..plain(&Theme::Light, text_editor::Status::Active)
            })
        });
        // A row at the top, above any letter.
        let row = &screen.show(filled, &[])[..SIZE.width as usize];
        row.iter().filter(|dark| **dark > 200).count() as f32
    }

    #[test]
    fn an_editor_can_grow_to_a_width() {
        let look = look(|editor| editor.grow_width(20, 100).compose_in_place(true));
        let mut screen = Screen::new("");
        assert_eq!(width(&mut screen, look), 20.0);
        screen.content = Content::with_text("four fo");
        let some = width(&mut screen, look);
        assert!(some > 30.0 && some < 90.0, "{some}");
        screen.show(look, &click());
        screen.show(look, &[compose("aa", Some(2..2))]);
        assert!(width(&mut screen, look) > some + 10.0);
        screen.show(look, &[compose("", None)]);
        screen.content = Content::with_text("words that do not fit in it");
        let most = width(&mut screen, look);
        assert!(most > 80.0 && most <= 100.0, "{most}");
    }

    #[test]
    fn a_tab_is_as_wide_as_the_app_says() {
        let left = |spaces: u16| {
            let look = look(move |editor| editor.width(300).tab_width(spaces));
            let shown = Screen::new("\tx").show(look, &[]);
            let dark = shown.iter().enumerate().filter(|(_, dark)| **dark > 100);
            dark.map(|(at, _)| at % SIZE.width as usize).min().unwrap()
        };
        assert!(left(8) > left(2) + 15);
    }
}
