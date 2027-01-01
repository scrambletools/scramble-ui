use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use futures_channel::oneshot;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, extern_class, msg_send,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_photos_ui::{
    PHPickerConfiguration, PHPickerConfigurationAssetRepresentationMode, PHPickerFilter,
    PHPickerResult, PHPickerViewControllerDelegate,
};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIApplication,
    UIDocumentPickerDelegate, UIDocumentPickerViewController, UIImage, UIPopoverArrowDirection,
    UIResponder, UIUserInterfaceStyle, UIViewController,
};
use objc2_uniform_type_identifiers::{
    UTType, UTTypeAudio, UTTypeFolder, UTTypeImage, UTTypeItem, UTTypeMovie, UTTypeText,
};

use super::file::{create_unused, safe_name};
use super::{ANY, Choice, Dialog, File, Kind, Library, Photos, Result, Saved, on_disk};

const NOT_SHOWN: &str = "the picker did not open";

pub async fn files(dialog: Dialog, several: bool) -> Result<Vec<File>> {
    let folder = dialog.folder;
    let paths = match dialog.library {
        Some(Library::Only(photos)) => from_library(photos, several).await?,
        Some(Library::Or(photos, choice)) => match which(choice, dialog.dark).await? {
            Some(From::Library) => from_library(photos, several).await?,
            Some(From::Files) => pick(Wanted::Files(dialog.kinds), several, folder).await?,
            None => Vec::new(),
        },
        None => pick(Wanted::Files(dialog.kinds), several, folder).await?,
    };
    Ok(paths.into_iter().map(on_disk).collect())
}

pub async fn folder(dialog: Dialog) -> Result<Option<PathBuf>> {
    let picked = pick(Wanted::Folder, false, dialog.folder).await?;
    Ok(picked.into_iter().next())
}

pub async fn save(dialog: Dialog, name: String) -> Result<Option<Saved>> {
    let documents = || Some(crate::folders::home()?.join("Documents"));
    let folder = dialog.folder.filter(|folder| folder.is_dir());
    let folder = folder.or_else(documents);
    let folder = folder.ok_or("the app has no folder")?;
    let made = std::fs::create_dir_all(&folder)
        .and_then(|()| create_unused(&folder, &safe_name(&name)))
        .map_err(|error| error.to_string())?;
    Ok(Some(Saved {
        file: on_disk(made.0),
        menus: Dialog::unchanged(dialog.menus),
    }))
}

pub fn save_png(file: &File, to: &Path) -> std::io::Result<()> {
    let path = NSString::from_str(&file.address());
    let png = UIImage::imageWithContentsOfFile(&path)
        .and_then(|picture| picture.png_representation())
        .ok_or_else(|| std::io::Error::other("the picture was not read"))?;
    std::fs::write(to, png.to_vec())
}

/// Shows something over what the app shows now. The answer comes to nothing where it cannot.
fn show(present: impl FnOnce(&UIViewController, MainThreadMarker) + Send + 'static) {
    DispatchQueue::main().exec_async(move || {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        #[allow(deprecated)]
        let windows = UIApplication::sharedApplication(main).windows();
        let mut front = windows
            .iter()
            .find_map(|window| window.rootViewController());
        while let Some(over) = front
            .as_ref()
            .and_then(|front| front.presentedViewController())
            .filter(|over| !over.isBeingDismissed())
        {
            front = Some(over);
        }
        if let Some(front) = front {
            present(&front, main);
        }
    });
}

type Answer<T> = RefCell<Option<oneshot::Sender<T>>>;

fn tell<T>(answer: &Answer<T>, what: T) {
    if let Some(answer) = answer.borrow_mut().take() {
        let _ = answer.send(what);
    }
}

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScrambleFilesPicked"]
    #[ivars = Answer<Vec<PathBuf>>]
    struct FilesPicked;

    // SAFETY: the protocol has no rules.
    unsafe impl NSObjectProtocol for FilesPicked {}

    // SAFETY: the methods have the signatures of the protocol.
    unsafe impl UIDocumentPickerDelegate for FilesPicked {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            tell(self.ivars(), urls.iter().filter_map(|url| lasting(&url)).collect());
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _: &UIDocumentPickerViewController) {
            tell(self.ivars(), Vec::new());
        }
    }
);

