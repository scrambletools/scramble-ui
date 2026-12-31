//! macOS and Windows, through rfd.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rfd::AsyncFileDialog;

use super::{ANY, Dialog, File, Result, Saved, lock, on_disk};

/// Else the first dialog begins where the app was started from.
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

pub async fn files(dialog: Dialog, several: bool) -> Result<Vec<File>> {
    let shown = shown(&dialog);
    let chosen = if several {
        shown.pick_files().await.unwrap_or_default()
    } else {
        shown.pick_file().await.into_iter().collect()
    };
    let paths = chosen.iter().map(|file| file.path().to_path_buf());
    let paths: Vec<_> = paths.collect();
    if let Some(folder) = paths.first().and_then(|path| path.parent()) {
        remember(folder);
    }
    Ok(paths.into_iter().map(on_disk).collect())
}

pub async fn folder(dialog: Dialog) -> Result<Option<PathBuf>> {
    let chosen = shown(&dialog).pick_folder().await;
    Ok(chosen.map(|folder| folder.path().to_path_buf()))
}

pub async fn save(dialog: Dialog, name: String) -> Result<Option<Saved>> {
    let chosen = shown(&dialog).set_file_name(name).save_file().await;
    Ok(chosen.map(|file| {
        let path = file.path().to_path_buf();
        if let Some(folder) = path.parent() {
            remember(folder);
        }
        Saved {
            file: on_disk(path),
            menus: Dialog::unchanged(dialog.menus),
        }
    }))
}

fn remember(folder: &Path) {
    *lock(&LAST) = Some(folder.to_path_buf());
}

fn shown(dialog: &Dialog) -> AsyncFileDialog {
    let mut shown = AsyncFileDialog::new().set_title(&dialog.title);
    let is_there = |folder: &PathBuf| folder.is_dir();
    let start = dialog.folder.clone().filter(is_there);
    let documents = || Some(crate::folders::user_home()?.join("Documents"));
    let start = start
        .or_else(|| lock(&LAST).clone().filter(is_there))
        .or_else(|| documents().filter(is_there));
    if let Some(start) = start {
        shown = shown.set_directory(start);
    }
    // A Mac has one list for all kinds, and no word for any file.
    let any = |extensions: &[String]| extensions.iter().any(|extension| extension == ANY);
    if cfg!(target_os = "macos") && dialog.kinds.iter().any(|kind| any(&kind.extensions)) {
        return shown;
    }
    dialog.kinds.iter().fold(shown, |shown, kind| {
        shown.add_filter(&kind.name, &kind.extensions)
    })
}
