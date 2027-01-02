use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Mutex;

use super::file_uri::{file_uri, uri_path};
use crate::platform::dialogs::{answer_on_thread, dialog_proof, FileDialog, FolderPick};

/// "x11:<XID in hex>"; empty under Wayland, where tying the dialog to the window would need xdg-foreign.
static PARENT_WINDOW: Mutex<String> = Mutex::new(String::new());

pub(super) fn set_parent_window(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let parent = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => format!("x11:{:x}", h.window),
        Ok(RawWindowHandle::Xcb(h)) => format!("x11:{:x}", h.window.get()),
        _ => String::new(),
    };
    println!(
        "{}",
        serde_json::json!({"event": "portalParent", "parent": parent})
    );
    if let Ok(mut p) = PARENT_WINDOW.lock() {
        *p = parent;
    }
}

pub(crate) fn pick_folder(pick: FolderPick) -> Receiver<Option<PathBuf>> {
    answer_on_thread("folder dialog", move || {
        portal_dialog(PortalDialog::Folder(pick), "", dialog_proof())
            .into_iter()
            .next()
    })
}

pub(crate) fn file_dialog(kind: FileDialog, name: String) -> Receiver<Vec<PathBuf>> {
    answer_on_thread("file dialog", move || {
        portal_dialog(PortalDialog::File(kind), &name, dialog_proof())
    })
}

#[derive(Clone, Copy, Debug)]
enum PortalDialog {
    Folder(FolderPick),
    File(FileDialog),
}

