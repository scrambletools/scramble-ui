use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion,
    NSAboutPanelOptionVersion, NSApplication, NSControlStateValueOff, NSControlStateValueOn,
    NSEventModifierFlags, NSMenu, NSMenuItem,
};
use objc2_foundation::{
    NSDictionary, NSMutableDictionary, NSNumber, NSObject, NSString, NSUserDefaults, ns_string,
};

use super::{About, Choice, Item, Key, Kind, Menu, System};

type Tell = Arc<dyn Fn(&str) + Send + Sync>;

static TELL: Mutex<Option<Tell>> = Mutex::new(None);

#[derive(Default)]
struct State {
    disabled: RefCell<HashSet<String>>,
    about: RefCell<About>,
}

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScrambleMenuTarget"]
    #[ivars = State]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            let tell = TELL.lock().unwrap_or_else(PoisonError::into_inner).clone();
            if let (Some(tell), Some(id)) = (tell, id(item)) {
                tell(&id);
            }
        }

        #[unsafe(method(validateMenuItem:))]
        fn is_enabled(&self, item: &NSMenuItem) -> bool {
            id(item).is_none_or(|id| !self.ivars().disabled.borrow().contains(&id))
        }

        #[unsafe(method(about:))]
        fn about(&self, _: &AnyObject) {
            let options = NSMutableDictionary::<NSString, AnyObject>::new();
            let about = self.ivars().about.borrow();
            // SAFETY: names AppKit has.
            let (name, version, build) = unsafe {
                (
                    NSAboutPanelOptionApplicationName,
                    NSAboutPanelOptionApplicationVersion,
                    NSAboutPanelOptionVersion,
                )
            };
            for (option, text) in [
                (name, &about.name),
                (version, &about.version),
                (ns_string!("Copyright"), &about.copyright),
            ] {
                if let Some(text) = text {
                    options.insert(option, &NSString::from_str(text));
                }
            }
            if about.version.is_some() {
                options.insert(build, &NSString::new());
            }
            let app = NSApplication::sharedApplication(self.mtm());
            // SAFETY: each option is a string, as it takes them.
            unsafe { app.orderFrontStandardAboutPanelWithOptions(&options) };
        }
    }
);

struct Shown {
    menu: Retained<NSMenu>,
    items: Vec<(Item, Retained<NSMenuItem>, Option<Self>)>,
}

struct Bar {
    target: Retained<Target>,
    shown: Shown,
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

fn id(item: &NSMenuItem) -> Option<String> {
    let id = item.representedObject()?.downcast::<NSString>().ok()?;
    Some(id.to_string())
}

pub fn on_chosen(tell: Tell) {
    *TELL.lock().unwrap_or_else(PoisonError::into_inner) = Some(tell);
}

pub fn show(menus: &[Menu]) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let menus: Vec<Item> = menus.iter().cloned().map(Item::Menu).collect();
    BAR.with_borrow_mut(|bar| {
        let bar = bar.get_or_insert_with(|| {
            leave_out_full_screen();
            let target = Target::alloc(main).set_ivars(State::default());
            Bar {
                // SAFETY: NSObject's plain initializer.
                target: unsafe { msg_send![super(target), init] },
                shown: Shown::new("", main),
            }
        });
        let (mut disabled, mut about) = (HashSet::new(), About::default());
        gather(&menus, &mut disabled, &mut about);
        bar.target.ivars().disabled.replace(disabled);
        bar.target.ivars().about.replace(about);
        bar.shown.fill(&menus, &bar.target);
        let app = NSApplication::sharedApplication(main);
        if app.mainMenu().as_deref() != Some(&bar.shown.menu) {
            app.setMainMenu(Some(&bar.shown.menu));
        }
    });
}

fn gather(items: &[Item], disabled: &mut HashSet<String>, about: &mut About) {
    for item in items {
        match item {
            Item::Choice(choice) if !choice.enabled => {
                disabled.insert(choice.id.clone());
            }
            Item::About(_, shown) => about.clone_from(shown),
            Item::Menu(menu) => gather(&menu.items, disabled, about),
            _ => {}
        }
    }
}

/// AppKit would add its own item to a menu called View.
fn leave_out_full_screen() {
    let off = NSNumber::new_bool(false);
    let usual = NSDictionary::<NSString, AnyObject>::from_slices(
        &[ns_string!("NSFullScreenMenuItemEverywhere")],
        &[&*off],
    );
    // SAFETY: a number, as this setting takes.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&usual) };
}

impl Shown {
    fn new(title: &str, main: MainThreadMarker) -> Self {
        Self {
            menu: NSMenu::initWithTitle(NSMenu::alloc(main), &NSString::from_str(title)),
            items: Vec::new(),
        }
    }

