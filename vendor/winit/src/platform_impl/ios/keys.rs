//! PATCHED: the keys of an iPad's keyboard. Command is told as Ctrl, as iced has it on iOS, and Control as the key of the system.

use std::cell::{Cell, RefCell};

use objc2::{sel, DeclaredClass};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSProcessInfo, NSSet};
use objc2_ui_kit::{UIApplication, UIKeyModifierFlags, UIPress};
use smol_str::SmolStr;

use super::app_state::{self, EventWrapper};
use super::view::WinitView;
use super::window::WinitUIWindow;
use crate::event::{ElementState, Event, KeyEvent, WindowEvent};
use crate::keyboard::{
    Key, KeyCode, KeyLocation, ModifiersState, NamedKey, NativeKey, NativeKeyCode, PhysicalKey,
};
use crate::platform_impl::platform::DEVICE_ID;
use crate::platform_impl::KeyEventExtra;
use crate::window::WindowId as RootWindowId;

const REPEATS_AFTER: f64 = 0.4;
const REPEATS_EACH: f64 = 0.04;

#[derive(Default)]
pub(super) struct Keys {
    modifiers: Cell<ModifiersState>,
    held: RefCell<Vec<Held>>,
    repeats: Cell<Option<isize>>,
    /// When UIKit last did a shortcut of its own, in seconds since the start of the system.
    shortcut: Cell<f64>,
}

#[derive(Clone)]
struct Held {
    usage: isize,
    event: KeyEvent,
    /// Instead of those that are held.
    modifiers: Option<ModifiersState>,
}

impl WinitView {
    /// Whether the app was told of them all, so that UIKit must not type them too.
    pub(super) fn press_keys(&self, presses: &NSSet<UIPress>, pressed: bool) -> bool {
        presses.iter().fold(true, |told, press| self.press_key(press, pressed) && told)
    }

    fn press_key(&self, press: &UIPress, pressed: bool) -> bool {
        let Some(key) = (unsafe { press.key(MainThreadMarker::from(self)) }) else { return false };
        let usage = unsafe { key.keyCode() }.0 as isize;
        trial(&format!("press {usage:#x} {pressed} first {}", unsafe { self.isFirstResponder() }));
        let code = key_code(usage);
        let named = code.and_then(named);
        let mut modifiers = to_modifiers(unsafe { key.modifierFlags() });
        if let Some(modifier) = named.and_then(modifier) {
            modifiers.set(modifier, pressed);
        }
        self.hold(modifiers);
        if !pressed {
            return self.release_key(usage);
        }

        let command = modifiers.intersects(ModifiersState::CONTROL | ModifiersState::SUPER);
        let typing = unsafe { self.isFirstResponder() };
        if typing && !command && named.map_or(true, |named| named == NamedKey::Space) {
            return false;
        }
        if edits(code) && unsafe { press.timestamp() } <= self.ivars().keys.shortcut.get() {
            return true;
        }

        let character = |characters: String| match characters.as_str() {
            "" => Key::Unidentified(NativeKey::Unidentified),
            characters if characters.starts_with("UIKeyInput") => {
                Key::Unidentified(NativeKey::Unidentified)
            },
            characters => Key::Character(characters.into()),
        };
        let (logical, alone) = match named {
            Some(named) => (Key::Named(named), Key::Named(named)),
            None => unsafe {
                (
                    character(key.characters().to_string()),
                    character(key.charactersIgnoringModifiers().to_string().to_lowercase()),
                )
            },
        };
        let text = logical.to_text().filter(|_| !command).map(SmolStr::new);
        let mut held = Held {
            usage,
            event: KeyEvent {
                physical_key: code
                    .map_or(PhysicalKey::Unidentified(NativeKeyCode::Unidentified), |code| {
                        PhysicalKey::Code(code)
                    }),
                logical_key: logical,
                text: text.clone(),
                location: location(code),
                state: ElementState::Pressed,
                repeat: false,
                platform_specific: KeyEventExtra {
                    text_with_all_modifiers: text,
                    key_without_modifiers: alone,
                },
            },
            modifiers: None,
        };
        if let Some((named, modifiers)) =
            named.filter(|_| typing).and_then(|named| in_a_field(named, modifiers))
        {
            held.event.logical_key = Key::Named(named);
            held.event.platform_specific.key_without_modifiers = Key::Named(named);
            held.modifiers = Some(modifiers);
        }

        self.ivars().keys.held.borrow_mut().push(held.clone());
        self.tell_key(held);
        if named.and_then(modifier).is_none() && named != Some(NamedKey::CapsLock) {
            self.stop_repeating();
            self.ivars().keys.repeats.set(Some(usage));
            self.repeat_after(REPEATS_AFTER);
        }
        true
    }

