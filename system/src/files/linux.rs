//! Through the desktop's portal, which also remembers where the last dialog ended.

use std::path::{Path, PathBuf};

use ashpd::desktop::file_chooser::{
    Choice, FileFilter, OpenFileRequest, SaveFileRequest, SelectedFiles,
};
use ashpd::zbus::block_on;

use super::{ANY, Dialog, File, Kind, Result, Saved, on_disk, path_of};

const NO_ANSWER: &str = "the desktop did not answer";

pub async fn files(dialog: Dialog, several: bool) -> Result<Vec<File>> {
    let paths = ask(dialog, move |request| request.multiple(several)).await?;
    Ok(paths.into_iter().map(on_disk).collect())
}

pub async fn folder(dialog: Dialog) -> Result<Option<PathBuf>> {
    let paths = ask(dialog, |request| request.directory(true)).await?;
    Ok(paths.into_iter().next())
}

async fn ask(
    dialog: Dialog,
    how: impl FnOnce(OpenFileRequest) -> OpenFileRequest + Send + 'static,
) -> Result<Vec<PathBuf>> {
    let asked = crate::apart(move || {
        let request = SelectedFiles::open_file()
            .title(dialog.title.as_str())
            .modal(true)
            .current_folder::<&Path>(start(&dialog))
            .map_err(|error| error.to_string())?;
        let filters: Vec<_> = dialog.kinds.iter().map(filter).collect();
        let request = how(request
            .current_filter(filters.first().cloned())
            .filters(filters));
        let chosen = answer(block_on(async { request.send().await?.response() }))?;
        Ok(chosen.map(|chosen| paths(&chosen)).unwrap_or_default())
    });
    asked.await.unwrap_or_else(|| Err(NO_ANSWER.to_owned()))
}

pub async fn save(dialog: Dialog, name: String) -> Result<Option<Saved>> {
    let asked = crate::apart(move || {
        let menus = dialog.menus.iter().map(|menu| {
            let choice = Choice::new(&menu.id, &menu.label, &menu.chosen);
            let options = menu.options.iter();
            options.fold(choice, |choice, (id, label)| choice.insert(id, label))
        });
        let request: SaveFileRequest = SelectedFiles::save_file()
            .title(dialog.title.as_str())
            .modal(true)
            .current_name(name.as_str())
            .current_folder::<&Path>(start(&dialog))
            .map_err(|error| error.to_string())?
            .choices(menus);
        let filters: Vec<_> = dialog.kinds.iter().map(filter).collect();
        let request = request
            .current_filter(filters.first().cloned())
            .filters(filters);
        let chosen = answer(block_on(async { request.send().await?.response() }))?;
        Ok(chosen.and_then(|chosen| {
            Some(Saved {
                file: on_disk(paths(&chosen).into_iter().next()?),
                menus: chosen.choices().to_vec(),
            })
        }))
    });
    asked.await.unwrap_or_else(|| Err(NO_ANSWER.to_owned()))
}

fn start(dialog: &Dialog) -> Option<&Path> {
    dialog.folder.as_deref().filter(|folder| folder.is_dir())
}

/// GTK's dialog reports Escape as another end than its Cancel button. Either way nothing is chosen.
fn answer(answered: ashpd::Result<SelectedFiles>) -> Result<Option<SelectedFiles>> {
    match answered {
        Ok(chosen) => Ok(Some(chosen)),
        Err(ashpd::Error::Response(_)) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn paths(chosen: &SelectedFiles) -> Vec<PathBuf> {
    let addresses = chosen.uris().iter();
    addresses
        .filter_map(|address| path_of(address.as_str()))
        .collect()
}

fn filter(kind: &Kind) -> FileFilter {
    let filter = FileFilter::new(&kind.name);
    let filter = kind
        .media_types
        .iter()
        .fold(filter, |filter, kind| filter.mimetype(kind));
    kind.extensions
        .iter()
        .fold(filter, |filter, extension| match extension.as_str() {
            ANY => filter.glob(ANY),
            extension => filter
                .glob(&format!("*.{extension}"))
                .glob(&format!("*.{}", extension.to_ascii_uppercase())),
        })
}
