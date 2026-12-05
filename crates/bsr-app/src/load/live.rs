//! A live stream's loads: a recording's map, its replay fed as the recording arrives, and the menu's stand-in map. A
//! staged load's player calls go to the switch staged beside the session that plays: its constructor ends focused on
//! it.

use bsr_player::Player;
use bsr_shell_core::sources;
use bsr_shell_live::menu::{MenuMap, MENU_DIFFICULTY_FILE};
use serde_json::Value;

use super::map::MapInfo;
use super::{keep_map, KeptMap, Loader, Song, Source};
use crate::net::{json, Net};

pub struct LiveMap<'a> {
    pub hash: &'a str,
    pub mode: &'a str,
    pub difficulty: &'a str,
    /// The mirror's folder when known (Some(None): none).
    pub folder: Option<Option<String>>,
    /// The recording's info as the server summarized it: the replay's names before its own info arrives.
    pub info: Option<Value>,
}

/// A staged fresh load: the player stages it beside the session (false: it can't).
fn stage_fresh(player: &mut Player, mode: &str, difficulty: &str) -> bool {
    player.stage_load(mode, difficulty) && player.stage_focus(true)
}

impl Loader {
    /// The map is kept when the player has it (a restart of the same map and difficulty), else loaded as a fresh one.
    /// None: a staged load the player could not stage.
    pub fn live_map(
        source: Source,
        map: LiveMap,
        kept: Option<KeptMap>,
        staged: bool,
        player: &mut Player,
        net: &mut Net,
    ) -> Option<Loader> {
        let mut l = Loader::blank(&source);
        l.staged = staged;
        l.status = "live".into();
        l.replay_info = map.info;
        let hash = sources::normalize_hash(map.hash).to_lowercase();
        let same = kept
            .as_ref()
            .is_some_and(|k| k.hash.as_deref().is_some_and(|h| hash.starts_with(h)));
        if let Some(k) = kept {
            if same && keep_map(staged, player, map.mode, map.difficulty) {
                l.mode = map.mode.to_owned();
                l.difficulty = map.difficulty.to_owned();
                l.adopt(player, k);
                return Some(l);
            }
            if staged {
                return None;
            }
            l.unswapped = true;
        }
        if staged {
            if !stage_fresh(player, map.mode, map.difficulty) {
                return None;
            }
        } else {
            player.reset(map.mode, map.difficulty);
        }
        l.load_map(net, map.hash, map.folder, map.mode, map.difficulty);
        Some(l)
    }

    /// The streamer's head and hands play on the menu's stand-in map. None: a staged load the player could not stage.
    pub fn live_menu(
        source: Source,
        menu: &MenuMap,
        staged: bool,
        player: &mut Player,
    ) -> Option<Loader> {
        let (mode, difficulty) = ("Standard", "ExpertPlus");
        if staged {
            if !stage_fresh(player, mode, difficulty) {
                return None;
            }
        } else {
            player.reset(mode, difficulty);
        }
        let mut l = Loader::blank(&source);
        l.staged = staged;
        l.status = "live".into();
        l.mode = mode.to_owned();
        l.difficulty = difficulty.to_owned();
        l.map_requested = true;
        let info = player
            .map_info(&menu.info)
            .ok()
            .and_then(|t| json::parse::<MapInfo>(t.as_bytes()));
        player.map_file(MENU_DIFFICULTY_FILE, &menu.difficulty);
        player.map_files_done();
        if let Err(e) = player.live_info(&menu.info_bytes) {
            l.fail(&e.0);
        }
        l.set_environment(info.and_then(|i| i.environment));
        l.song = Some(Song::None);
        l.map_complete = true;
        l.map_done(player);
        Some(l)
    }

    /// The recording's info section came (the player's info JSON).
    pub fn live_info(&mut self, info: Option<Value>) {
        self.mark("replayHead");
        if let Some(info) = info {
            self.replay_info = Some(info);
        }
    }

    /// The live delay's worth of frames is in.
    pub fn live_ready(&mut self, player: &mut Player) {
        if self.replay_ready {
            return;
        }
        self.mark("replayReady");
        self.replay_done(player);
    }

    pub fn live_end(&mut self, player: &mut Player) {
        player.replay_frames_done();
        self.mark("framesDone");
        self.live_ready(player);
    }
}