    fn release_key(&self, usage: isize) -> bool {
        let keys = &self.ivars().keys;
        if keys.repeats.get() == Some(usage) {
            self.stop_repeating();
        }
        let held = {
            let mut held = keys.held.borrow_mut();
            held.iter().position(|held| held.usage == usage).map(|at| held.remove(at))
        };
        let Some(mut held) = held else { return false };
        held.event.state = ElementState::Released;
        held.event.text = None;
        held.event.platform_specific.text_with_all_modifiers = None;
        self.tell_key(held);
        true
    }

    /// Nothing says later that a key was released while another app had the keyboard.
    pub(super) fn release_keys(&self) {
        let usages: Vec<_> =
            self.ivars().keys.held.borrow().iter().map(|held| held.usage).collect();
        for usage in usages {
            self.release_key(usage);
        }
        self.hold(ModifiersState::empty());
    }

    pub(super) fn hold(&self, modifiers: ModifiersState) {
        if self.ivars().keys.modifiers.replace(modifiers) != modifiers {
            self.tell([WindowEvent::ModifiersChanged(modifiers.into())]);
        }
    }

    pub(super) fn repeat_held_key(&self) {
        let keys = &self.ivars().keys;
        let held = {
            let held = keys.held.borrow();
            held.iter().find(|held| Some(held.usage) == keys.repeats.get()).cloned()
        };
        if let Some(mut held) = held {
            held.event.repeat = true;
            self.repeat_after(REPEATS_EACH);
            self.tell_key(held);
        }
    }

    fn repeat_after(&self, seconds: f64) {
        self.call_after(sel!(repeatKey), seconds);
    }

    fn stop_repeating(&self) {
        self.ivars().keys.repeats.set(None);
        self.call_off(sel!(repeatKey));
    }

    fn tell_key(&self, held: Held) {
        let key =
            WindowEvent::KeyboardInput { device_id: DEVICE_ID, event: held.event, is_synthetic: false };
        let now = self.ivars().keys.modifiers.get();
        match held.modifiers {
            Some(instead) if instead != now => self.tell([
                WindowEvent::ModifiersChanged(instead.into()),
                key,
                WindowEvent::ModifiersChanged(now.into()),
            ]),
            _ => self.tell([key]),
        }
    }

    /// One of Cut, Copy, Paste and Select all, from a menu or from the keyboard.
    pub(super) fn press_shortcut(&self, letter: &str, code: KeyCode) {
        let keys = &self.ivars().keys;
        let told = PhysicalKey::Code(code);
        if keys.held.borrow().iter().any(|held| held.event.physical_key == told) {
            return;
        }
        keys.shortcut.set(unsafe { NSProcessInfo::processInfo().systemUptime() });
        for state in [ElementState::Pressed, ElementState::Released] {
            self.tell_key(Held {
                usage: 0,
                event: KeyEvent {
                    state,
                    logical_key: Key::Character(letter.into()),
                    physical_key: told,
                    platform_specific: KeyEventExtra {
                        text_with_all_modifiers: None,
                        key_without_modifiers: Key::Character(letter.into()),
                    },
                    repeat: false,
                    location: KeyLocation::Standard,
                    text: None,
                },
                modifiers: Some(ModifiersState::CONTROL),
            });
        }
    }

