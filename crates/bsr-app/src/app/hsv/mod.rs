//! The Hit scores tab's configs (the pure parts in bsr_shell_hud::hsvedit): the viewer's own configs in the
//! hitScoreConfigs setting ({id, name, config, updated, from}), selected as "local:<id>"; imports, exports, deletes
//! with Undo, and the replay's cuts for the editor's histograms.

mod import;
mod server;
mod stats;

pub(crate) use server::{ServerAction, ServerConfig, ServerView, SERVER_PREFIX};

use std::sync::Arc;

use bsr_shell_core::json::{obj_set, Json};
use bsr_shell_hud::hsv::Gameplay;
use bsr_shell_hud::hsvedit::choice::{self, CLASSIC, LOCAL_PREFIX};
use bsr_shell_hud::hsvedit::CutValue;
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use import::{ConfigRequest, ImportRequest};
use stats::Gather;

/// One good cut.
#[derive(Clone, Debug)]
pub struct Cut {
    pub gameplay: Option<Gameplay>,
    pub total: f64,
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub td: f64,
}

#[derive(Clone, Debug, Default)]
pub struct HsvStats {
    pub cuts: Vec<Cut>,
    pub misses: usize,
    pub bad: usize,
    pub bombs: usize,
}

impl HsvStats {
    /// A histogram's values: `value` of the cuts whose gameplay is in `cuts`.
    pub fn values(&self, cuts: &[Gameplay], value: CutValue) -> Vec<f64> {
        self.cuts
            .iter()
            .filter(|c| c.gameplay.is_some_and(|gameplay| cuts.contains(&gameplay)))
            .map(|c| match value {
                CutValue::Before => c.before,
                CutValue::Center => c.center,
                CutValue::After => c.after,
                CutValue::TimeDependence => c.td,
                CutValue::Total => c.total,
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub enum StatsView {
    /// No replay: a map preview, or nothing loaded.
    #[default]
    None,
    Pending,
    Ready(Arc<HsvStats>),
}

#[derive(Clone, Debug, Default)]
pub struct HsvView {
    /// (text, error, Undo follows); `serial` counts the messages.
    pub message: Option<(String, bool, bool)>,
    pub serial: u32,
    /// The last import succeeded: the import box closes.
    pub imported: bool,
    /// What plays, in words.
    pub active: String,
    /// The shared ?hsvConfig='s name, once loaded.
    pub shared: Option<String>,
    pub stats: StatsView,
    pub server: Arc<ServerView>,
}

/// A deleted config while its message shows.
struct Deleted {
    index: usize,
    config: Json,
    was_selected: bool,
}

/// A shared ?hsvConfig= once fetched.
#[derive(Clone)]
struct SharedConfig {
    id: String,
    name: String,
    config: Json,
}

#[derive(Default)]
pub(super) struct HsvState {
    message: Option<(String, bool, bool)>,
    serial: u32,
    imported: bool,
    undo: Option<Deleted>,
    imports: Vec<ImportRequest>,
    /// BeatLeader configs asked for: the shared one or the replay player's.
    config_requests: Vec<ConfigRequest>,
    shared: Option<SharedConfig>,
    gather: Gather,
    /// (name, JSON) waiting for the save dialog.
    export: Option<(String, Json)>,
    server: server::ServerState,
}

/// Whether a local config list entry is `id` ("local:<id>").
fn is_local(entry: &Json, id: &str) -> bool {
    choice::local_id(entry) == id
}

fn text_of(entry: &Json, key: &str) -> String {
    entry.get(key).map(Json::to_js_string).unwrap_or_default()
}

/// The time in ms in base 36 and four random base-36 digits.
fn random_id() -> String {
    let ms = wall_ms() as u64;
    let base36 = |mut n: u64, len: Option<usize>| {
        let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
        let mut s = Vec::new();
        loop {
            s.push(digits[(n % 36) as usize]);
            n /= 36;
            if n == 0 && len.is_none_or(|l| s.len() >= l) {
                break;
            }
        }
        s.reverse();
        String::from_utf8(s).unwrap_or_default()
    };
    format!(
        "{}{}",
        base36(ms, None),
        base36(fastrand::u64(..36u64.pow(4)), Some(4))
    )
}

fn wall_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64)
}

impl App {
    fn hsv_local(&self) -> Vec<Json> {
        self.settings
            .get(keys::HIT_SCORE_CONFIGS)
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default()
    }

    fn hsv_local_entry(&self, selected: &str) -> Option<Json> {
        self.hsv_local()
            .into_iter()
            .find(|entry| is_local(entry, selected))
    }

    fn hsv_selected(&self) -> String {
        choice::selected_id(self.settings.get(keys::HIT_SCORE_CONFIG))
    }

    fn hsv_show_message(&mut self, text: &str, error: bool, undo: bool) {
        self.hsv.message = Some((text.to_owned(), error, undo));
        self.hsv.serial += 1;
        if !undo {
            self.hsv.undo = None;
        }
        self.event("hsv", json!({"message": text, "error": error}));
    }

    pub(super) fn hsv_message(&mut self, text: &str, error: bool) {
        self.hsv_show_message(text, error, false);
    }

    fn hsv_save_local(&mut self, list: Vec<Json>) {
        self.set(keys::HIT_SCORE_CONFIGS, Json::Arr(list));
    }

    /// A new config of the viewer's own, selected.
    pub(super) fn hsv_add(&mut self, name: &str, config: Json, from: Option<String>) -> String {
        let id = random_id();
        let mut item = vec![
            ("id".into(), Json::str(&id)),
            ("name".into(), Json::Str(choice::local_name(name))),
            ("config".into(), config),
            ("updated".into(), Json::Num(wall_ms())),
        ];
        if let Some(from) = from {
            item.push(("from".into(), Json::Str(from)));
        }
        let mut list = self.hsv_local();
        list.push(Json::Obj(item));
        self.hsv_save_local(list);
        self.hsv_select(&choice::local_config_id(&id));
        id
    }

    pub(super) fn hsv_select(&mut self, id: &str) {
        self.set(keys::HIT_SCORE_CONFIG, Json::str(id));
        self.event("hsvSelect", json!({"id": id}));
    }

    /// The editor's change of a local config.
    pub(super) fn hsv_edit(&mut self, id: &str, config: Json) {
        if id.starts_with(SERVER_PREFIX) {
            return self.hsv_server_edit(id, config);
        }
        let mut list = self.hsv_local();
        let Some(item) = list.iter_mut().find(|x| is_local(x, id)) else {
            return;
        };
        if let Json::Obj(o) = item {
            obj_set(o, "config", config);
            obj_set(o, "updated", Json::Num(wall_ms()));
        }
        self.hsv_save_local(list);
    }

    pub(super) fn hsv_rename(&mut self, id: &str, name: &str) {
        let mut list = self.hsv_local();
        if let Some(Json::Obj(o)) = list.iter_mut().find(|x| is_local(x, id)) {
            obj_set(o, "name", Json::Str(choice::clip_name(name)));
        }
        self.hsv_save_local(list);
    }

    /// Deleted with Undo; a selected one gives way to the Classic look.
    pub(super) fn hsv_delete(&mut self, id: &str) {
        let mut list = self.hsv_local();
        let Some(index) = list.iter().position(|x| is_local(x, id)) else {
            return;
        };
        let config = list.remove(index);
        let was_selected = self.hsv_selected() == id;
        self.hsv_save_local(list);
        if was_selected {
            self.hsv_select(CLASSIC);
        }
        let name = text_of(&config, "name");
        self.hsv_show_message(&choice::deleted_message(&name), false, true);
        self.hsv.undo = Some(Deleted {
            index,
            config,
            was_selected,
        });
    }

    pub(super) fn hsv_undo(&mut self) {
        let Some(deleted) = self.hsv.undo.take() else {
            return;
        };
        let mut list = self.hsv_local();
        let id = text_of(&deleted.config, "id");
        let name = text_of(&deleted.config, "name");
        list.insert(deleted.index.min(list.len()), deleted.config);
        self.hsv_save_local(list);
        if deleted.was_selected {
            self.hsv_select(&choice::local_config_id(&id));
        }
        self.hsv_message(&choice::restored_message(&name), false);
    }

    /// The look that plays, in words.
    fn hsv_active(&self) -> String {
        let game_view = self.applier.game_view;
        match &self.overlay {
            Some(overlay) => overlay.playing(&self.settings, game_view).label,
            None => {
                let configs = Default::default();
                crate::overlay::playing(
                    &self.settings,
                    game_view,
                    [&None, &None],
                    false,
                    &[],
                    &configs,
                )
                .label
            }
        }
    }

    pub(super) fn hsv_view(&mut self) -> HsvView {
        let stats = match &self.hsv.gather {
            Gather::Done { serial, stats } if *serial == self.serial => {
                StatsView::Ready(stats.clone())
            }
            _ if self.has_replay_session() => StatsView::Pending,
            _ => StatsView::None,
        };
        HsvView {
            message: self.hsv.message.clone(),
            serial: self.hsv.serial,
            imported: self.hsv.imported,
            active: self.hsv_active(),
            shared: self.hsv.shared.as_ref().map(|s| s.name.clone()),
            stats,
            server: self.hsv_server_view(),
        }
    }

    fn has_replay_session(&self) -> bool {
        self.load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some() && !l.loader.is_preview())
    }
}
