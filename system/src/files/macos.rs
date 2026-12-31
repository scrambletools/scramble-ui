//! AppKit's own panels, over the app's window if it has one. They remember where the last one ended.

use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use futures_channel::oneshot;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSModalResponse, NSModalResponseCancel, NSModalResponseOK, NSOpenPanel,
    NSSavePanel, NSWindow,
};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

use super::{ANY, Dialog, File, Kind, Result, Saved, on_disk};

pub async fn files(dialog: Dialog, several: bool) -> Result<Vec<File>> {
    let paths = ask(&dialog, move |main| {
        let panel = NSOpenPanel::openPanel(main);
        panel.setAllowsMultipleSelection(several);
        panel.into_super()
    });
    Ok(paths.await?.into_iter().map(on_disk).collect())
}

pub async fn folder(mut dialog: Dialog) -> Result<Option<PathBuf>> {
    dialog.kinds.clear();
    let paths = ask(&dialog, |main| {
        let panel = NSOpenPanel::openPanel(main);
        panel.setCanChooseFiles(false);
        panel.setCanChooseDirectories(true);
        panel.into_super()
    });
    Ok(paths.await?.into_iter().next())
}

pub async fn save(dialog: Dialog, name: String) -> Result<Option<Saved>> {
    let paths = ask(&dialog, move |main| {
        let panel = NSSavePanel::savePanel(main);
        panel.setNameFieldStringValue(&NSString::from_str(&name));
        panel
    });
    let path = paths.await?.into_iter().next();
    Ok(path.map(|path| Saved {
        file: on_disk(path),
        menus: Dialog::unchanged(dialog.menus),
    }))
}

async fn ask(
    dialog: &Dialog,
    panel: impl FnOnce(MainThreadMarker) -> Retained<NSSavePanel> + Send + 'static,
) -> Result<Vec<PathBuf>> {
    let (title, kinds) = (dialog.title.clone(), dialog.kinds.clone());
    let folder = dialog.folder.clone().filter(|folder| folder.is_dir());
    let (answer, answered) = oneshot::channel();
    DispatchQueue::main().exec_async(move || {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let panel = panel(main);
        // Over a window it has no title.
        panel.setMessage(Some(&NSString::from_str(&title)));
        panel.setCanCreateDirectories(true);
        if let Some(types) = types(&kinds) {
            panel.setAllowedContentTypes(&types);
        }
        if let Some(folder) = folder {
            let folder = NSString::from_str(&folder.to_string_lossy());
            panel.setDirectoryURL(Some(&NSURL::fileURLWithPath_isDirectory(&folder, true)));
        }
        let (answer, closed) = (Cell::new(Some(answer)), panel.clone());
        let closed = RcBlock::new(move |response: NSModalResponse| {
            let paths = match response {
                response if response == NSModalResponseOK => Ok(chosen(&closed)),
                response if response == NSModalResponseCancel => Ok(Vec::new()),
                _ => return drop(answer.take()),
            };
            if let Some(answer) = answer.take() {
                let _ = answer.send(paths);
            }
        });
        let app = NSApplication::sharedApplication(main);
        match front(&app) {
            Some(window) => panel.beginSheetModalForWindow_completionHandler(&window, &closed),
            None => {
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
                panel.beginWithCompletionHandler(&closed);
            }
        }
    });
    answered
        .await
        .unwrap_or_else(|_| Err("the dialog did not open".to_owned()))
}

/// The window that the person uses, which is none of a menu bar's icon.
fn front(app: &NSApplication) -> Option<Retained<NSWindow>> {
    let shown = |window: &Retained<NSWindow>| window.isVisible() && window.canBecomeMainWindow();
    app.mainWindow()
        .filter(shown)
        .or_else(|| app.windows().iter().find(shown))
}

fn chosen(panel: &NSSavePanel) -> Vec<PathBuf> {
    let addresses = match panel.downcast_ref::<NSOpenPanel>() {
        Some(panel) => panel.URLs().to_vec(),
        None => panel.URL().into_iter().collect(),
    };
    let paths = addresses.iter().filter_map(|address| address.path());
    paths.map(|path| path.to_string().into()).collect()
}

/// A Mac has one list for all kinds, and none for any file.
fn types(kinds: &[Kind]) -> Option<Retained<NSArray<UTType>>> {
    let extensions = || kinds.iter().flat_map(|kind| &kind.extensions);
    if extensions().any(|extension| extension == ANY) {
        return None;
    }
    let types: Vec<_> = extensions()
        .filter_map(|extension| UTType::typeWithFilenameExtension(&NSString::from_str(extension)))
        .collect();
    (!types.is_empty()).then(|| NSArray::from_retained_slice(&types))
}
