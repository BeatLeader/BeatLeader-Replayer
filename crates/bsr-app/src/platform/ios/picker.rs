use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, ClassType, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_ui_kit::{UIDocumentPickerDelegate, UIDocumentPickerViewController};
use objc2_uniform_type_identifiers::UTType;

use super::{opened_file, scene};
use crate::platform::dialogs::{dialog_proof, panel_spec, FileDialog, FolderPick};

const FOLDER_TYPE: &str = "public.folder";

thread_local! {
    /// The picker holds its delegate weakly.
    static PICKER: RefCell<Option<(Retained<PickerDelegate>, Sender<Vec<PathBuf>>)>> = const { RefCell::new(None) };
    static LAST_PICKER: RefCell<Option<Retained<UIDocumentPickerViewController>>> = const { RefCell::new(None) };
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BsrPickerDelegate"]
    struct PickerDelegate;

    unsafe impl NSObjectProtocol for PickerDelegate {}

    unsafe impl UIDocumentPickerDelegate for PickerDelegate {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _controller: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            let paths: Vec<PathBuf> = urls.iter().filter_map(|u| picked_path(&u)).collect();
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "picked": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
            );
            answer(paths);
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _controller: &UIDocumentPickerViewController) {
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "picked": [], "cancelled": true})
            );
            answer(Vec::new());
        }
    }
);

fn answer(paths: Vec<PathBuf>) {
    if let Some((_, tx)) = PICKER.with(|p| p.borrow_mut().take()) {
        let _ = tx.send(paths);
    }
}

/// A file is copied while its security scope is open (opened_file); a folder (a map's) keeps its scope open for the
/// session, as its files are read later by the load's threads.
fn picked_path(url: &NSURL) -> Option<PathBuf> {
    let path = PathBuf::from(url.path()?.to_string());
    if path.is_dir() || url.hasDirectoryPath() {
        // SAFETY: the folder's scope stays open (never stopped) while the app runs
        let scoped = unsafe { url.startAccessingSecurityScopedResource() };
        println!(
            "{}",
            serde_json::json!({"event": "pickedFolder", "path": path.display().to_string(), "scoped": scoped})
        );
        return Some(path);
    }
    opened_file(url)
}

fn folder_type() -> Option<Retained<UTType>> {
    UTType::typeWithIdentifier(&NSString::from_str(FOLDER_TYPE))
}

/// A save has no picker: the file goes into the app's Documents folder.
pub(crate) fn file_dialog(kind: FileDialog, name: String) -> Receiver<Vec<PathBuf>> {
    let (tx, rx) = channel();
    let spec = panel_spec(kind, &name);
    if spec.save {
        let documents = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Documents"));
        let path = documents.map(|d| d.join(spec.name.unwrap_or_else(|| "export.json".into())));
        println!(
            "{}",
            serde_json::json!({"event": "documentPicker", "kind": format!("{kind:?}"), "saveTo": path.as_ref().map(|p| p.display().to_string())})
        );
        let _ = tx.send(path.into_iter().collect());
        return rx;
    }
    let mut types: Vec<Retained<UTType>> = spec
        .types
        .iter()
        .filter(|extension| **extension != "dat")
        .filter_map(|extension| UTType::typeWithFilenameExtension(&NSString::from_str(extension)))
        .collect();
    if spec.dirs {
        types.extend(folder_type());
    }
    present_picker(&format!("{kind:?}"), types, spec.multiple, tx);
    rx
}

pub(crate) fn pick_folder(_pick: FolderPick) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = channel();
    let (paths_tx, paths_rx) = channel::<Vec<PathBuf>>();
    present_picker(
        "Folder",
        folder_type().into_iter().collect(),
        false,
        paths_tx,
    );
    let _ = std::thread::Builder::new()
        .name("folder picker".into())
        .spawn(move || {
            let _ = tx.send(paths_rx.recv().ok().and_then(|v| v.into_iter().next()));
        });
    rx
}

fn present_picker(
    kind: &str,
    types: Vec<Retained<UTType>>,
    multiple: bool,
    tx: Sender<Vec<PathBuf>>,
) {
    let Some(main_thread) = MainThreadMarker::new() else {
        let _ = tx.send(Vec::new());
        return;
    };
    let array = NSArray::from_retained_slice(&types);
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        main_thread.alloc(),
        &array,
        false,
    );
    picker.setAllowsMultipleSelection(multiple);
    // SAFETY: +new on the delegate's class (no ivars), on the main thread
    let delegate: Retained<PickerDelegate> = unsafe { msg_send![PickerDelegate::class(), new] };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let identifiers: Vec<String> = types.iter().map(|t| t.identifier().to_string()).collect();
    if let Some(answer) = dialog_proof() {
        println!(
            "{}",
            serde_json::json!({"event": "dialogProof", "dialog": kind, "picker": "UIDocumentPickerViewController", "types": identifiers, "multiple": picker.allowsMultipleSelection(), "shown": false, "answer": answer.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
        );
        let _ = tx.send(answer);
        LAST_PICKER.with(|p| *p.borrow_mut() = Some(picker));
        return;
    }
    PICKER.with(|p| *p.borrow_mut() = Some((delegate, tx)));
    match scene::window().and_then(|window| window.rootViewController()) {
        Some(root) => {
            root.presentViewController_animated_completion(&picker, true, None);
            println!(
                "{}",
                serde_json::json!({"event": "documentPicker", "kind": kind, "types": identifiers, "multiple": multiple, "shown": true})
            );
        }
        None => {
            eprintln!("document picker: no view controller to present it from");
            answer(Vec::new());
        }
    }
    LAST_PICKER.with(|p| *p.borrow_mut() = Some(picker));
}

/// As a cancel.
pub(crate) fn dismiss_picker() {
    if let Some(picker) = LAST_PICKER.with(|p| p.borrow_mut().take()) {
        picker.dismissViewControllerAnimated_completion(true, None);
        answer(Vec::new());
        println!(
            "{}",
            serde_json::json!({"event": "documentPicker", "dismissed": true})
        );
    }
}