extern_class!(
    /// objc2-photos-ui has it for the Mac only.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[name = "PHPickerViewController"]
    struct LibraryPicker;
);

type Copy = oneshot::Receiver<PathBuf>;

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScramblePhotosPicked"]
    #[ivars = Answer<Vec<Copy>>]
    struct PhotosPicked;

    // SAFETY: the protocol has no rules.
    unsafe impl NSObjectProtocol for PhotosPicked {}

    // SAFETY: its one method is below, as the crate has it for the Mac only.
    unsafe impl PHPickerViewControllerDelegate for PhotosPicked {}

    impl PhotosPicked {
        #[unsafe(method(picker:didFinishPicking:))]
        fn picked(&self, picker: &LibraryPicker, photos: &NSArray<PHPickerResult>) {
            picker.dismissViewControllerAnimated_completion(true, None);
            tell(self.ivars(), photos.iter().map(|photo| copy(&photo)).collect());
        }
    }
);

thread_local! {
    /// The pickers do not keep those they answer.
    static FILES: RefCell<Option<Retained<FilesPicked>>> = const { RefCell::new(None) };
    static PHOTOS: RefCell<Option<Retained<PhotosPicked>>> = const { RefCell::new(None) };
}

/// The app may read and write the file until it ends.
fn lasting(url: &NSURL) -> Option<PathBuf> {
    // SAFETY: the system gave the address. A no only says that it needs no leave.
    unsafe { url.startAccessingSecurityScopedResource() };
    url.path().map(|path| path.to_string().into())
}

enum Wanted {
    Files(Vec<Kind>),
    Folder,
}

async fn pick(wanted: Wanted, several: bool, folder: Option<PathBuf>) -> Result<Vec<PathBuf>> {
    let (answer, answered) = oneshot::channel();
    show(move |front, main| {
        let types = match wanted {
            // SAFETY: a constant of the system's.
            Wanted::Folder => vec![unsafe { UTTypeFolder }.retain()],
            Wanted::Files(kinds) => types(&kinds),
        };
        let picker = UIDocumentPickerViewController::initForOpeningContentTypes(
            UIDocumentPickerViewController::alloc(main),
            &NSArray::from_retained_slice(&types),
        );
        picker.setAllowsMultipleSelection(several);
        if let Some(folder) = folder {
            let folder = NSString::from_str(&folder.to_string_lossy());
            picker.setDirectoryURL(Some(&NSURL::fileURLWithPath(&folder)));
        }
        let picked = FilesPicked::alloc(main).set_ivars(RefCell::new(Some(answer)));
        // SAFETY: NSObject's plain initializer.
        let picked: Retained<FilesPicked> = unsafe { msg_send![super(picked), init] };
        picker.setDelegate(Some(ProtocolObject::from_ref(&*picked)));
        FILES.set(Some(picked));
        front.presentViewController_animated_completion(&picker, true, None);
    });
    answered.await.map_err(|_| NOT_SHOWN.to_owned())
}

fn types(kinds: &[Kind]) -> Vec<Retained<UTType>> {
    // SAFETY: constants of the system's.
    let (any, image, movie, audio, text) = unsafe {
        (
            UTTypeItem,
            UTTypeImage,
            UTTypeMovie,
            UTTypeAudio,
            UTTypeText,
        )
    };
    let mut types = Vec::new();
    for kind in kinds {
        for media_type in &kind.media_types {
            types.extend(match media_type.as_str() {
                "*/*" => Some(any.retain()),
                "image/*" => Some(image.retain()),
                "video/*" => Some(movie.retain()),
                "audio/*" => Some(audio.retain()),
                "text/*" => Some(text.retain()),
                other => UTType::typeWithMIMEType(&NSString::from_str(other)),
            });
        }
        for extension in &kind.extensions {
            types.extend(match extension.as_str() {
                ANY => Some(any.retain()),
                extension => UTType::typeWithFilenameExtension(&NSString::from_str(extension)),
            });
        }
    }
    if types.is_empty() {
        types.push(any.retain());
    }
    types
}

