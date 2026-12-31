use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObject, NSSize, NSString};

use super::{Chosen, Icon, Item, Picture, Tell};

/// The height of a picture in the menu bar.
const HEIGHT: f64 = 18.0;

struct Heard {
    tell: Tell,
    ids: RefCell<Vec<String>>,
}

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScrambleTrayTarget"]
    #[ivars = Heard]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            let heard = self.ivars();
            let index = usize::try_from(item.tag()).ok();
            let id = index.and_then(|index| heard.ids.borrow().get(index).cloned());
            if let Some(id) = id {
                (heard.tell)(Chosen::Item(id));
            }
        }

        #[unsafe(method(pressed:))]
        fn pressed(&self, _: &AnyObject) {
            (self.ivars().tell)(Chosen::Icon);
        }
    }
);

struct Entry {
    item: Retained<NSStatusItem>,
    target: Retained<Target>,
}

thread_local! {
    static ENTRIES: RefCell<HashMap<usize, Rc<Entry>>> = RefCell::new(HashMap::new());
}

/// AppKit's part is all on the main thread, where it is found by its number.
pub struct Shown(usize);

fn on_main(run: impl FnOnce(MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(|| {
        if let Some(main) = MainThreadMarker::new() {
            run(main);
        }
    });
}

impl Shown {
    pub fn new(icon: Icon, tell: Tell) -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        on_main(move |main| {
            let bar = NSStatusBar::systemStatusBar();
            let target = Target::alloc(main).set_ivars(Heard {
                tell,
                ids: RefCell::default(),
            });
            let entry = Entry {
                item: bar.statusItemWithLength(NSVariableStatusItemLength),
                // SAFETY: NSObject's plain initializer.
                target: unsafe { msg_send![super(target), init] },
            };
            entry.dress(&icon, main);
            ENTRIES.with_borrow_mut(|entries| entries.insert(number, Rc::new(entry)));
        });
        Ok(Self(number))
    }

    pub fn change(&self, icon: Icon) {
        let number = self.0;
        on_main(move |main| {
            let entry = ENTRIES.with_borrow(|entries| entries.get(&number).cloned());
            if let Some(entry) = entry {
                entry.dress(&icon, main);
            }
        });
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let number = self.0;
        on_main(move |_| {
            let entry = ENTRIES.with_borrow_mut(|entries| entries.remove(&number));
            if let Some(entry) = entry {
                NSStatusBar::systemStatusBar().removeStatusItem(&entry.item);
            }
        });
    }
}

impl Entry {
    fn dress(&self, icon: &Icon, main: MainThreadMarker) {
        let title = NSString::from_str(&icon.title);
        if let Some(button) = self.item.button(main) {
            let symbol = icon.symbol.as_ref().and_then(|name| {
                let name = NSString::from_str(name);
                NSImage::imageWithSystemSymbolName_accessibilityDescription(&name, Some(&title))
            });
            match symbol.or_else(|| image(&icon.pictures)) {
                Some(image) => {
                    image.setTemplate(icon.symbol.is_some());
                    button.setImage(Some(&image));
                    button.setTitle(&NSString::new());
                }
                None => button.setTitle(&title),
            }
            let tip = if icon.tip.is_empty() {
                &icon.title
            } else {
                &icon.tip
            };
            button.setToolTip(Some(&NSString::from_str(tip)));
            // SAFETY: the target has the method, and is there as long as the button.
            unsafe {
                button.setTarget(Some(&self.target));
                button.setAction(Some(sel!(pressed:)));
            }
        }
        let menu = (!icon.menu.is_empty()).then(|| self.menu(&icon.menu, main));
        self.item.setMenu(menu.as_deref());
    }

    fn menu(&self, items: &[Item], main: MainThreadMarker) -> Retained<NSMenu> {
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        let mut ids = Vec::new();
        for item in items {
            let Item::Choice { id, label, enabled } = item else {
                menu.addItem(&NSMenuItem::separatorItem(main));
                continue;
            };
            // SAFETY: the target has the method, and is there as long as the menu.
            let entry = unsafe {
                let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(main),
                    &NSString::from_str(label),
                    Some(sel!(chosen:)),
                    &NSString::new(),
                );
                entry.setTarget(Some(&self.target));
                entry
            };
            entry.setTag(ids.len() as isize);
            entry.setEnabled(*enabled);
            menu.addItem(&entry);
            ids.push(id.clone());
        }
        *self.target.ivars().ids.borrow_mut() = ids;
        menu
    }
}

/// All sizes in one picture, of which AppKit takes the one for the screen.
fn image(pictures: &[Picture]) -> Option<Retained<NSImage>> {
    let first = pictures.first()?;
    let width = HEIGHT * f64::from(first.width) / f64::from(first.height.max(1));
    let size = NSSize::new(width, HEIGHT);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    for picture in pictures {
        if let Some(pixels) = pixels(picture) {
            pixels.setSize(size);
            image.addRepresentation(&pixels);
        }
    }
    Some(image)
}

fn pixels(picture: &Picture) -> Option<Retained<NSBitmapImageRep>> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    if picture.pixels.len() != width * height * 4 {
        return None;
    }
    // SAFETY: AppKit makes room for the pixels itself, and they are copied into what it made.
    unsafe {
        let made = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            width as isize * 4,
            32,
        )?;
        let to = made.bitmapData();
        if to.is_null() {
            return None;
        }
        // AppKit takes colors that are already as faint as their opacity.
        for (at, pixel) in picture.pixels.as_chunks::<4>().0.iter().enumerate() {
            let faint = |color: u8| (u16::from(color) * u16::from(pixel[3]) / 255) as u8;
            let pixel = [faint(pixel[0]), faint(pixel[1]), faint(pixel[2]), pixel[3]];
            to.add(at * 4).copy_from(pixel.as_ptr(), 4);
        }
        Some(made)
    }
}

pub fn available() -> bool {
    true
}