    pub(super) fn tell(&self, events: impl IntoIterator<Item = WindowEvent>) {
        let Some(window) = self.window() else { return };
        let window_id = RootWindowId(window.id());
        app_state::handle_nonuser_events(
            MainThreadMarker::from(self),
            events
                .into_iter()
                .map(|event| EventWrapper::StaticEvent(Event::WindowEvent { window_id, event })),
        );
    }
}

pub(super) fn release_all(application: &UIApplication) {
    #[allow(deprecated)]
    for window in application.windows().iter() {
        let view = window
            .is_kind_of::<WinitUIWindow>()
            .then(|| window.rootViewController())
            .flatten()
            .and_then(|root| root.view());
        if let Some(view) = view.filter(|view| view.is_kind_of::<WinitView>()) {
            let view: *const objc2_ui_kit::UIView = &*view;
            // SAFETY: We just checked its class.
            unsafe { &*view.cast::<WinitView>() }.release_keys();
        }
    }
}

pub(super) fn to_modifiers(flags: UIKeyModifierFlags) -> ModifiersState {
    let mut modifiers = ModifiersState::empty();
    for (flag, modifier) in [
        (UIKeyModifierFlags::UIKeyModifierShift, ModifiersState::SHIFT),
        (UIKeyModifierFlags::UIKeyModifierCommand, ModifiersState::CONTROL),
        (UIKeyModifierFlags::UIKeyModifierAlternate, ModifiersState::ALT),
        (UIKeyModifierFlags::UIKeyModifierControl, ModifiersState::SUPER),
    ] {
        modifiers.set(modifier, flags.contains(flag));
    }
    modifiers
}

fn modifier(named: NamedKey) -> Option<ModifiersState> {
    Some(match named {
        NamedKey::Shift => ModifiersState::SHIFT,
        NamedKey::Control => ModifiersState::CONTROL,
        NamedKey::Alt => ModifiersState::ALT,
        NamedKey::Super => ModifiersState::SUPER,
        _ => return None,
    })
}

/// UIKit has shortcuts of its own for these in a text field.
fn edits(code: Option<KeyCode>) -> bool {
    matches!(code, Some(KeyCode::KeyA | KeyCode::KeyC | KeyCode::KeyV | KeyCode::KeyX))
}

/// An iPad goes by words with Option and to the ends with Command, where iced has Ctrl, Home and End.
fn in_a_field(named: NamedKey, modifiers: ModifiersState) -> Option<(NamedKey, ModifiersState)> {
    use NamedKey::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete, End, Home};

    let ends = modifiers.contains(ModifiersState::CONTROL);
    let words = modifiers.contains(ModifiersState::ALT);
    let rest = modifiers - ModifiersState::CONTROL - ModifiersState::ALT;
    Some(match named {
        ArrowLeft if ends => (Home, rest),
        ArrowRight if ends => (End, rest),
        ArrowUp if ends => (Home, rest | ModifiersState::CONTROL),
        ArrowDown if ends => (End, rest | ModifiersState::CONTROL),
        ArrowLeft | ArrowRight | Backspace | Delete if words => {
            (named, rest | ModifiersState::CONTROL)
        },
        _ => return None,
    })
}

fn location(code: Option<KeyCode>) -> KeyLocation {
    use KeyCode::*;

    match code {
        Some(ShiftLeft | ControlLeft | AltLeft | SuperLeft) => KeyLocation::Left,
        Some(ShiftRight | ControlRight | AltRight | SuperRight) => KeyLocation::Right,
        Some(
            Numpad0 | Numpad1 | Numpad2 | Numpad3 | Numpad4 | Numpad5 | Numpad6 | Numpad7
            | Numpad8 | Numpad9 | NumpadAdd | NumpadComma | NumpadDecimal | NumpadDivide
            | NumpadEnter | NumpadEqual | NumpadMultiply | NumpadSubtract | NumLock,
        ) => KeyLocation::Numpad,
        _ => KeyLocation::Standard,
    }
}

