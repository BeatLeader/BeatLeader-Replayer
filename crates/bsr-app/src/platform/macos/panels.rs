use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::{NSArray, NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

use crate::platform::dialogs::{dialog_proof, panel_spec, FileDialog, FolderPick};

/// Modeless (beginWithCompletionHandler) on the main thread, the caller's.
pub(crate) fn file_dialog(kind: FileDialog, name: String) -> Receiver<Vec<PathBuf>> {
    let (tx, rx) = channel();
    file_panel(kind, &name, tx);
    rx
}

pub(crate) fn pick_folder(pick: FolderPick) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = channel();
    folder_panel(pick, tx);
    rx
}

fn url_paths(urls: &[Retained<NSURL>]) -> Vec<PathBuf> {
    urls.iter()
        .filter_map(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
        .collect()
}

fn file_urls(paths: &[PathBuf]) -> Vec<Retained<NSURL>> {
    paths
        .iter()
        .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy())))
        .collect()
}

/// --dialog-proof: the configured panel read back from the object itself, with the answer it is given.
fn log_panel(
    dialog: &str,
    kind: &str,
    panel: &NSSavePanel,
    open: Option<&NSOpenPanel>,
    answer: &[PathBuf],
) {
    let types: Vec<serde_json::Value> = panel
        .allowedContentTypes()
        .iter()
        .map(|t| {
            serde_json::json!([
                t.identifier().to_string(),
                t.preferredFilenameExtension().map(|e| e.to_string())
            ])
        })
        .collect();
    let mut event = serde_json::json!({"event": "dialogProof", "dialog": dialog, "kind": kind, "panel": if open.is_some() { "NSOpenPanel" } else { "NSSavePanel" }, "title": panel.title().to_string(), "message": panel.message().to_string(), "types": types, "shown": false, "answer": answer.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()});
    match open {
        Some(o) => {
            event["files"] = o.canChooseFiles().into();
            event["dirs"] = o.canChooseDirectories().into();
            event["multiple"] = o.allowsMultipleSelection().into();
        }
        None => event["name"] = panel.nameFieldStringValue().to_string().into(),
    }
    println!("{event}");
}

fn file_panel(kind: FileDialog, name: &str, tx: Sender<Vec<PathBuf>>) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = tx.send(Vec::new());
        return;
    };
    let spec = panel_spec(kind, name);
    let open = (!spec.save).then(|| NSOpenPanel::openPanel(mtm));
    let panel: Retained<NSSavePanel> = match &open {
        Some(o) => Retained::into_super(o.clone()),
        None => NSSavePanel::savePanel(mtm),
    };
    panel.setTitle(Some(&NSString::from_str(spec.title)));
    panel.setMessage(Some(&NSString::from_str(spec.message)));
    // the types first, with the folder type where folders are chosen (else canChooseDirectories reads back false)
    let mut types: Vec<Retained<UTType>> = spec
        .types
        .iter()
        .filter_map(|e| UTType::typeWithFilenameExtension(&NSString::from_str(e)))
        .collect();
    if spec.dirs {
        types.extend(UTType::typeWithIdentifier(&NSString::from_str(
            "public.folder",
        )));
    }
    panel.setAllowedContentTypes(&NSArray::from_retained_slice(&types));
    if let Some(o) = &open {
        o.setCanChooseFiles(spec.files);
        o.setCanChooseDirectories(spec.dirs);
        o.setAllowsMultipleSelection(spec.multiple);
    }
    if let Some(n) = &spec.name {
        panel.setNameFieldStringValue(&NSString::from_str(n));
    }
    if let Some(answer) = dialog_proof() {
        log_panel(
            "file",
            &format!("{kind:?}"),
            &panel,
            open.as_deref(),
            &answer,
        );
        let _ = tx.send(url_paths(&file_urls(&answer)));
        return;
    }
    let tx = Mutex::new(Some(tx));
    let answered = panel.clone();
    let handler = RcBlock::new(move |response: NSModalResponse| {
        let urls: Vec<Retained<NSURL>> = if response != NSModalResponseOK {
            Vec::new()
        } else if let Some(o) = &open {
            o.URLs().to_vec()
        } else {
            answered.URL().into_iter().collect()
        };
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(url_paths(&urls));
        }
    });
    panel.beginWithCompletionHandler(&handler);
}

fn folder_panel(pick: FolderPick, tx: Sender<Option<PathBuf>>) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = tx.send(None);
        return;
    };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(pick.title())));
    if let Some(answer) = dialog_proof() {
        log_panel(
            "folder",
            &format!("{pick:?}Folder"),
            &panel,
            Some(&panel),
            &answer,
        );
        let _ = tx.send(url_paths(&file_urls(&answer)).into_iter().next());
        return;
    }
    let tx = Mutex::new(Some(tx));
    let answered = panel.clone();
    let handler = RcBlock::new(move |response: NSModalResponse| {
        let path = (response == NSModalResponseOK)
            .then(|| answered.URLs().firstObject())
            .flatten()
            .and_then(|url| url.path())
            .map(|p| PathBuf::from(p.to_string()));
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(path);
        }
    });
    panel.beginWithCompletionHandler(&handler);
}
