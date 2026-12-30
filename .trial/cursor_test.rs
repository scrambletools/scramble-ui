
mod trial {
    use super::*;
    use objc2::runtime::{AnyClass, Bool};
    use CursorIcon::*;

    const ICONS: [CursorIcon; 36] = [
        Default, ContextMenu, Help, Pointer, Progress, Wait, Cell, Crosshair, Text, VerticalText,
        Alias, Copy, Move, NoDrop, NotAllowed, Grab, Grabbing, EResize, NResize, NeResize,
        NwResize, SResize, SeResize, SwResize, WResize, EwResize, NsResize, NeswResize,
        NwseResize, ColResize, RowResize, AllScroll, ZoomIn, ZoomOut, DndAsk, AllResize,
    ];

    fn describe(c: &NSCursor) -> String {
        let (image, spot) = unsafe { (c.image(), c.hotSpot()) };
        let size = unsafe { image.size() };
        let tiff = unsafe { image.TIFFRepresentation() };
        let hash = tiff.map_or(0, |t| {
            t.bytes().iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
        });
        format!("{}x{} at {},{} image {hash:016x}", size.width, size.height, spot.x, spot.y)
    }

    fn dump(tag: &str) -> Vec<(CursorIcon, String)> {
        ICONS
            .iter()
            .map(|&icon| {
                let c = cursor_from_icon(icon);
                unsafe { c.set() };
                let d = describe(&c);
                println!("{tag} {icon:?} {d}");
                (icon, d)
            })
            .collect()
    }

    extern "C" {
        fn object_getClass(o: *const AnyClass) -> *mut AnyClass;
        fn class_addMethod(c: *mut AnyClass, s: Sel, f: extern "C" fn(*const AnyClass, Sel, Sel) -> Bool, t: *const u8) -> Bool;
        fn class_respondsToSelector(c: *const AnyClass, s: Sel) -> Bool;
    }

    extern "C" fn before_15(this: *const AnyClass, _: Sel, s: Sel) -> Bool {
        if [sel!(zoomInCursor), sel!(zoomOutCursor), sel!(frameResizeCursorFromPosition:inDirections:)].contains(&s) {
            return Bool::NO;
        }
        unsafe { class_respondsToSelector(object_getClass(this), s) }
    }

    #[no_mangle]
    extern "C" fn cursor_trial() {
        let arrow = describe(&default_cursor());
        let all = dump("CURSOR");
        if !cfg!(feature = "macos-public-api") {
            return;
        }
        let new = [NeResize, NwResize, SeResize, SwResize, NeswResize, NwseResize, ZoomIn, ZoomOut];
        for (icon, d) in &all {
            if new.contains(icon) {
                assert_ne!(*d, arrow, "{icon:?}");
            }
            if [Help, Wait, Progress, Move, AllScroll, Cell].contains(icon) {
                assert_eq!(*d, arrow, "{icon:?}");
            }
        }
        let added = unsafe {
            class_addMethod(object_getClass(NSCursor::class()), sel!(respondsToSelector:), before_15, if cfg!(target_arch = "x86_64") { b"c@::\0" } else { b"B@::\0" }.as_ptr())
        };
        assert!(added.as_bool());
        for ((icon, d), (_, now)) in dump("FALLBACK").iter().zip(&all) {
            if new.contains(icon) {
                assert_eq!(*d, arrow, "{icon:?}");
            } else {
                assert_eq!(d, now, "{icon:?}");
            }
        }
    }
}