#[derive(Clone, Copy)]
enum From {
    Library,
    Files,
}

async fn which(words: Choice, dark: Option<bool>) -> Result<Option<From>> {
    let (answer, answered) = oneshot::channel();
    show(move |front, main| {
        let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
            None,
            None,
            UIAlertControllerStyle::ActionSheet,
            main,
        );
        if let Some(dark) = dark {
            sheet.setOverrideUserInterfaceStyle(if dark {
                UIUserInterfaceStyle::Dark
            } else {
                UIUserInterfaceStyle::Light
            });
        }
        let answer = Rc::new(RefCell::new(Some(answer)));
        for (words, style, from) in [
            (
                &words.photos,
                UIAlertActionStyle::Default,
                Some(From::Library),
            ),
            (&words.files, UIAlertActionStyle::Default, Some(From::Files)),
            (&words.cancel, UIAlertActionStyle::Cancel, None),
        ] {
            let answer = answer.clone();
            let chosen = RcBlock::new(move |_| tell(&answer, from));
            sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
                Some(&NSString::from_str(words)),
                style,
                Some(&chosen),
                main,
            ));
        }
        // An iPad ends an app that gives the sheet no place.
        if let (Some(popover), Some(view)) = (sheet.popoverPresentationController(), front.view()) {
            let size = view.bounds().size;
            popover.setSourceView(Some(&view));
            popover.setSourceRect(CGRect::new(
                CGPoint::new(size.width / 2.0, size.height / 2.0),
                CGSize::new(1.0, 1.0),
            ));
            popover.setPermittedArrowDirections(UIPopoverArrowDirection::empty());
        }
        front.presentViewController_animated_completion(&sheet, true, None);
    });
    answered.await.map_err(|_| NOT_SHOWN.to_owned())
}

async fn from_library(photos: Photos, several: bool) -> Result<Vec<PathBuf>> {
    let (answer, answered) = oneshot::channel();
    show(move |front, main| {
        let picked = PhotosPicked::alloc(main).set_ivars(RefCell::new(Some(answer)));
        // SAFETY: plain setters and the initializers that the classes document.
        let (picked, picker): (Retained<PhotosPicked>, Retained<LibraryPicker>) = unsafe {
            let picked: Retained<PhotosPicked> = msg_send![super(picked), init];
            let wanted = PHPickerConfiguration::new();
            match photos {
                Photos::Pictures => wanted.setFilter(Some(&PHPickerFilter::imagesFilter())),
                Photos::Videos => wanted.setFilter(Some(&PHPickerFilter::videosFilter())),
                Photos::Both => {}
            }
            wanted.setSelectionLimit(if several { 0 } else { 1 });
            // Else the system may take long to turn a video into an older kind.
            wanted.setPreferredAssetRepresentationMode(
                PHPickerConfigurationAssetRepresentationMode::Current,
            );
            let picker = msg_send![LibraryPicker::alloc(main), initWithConfiguration: &*wanted];
            let _: () = msg_send![&picker, setDelegate: &*picked];
            (picked, picker)
        };
        PHOTOS.set(Some(picked));
        front.presentViewController_animated_completion(&picker, true, None);
    });
    let copies = answered.await.map_err(|_| NOT_SHOWN.to_owned())?;
    let several = !copies.is_empty();
    let mut paths = Vec::new();
    for copy in copies {
        paths.extend(copy.await.ok());
    }
    if several && paths.is_empty() {
        return Err("the photo library did not give the file".to_owned());
    }
    Ok(paths)
}