impl PortalDialog {
    fn log_name(self) -> String {
        match self {
            PortalDialog::Folder(pick) => format!("{pick:?}Folder"),
            PortalDialog::File(kind) => format!("{kind:?}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct PortalSpec {
    save: bool,
    title: &'static str,
    /// (name, glob patterns)
    filters: Vec<(&'static str, Vec<&'static str>)>,
    multiple: bool,
    directory: bool,
    name: Option<String>,
}

/// Windows' titles and filters; a map's folder is picked by its Info.dat as on Windows (the portal picks files or
/// folders, not both).
fn portal_spec(dialog: PortalDialog, name: &str) -> PortalSpec {
    let open = |title: &'static str,
                filters: Vec<(&'static str, Vec<&'static str>)>,
                multiple: bool| PortalSpec {
        save: false,
        title,
        filters,
        multiple,
        directory: false,
        name: None,
    };
    let info = (
        "A map's folder (its Info.dat)",
        vec!["Info.dat", "info.dat"],
    );
    let all_files = ("All files", vec!["*"]);
    let kind = match dialog {
        PortalDialog::Folder(pick) => {
            return PortalSpec {
                save: false,
                title: pick.title(),
                filters: Vec::new(),
                multiple: false,
                directory: true,
                name: None,
            }
        }
        PortalDialog::File(kind) => kind,
    };
    match kind {
        FileDialog::ExportSettings => PortalSpec { save: true, title: "Export settings", filters: vec![("Settings (*.json)", vec!["*.json"])], multiple: false, directory: false, name: Some("web-replays-settings.json".into()) },
        FileDialog::ExportHsv => PortalSpec { save: true, title: "Export the hit score config", filters: vec![("HitScoreVisualizer config (*.json)", vec!["*.json"])], multiple: false, directory: false, name: Some(if name.is_empty() { "HitScoreVisualizerConfig.json".into() } else { name.to_owned() }) },
        FileDialog::ImportHsv => open("Import a hit score config", vec![("HitScoreVisualizer configs (*.json, *.hsv, *.hsvconfig)", vec!["*.json", "*.hsv", "*.hsvconfig"])], false),
        FileDialog::OpenPlaylist => open("Open a playlist", vec![("Playlists (*.bplist, *.bsorlist, *.json)", vec!["*.bplist", "*.bsorlist", "*.json"])], false),
        FileDialog::HitSound => open("Choose a hit sound", vec![("Sounds (*.mp3, *.wav, *.ogg)", vec!["*.mp3", "*.wav", "*.ogg"])], false),
        FileDialog::StartReplays => open("Open a replay, a map or a playlist", vec![("Replays, map zips, playlists (*.bsor, *.bsortemp, *.tarf, *.zip, *.bplist, *.bsorlist)", vec!["*.bsor", "*.bsortemp", "*.tarf", "*.zip", "*.bplist", "*.bsorlist"]), info], true),
        FileDialog::StartMaps => open("Open a map", vec![("Map zips (*.zip)", vec!["*.zip"]), info], true),
        FileDialog::OpenReplays => open("Open replay files (a .bsor or .tarf and its map's .zip)", vec![("Replays and maps (*.bsor, *.bsortemp, *.tarf, *.zip)", vec!["*.bsor", "*.bsortemp", "*.tarf", "*.zip"])], true),
        FileDialog::ImportSettings => open("Import settings", vec![("Settings (*.json)", vec!["*.json"])], false),
        FileDialog::EmoteImage => open("Choose an emote image", vec![("Images (*.png, *.gif, *.webp)", vec!["*.png", "*.gif", "*.webp"])], false),
        FileDialog::CustomSaber => open("Add a saber", vec![("Sabers (*.saber, *.saber2, *.whacker, *.qsaber)", vec!["*.saber", "*.saber2", "*.whacker", "*.qsaber"]), all_files], false),
        FileDialog::CustomNote => open("Add a note", vec![("Notes (*.bloq, *.cyoob, *.qbloq)", vec!["*.bloq", "*.cyoob", "*.qbloq"]), all_files], false),
        FileDialog::CustomWall => open("Add a wall", vec![("Walls (*.box, *.qwall)", vec!["*.box", "*.qwall"]), all_files], false),
        FileDialog::ReesaberPreset => open("Load a ReeSabers preset", vec![("ReeSabers presets (*.reesaber, *.json)", vec!["*.reesaber", "*.json"]), all_files], false),
    }
}

const DEST: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";

fn options<'a>(
    spec: &'a PortalSpec,
    token: &'a str,
) -> HashMap<&'static str, zbus::zvariant::Value<'a>> {
    use zbus::zvariant::Value;
    let mut o: HashMap<&'static str, Value<'a>> = HashMap::new();
    o.insert("handle_token", Value::from(token));
    o.insert("modal", Value::from(true));
    if spec.multiple {
        o.insert("multiple", Value::from(true));
    }
    if spec.directory {
        o.insert("directory", Value::from(true));
    }
    if !spec.filters.is_empty() {
        let filters: Vec<(String, Vec<(u32, String)>)> = spec
            .filters
            .iter()
            .map(|(n, globs)| {
                (
                    (*n).to_owned(),
                    globs.iter().map(|g| (0u32, (*g).to_owned())).collect(),
                )
            })
            .collect();
        o.insert("current_filter", Value::from(filters[0].clone()));
        o.insert("filters", Value::from(filters));
    }
    if let Some(n) = &spec.name {
        o.insert("current_name", Value::from(n.as_str()));
    }
    o
}

fn spec_json(method: &str, parent: &str, spec: &PortalSpec) -> serde_json::Value {
    serde_json::json!({"method": method, "parent": parent, "title": spec.title, "filters": spec.filters, "multiple": spec.multiple, "directory": spec.directory, "currentName": spec.name, "modal": true})
}

/// Blocks the caller's thread. `proof`: --dialog-proof's answer, logged and returned without a request, or
/// `portal:<s>`: the real dialog, closed by the app after s seconds.
fn portal_dialog(dialog: PortalDialog, name: &str, proof: Option<Vec<PathBuf>>) -> Vec<PathBuf> {
    let spec = portal_spec(dialog, name);
    let method = if spec.save { "SaveFile" } else { "OpenFile" };
    let parent = PARENT_WINDOW.lock().map(|p| p.clone()).unwrap_or_default();
    let dialog = dialog.log_name();
    let mut real_for = None;
    if let Some(answer) = proof {
        let secs = answer
            .first()
            .and_then(|p| p.to_str())
            .and_then(|s| s.strip_prefix("portal:"))
            .and_then(|s| s.parse::<f64>().ok());
        match secs {
            Some(s) => real_for = Some(s),
            None => {
                let uris: Vec<String> = answer.iter().map(|p| file_uri(p)).collect();
                let paths: Vec<PathBuf> = uris.iter().filter_map(|u| uri_path(u)).collect();
                println!(
                    "{}",
                    serde_json::json!({"event": "dialogProof", "dialog": dialog, "portal": spec_json(method, &parent, &spec), "shown": false, "uris": uris, "answer": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
                );
                return paths;
            }
        }
    }
    match portal_call(&spec, method, &parent, &dialog, real_for) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("file dialog ({dialog}): the desktop portal: {e}");
            println!(
                "{}",
                serde_json::json!({"event": "dialogPortal", "dialog": dialog, "error": e})
            );
            Vec::new()
        }
    }
}

fn portal_call(
    spec: &PortalSpec,
    method: &str,
    parent: &str,
    dialog: &str,
    close_after: Option<f64>,
) -> Result<Vec<PathBuf>, String> {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue};
    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let e = |e: zbus::Error| e.to_string();
    let conn = Connection::session().map_err(e)?;
    // the request's object path is known before the call, so its Response is subscribed to first
    let token = format!(
        "bsr{}_{}",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let unique = conn
        .unique_name()
        .map(|u| u.as_str().trim_start_matches(':').replace('.', "_"))
        .ok_or("no unique name")?;
    let expected = format!("{DESKTOP}/request/{unique}/{token}");
    let request = Proxy::new(
        &conn,
        DEST,
        expected.as_str(),
        "org.freedesktop.portal.Request",
    )
    .map_err(e)?;
    let mut responses = request.receive_signal("Response").map_err(e)?;
    let chooser =
        Proxy::new(&conn, DEST, DESKTOP, "org.freedesktop.portal.FileChooser").map_err(e)?;
    let opts = options(spec, &token);
    let at = std::time::Instant::now();
    let handle: OwnedObjectPath = chooser
        .call(method, &(parent, spec.title, opts))
        .map_err(e)?;
    println!(
        "{}",
        serde_json::json!({"event": "dialogPortal", "dialog": dialog, "method": method, "handle": handle.as_str(), "expected": handle.as_str() == expected, "portal": spec_json(method, parent, spec), "shown": true})
    );
    if let Some(secs) = close_after {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        let req = Proxy::new(
            &conn,
            DEST,
            handle.as_str(),
            "org.freedesktop.portal.Request",
        )
        .map_err(e)?;
        let closed: Result<(), zbus::Error> = req.call("Close", &());
        println!(
            "{}",
            serde_json::json!({"event": "dialogPortal", "dialog": dialog, "closed": closed.is_ok(), "error": closed.err().map(|x| x.to_string()), "afterMs": (at.elapsed().as_secs_f64() * 1000.0).round()})
        );
        return Ok(Vec::new());
    }
    let mut other;
    // an older portal names another request path
    let signals: &mut zbus::blocking::proxy::SignalIterator<'_> = if handle.as_str() == expected {
        &mut responses
    } else {
        let p = Proxy::new(
            &conn,
            DEST,
            handle.as_str(),
            "org.freedesktop.portal.Request",
        )
        .map_err(e)?;
        other = p.receive_signal("Response").map_err(e)?;
        &mut other
    };
    let msg = signals.next().ok_or("the portal's connection closed")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) =
        msg.body().deserialize().map_err(e)?;
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .unwrap_or_default();
    println!(
        "{}",
        serde_json::json!({"event": "dialogPortal", "dialog": dialog, "response": code, "uris": uris, "ms": (at.elapsed().as_secs_f64() * 1000.0).round()})
    );
    Ok(if code == 0 {
        uris.iter().filter_map(|u| uri_path(u)).collect()
    } else {
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_specs_as_the_dialogs() {
        use FileDialog as F;
        for k in [
            F::OpenReplays,
            F::ImportSettings,
            F::ExportSettings,
            F::ImportHsv,
            F::ExportHsv,
            F::OpenPlaylist,
            F::HitSound,
            F::StartReplays,
            F::StartMaps,
            F::CustomSaber,
            F::CustomNote,
            F::CustomWall,
            F::ReesaberPreset,
        ] {
            let s = portal_spec(PortalDialog::File(k), "");
            assert!(
                !s.title.is_empty() && !s.filters.is_empty() && !s.directory,
                "{k:?}"
            );
            assert_eq!(
                s.save,
                matches!(k, F::ExportSettings | F::ExportHsv),
                "{k:?}"
            );
            assert_eq!(s.name.is_some(), s.save, "{k:?}");
        }
        let start = portal_spec(PortalDialog::File(F::StartReplays), "");
        assert!(start.multiple && start.filters[1].1.contains(&"Info.dat"));
        assert!(portal_spec(PortalDialog::Folder(FolderPick::Maps), "").directory);
        assert_eq!(
            portal_spec(PortalDialog::File(F::ExportHsv), "Mine.json")
                .name
                .as_deref(),
            Some("Mine.json")
        );
    }
}
