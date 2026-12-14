//! The file dialogs' answers and dropped or opened files.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::custom_models::ModelKind;
use super::App;
use crate::load::{PreviewMap, Source};
use crate::platform::FileDialog;
use crate::ui::Icon;

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case(extension))
}

impl App {
    pub(super) fn files_chosen(&mut self, kind: FileDialog, paths: Vec<PathBuf>) {
        self.event("files", json!({"kind": format!("{kind:?}"), "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()}));
        // A cancel matters here: without a stored sound it goes back to the choice before.
        if kind == FileDialog::HitSound {
            self.hit_sound_chosen(paths.first());
            return;
        }
        if paths.is_empty() {
            return;
        }
        match kind {
            FileDialog::OpenReplays | FileDialog::StartReplays | FileDialog::StartMaps => {
                self.open_files(&paths);
            }
            FileDialog::ImportSettings => self.import_settings(&paths[0]),
            FileDialog::ExportSettings => {
                match std::fs::write(&paths[0], self.settings.export_text()) {
                    Ok(()) => self.notify("Settings exported", Some(Icon::FileExport)),
                    Err(e) => self.notify(&format!("Export: {e}"), Some(Icon::FileExport)),
                }
            }
            FileDialog::ImportHsv | FileDialog::ExportHsv => self.hsv_files(kind, &paths),
            FileDialog::OpenPlaylist => self.playlist_open_file(&paths[0], false),
            FileDialog::EmoteImage => self.live_emote_file_chosen(paths.first()),
            FileDialog::CustomSaber => self.custom_upload(ModelKind::Saber, &paths[0]),
            FileDialog::CustomNote => self.custom_upload(ModelKind::Note, &paths[0]),
            FileDialog::CustomWall => self.custom_upload(ModelKind::Wall, &paths[0]),
            FileDialog::ReesaberPreset => self.reesabers_local_file(&paths[0]),
            FileDialog::HitSound => {}
        }
    }

    fn import_settings(&mut self, path: &Path) {
        let imported = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                self.settings
                    .import_text(&text, self.opts.device())
                    .map(str::to_owned)
            });
        match imported {
            Ok(message) => {
                let calls = self.applier.changed(&self.settings, None);
                self.dispatch(calls);
                self.notify(&message, Some(Icon::FileImport));
            }
            Err(e) => self.notify(&e, Some(Icon::FileImport)),
        }
    }

    /// Files opened together: a .bsor (or .bsortemp, or a .tarf recording) with or without its map's zip; else a
    /// playlist; else a map's zip; else a map's folder or its Info.dat. False when nothing opened.
    pub fn open_files(&mut self, files: &[PathBuf]) -> bool {
        let bsor = files.iter().find(|p| {
            has_extension(p, "bsor") || has_extension(p, "bsortemp") || has_extension(p, "tarf")
        });
        let zip = files.iter().find(|p| has_extension(p, "zip"));
        let bplist = files
            .iter()
            .find(|p| has_extension(p, "bplist") || has_extension(p, "bsorlist"));
        let folder = files.iter().find_map(|p| {
            if p.is_dir() {
                Some(p.clone())
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("Info.dat"))
            {
                p.parent().map(|d| d.to_owned())
            } else {
                None
            }
        });
        self.event("openFiles", json!({"files": files.len(), "bsor": bsor.is_some(), "zip": zip.is_some(), "bplist": bplist.is_some(), "folder": folder.as_ref().map(|f| f.display().to_string())}));
        let text = |p: &PathBuf| p.display().to_string();
        let source = match (bsor, zip, bplist, folder) {
            (Some(bsor), Some(zip), _, _) => Source::Files {
                map: text(zip),
                bsor: text(bsor),
            },
            (Some(bsor), None, _, _) => Source::Link(text(bsor)),
            (None, _, Some(playlist), _) => {
                let playlist = playlist.clone();
                self.playlist_open_file(&playlist, false);
                return true;
            }
            (None, Some(zip), None, _) => Source::preview(PreviewMap::Zip(text(zip))),
            (None, None, None, Some(dir)) => Source::preview(PreviewMap::Folder(dir)),
            _ => {
                self.notify(
                    "Drop a .bsor or .tarf replay, a map .zip or a .bplist / .bsorlist playlist",
                    Some(Icon::FolderOpen),
                );
                return false;
            }
        };
        self.open_query(source, &bsr_shell_core::query::Params::default());
        true
    }
}
