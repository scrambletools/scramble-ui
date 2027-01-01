//! PATCHED: the text a keyboard composes before it is done, as for Chinese, Japanese and Korean, and the text around it, in UTF-16 as UIKit counts.

use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::ops::Range;

use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{declare_class, msg_send_id, mutability, ClassType, DeclaredClass};
use objc2_foundation::{
    CGPoint, CGRect, CGSize, MainThreadMarker, NSComparisonResult, NSObject, NSRange, NSString,
};
use objc2_ui_kit::{
    UIResponder, UITextInput, UITextInputDelegate, UITextInputStringTokenizer, UITextPosition, UITextRange,
};

use super::view::WinitView;
use crate::event::{Ime, WindowEvent};

#[derive(Default)]
pub(super) struct Composing {
    document: RefCell<Document>,
    caret: Cell<CGRect>,
    /// Kept as a class that can be, whatever it is.
    delegate: RefCell<Option<Weak<UIResponder>>>,
    tokenizer: OnceCell<Retained<UITextInputStringTokenizer>>,
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Document {
    text: Vec<u16>,
    selected: Range<usize>,
    composed: Option<Range<usize>>,
}

impl Document {
    /// Where typing goes.
    fn target(&self) -> Range<usize> {
        self.composed.clone().unwrap_or(self.selected.clone())
    }

    fn put(&mut self, text: &[u16]) -> Range<usize> {
        let Range { start, end } = self.target();
        self.text.splice(start..end, text.iter().copied());
        let end = start + text.len();
        self.selected = end..end;
        self.composed = None;
        start..end
    }

    fn clip(&self, range: Range<usize>) -> Range<usize> {
        let end = range.end.min(self.text.len());
        range.start.min(end)..end
    }

    /// Takes in what the field says is around its selection. True if it was not as expected.
    fn follow(&mut self, before: &[u16], selected: &[u16], after: &[u16]) -> bool {
        let target = self.target();
        let (head, tail) = (&self.text[..target.start], &self.text[target.end..]);
        let same = (head.ends_with(before) && (head.len() == before.len() || !before.is_empty()))
            && (after.starts_with(tail) || tail.starts_with(after))
            && (self.composed.is_some() || self.text[target.clone()] == *selected);
        let held = self.composed.is_some().then(|| self.text[target.clone()].to_vec());
        let caret = self.selected.start.saturating_sub(target.start)
            ..self.selected.end.saturating_sub(target.start);
        let middle = held.as_deref().unwrap_or(selected);
        let start = before.len();
        *self = Self {
            text: [before, middle, after].concat(),
            selected: if held.is_some() {
                start + caret.start..start + caret.end
            } else {
                start..start + selected.len()
            },
            composed: held.as_ref().map(|held| start..start + held.len()),
        };
        !same
    }
}

fn units(text: &NSString) -> Vec<u16> {
    text.to_string().encode_utf16().collect()
}

/// The bytes of `text` that `range` of its UTF-16 is.
fn bytes(text: &[u16], range: Range<usize>) -> (usize, usize) {
    let count = |to: usize| String::from_utf16_lossy(&text[..to.min(text.len())]).len();
    (count(range.start), count(range.end))
}

declare_class!(
    pub(super) struct Position;

    unsafe impl ClassType for Position {
        #[inherits(NSObject)]
        type Super = UITextPosition;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "WinitTextPosition";
    }

    impl DeclaredClass for Position {
        type Ivars = usize;
    }
);

declare_class!(
    pub(super) struct Span;

    unsafe impl ClassType for Span {
        #[inherits(NSObject)]
        type Super = UITextRange;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "WinitTextRange";
    }

    impl DeclaredClass for Span {
        type Ivars = Range<usize>;
    }

    unsafe impl Span {
        #[method(isEmpty)]
        fn is_empty(&self) -> bool {
            self.ivars().is_empty()
        }

        #[method_id(start)]
        fn start(&self) -> Retained<UITextPosition> {
            position(self.ivars().start)
        }

        #[method_id(end)]
        fn end(&self) -> Retained<UITextPosition> {
            position(self.ivars().end)
        }
    }
);

pub(super) fn position(index: usize) -> Retained<UITextPosition> {
    let mtm = MainThreadMarker::new().unwrap();
    let this = mtm.alloc::<Position>().set_ivars(index);
    let this: Retained<Position> = unsafe { msg_send_id![super(this), init] };
    Retained::into_super(this)
}

pub(super) fn span(range: Range<usize>) -> Retained<UITextRange> {
    let mtm = MainThreadMarker::new().unwrap();
    let this = mtm.alloc::<Span>().set_ivars(range);
    let this: Retained<Span> = unsafe { msg_send_id![super(this), init] };
    Retained::into_super(this)
}

pub(super) fn index(position: &UITextPosition) -> usize {
    // SAFETY: UIKit has only the positions this view gives it.
    *unsafe { &*(position as *const UITextPosition).cast::<Position>() }.ivars()
}

pub(super) fn range(range: &UITextRange) -> Range<usize> {
    // SAFETY: UIKit has only the ranges this view gives it.
    unsafe { &*(range as *const UITextRange).cast::<Span>() }.ivars().clone()
}

pub(super) fn compare(one: &UITextPosition, other: &UITextPosition) -> NSComparisonResult {
    match index(one).cmp(&index(other)) {
        Ordering::Less => NSComparisonResult::Ascending,
        Ordering::Equal => NSComparisonResult::Same,
        Ordering::Greater => NSComparisonResult::Descending,
    }
}

impl WinitView {
    pub(super) fn is_composing(&self) -> bool {
        self.ivars().composing.document.borrow().composed.is_some()
    }

