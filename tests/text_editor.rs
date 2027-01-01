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
