use std::sync::Mutex;

use dispatch2::MainThreadBound;
use iced::Point;
use iced_widget::ime_context;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_core_foundation::CGPoint;
use objc2_foundation::NSString;
use objc2_ui_kit::{
    UIEditMenuConfiguration, UIEditMenuInteraction, UIKeyboardType, UIReturnKeyType,
};

use super::screen::on_main;
use crate::mobile::{Enter, Typing, lock};

static MENU: Mutex<Option<MainThreadBound<Retained<UIEditMenuInteraction>>>> = Mutex::new(None);

pub fn start() {
    ime_context::on_recorded(|| {
        on_main(|window, _| {
            let Some(view) = window.rootViewController().and_then(|root| root.view()) else {
                return;
            };
            let field = ime_context::get().unwrap_or_default();
            let (typing, enter) = field.keys;
            let typing = UIKeyboardType(typing as isize);
            let enter = UIReturnKeyType(enter as isize);
            // SAFETY: setters of the copy of winit in vendor/, with the types it gives them.
            unsafe {
                let _: () = msg_send![&*view, setKeyboardType: typing];
                let _: () = msg_send![&*view, setReturnKeyType: enter];
                let _: () = msg_send![&*view, setHasSelection: !field.selected.is_empty()];
                let (before, selected, after) = (
                    NSString::from_str(&field.before),
                    NSString::from_str(&field.selected),
                    NSString::from_str(&field.after),
                );
                let _: () = msg_send![&*view, setTextBefore: &*before, selected: &*selected, after: &*after];
            }
        });
    });
    ime_context::set_menu_handler(show_menu);
}

/// The view does what the menu says, and says what the menu has.
fn show_menu(place: Point, selected: bool) {
    on_main(move |window, main| {
        let Some(view) = window.rootViewController().and_then(|root| root.view()) else {
            return;
        };
        // SAFETY: a setter of the copy of winit in vendor/.
        let _: () = unsafe { msg_send![&*view, setHasSelection: selected] };
        let mut menu = lock(&MENU);
        let menu = menu.get_or_insert_with(|| {
            let menu = UIEditMenuInteraction::initWithDelegate(main.alloc(), None);
            view.addInteraction(ProtocolObject::from_ref(&*menu));
            MainThreadBound::new(menu, main)
        });
        let place = CGPoint::new(place.x.into(), place.y.into());
        // SAFETY: a menu needs no name.
        let shown = unsafe {
            UIEditMenuConfiguration::configurationWithIdentifier_sourcePoint(None, place, main)
        };
        menu.get(main).presentEditMenuWithConfiguration(&shown);
    });
}

pub fn set_field(typing: Typing, enter: Option<Enter>) {
    let typing = match typing {
        Typing::Text => UIKeyboardType::Default,
        Typing::Email => UIKeyboardType::EmailAddress,
        Typing::WebAddress => UIKeyboardType::URL,
        Typing::Number => UIKeyboardType::NumberPad,
        // The pad with a fraction's point has no sign.
        Typing::Decimal => UIKeyboardType::NumbersAndPunctuation,
        Typing::Phone => UIKeyboardType::PhonePad,
    };
    let breaks_lines = ime_context::get().is_some_and(|text| text.breaks_lines);
    let usual = if breaks_lines {
        Enter::Line
    } else {
        Enter::Done
    };
    let enter = match enter.unwrap_or(usual) {
        Enter::Done => UIReturnKeyType::Done,
        Enter::Go => UIReturnKeyType::Go,
        Enter::Next => UIReturnKeyType::Next,
        Enter::Search => UIReturnKeyType::Search,
        Enter::Send => UIReturnKeyType::Send,
        Enter::Line => UIReturnKeyType::Default,
    };
    ime_context::set_keys(typing.0 as i32, enter.0 as i32);
}