/// The system deletes its file once the block returns, so it is moved first.
fn copy(photo: &PHPickerResult) -> Copy {
    let (done, copied) = oneshot::channel();
    let done = Mutex::new(Some(done));
    let block = RcBlock::new(move |url: *mut NSURL, _| {
        // SAFETY: the address, if there is one, lasts through the call.
        let path = unsafe { url.as_ref() }.and_then(NSURL::path);
        if let Some(path) = path.and_then(|path| keep(Path::new(&path.to_string())))
            && let Some(done) = super::lock(&done).take()
        {
            let _ = done.send(path);
        }
    });
    // SAFETY: the block holds only what any thread may have, and the types are the system's.
    unsafe {
        let provider = photo.itemProvider();
        let movie = UTTypeMovie.identifier();
        let kind = if provider.hasItemConformingToTypeIdentifier(&movie) {
            movie
        } else {
            UTTypeImage.identifier()
        };
        provider.loadFileRepresentationForTypeIdentifier_completionHandler(&kind, &block);
    }
    copied
}

fn keep(from: &Path) -> Option<PathBuf> {
    let folder = super::copies();
    std::fs::create_dir_all(&folder).ok()?;
    let name = safe_name(&from.file_name()?.to_string_lossy());
    let (to, _) = create_unused(&folder, &name).ok()?;
    std::fs::rename(from, &to)
        .or_else(|_| std::fs::copy(from, &to).map(drop))
        .ok()?;
    Some(to)
}

/// What other apps open with this one. An app with scramble-ui calls `mobile::start` instead.
pub mod scene {
    use objc2::ClassType;
    use objc2_foundation::{NSSet, NSUserActivity, NSUserActivityTypeBrowsingWeb};
    use objc2_ui_kit::{
        UIOpenURLContext, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession,
        UIWindowSceneDelegate,
    };

    use super::*;

    define_class!(
        // SAFETY: UIResponder has no rules for its subclasses, and this has no Drop.
        #[unsafe(super(UIResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "ScrambleScene"]
        struct Scene;

        // SAFETY: the protocol has no rules.
        unsafe impl NSObjectProtocol for Scene {}

        // SAFETY: the methods have the signatures of the protocol.
        unsafe impl UISceneDelegate for Scene {
            #[unsafe(method(scene:willConnectToSession:options:))]
            fn connects(
                &self,
                _: &UIScene,
                _: &UISceneSession,
                options: &UISceneConnectionOptions,
            ) {
                // SAFETY: the property's own type, but null where nothing is opened.
                let opened: Option<Retained<NSSet<UIOpenURLContext>>> =
                    unsafe { msg_send![options, URLContexts] };
                if let Some(opened) = opened {
                    hand_over(&opened);
                }
                // SAFETY: as above.
                let went_on: Option<Retained<NSSet<NSUserActivity>>> =
                    unsafe { msg_send![options, userActivities] };
                for activity in went_on.iter().flatten() {
                    go_on(&activity);
                }
            }

            #[unsafe(method(scene:openURLContexts:))]
            fn opens(&self, _: &UIScene, opened: &NSSet<UIOpenURLContext>) {
                hand_over(opened);
            }

            #[unsafe(method(scene:continueUserActivity:))]
            fn goes_on(&self, _: &UIScene, activity: &NSUserActivity) {
                go_on(activity);
            }
        }

        // SAFETY: as above.
        unsafe impl UIWindowSceneDelegate for Scene {}
    );

    fn hand_over(opened: &NSSet<UIOpenURLContext>) {
        let files = opened.iter().filter_map(|context| {
            let url = context.URL();
            if url.isFileURL() {
                return lasting(&url).map(on_disk);
            }
            link(&url)
        });
        let files: Vec<_> = files.collect();
        if !files.is_empty() {
            super::super::hand_over(files);
        }
    }

    /// A page of the web that iOS opens with the app instead of a browser.
    fn go_on(activity: &NSUserActivity) {
        // SAFETY: a constant of the system.
        if *activity.activityType() != *unsafe { NSUserActivityTypeBrowsingWeb } {
            return;
        }
        if let Some(link) = activity.webpageURL().and_then(|url| link(&url)) {
            super::super::hand_over(vec![link]);
        }
    }

    fn link(url: &NSURL) -> Option<File> {
        Some(File {
            path: url.absoluteString()?.to_string().into(),
            name: None,
            size: None,
            media_type: None,
        })
    }

    /// Call it first in `main`. Info.plist names `ScrambleScene` as the class of the scene's delegate, which iOS looks up as the app starts.
    pub fn start() {
        Scene::class();
    }
}
