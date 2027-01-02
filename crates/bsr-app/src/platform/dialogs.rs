use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileDialog {
    OpenReplays,
    ImportSettings,
    ExportSettings,
    ImportHsv,
    ExportHsv,
    OpenPlaylist,
    HitSound,
    /// A map's folder is chosen by its Info.dat.
    StartReplays,
    StartMaps,
    /// A live chat emote's image.
    EmoteImage,
    CustomSaber,
    CustomNote,
    CustomWall,
    /// A ReeSabers preset for the viewer's own setup.
    ReesaberPreset,
}

/// What a folder dialog chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FolderPick {
    Maps,
    Videos,
}

impl FolderPick {
    #[cfg_attr(target_os = "ios", allow(dead_code))]
    pub(crate) fn title(self) -> &'static str {
        match self {
            FolderPick::Maps => "A map's folder, CustomLevels or CustomWIPLevels",
            FolderPick::Videos => "The folder for rendered videos",
        }
    }
}

/// --dialog-proof: no dialog is shown; each one is configured as for real, logged as a "dialogProof" event and
/// answered with the next queued answer (none left: a cancel).
pub(crate) static DIALOG_PROOF: Mutex<Option<VecDeque<Vec<PathBuf>>>> = Mutex::new(None);

pub(super) fn dialog_proof() -> Option<Vec<PathBuf>> {
    DIALOG_PROOF
        .lock()
        .ok()
        .and_then(|mut proof| proof.as_mut().map(|q| q.pop_front().unwrap_or_default()))
}

/// Runs a blocking dialog (it has its own message loop) on a thread of its own.
#[cfg(any(windows, target_os = "linux"))]
pub(super) fn answer_on_thread<T: Send + 'static>(
    thread_name: &str,
    dialog: impl FnOnce() -> T + Send + 'static,
) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name(thread_name.into())
        .spawn(move || {
            let _ = tx.send(dialog());
        });
    rx
}

/// A dialog as Apple's panels and pickers take it: the same titles and types as Windows' dialogs, but a map's folder is
/// picked as a folder (the panels filter by type, not by name).
#[cfg(any(target_vendor = "apple", test))]
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PanelSpec {
    pub(super) save: bool,
    pub(super) title: &'static str,
    pub(super) message: &'static str,
    pub(super) types: &'static [&'static str],
    pub(super) dirs: bool,
    pub(super) files: bool,
    pub(super) multiple: bool,
    pub(super) name: Option<String>,
}

#[cfg(any(target_vendor = "apple", test))]
pub(super) fn panel_spec(kind: FileDialog, name: &str) -> PanelSpec {
    let open = |title: &'static str,
                message: &'static str,
                types: &'static [&'static str],
                dirs: bool,
                multiple: bool| PanelSpec {
        save: false,
        title,
        message,
        types,
        dirs,
        files: true,
        multiple,
        name: None,
    };
    match kind {
        FileDialog::ExportSettings => PanelSpec { save: true, title: "Export settings", message: "Settings (.json)", types: &["json"], dirs: false, files: true, multiple: false, name: Some("web-replays-settings.json".into()) },
        FileDialog::ExportHsv => PanelSpec { save: true, title: "Export the hit score config", message: "HitScoreVisualizer config (.json)", types: &["json"], dirs: false, files: true, multiple: false, name: Some(if name.is_empty() { "HitScoreVisualizerConfig.json".into() } else { name.to_owned() }) },
        FileDialog::ImportHsv => open("Import a hit score config", "HitScoreVisualizer configs (.json, .hsv, .hsvconfig)", &["json", "hsv", "hsvconfig"], false, false),
        FileDialog::OpenPlaylist => open("Open a playlist", "Playlists (.bplist, .bsorlist, .json)", &["bplist", "bsorlist", "json"], false, false),
        FileDialog::HitSound => open("Choose a hit sound", "Sounds (.mp3, .wav, .ogg)", &["mp3", "wav", "ogg"], false, false),
        FileDialog::StartReplays => open("Open a replay, a map or a playlist", "Replays, map zips, playlists (.bsor, .bsortemp, .tarf, .zip, .bplist, .bsorlist), or a map's folder", &["bsor", "bsortemp", "tarf", "zip", "bplist", "bsorlist", "dat"], true, true),
        FileDialog::StartMaps => open("Open a map", "Map zips (.zip), or a map's folder", &["zip", "dat"], true, true),
        FileDialog::OpenReplays => open("Open replay files (a .bsor or .tarf and its map's .zip)", "Replays and maps (.bsor, .bsortemp, .tarf, .zip)", &["bsor", "bsortemp", "tarf", "zip"], false, true),
        FileDialog::ImportSettings => open("Import settings", "Settings (.json)", &["json"], false, false),
        FileDialog::EmoteImage => open("Choose an emote image", "Images (.png, .gif, .webp)", &["png", "gif", "webp"], false, false),
        FileDialog::CustomSaber => open("Add a saber", "Sabers (.saber, .saber2, .whacker, .qsaber)", crate::app::custom_models::ModelKind::Saber.extensions(), false, false),
        FileDialog::CustomNote => open("Add a note", "Notes (.bloq, .cyoob, .qbloq)", crate::app::custom_models::ModelKind::Note.extensions(), false, false),
        FileDialog::CustomWall => open("Add a wall", "Walls (.box, .qwall)", crate::app::custom_models::ModelKind::Wall.extensions(), false, false),
        FileDialog::ReesaberPreset => open("Load a ReeSabers preset", "ReeSabers presets (.reesaber, .json)", &["reesaber", "json"], false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_as_the_dialogs() {
        use FileDialog as F;
        let all = [
            F::OpenReplays,
            F::ImportSettings,
            F::ExportSettings,
            F::ImportHsv,
            F::ExportHsv,
            F::OpenPlaylist,
            F::HitSound,
            F::StartReplays,
            F::StartMaps,
            F::EmoteImage,
            F::CustomSaber,
            F::CustomNote,
            F::CustomWall,
            F::ReesaberPreset,
        ];
        for k in all {
            let s = panel_spec(k, "");
            assert!(
                !s.title.is_empty() && !s.message.is_empty() && !s.types.is_empty() && s.files,
                "{k:?}"
            );
            assert_eq!(
                s.save,
                matches!(k, F::ExportSettings | F::ExportHsv),
                "{k:?}"
            );
            assert_eq!(s.name.is_some(), s.save, "{k:?}");
        }
        let start = panel_spec(F::StartReplays, "");
        assert!(
            start.dirs
                && start.multiple
                && ["bsor", "bsortemp", "tarf", "zip", "bplist", "bsorlist"]
                    .iter()
                    .all(|t| start.types.contains(t))
        );
        assert!(panel_spec(F::StartMaps, "").dirs);
        assert_eq!(panel_spec(F::HitSound, "").types, &["mp3", "wav", "ogg"]);
        assert_eq!(
            panel_spec(F::ExportHsv, "Mine.json").name.as_deref(),
            Some("Mine.json")
        );
        assert_eq!(
            panel_spec(F::ExportSettings, "").name.as_deref(),
            Some("web-replays-settings.json")
        );
    }
}
