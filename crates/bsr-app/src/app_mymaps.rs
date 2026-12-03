//! My maps on the start page's Maps tab (web/maps-folder.js): CustomLevels is read once per run (again after a new
//! pick), CustomWIPLevels each time it shows.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

use bsr_shell::json::Json;
use serde_json::json;

use super::App;
use crate::load::{PreviewMap, Source};
use crate::mymaps::{self, Listing, MapCard, Pick};

pub const SOURCE_KEY: &str = "bsr.startMapSource";
pub const KIND_KEY: &str = "bsr.mapsKind";
/// {"levels": path, "wip": path}: the page keeps the folder handles in IndexedDB.
pub const FOLDERS_KEY: &str = "mapsFolders";

#[derive(Default)]
pub(super) struct MyMaps {
    /// (CustomLevels, CustomWIPLevels)
    dirs: [Option<PathBuf>; 2],
    /// "pick", "game" or "".
    from: &'static str,
    resolved: bool,
    lists: [Option<Listing>; 2],
    rx: [Option<Receiver<Result<Vec<MapCard>, String>>>; 2],
    pub covers: Arc<HashMap<PathBuf, Option<Arc<Vec<u8>>>>>,
    cover_reqs: Vec<(u64, PathBuf)>,
    /// The open folder dialog.
    picking: Option<Receiver<Option<PathBuf>>>,
}

#[derive(Clone, Debug, Default)]
pub struct MyMapsView {
    /// The viewer's maps, else the trending list.
    pub local: bool,
    pub wip: bool,
    /// None: none found or picked.
    pub folder: Option<String>,
    pub from: &'static str,
    pub list: Option<Listing>,
    pub covers: Arc<HashMap<PathBuf, Option<Arc<Vec<u8>>>>>,
}

impl App {
    fn maps_wip(&self) -> bool {
        self.store.text(KIND_KEY).as_deref() == Some("wip")
    }

    pub(super) fn maps_local(&self) -> bool {
        self.store.text(SOURCE_KEY).as_deref() == Some("local")
    }

    /// --maps-folder, else the kept pick, else the game install's.
    fn resolve_maps(&mut self) {
        if self.my_maps.resolved {
            return;
        }
        self.my_maps.resolved = true;
        let kept = self.store.get(FOLDERS_KEY).cloned();
        let path = |k: &str| {
            kept.as_ref()
                .and_then(|j| j.get(k))
                .and_then(Json::as_str)
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
        };
        if let Some(dir) = self.opts.maps_folder.clone() {
            self.set_maps_pick(&dir, false);
            return;
        }
        if path("levels").is_some() || path("wip").is_some() {
            self.my_maps.dirs = [path("levels"), path("wip")];
            self.my_maps.from = "pick";
            return;
        }
        if let Some(game) = mymaps::find_game() {
            if let Pick::Levels(l, w) = mymaps::classify(&game) {
                self.my_maps.dirs = [l, w];
                self.my_maps.from = "game";
            }
        }
    }

    /// One map opens at once; levels folders become My maps'.
    fn set_maps_pick(&mut self, dir: &std::path::Path, keep: bool) {
        match mymaps::classify(dir) {
            Pick::Map(m) => self.open_query(
                Source::preview(PreviewMap::Folder(m)),
                &bsr_shell::query::Params::default(),
            ),
            Pick::Levels(l, w) => {
                let wip_only = l.is_none() && w.is_some();
                self.my_maps.dirs = [l.clone(), w.clone()];
                self.my_maps.from = "pick";
                self.my_maps.lists = [None, None];
                self.my_maps.rx = [None, None];
                if keep {
                    let s = |p: &Option<PathBuf>| {
                        p.as_ref()
                            .map_or(Json::Null, |p| Json::str(&p.display().to_string()))
                    };
                    self.store.set(
                        FOLDERS_KEY,
                        Json::Obj(vec![("levels".into(), s(&l)), ("wip".into(), s(&w))]),
                    );
                }
                if wip_only {
                    self.store.set(KIND_KEY, Json::str("wip"));
                }
                self.event("mapsFolder", json!({"levels": l.map(|p| p.display().to_string()), "wip": w.map(|p| p.display().to_string())}));
            }
        }
    }

    /// The shown kind's list; `fresh` re-reads CustomWIPLevels.
    pub fn want_my_maps(&mut self, fresh: bool) {
        self.resolve_maps();
        let k = self.maps_wip() as usize;
        let Some(dir) = self.my_maps.dirs[k].clone() else {
            return;
        };
        let reading = self.my_maps.rx[k].is_some();
        if reading || (self.my_maps.lists[k].is_some() && !(fresh && k == 1)) {
            return;
        }
        self.my_maps.lists[k] = Some(Listing::Reading);
        self.my_maps.rx[k] = Some(mymaps::spawn_read(dir));
    }