    fn tell_ime(&self, events: impl IntoIterator<Item = Ime>) {
        self.tell(events.into_iter().map(WindowEvent::Ime));
    }

    fn tell_composed(&self) {
        let document = self.ivars().composing.document.borrow().clone();
        let Some(composed) = document.composed else { return };
        let caret = document.selected.start.max(composed.start) - composed.start
            ..document.selected.end.max(composed.start) - composed.start;
        let text = &document.text[composed];
        self.tell_ime([Ime::Preedit(String::from_utf16_lossy(text), Some(bytes(text, caret)))]);
    }

    pub(super) fn compose(&self, text: Option<&NSString>, selected: NSRange) {
        let text = text.map(units).unwrap_or_default();
        if text.is_empty() {
            self.drop_composed();
            return;
        }
        {
            let mut document = self.ivars().composing.document.borrow_mut();
            let composed = document.put(&text);
            let start = (composed.start + selected.location).min(composed.end);
            document.selected = start..(start + selected.length).min(composed.end);
            document.composed = Some(composed);
        }
        self.tell_composed();
    }

    /// Ends composing without its text.
    pub(super) fn drop_composed(&self) {
        if self.is_composing() {
            self.ivars().composing.document.borrow_mut().put(&[]);
            self.tell_ime([Ime::Preedit(String::new(), None)]);
        }
    }

    pub(super) fn keep_composed(&self) {
        let composed = {
            let document = self.ivars().composing.document.borrow();
            let Some(composed) = document.composed.clone() else { return };
            document.text[composed].to_vec()
        };
        self.commit(&composed);
    }

    fn commit(&self, text: &[u16]) {
        self.ivars().composing.document.borrow_mut().put(text);
        let text = String::from_utf16_lossy(text);
        self.tell_ime([Ime::Preedit(String::new(), None), Ime::Commit(text)]);
    }

    pub(super) fn type_text(&self, text: &NSString) {
        if self.is_composing() {
            self.commit(&units(text));
        } else {
            self.ivars().composing.document.borrow_mut().put(&units(text));
            self.handle_insert_text(text);
        }
    }

    pub(super) fn type_backspace(&self) {
        let composing = self.is_composing();
        let document = &self.ivars().composing.document;
        {
            let mut document = document.borrow_mut();
            if document.selected.is_empty() {
                let end = document.selected.end;
                let pair = end > 1 && (0xdc00..0xe000).contains(&document.text[end - 1]);
                let least = document.composed.as_ref().map_or(0, |composed| composed.start);
                document.selected.start = end.saturating_sub(1 + usize::from(pair)).max(least);
            }
            let Range { start, end } = document.selected.clone();
            document.text.drain(start..end);
            document.selected = start..start;
            if let Some(composed) = &mut document.composed {
                composed.end -= end - start;
            }
        }
        if !composing {
            self.handle_delete_backward();
        } else if document.borrow().composed.as_ref().is_some_and(Range::is_empty) {
            self.drop_composed();
        } else {
            self.tell_composed();
        }
    }

    pub(super) fn replace(&self, replaced: Range<usize>, text: &NSString) {
        if !self.is_composing() {
            let erased = {
                let document = self.ivars().composing.document.borrow();
                let replaced = document.clip(replaced);
                // A field is changed only at its cursor.
                if !document.selected.is_empty() || replaced.end != document.selected.start {
                    0
                } else {
                    String::from_utf16_lossy(&document.text[replaced]).chars().count()
                }
            };
            for _ in 0..erased {
                self.type_backspace();
            }
        }
        self.type_text(text);
    }

