//! My maps on the start page's Maps tab: CustomLevels is read once per run (again after a new pick), CustomWIPLevels
//! each time it shows.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use bsr_shell_core::json::Json;
use serde_json::json;

use super::App;
use crate::background::Task;
use crate::load::{PreviewMap, Source};
use crate::local_maps::listing::{self, Listing, MapCard, Pick};

/// state.json: "local" (the viewer's maps) or "trending".
const SOURCE_KEY: &str = "bsr.startMapSource";
/// state.json: "wip" or "levels".
const KIND_KEY: &str = "bsr.mapsKind";
/// {"levels": path, "wip": path}.
const FOLDERS_KEY: &str = "mapsFolders";
const LEVELS: usize = 0;
const WIP: usize = 1;

/// Where My maps' folders came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FolderOrigin {
    #[default]
    None,
    Pick,
    Game,
}

impl FolderOrigin {
    fn id(self) -> &'static str {
        match self {
            FolderOrigin::None => "",
            FolderOrigin::Pick => "pick",
            FolderOrigin::Game => "game",
        }
    }
}

type Covers = Arc<HashMap<PathBuf, Option<Arc<Vec<u8>>>>>;
type Reading = Task<Result<Vec<MapCard>, String>>;

#[derive(Default)]
pub(super) struct MyMaps {
    /// (CustomLevels, CustomWIPLevels)
    dirs: [Option<PathBuf>; 2],
    from: FolderOrigin,
    resolved: bool,
    lists: [Option<Listing>; 2],
    reads: [Option<Reading>; 2],
    covers: Covers,
    cover_requests: Vec<(u64, PathBuf)>,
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
    pub from: FolderOrigin,
    pub list: Option<Listing>,
    pub covers: Covers,
}

