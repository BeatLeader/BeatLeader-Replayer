use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use windows::core::{w, Interface, HSTRING, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};

use crate::platform::dialogs::{answer_on_thread, dialog_proof, FileDialog, FolderPick};

type Paths = windows::core::Result<Vec<PathBuf>>;

pub(crate) fn pick_folder(pick: FolderPick) -> Receiver<Option<PathBuf>> {
    answer_on_thread("folder dialog", move || folder_dialog(pick))
}

pub(crate) fn file_dialog(kind: FileDialog, name: String) -> Receiver<Vec<PathBuf>> {
    answer_on_thread("file dialog", move || run_file_dialog(kind, &name))
}

fn path_of(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the display name freed after copying
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path.map(PathBuf::from)
    }
}

fn filter(name: PCWSTR, spec: PCWSTR) -> COMDLG_FILTERSPEC {
    COMDLG_FILTERSPEC {
        pszName: name,
        pszSpec: spec,
    }
}

/// --dialog-proof's answer, with the configured dialog logged.
fn proof(title: PCWSTR, filters: &[COMDLG_FILTERSPEC], multiple: bool) -> Option<Vec<PathBuf>> {
    let answer = dialog_proof()?;
    // SAFETY: static, NUL-terminated strings
    let text = |s: PCWSTR| unsafe { s.to_string() }.unwrap_or_default();
    let types: Vec<[String; 2]> = filters
        .iter()
        .map(|f| [text(f.pszName), text(f.pszSpec)])
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "dialogProof", "dialog": "IFileDialog", "title": text(title), "types": types, "multiple": multiple, "shown": false, "answer": answer.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
    );
    Some(answer)
}

fn save(filter_name: PCWSTR, file: &str, title: PCWSTR) -> Paths {
    // SAFETY: COM objects on the caller's STA thread; the static strings live through the calls
    unsafe {
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
        let dialog: IFileDialog = dialog.cast()?;
        let filters = [filter(filter_name, w!("*.json"))];
        dialog.SetFileTypes(&filters)?;
        dialog.SetFileName(&HSTRING::from(file))?;
        dialog.SetDefaultExtension(w!("json"))?;
        dialog.SetTitle(title)?;
        if let Some(answer) = proof(title, &filters, false) {
            return Ok(answer);
        }
        dialog.Show(None)?;
        Ok(path_of(&dialog.GetResult()?).into_iter().collect())
    }
}

fn open(multiple: bool, filters: &[COMDLG_FILTERSPEC], title: PCWSTR) -> Paths {
    // SAFETY: COM objects on the caller's STA thread; the filters' static strings live through the calls
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        dialog.SetOptions(if multiple {
            options | FOS_ALLOWMULTISELECT
        } else {
            options
        })?;
        dialog.SetFileTypes(filters)?;
        dialog.SetTitle(title)?;
        if let Some(answer) = proof(title, filters, multiple) {
            return Ok(answer);
        }
        dialog.Show(None)?;
        let items = dialog.GetResults()?;
        let mut paths = Vec::new();
        for i in 0..items.GetCount()? {
            if let Some(path) = path_of(&items.GetItemAt(i)?) {
                paths.push(path);
            }
        }
        Ok(paths)
    }
}

fn run_file_dialog(kind: FileDialog, name: &str) -> Vec<PathBuf> {
    // SAFETY: COM on this thread (STA, as the dialogs want), released at the end
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return Vec::new();
        }
        let map_folder = filter(w!("A map's folder (its Info.dat)"), w!("Info.dat"));
        let all_files = filter(w!("All files (*.*)"), w!("*.*"));
        let result = match kind {
            FileDialog::ExportSettings => save(w!("Settings (*.json)"), "web-replays-settings.json", w!("Export settings")),
            FileDialog::ExportHsv => save(w!("HitScoreVisualizer config (*.json)"), if name.is_empty() { "HitScoreVisualizerConfig.json" } else { name }, w!("Export the hit score config")),
            FileDialog::ImportHsv => open(false, &[filter(w!("HitScoreVisualizer configs (*.json, *.hsv, *.hsvconfig)"), w!("*.json;*.hsv;*.hsvconfig"))], w!("Import a hit score config")),
            FileDialog::OpenPlaylist => open(false, &[filter(w!("Playlists (*.bplist, *.bsorlist, *.json)"), w!("*.bplist;*.bsorlist;*.json"))], w!("Open a playlist")),
            FileDialog::HitSound => open(false, &[filter(w!("Sounds (*.mp3, *.wav, *.ogg)"), w!("*.mp3;*.wav;*.ogg"))], w!("Choose a hit sound")),
            FileDialog::ImportSettings => open(false, &[filter(w!("Settings (*.json)"), w!("*.json"))], w!("Import settings")),
            FileDialog::EmoteImage => open(false, &[filter(w!("Images (*.png, *.gif, *.webp)"), w!("*.png;*.gif;*.webp"))], w!("Choose an emote image")),
            FileDialog::CustomSaber => open(false, &[filter(w!("Sabers (*.saber, *.saber2, *.whacker, *.qsaber)"), w!("*.saber;*.saber2;*.whacker;*.qsaber")), all_files], w!("Add a saber")),
            FileDialog::CustomNote => open(false, &[filter(w!("Notes (*.bloq, *.cyoob, *.qbloq)"), w!("*.bloq;*.cyoob;*.qbloq")), all_files], w!("Add a note")),
            FileDialog::CustomWall => open(false, &[filter(w!("Walls (*.box, *.qwall)"), w!("*.box;*.qwall")), all_files], w!("Add a wall")),
            FileDialog::ReesaberPreset => open(false, &[filter(w!("ReeSabers presets (*.reesaber, *.json)"), w!("*.reesaber;*.json")), all_files], w!("Load a ReeSabers preset")),
            FileDialog::OpenReplays => open(true, &[filter(w!("Replays and maps (*.bsor, *.bsortemp, *.tarf, *.zip)"), w!("*.bsor;*.bsortemp;*.tarf;*.zip"))], w!("Open replay files (a .bsor or .tarf and its map's .zip)")),
            FileDialog::StartReplays => open(true, &[filter(w!("Replays, map zips, playlists (*.bsor, *.bsortemp, *.tarf, *.zip, *.bplist, *.bsorlist)"), w!("*.bsor;*.bsortemp;*.tarf;*.zip;*.bplist;*.bsorlist")), map_folder], w!("Open a replay, a map or a playlist")),
            FileDialog::StartMaps => open(true, &[filter(w!("Map zips (*.zip)"), w!("*.zip")), map_folder], w!("Open a map")),
        };
        CoUninitialize();
        result.unwrap_or_default()
    }
}

fn folder_dialog(pick: FolderPick) -> Option<PathBuf> {
    // SAFETY: COM on this thread (STA, as the dialog wants), released at the end
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return None;
        }
        let result = (|| -> windows::core::Result<PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            let title = HSTRING::from(pick.title());
            dialog.SetTitle(&title)?;
            if let Some(answer) = proof(PCWSTR(title.as_ptr()), &[], false) {
                return answer
                    .into_iter()
                    .next()
                    .ok_or_else(windows::core::Error::empty);
            }
            dialog.Show(None)?;
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().map_err(|_| windows::core::Error::empty());
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(PathBuf::from(path?))
        })();
        CoUninitialize();
        result.ok()
    }
}