    pub fn set_maps_local(&mut self, on: bool) {
        self.store
            .set(SOURCE_KEY, Json::str(if on { "local" } else { "trending" }));
        if on {
            self.want_my_maps(true);
        }
    }

    pub fn set_maps_wip(&mut self, on: bool) {
        self.store
            .set(KIND_KEY, Json::str(if on { "wip" } else { "levels" }));
        self.want_my_maps(true);
    }

    pub fn pick_maps_folder(&mut self) {
        if self.my_maps.picking.is_none() {
            self.my_maps.picking = Some(crate::platform::pick_folder());
        }
    }

    /// Read once, when its card is drawn.
    pub fn want_cover(&mut self, path: PathBuf) {
        if self.my_maps.covers.contains_key(&path) {
            return;
        }
        Arc::make_mut(&mut self.my_maps.covers).insert(path.clone(), None);
        let r = self.net.file(&path, false);
        self.my_maps.cover_reqs.push((r, path));
    }

    pub(super) fn cover_reply(&mut self, reply: &crate::net::Reply) -> bool {
        let Some(k) = self
            .my_maps
            .cover_reqs
            .iter()
            .position(|(r, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, path) = self.my_maps.cover_reqs.remove(k);
        if let Ok(b) = &reply.result {
            Arc::make_mut(&mut self.my_maps.covers).insert(path, Some(Arc::new(b.clone())));
        }
        true
    }

    pub(super) fn pump_my_maps(&mut self) {
        for k in 0..2 {
            if let Some(rx) = &self.my_maps.rx[k] {
                if let Ok(r) = rx.try_recv() {
                    self.my_maps.rx[k] = None;
                    let n = r.as_ref().map_or(0, Vec::len);
                    self.my_maps.lists[k] = Some(match r {
                        Ok(cards) => Listing::Ready(Arc::new(cards)),
                        Err(e) => Listing::Failed(e),
                    });
                    self.event("myMaps", json!({"wip": k == 1, "maps": n}));
                }
            }
        }
        if let Some(rx) = &self.my_maps.picking {
            match rx.try_recv() {
                Ok(dir) => {
                    self.my_maps.picking = None;
                    if let Some(d) = dir {
                        self.set_maps_pick(&d, true);
                        self.want_my_maps(true);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.my_maps.picking = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// --ui-script mymap:<n>: the shown list's `n`-th card, as a click on it.
    pub fn open_my_map(&mut self, n: usize) -> bool {
        let k = self.maps_wip() as usize;
        let Some(Listing::Ready(cards)) = &self.my_maps.lists[k] else {
            return false;
        };
        let Some(dir) = cards.get(n).map(|c| c.dir.clone()) else {
            return false;
        };
        self.event("myMapOpen", json!({"dir": dir.display().to_string()}));
        self.open_query(
            Source::preview(PreviewMap::Folder(dir)),
            &bsr_shell::query::Params::default(),
        );
        true
    }

    /// The Files tab's "Clear selection": back to the game install's folders, if found.
    pub fn clear_maps_folder(&mut self) {
        self.store.set(FOLDERS_KEY, Json::Null);
        self.my_maps.dirs = [None, None];
        self.my_maps.from = "";
        self.my_maps.resolved = false;
        self.my_maps.lists = [None, None];
        self.my_maps.rx = [None, None];
        self.resolve_maps();
        self.event(
            "mapsFolder",
            json!({"cleared": true, "from": self.my_maps.from}),
        );
    }

    /// The file dialogs' answers.
    pub(super) fn files_chosen(&mut self, kind: crate::platform::FileDialog, paths: Vec<PathBuf>) {
        use crate::platform::FileDialog as F;
        self.event("files", json!({"kind": format!("{kind:?}"), "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()}));
        // A cancel matters here: without a stored sound it goes back to the choice before.
        if kind == F::HitSound {
            self.hit_sound_chosen(paths.first());
            return;
        }
        if paths.is_empty() {
            return;
        }
        match kind {
            F::OpenReplays | F::StartReplays | F::StartMaps => {
                self.open_files(&paths);
            }
            F::ImportSettings => match std::fs::read_to_string(&paths[0])
                .map_err(|e| e.to_string())
                .and_then(|t| {
                    self.settings
                        .import_text(&t, self.opts.wide)
                        .map(str::to_owned)
                }) {
                Ok(msg) => {
                    let calls = self.applier.changed(&self.settings, None);
                    self.dispatch(calls);
                    self.notify(&msg, "file-import");
                }
                Err(e) => self.notify(&e, "file-import"),
            },
            F::ExportSettings => match std::fs::write(&paths[0], self.settings.export_text()) {
                Ok(()) => self.notify("Settings exported", "file-export"),
                Err(e) => self.notify(&format!("Export: {e}"), "file-export"),
            },
            F::ImportHsv | F::ExportHsv => self.hsv_files(kind, &paths),
            F::OpenPlaylist => self.playlist_open_file(&paths[0], false),
            F::HitSound => {}
        }
    }

    /// hitsoundName is written without listeners, hitSound (base64) through its listener, which decodes it. A cancel
    /// with no stored sound while Custom is chosen goes back to the choice before.
    pub(super) fn hit_sound_chosen(&mut self, path: Option<&PathBuf>) {
        let stored = self
            .settings
            .get("hitSound")
            .and_then(Json::as_str)
            .is_some_and(|b| !b.is_empty());
        let Some(path) = path else {
            if !stored && self.settings.is("hitSoundChoice", "custom") {
                let back = self
                    .hit_sound_previous
                    .clone()
                    .unwrap_or_else(|| "click".into());
                self.event("hitSoundCancel", json!({"back": back}));
                self.set("hitSoundChoice", Json::str(&back));
            }
            return;
        };
        match std::fs::read(path) {
            Ok(bytes) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.event("hitSoundFile", json!({"name": name, "bytes": bytes.len()}));
                self.settings.write("hitsoundName", Json::str(&name));
                self.set("hitSound", Json::str(&crate::app::base64_encode(&bytes)));
            }
            Err(e) => self.notify(
                &format!("The hit sound file can't be read ({e})"),
                "file-import",
            ),
        }
    }

    /// Files opened together: a .bsor (or .bsortemp) with or without its map's zip; else a playlist; else a map's zip;
    /// else a map's folder or its Info.dat. False when nothing opened.
    pub fn open_files(&mut self, files: &[PathBuf]) -> bool {
        let ext = |p: &PathBuf, e: &str| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| x.eq_ignore_ascii_case(e))
        };
        let bsor = files.iter().find(|p| ext(p, "bsor") || ext(p, "bsortemp"));
        let zip = files.iter().find(|p| ext(p, "zip"));
        let bplist = files
            .iter()
            .find(|p| ext(p, "bplist") || ext(p, "bsorlist"));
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
        let s = |p: &PathBuf| p.display().to_string();
        let source = match (bsor, zip, bplist, folder) {
            (Some(b), Some(z), _, _) => Source::Files {
                map: s(z),
                bsor: s(b),
            },
            (Some(b), None, _, _) => Source::Link(s(b)),
            (None, _, Some(p), _) => {
                let p = p.clone();
                self.playlist_open_file(&p, false);
                return true;
            }
            (None, Some(z), None, _) => Source::preview(PreviewMap::Zip(s(z))),
            (None, None, None, Some(d)) => Source::preview(PreviewMap::Folder(d)),
            _ => {
                self.notify(
                    "Drop a .bsor replay, a map .zip or a .bplist / .bsorlist playlist",
                    "folder-open",
                );
                return false;
            }
        };
        self.open_query(source, &bsr_shell::query::Params::default());
        true
    }

    /// My maps' CustomLevels, searched first for a map by its hash, and the hash cache beside the settings (none with
    /// --no-save).
    pub(super) fn custom_levels_lookup(&mut self) -> (Option<PathBuf>, Option<PathBuf>) {
        self.resolve_maps();
        let dir = self.my_maps.dirs[0].clone().filter(|d| d.is_dir());
        let cache = if self.opts.no_save {
            None
        } else {
            self.settings_path
                .as_ref()
                .and_then(|p| p.parent())
                .map(|d| d.join("local-hashes.json"))
        };
        (dir, cache)
    }

    /// A newer read replaces one still running.
    pub fn refresh_my_maps(&mut self) {
        self.resolve_maps();
        let k = self.maps_wip() as usize;
        let Some(dir) = self.my_maps.dirs[k].clone() else {
            return;
        };
        self.my_maps.lists[k] = Some(Listing::Reading);
        self.my_maps.rx[k] = Some(mymaps::spawn_read(dir));
        self.event("myMapsRefresh", json!({"wip": k == 1}));
    }

    pub(super) fn my_maps_view(&self) -> MyMapsView {
        let k = self.maps_wip() as usize;
        MyMapsView {
            local: self.maps_local(),
            wip: k == 1,
            folder: self.my_maps.dirs[k]
                .as_ref()
                .map(|p| p.display().to_string()),
            from: self.my_maps.from,
            list: self.my_maps.lists[k].clone(),
            covers: self.my_maps.covers.clone(),
        }
    }
}