fn named(code: KeyCode) -> Option<NamedKey> {
    Some(match code {
        KeyCode::Enter | KeyCode::NumpadEnter => NamedKey::Enter,
        KeyCode::Escape => NamedKey::Escape,
        KeyCode::Backspace => NamedKey::Backspace,
        KeyCode::Tab => NamedKey::Tab,
        KeyCode::Space => NamedKey::Space,
        KeyCode::CapsLock => NamedKey::CapsLock,
        KeyCode::F1 => NamedKey::F1,
        KeyCode::F2 => NamedKey::F2,
        KeyCode::F3 => NamedKey::F3,
        KeyCode::F4 => NamedKey::F4,
        KeyCode::F5 => NamedKey::F5,
        KeyCode::F6 => NamedKey::F6,
        KeyCode::F7 => NamedKey::F7,
        KeyCode::F8 => NamedKey::F8,
        KeyCode::F9 => NamedKey::F9,
        KeyCode::F10 => NamedKey::F10,
        KeyCode::F11 => NamedKey::F11,
        KeyCode::F12 => NamedKey::F12,
        KeyCode::Insert => NamedKey::Insert,
        KeyCode::Home => NamedKey::Home,
        KeyCode::End => NamedKey::End,
        KeyCode::PageUp => NamedKey::PageUp,
        KeyCode::PageDown => NamedKey::PageDown,
        KeyCode::Delete => NamedKey::Delete,
        KeyCode::ArrowLeft => NamedKey::ArrowLeft,
        KeyCode::ArrowRight => NamedKey::ArrowRight,
        KeyCode::ArrowUp => NamedKey::ArrowUp,
        KeyCode::ArrowDown => NamedKey::ArrowDown,
        KeyCode::ContextMenu => NamedKey::ContextMenu,
        KeyCode::ShiftLeft | KeyCode::ShiftRight => NamedKey::Shift,
        KeyCode::AltLeft | KeyCode::AltRight => NamedKey::Alt,
        KeyCode::SuperLeft | KeyCode::SuperRight => NamedKey::Control,
        KeyCode::ControlLeft | KeyCode::ControlRight => NamedKey::Super,
        _ => return None,
    })
}

/// From the keyboard page of USB's usage tables.
fn key_code(usage: isize) -> Option<KeyCode> {
    use KeyCode::*;

    const FROM_A: [KeyCode; 99] = [
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
        KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Digit1, Digit2, Digit3,
        Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Enter, Escape, Backspace, Tab,
        Space, Minus, Equal, BracketLeft, BracketRight, Backslash, Backslash, Semicolon, Quote,
        Backquote, Comma, Period, Slash, CapsLock, F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11,
        F12, PrintScreen, ScrollLock, Pause, Insert, Home, PageUp, Delete, End, PageDown,
        ArrowRight, ArrowLeft, ArrowDown, ArrowUp, NumLock, NumpadDivide, NumpadMultiply,
        NumpadSubtract, NumpadAdd, NumpadEnter, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5,
        Numpad6, Numpad7, Numpad8, Numpad9, Numpad0, NumpadDecimal, IntlBackslash, ContextMenu,
        Power,
    ];
    const FROM_CONTROL: [KeyCode; 8] = [
        ControlLeft, ShiftLeft, AltLeft, SuperLeft, ControlRight, ShiftRight, AltRight, SuperRight,
    ];

    let at = |keys: &[KeyCode], first| {
        usize::try_from(usage - first).ok().and_then(|at| keys.get(at)).copied()
    };
    at(&FROM_A, 0x04).or_else(|| at(&FROM_CONTROL, 0xE0))
}

pub(super) fn trial(text: &str) {
    use std::io::Write;
    let home = std::env::var_os("HOME").unwrap_or_default();
    let file = std::path::PathBuf::from(home).join("Documents/said.txt");
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(file) {
        let _ = writeln!(file, "trial {text}");
    }
}