    pub(super) fn text_in(&self, range: Range<usize>) -> Retained<NSString> {
        let document = self.ivars().composing.document.borrow();
        NSString::from_str(&String::from_utf16_lossy(&document.text[document.clip(range)]))
    }

    pub(super) fn selected(&self) -> Range<usize> {
        self.ivars().composing.document.borrow().selected.clone()
    }

    pub(super) fn composed(&self) -> Option<Range<usize>> {
        self.ivars().composing.document.borrow().composed.clone()
    }

    pub(super) fn length(&self) -> usize {
        self.ivars().composing.document.borrow().text.len()
    }

    /// Within composed text only: a field moves its cursor by itself.
    pub(super) fn select(&self, selected: Range<usize>) {
        let inside = |composed: Range<usize>| {
            composed.start <= selected.start && selected.end <= composed.end
        };
        if self.composed().is_some_and(inside) && self.selected() != selected {
            self.ivars().composing.document.borrow_mut().selected = selected;
            self.tell_composed();
        }
    }

    pub(super) fn moved(&self, from: usize, by: isize) -> Option<usize> {
        from.checked_add_signed(by).filter(|to| *to <= self.length())
    }

    pub(super) fn surround(&self, before: &NSString, selected: &NSString, after: &NSString) {
        let input = ProtocolObject::<dyn UITextInput>::from_ref(self);
        let (before, selected, after) = (units(before), units(selected), units(after));
        let mut document = self.ivars().composing.document.borrow().clone();
        let changed = document.follow(&before, &selected, &after);
        let retyped = document.text != self.ivars().composing.document.borrow().text;
        let delegate = self.delegate().filter(|_| changed);
        if let Some(delegate) = &delegate {
            unsafe {
                if retyped {
                    delegate.textWillChange(Some(input));
                }
                delegate.selectionWillChange(Some(input));
            }
        }
        *self.ivars().composing.document.borrow_mut() = document;
        if let Some(delegate) = &delegate {
            unsafe {
                delegate.selectionDidChange(Some(input));
                if retyped {
                    delegate.textDidChange(Some(input));
                }
            }
        }
    }

    pub(super) fn delegate(&self) -> Option<Retained<ProtocolObject<dyn UITextInputDelegate>>> {
        let delegate = self.ivars().composing.delegate.borrow().as_ref().and_then(Weak::load)?;
        // SAFETY: `set_delegate` took it as one.
        Some(unsafe { Retained::cast(delegate) })
    }

    pub(super) fn set_delegate(
        &self,
        delegate: Option<&ProtocolObject<dyn UITextInputDelegate>>,
    ) {
        let delegate = delegate.map(|delegate| {
            // SAFETY: Each delegate is an object, and is only kept as one.
            Weak::new(unsafe { &*(delegate as *const ProtocolObject<_>).cast::<UIResponder>() })
        });
        self.ivars().composing.delegate.replace(delegate);
    }

    pub(super) fn tokens(&self) -> Retained<UITextInputStringTokenizer> {
        let tokenizer = self.ivars().composing.tokenizer.get_or_init(|| {
            let mtm = MainThreadMarker::from(self);
            unsafe { msg_send_id![mtm.alloc::<UITextInputStringTokenizer>(), initWithTextInput: self] }
        });
        tokenizer.clone()
    }

    /// Where the field has its caret, which the choices for composed text go beside.
    pub(super) fn caret(&self) -> CGRect {
        self.ivars().composing.caret.get()
    }

    pub(super) fn set_caret(&self, origin: CGPoint, size: CGSize) {
        self.ivars().composing.caret.set(CGRect { origin, size });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn composed_text_stays_while_the_field_tells_what_is_around_it() {
        let mut document = Document::default();
        assert!(document.follow(&of("a "), &of(""), &of(" b")));
        assert!(!document.follow(&of("a "), &of(""), &of(" b")));
        document.composed = Some(document.put(&of("か")));
        assert!(!document.follow(&of("a "), &of(""), &of(" b")));
        assert_eq!(document.text, of("a か b"));
        assert_eq!(document.composed, Some(2..3));
        assert_eq!(document.selected, 3..3);
        document.put(&of("蚊"));
        assert!(!document.follow(&of("a 蚊"), &of(""), &of(" b")));
        assert!(document.follow(&of(""), &of(""), &of("")));
    }

    #[test]
    fn a_range_is_told_in_bytes() {
        assert_eq!(bytes(&of("か👍b"), 1..3), (3, 7));
    }
}