impl App {
    /// The shown kind: LEVELS or WIP.
    fn maps_kind(&self) -> usize {
        if self.store.text(KIND_KEY).as_deref() == Some("wip") {
            WIP
        } else {
            LEVELS
        }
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
            self.my_maps.from = FolderOrigin::Pick;
            return;
        }
        if let Some(game) = crate::platform::find_game_install() {
            if let Pick::Levels(levels, wip) = listing::classify(&game) {
                self.my_maps.dirs = [levels, wip];
                self.my_maps.from = FolderOrigin::Game;
            }
        }
    }

    /// One map opens at once; levels folders become My maps'.
    fn set_maps_pick(&mut self, dir: &Path, keep: bool) {
        match listing::classify(dir) {
            Pick::Map(map) => self.open_query(
                Source::preview(PreviewMap::Folder(map)),
                &bsr_shell_core::query::Params::default(),
            ),
            Pick::Levels(levels, wip) => {
                let wip_only = levels.is_none() && wip.is_some();
                self.my_maps.dirs = [levels.clone(), wip.clone()];
                self.my_maps.from = FolderOrigin::Pick;
                self.my_maps.lists = [None, None];
                self.my_maps.reads = [None, None];
                if keep {
                    let text = |p: &Option<PathBuf>| {
                        p.as_ref()
                            .map_or(Json::Null, |p| Json::str(&p.display().to_string()))
                    };
                    self.store.set(
                        FOLDERS_KEY,
                        Json::Obj(vec![
                            ("levels".into(), text(&levels)),
                            ("wip".into(), text(&wip)),
                        ]),
                    );
                }
                if wip_only {
                    self.store.set(KIND_KEY, Json::str("wip"));
                }
                self.event("mapsFolder", json!({"levels": levels.map(|p| p.display().to_string()), "wip": wip.map(|p| p.display().to_string())}));
            }
        }
    }

    /// The shown kind's list; `fresh` re-reads CustomWIPLevels.
    pub(super) fn want_my_maps(&mut self, fresh: bool) {
        self.resolve_maps();
        let kind = self.maps_kind();
        let Some(dir) = self.my_maps.dirs[kind].clone() else {
            return;
        };
        let reading = self.my_maps.reads[kind].is_some();
        if reading || (self.my_maps.lists[kind].is_some() && !(fresh && kind == WIP)) {
            return;
        }
        self.my_maps.lists[kind] = Some(Listing::Reading);
        self.my_maps.reads[kind] = Some(listing::spawn_read(dir));
    }

    pub(super) fn set_maps_local(&mut self, on: bool) {
        self.store
            .set(SOURCE_KEY, Json::str(if on { "local" } else { "trending" }));
        if on {
            self.want_my_maps(true);
        }
    }

    pub(super) fn set_maps_wip(&mut self, on: bool) {
        self.store
            .set(KIND_KEY, Json::str(if on { "wip" } else { "levels" }));
        self.want_my_maps(true);
    }

    pub(super) fn pick_maps_folder(&mut self) {
        if self.my_maps.picking.is_none() {
            self.my_maps.picking = Some(crate::platform::pick_folder(
                crate::platform::FolderPick::Maps,
            ));
        }
    }

    /// Read once, when its card is drawn.
    pub(super) fn want_cover(&mut self, path: PathBuf) {
        if self.my_maps.covers.contains_key(&path) {
            return;
        }
        Arc::make_mut(&mut self.my_maps.covers).insert(path.clone(), None);
        let request = self.net.file(&path, false);
        self.my_maps.cover_requests.push((request, path));
    }

    pub(super) fn cover_reply(&mut self, reply: &crate::net::Reply) -> bool {
        let Some(k) = self
            .my_maps
            .cover_requests
            .iter()
            .position(|(r, _)| *r == reply.id)
        else {
            return false;
        };
        let (_, path) = self.my_maps.cover_requests.remove(k);
        if let Ok(bytes) = &reply.result {
            Arc::make_mut(&mut self.my_maps.covers).insert(path, Some(Arc::new(bytes.clone())));
        }
        true
    }

    pub(super) fn pump_my_maps(&mut self) {
        for kind in [LEVELS, WIP] {
            let Some(done) = self.my_maps.reads[kind].as_mut().and_then(Task::poll) else {
                continue;
            };
            self.my_maps.reads[kind] = None;
            let Some(result) = done else {
                continue;
            };
            let maps = result.as_ref().map_or(0, Vec::len);
            self.my_maps.lists[kind] = Some(match result {
                Ok(cards) => Listing::Ready(Arc::new(cards)),
                Err(e) => Listing::Failed(e),
            });
            self.event("myMaps", json!({"wip": kind == WIP, "maps": maps}));
        }
        if let Some(picking) = &self.my_maps.picking {
            match picking.try_recv() {
                Ok(dir) => {
                    self.my_maps.picking = None;
                    if let Some(dir) = dir {
                        self.set_maps_pick(&dir, true);
                        self.want_my_maps(true);
                    }
                }
                Err(TryRecvError::Disconnected) => self.my_maps.picking = None,
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    /// --ui-script mymap:<n>: the shown list's `n`-th card, as a click on it.
    pub fn open_my_map(&mut self, n: usize) -> bool {
        let kind = self.maps_kind();
        let Some(Listing::Ready(cards)) = &self.my_maps.lists[kind] else {
            return false;
        };
        let Some(dir) = cards.get(n).map(|c| c.dir.clone()) else {
            return false;
        };
        self.event("myMapOpen", json!({"dir": dir.display().to_string()}));
        self.open_query(
            Source::preview(PreviewMap::Folder(dir)),
            &bsr_shell_core::query::Params::default(),
        );
        true
    }

    /// The Files tab's "Clear selection": back to the game install's folders, if found.
    pub(super) fn clear_maps_folder(&mut self) {
        self.store.set(FOLDERS_KEY, Json::Null);
        self.my_maps.dirs = [None, None];
        self.my_maps.from = FolderOrigin::None;
        self.my_maps.resolved = false;
        self.my_maps.lists = [None, None];
        self.my_maps.reads = [None, None];
        self.resolve_maps();
        self.event(
            "mapsFolder",
            json!({"cleared": true, "from": self.my_maps.from.id()}),
        );
    }

    /// My maps' CustomLevels, searched first for a map by its hash, and the hash cache beside the settings (none with
    /// --no-save).
    pub(super) fn custom_levels_lookup(&mut self) -> (Option<PathBuf>, Option<PathBuf>) {
        self.resolve_maps();
        let dir = self.my_maps.dirs[LEVELS].clone().filter(|d| d.is_dir());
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
    pub(super) fn refresh_my_maps(&mut self) {
        self.resolve_maps();
        let kind = self.maps_kind();
        let Some(dir) = self.my_maps.dirs[kind].clone() else {
            return;
        };
        self.my_maps.lists[kind] = Some(Listing::Reading);
        self.my_maps.reads[kind] = Some(listing::spawn_read(dir));
        self.event("myMapsRefresh", json!({"wip": kind == WIP}));
    }

    pub(super) fn my_maps_view(&self) -> MyMapsView {
        let kind = self.maps_kind();
        MyMapsView {
            local: self.maps_local(),
            wip: kind == WIP,
            folder: self.my_maps.dirs[kind]
                .as_ref()
                .map(|p| p.display().to_string()),
            from: self.my_maps.from,
            list: self.my_maps.lists[kind].clone(),
            covers: self.my_maps.covers.clone(),
        }
    }
}
