//! Android's fonts, partly from iced_android; see LICENSE-iced_android.

use std::borrow::Cow;
use std::path::Path;
use std::sync::OnceLock;

use memmap2::{Mmap, UncheckedAdvice};

/// Of each row, the first that iced can draw.
const FILES: [&[&str]; 7] = [
    &["Roboto-Regular.ttf"],
    // Later versions have one Roboto with every weight.
    &["Roboto-Bold.ttf"],
    // Emoji only as pictures: iced cannot draw the newer kind, which would hide the symbols of the fonts below.
    &["NotoColorEmojiLegacy.ttf", "NotoColorEmoji.ttf"],
    &["NotoColorEmojiFlags.ttf"],
    &["NotoSansSymbols-Regular-Subsetted.ttf"],
    &["NotoSansSymbols-Regular-Subsetted2.ttf"],
    &["DroidSansMono.ttf"],
];

static FONTS: OnceLock<Vec<Mmap>> = OnceLock::new();

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    let fonts = FONTS.get_or_init(|| {
        let usual = FILES.iter().filter_map(|row| {
            row.iter().find_map(|name| {
                map(name).filter(|font| !name.contains("Emoji") || has_pictures(font))
            })
        });
        let scripts = std::fs::read_dir("/system/fonts").into_iter().flatten();
        let scripts = scripts
            .flatten()
            .filter_map(|file| file.file_name().into_string().ok())
            .filter(|name| draws_a_script(name))
            .filter_map(|name| map(&name));
        usual.chain(scripts).collect()
    });
    fonts.iter().map(|font| Cow::Borrowed(&font[..])).collect()
}

fn map(name: &str) -> Option<Mmap> {
    let file = std::fs::File::open(Path::new("/system/fonts").join(name)).ok()?;
    // SAFETY: Android's own files do not change while it runs.
    unsafe { Mmap::map(&file) }.ok()
}

fn draws_a_script(name: &str) -> bool {
    ["NotoSans", "NotoNaskhArabic"]
        .iter()
        .any(|family| name.starts_with(family))
        && ["-Regular.", "-VF."].iter().any(|kind| name.contains(kind))
        && !name.contains("Symbols")
}

/// Whether the font has a `CBDT` table.
fn has_pictures(font: &[u8]) -> bool {
    let count = font
        .get(4..6)
        .map_or(0, |count| u16::from_be_bytes([count[0], count[1]]));
    let tables = font.get(12..).unwrap_or_default().chunks_exact(16);
    tables
        .take(count.into())
        .any(|table| table.starts_with(b"CBDT"))
}

/// Gives the memory back that the fonts take, while the app is not seen. They are read again as text is drawn.
pub fn release() {
    for font in FONTS.get().into_iter().flatten() {
        // SAFETY: the pages are read-only and come from files that do not change.
        if let Err(error) = unsafe { font.unchecked_advise(UncheckedAdvice::DontNeed) } {
            eprintln!("scramble-ui: the fonts' memory: {error}");
        }
    }
}
