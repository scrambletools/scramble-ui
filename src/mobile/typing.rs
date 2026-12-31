//! What a keyboard that edits a copy of the text would have typed.

use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Backspace,
    Delete,
    Left,
    Right,
    /// Right with Shift.
    Select,
    Commit(String),
}

/// The field's text around its cursor, as far as the keyboard was given it.
#[derive(Debug, Default)]
pub struct Typed {
    text: String,
    start: usize,
    end: usize,
    /// Backspace and Delete take what looks like one character, and not one code point of it.
    whole: bool,
}

impl Typed {
    pub fn new(before: &str, selected: &str, after: &str, whole: bool) -> Self {
        Self {
            text: [before, selected, after].concat(),
            start: before.len(),
            end: before.len() + selected.len(),
            whole,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the selection starts and ends, as Java counts.
    pub fn selection(&self) -> (i32, i32) {
        let count = |to: usize| self.text[..to].encode_utf16().count() as i32;
        (count(self.start), count(self.end))
    }

    /// The presses that turn the field's text into `text`, with a selection Java counts from `start` to `end`.
    pub fn follow(&mut self, text: &str, start: i32, end: i32) -> Vec<Press> {
        let mut presses = Vec::new();
        if text != self.text {
            self.edit(text, &mut presses);
        }
        let (start, end) = (place(text, start), place(text, end));
        self.select(start.min(end), start.max(end), &mut presses);
        presses
    }

    /// The field edits only at its cursor, so what changes reaches from before it to after it.
    fn edit(&mut self, text: &str, presses: &mut Vec<Press>) {
        let same = |pair: &(char, char)| pair.0 == pair.1;
        let before = self.text[..self.start].chars().zip(text.chars());
        let mut from: usize = before.take_while(same).map(|(one, _)| one.len_utf8()).sum();
        while !self.is_between(from) {
            from -= 1;
        }
        let after = self.text[self.end..].chars().rev();
        let after = after.zip(text[from..].chars().rev());
        let kept: usize = after.take_while(same).map(|(one, _)| one.len_utf8()).sum();
        let mut to = self.text.len() - kept;
        while !self.is_between(to) {
            to += 1;
        }
        let inserted = &text[from..text.len() - (self.text.len() - to)];

        // The first Backspace takes the selection.
        let selected = usize::from(self.start < self.end);
        let erased = selected + self.erasing(from, self.start);
        presses.extend(std::iter::repeat_n(Press::Backspace, erased));
        presses.extend(std::iter::repeat_n(
            Press::Delete,
            self.erasing(self.end, to),
        ));
        if !inserted.is_empty() {
            presses.push(Press::Commit(inserted.to_owned()));
        }
        self.start = from + inserted.len();
        self.end = self.start;
        self.text = text.to_owned();
    }

    fn select(&mut self, start: usize, end: usize, presses: &mut Vec<Press>) {
        if (start, end) == (self.start, self.end) {
            return;
        }
        if self.start < self.end {
            // Left goes to the selection's start.
            presses.push(Press::Left);
        }
        let (way, steps) = if start < self.start {
            (Press::Left, self.characters(start, self.start))
        } else {
            (Press::Right, self.characters(self.start, start))
        };
        presses.extend(std::iter::repeat_n(way, steps));
        presses.extend(std::iter::repeat_n(
            Press::Select,
            self.characters(start, end),
        ));
        self.start = start;
        self.end = end;
    }

    fn erasing(&self, from: usize, to: usize) -> usize {
        if self.whole {
            self.characters(from, to)
        } else {
            self.text[from..to].chars().count()
        }
    }

    fn characters(&self, from: usize, to: usize) -> usize {
        let ends = self.text.grapheme_indices(true);
        let ends = ends.map(|(at, character)| at + character.len());
        ends.filter(|end| *end > from && *end <= to).count()
    }

    fn is_between(&self, at: usize) -> bool {
        at == self.text.len()
            || self
                .text
                .grapheme_indices(true)
                .any(|(start, _)| start == at)
    }
}

fn place(text: &str, count: i32) -> usize {
    let mut left = usize::try_from(count).unwrap_or(0);
    for (at, character) in text.char_indices() {
        if left < character.len_utf16() {
            return at;
        }
        left -= character.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field as iced has it: a cursor, and presses that change it.
    fn play(typed: &Typed, presses: &[Press]) -> (String, usize, usize) {
        let (mut text, mut start, mut end) = (typed.text.clone(), typed.start, typed.end);
        for press in presses {
            let next = |from: usize| {
                let rest = text[from..].graphemes(true).next().unwrap_or_default();
                from + rest.len()
            };
            let previous = |from: usize| {
                let rest = text[..from].graphemes(true).next_back();
                from - rest.unwrap_or_default().len()
            };
            match press {
                Press::Backspace | Press::Delete if start < end => {
                    text.replace_range(start..end, "");
                    end = start;
                }
                Press::Backspace => {
                    let from = if typed.whole {
                        previous(start)
                    } else {
                        start - text[..start].chars().next_back().map_or(0, char::len_utf8)
                    };
                    text.replace_range(from..start, "");
                    (start, end) = (from, from);
                }
                Press::Delete => {
                    let to = if typed.whole {
                        next(start)
                    } else {
                        start + text[start..].chars().next().map_or(0, char::len_utf8)
                    };
                    text.replace_range(start..to, "");
                }
                Press::Left => {
                    start = if start < end { start } else { previous(start) };
                    end = start;
                }
                Press::Right => {
                    end = if start < end { end } else { next(end) };
                    start = end;
                }
                Press::Select => end = next(end),
                Press::Commit(put) => {
                    text.replace_range(start..end, put);
                    start += put.len();
                    end = start;
                }
            }
        }
        (text, start, end)
    }

    fn count(text: &str) -> i32 {
        text.encode_utf16().count() as i32
    }

    #[test]
    fn a_word_is_typed_and_corrected() {
        let mut typed = Typed::new("I like ", "", ".", true);
        let write = |text: &str| Press::Commit(text.to_owned());
        assert_eq!(typed.follow("I like t.", 8, 8), [write("t")]);
        assert_eq!(typed.follow("I like teh.", 10, 10), [write("eh")]);
        assert_eq!(
            typed.follow("I like the.", 10, 10),
            [Press::Backspace, Press::Backspace, write("he")]
        );
        assert_eq!(typed.follow("I like the.", 10, 10), []);
        assert_eq!(typed.follow("I like the.", 9, 9), [Press::Left]);
        assert_eq!(
            typed.follow("I like the.", 7, 10),
            [
                Press::Left,
                Press::Left,
                Press::Select,
                Press::Select,
                Press::Select
            ]
        );
        assert_eq!(
            typed.follow("I like cats.", 11, 11),
            [Press::Backspace, write("cats")]
        );
    }

    #[test]
    fn the_field_ends_as_the_keyboard_has_it() {
        let texts = [
            "",
            "a",
            "aa",
            "ab👍🏽c",
            "ab👍🏿c",
            "👍",
            "e\u{301}te\u{301}",
            "été",
            "שלום עולם",
            "日本語 is 日本",
            "👨‍👩‍👧 and 👨‍👩‍👦",
            "one two three",
            "one too three",
        ];
        for whole in [true, false] {
            for from in texts {
                let places: Vec<usize> = from
                    .grapheme_indices(true)
                    .map(|(at, _)| at)
                    .chain([from.len()])
                    .collect();
                for (index, start) in places.iter().enumerate() {
                    for end in &places[index..] {
                        for to in texts {
                            for at in to
                                .grapheme_indices(true)
                                .map(|(at, _)| at)
                                .chain([to.len()])
                            {
                                let parts = (&from[..*start], &from[*start..*end], &from[*end..]);
                                let before = Typed::new(parts.0, parts.1, parts.2, whole);
                                let mut typed = Typed::new(parts.0, parts.1, parts.2, whole);
                                let cursor = count(&to[..at]);
                                let presses = typed.follow(to, cursor, cursor);
                                assert_eq!(typed.text(), to);
                                let (text, start, end) = play(&before, &presses);
                                assert_eq!((text.as_str(), start, end), (to, at, at));
                                assert_eq!(typed.selection(), (cursor, cursor));
                            }
                        }
                    }
                }
            }
        }
    }
}