    /// AppKit's own additions stay below. The items stay too where only their words change, as the menu may be open.
    fn fill(&mut self, items: &[Item], target: &Target) {
        let main = target.mtm();
        let old = self.items.iter().map(|(item, ..)| item);
        if self.items.len() != items.len() || !old.zip(items).all(|(old, new)| is_same(old, new)) {
            for (_, entry, _) in self.items.drain(..) {
                self.menu.removeItem(&entry);
            }
            for (place, item) in items.iter().enumerate() {
                let entry = made(item, target);
                let inside = if let Item::Menu(menu) = item {
                    let inside = Self::new(&menu.title, main);
                    entry.setSubmenu(Some(&inside.menu));
                    let app = NSApplication::sharedApplication(main);
                    match menu.kind {
                        Kind::Usual => {}
                        Kind::Window => app.setWindowsMenu(Some(&inside.menu)),
                        Kind::Help => app.setHelpMenu(Some(&inside.menu)),
                        Kind::Services => app.setServicesMenu(Some(&inside.menu)),
                    }
                    Some(inside)
                } else {
                    None
                };
                self.menu.insertItem_atIndex(&entry, place as isize);
                self.items.push((item.clone(), entry, inside));
            }
        }
        for ((old, entry, inside), new) in self.items.iter_mut().zip(items) {
            if old != new {
                *old = new.clone();
            }
            dress(entry, new);
            if let (Some(inside), Item::Menu(menu)) = (inside, new) {
                inside.menu.setTitle(&NSString::from_str(&menu.title));
                inside.fill(&menu.items, target);
            }
        }
    }
}

fn is_same(old: &Item, new: &Item) -> bool {
    match (old, new) {
        (Item::Choice(old), Item::Choice(new)) => old.id == new.id,
        (Item::System(old, _), Item::System(new, _)) => old == new,
        (Item::Menu(old), Item::Menu(new)) => old.kind == new.kind,
        (Item::About(..), Item::About(..)) | (Item::Line, Item::Line) => true,
        _ => false,
    }
}

fn made(item: &Item, target: &Target) -> Retained<NSMenuItem> {
    let main = target.mtm();
    let (action, own) = match item {
        Item::Line => return NSMenuItem::separatorItem(main),
        Item::Choice(_) => (Some(sel!(chosen:)), true),
        Item::About(..) => (Some(sel!(about:)), true),
        Item::System(system, _) => (Some(action(*system).0), false),
        Item::Menu(_) => (None, false),
    };
    let nothing = NSString::new();
    // SAFETY: the target has both methods and is never let go. Without one AppKit looks for who has the method.
    unsafe {
        let made = NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(main),
            &nothing,
            action,
            &nothing,
        );
        if own {
            made.setTarget(Some(target));
        }
        if let Item::Choice(choice) = item {
            made.setRepresentedObject(Some(&NSString::from_str(&choice.id)));
        }
        made
    }
}

fn dress(entry: &NSMenuItem, item: &Item) {
    let title = match item {
        Item::Line => return,
        Item::Choice(Choice { title, .. }) | Item::System(_, title) | Item::About(title, _) => {
            title
        }
        Item::Menu(menu) => &menu.title,
    };
    let title = NSString::from_str(title);
    if entry.title() != title {
        entry.setTitle(&title);
    }
    match item {
        Item::Choice(choice) => {
            press(entry, choice.key);
            let state = if choice.checked {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            };
            if entry.state() != state {
                entry.setState(state);
            }
        }
        Item::System(system, _) => press(entry, action(*system).1),
        Item::About(..) | Item::Menu(_) | Item::Line => {}
    }
}

fn press(entry: &NSMenuItem, key: Option<Key>) {
    let (text, mut held) = (key.map(|key| key.key.to_string()), NSEventModifierFlags(0));
    if let Some(key) = key {
        for (is_held, flag) in [
            (key.command, NSEventModifierFlags::Command),
            (key.shift, NSEventModifierFlags::Shift),
            (key.option, NSEventModifierFlags::Option),
            (key.control, NSEventModifierFlags::Control),
        ] {
            if is_held {
                held |= flag;
            }
        }
    }
    let text = NSString::from_str(&text.unwrap_or_default());
    if entry.keyEquivalent() != text || entry.keyEquivalentModifierMask() != held {
        entry.setKeyEquivalent(&text);
        entry.setKeyEquivalentModifierMask(held);
    }
}

fn action(system: System) -> (Sel, Option<Key>) {
    let command = |key| Some(Key::command(key));
    match system {
        System::Hide => (sel!(hide:), command('h')),
        System::HideOthers => (
            sel!(hideOtherApplications:),
            Some(Key::command('h').option()),
        ),
        System::ShowAll => (sel!(unhideAllApplications:), None),
        System::Cut => (sel!(cut:), command('x')),
        System::Copy => (sel!(copy:), command('c')),
        System::Paste => (sel!(paste:), command('v')),
        System::SelectAll => (sel!(selectAll:), command('a')),
        System::CloseWindow => (sel!(performClose:), command('w')),
        System::Minimize => (sel!(performMiniaturize:), command('m')),
        System::Zoom => (sel!(performZoom:), None),
        System::FullScreen => (
            sel!(toggleFullScreen:),
            Some(Key {
                control: true,
                ..Key::command('f')
            }),
        ),
        System::AllToFront => (sel!(arrangeInFront:), None),
    }
}
