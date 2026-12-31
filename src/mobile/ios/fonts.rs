use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Mutex;

use iced::advanced::graphics::text::cosmic_text::fontdb::{
    Database, FaceInfo, ID, Language, Source, Stretch, Style, Weight,
};
use iced::advanced::graphics::text::font_system;
use objc2_core_foundation::{CFRange, CFString, CFURL};
use objc2_core_text::{CTFont, CTFontUIFontType, kCTFontURLAttribute};

use crate::mobile::lock;

/// cosmic-text looks these names up by script on iOS, as on Linux.
const SCRIPTS: [(&str, &str); 24] = [
    ("Noto Sans Arabic", "ع"),
    ("Noto Sans Armenian", "Ա"),
    ("Noto Sans Bengali", "অ"),
    ("Noto Sans CJK KR", "한"),
    ("Noto Sans Devanagari", "अ"),
    ("Noto Sans Ethiopic", "አ"),
    ("Noto Sans Georgian", "ა"),
    ("Noto Sans Gujarati", "અ"),
    ("Noto Sans Gurmukhi", "ਅ"),
    ("Noto Sans Hebrew", "א"),
    ("Noto Sans Kannada", "ಅ"),
    ("Noto Sans Khmer", "ក"),
    ("Noto Sans Lao", "ກ"),
    ("Noto Sans Malayalam", "അ"),
    ("Noto Sans Myanmar", "က"),
    ("Noto Sans Oriya", "ଅ"),
    ("Noto Sans Sinhala", "අ"),
    ("Noto Sans Tamil", "அ"),
    ("Noto Sans Telugu", "అ"),
    ("Noto Sans Thai", "ก"),
    ("Noto Serif Tibetan", "ཀ"),
    ("Noto Sans Symbols", "♪"),
    ("Noto Sans Symbols2", "★"),
    ("Noto Color Emoji", "😀"),
];

const HAN: [&str; 5] = [
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK HK",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
];

const WEIGHTS: [Weight; 3] = [Weight::NORMAL, Weight::MEDIUM, Weight::BOLD];

#[derive(Clone, Copy, PartialEq)]
enum Han {
    Simplified,
    Traditional,
    Japanese,
}

#[derive(Default)]
struct Added {
    scripts: bool,
    han: Vec<ID>,
}

static ADDED: Mutex<Added> = Mutex::new(Added {
    scripts: false,
    han: Vec::new(),
});

/// An iPhone's fonts for the text the app's own lack. They go to iced by themselves, so there are none to give it.
///
/// iOS has Chinese only in a format iced can't draw. An app that wants it puts `NotoSansSC-Regular.otf` and `NotoSansTC-Regular.otf` in a folder `fonts` beside its program.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    prefer_languages(&[]);
    Vec::new()
}

/// Chinese and Japanese write some of the same letters in their own ways. The first of `languages` that has one is shown.
pub fn prefer_languages(languages: &[String]) {
    let Ok(mut fonts) = font_system().write() else {
        return;
    };
    let database = fonts.raw().db_mut();
    let mut added = lock(&ADDED);
    for id in added.han.drain(..).rev() {
        database.remove_face(id);
    }
    for han in order(languages) {
        let faces = match han {
            Han::Simplified => carried("NotoSansSC-Regular.otf"),
            Han::Traditional => carried("NotoSansTC-Regular.otf"),
            Han::Japanese => system("あ", Some("ja")),
        };
        added.han.extend(add(database, &faces, &HAN));
    }
    if !std::mem::replace(&mut added.scripts, true) {
        // Medium text finds Roboto Flex only at a weight a face registers.
        for file in crate::font::files() {
            let mut own = Database::new();
            own.load_font_source(Source::Binary(std::sync::Arc::new(file)));
            for face in own.faces().filter(|face| face.weight == Weight::NORMAL) {
                database.push_face_info(FaceInfo {
                    weight: Weight::MEDIUM,
                    ..face.clone()
                });
            }
        }
        for (name, letter) in SCRIPTS {
            add(database, &system(letter, None), &[name]);
        }
    }
}

fn order(languages: &[String]) -> Vec<Han> {
    let asked = languages.iter().filter_map(|tag| {
        let mut parts = tag.split(['-', '_']);
        match parts.next()? {
            "ja" => Some(Han::Japanese),
            "zh" if parts.any(|part| matches!(part, "Hant" | "TW" | "HK" | "MO")) => {
                Some(Han::Traditional)
            }
            "zh" => Some(Han::Simplified),
            _ => None,
        }
    });
    let mut order = Vec::new();
    for han in asked.chain([Han::Simplified, Han::Traditional, Han::Japanese]) {
        if !order.contains(&han) {
            order.push(han);
        }
    }
    order
}

fn add(database: &mut Database, faces: &[FaceInfo], names: &[&str]) -> Vec<ID> {
    let mut ids = Vec::new();
    for weight in WEIGHTS {
        let Some(face) = faces
            .iter()
            .min_by_key(|face| face.weight.0.abs_diff(weight.0))
        else {
            continue;
        };
        ids.push(
            database.push_face_info(FaceInfo {
                families: names
                    .iter()
                    .map(|name| ((*name).to_owned(), Language::English_UnitedStates))
                    .collect(),
                style: Style::Normal,
                stretch: Stretch::Normal,
                weight,
                ..face.clone()
            }),
        );
    }
    ids
}

fn faces(path: PathBuf) -> Vec<FaceInfo> {
    let mut database = Database::new();
    database.load_font_source(Source::File(path));
    database.faces().cloned().collect()
}

fn carried(name: &str) -> Vec<FaceInfo> {
    let path = std::env::current_exe().ok().and_then(|path| {
        let path = path.parent()?.join("fonts").join(name);
        path.exists().then_some(path)
    });
    path.map(faces).unwrap_or_default()
}

fn system(letter: &str, language: Option<&str>) -> Vec<FaceInfo> {
    let letter = CFString::from_str(letter);
    let language = language.map(CFString::from_str);
    let range = CFRange {
        location: 0,
        length: letter.length(),
    };
    // SAFETY: the range is the string's own.
    let (name, url) = unsafe {
        let Some(font) =
            CTFont::new_ui_font_for_language(CTFontUIFontType::System, 16.0, language.as_deref())
        else {
            return Vec::new();
        };
        let font = font.for_string(&letter, range);
        (
            font.post_script_name().to_string(),
            font.attribute(kCTFontURLAttribute),
        )
    };
    let path = url
        .and_then(|url| url.downcast::<CFURL>().ok())
        .and_then(|url| url.to_file_path());
    let mut faces = path.map(faces).unwrap_or_default();
    let family = faces
        .iter()
        .find(|face| face.post_script_name == name)
        .and_then(|face| face.families.first().cloned());
    if let Some(family) = family {
        faces.retain(|face| face.families.contains(&family));
    } else {
        eprintln!("scramble-ui: no font called {name}");
    }
    faces
}
