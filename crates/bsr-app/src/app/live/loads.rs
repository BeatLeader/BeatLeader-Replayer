//! A live phase's load: staged beside the session that plays, else made the load at once (the canvas keeps its last
//! frame after a live phase that played).

use bsr_shell_core::json::Json;
use bsr_shell_core::loading::MapFolder;
use bsr_shell_live::channel::{recording_map, same_recording_map};
use bsr_shell_live::menu::menu_map;
use serde_json::json;

use super::{From, LiveFeed, LiveKind, LiveLoad, MenuFeed};
use crate::app::{App, Load};
use crate::load::{LiveMap, Loader, Source};

/// s of frames a staged next map, or one from its first frame, needs before it can be set up.
const STAGE_READY: f64 = 0.3;

enum Phase {
    Map {
        summary: Json,
        /// The same map and difficulty as the session that plays (a restart): the player keeps the map.
        same: bool,
    },
    Menu {
        scene: String,
        inter: u64,
    },
}

/// The server's info JSON as the player's info reads it (`playerId`).
fn replay_info(summary: &Json) -> Option<serde_json::Value> {
    let info = summary.get("info").filter(|i| i.truthy())?;
    let mut value: serde_json::Value = serde_json::from_str(&info.stringify()).ok()?;
    let id = value["playerID"].clone();
    value["playerId"] = id;
    Some(value)
}

impl App {
    /// A recording's map. `stage`: beside the phase that plays; `from`: where it starts.
    pub(super) fn live_map_load(&mut self, summary: Json, stage: bool, from: From) {
        let same = self.live_load(false).is_some_and(|l| {
            l.kind == LiveKind::Map
                && l.summary
                    .as_ref()
                    .is_some_and(|s| same_recording_map(Some(s), Some(&summary)))
        }) && self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some());
        self.live_new_load(Phase::Map { summary, same }, stage, from);
        if let Some(live) = &mut self.live {
            live.socket.mirror.rewind();
        }
        self.live_pull();
    }

    /// The intermission's movement from its first message on the stand-in map in the next map's environment (else
    /// the last one's).
    pub(super) fn live_menu_load(&mut self, stage: bool, from: From) {
        let scene = self.live_menu_scene();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if live.inter.is_none() {
            live.inter = Some(live.new_inter(Json::Null, Vec::new()));
        }
        let inter = live.inter.as_ref().unwrap();
        let (serial, messages) = (inter.serial, inter.messages.clone());
        let Some(staged) = self.live_new_load(
            Phase::Menu {
                scene,
                inter: serial,
            },
            stage,
            from,
        ) else {
            return;
        };
        // the movement so far
        for bytes in messages {
            self.live_with_load(staged, |load, player| {
                if let (Some(menu), loader) = (
                    load.live.as_mut().and_then(|l| l.menu.as_mut()),
                    &mut load.loader,
                ) {
                    menu.push(&bytes, player, loader);
                }
            });
        }
    }

    /// Some(staged) once made.
    fn live_new_load(&mut self, phase: Phase, stage: bool, from: From) -> Option<bool> {
        let (channel, delay, name) = {
            let live = self.live.as_mut()?;
            if !stage {
                live.following = true;
                live.user_paused = false;
                live.holding = false;
            }
            (live.player_id.clone(), live.delay, live.name())
        };
        self.drop_pending();
        let previous_live = self.live_load(false).is_some();
        let previous_session = self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some());
        let staged = stage && previous_session && !self.opts.no_swap;
        let keep_canvas = !stage && previous_session && previous_live;
        let swap = matches!(phase, Phase::Map { same: true, .. });
        let held = self.opts.held.is_some();
        let first = self.loads == 0;
        let mut resume = false;
        if !staged {
            let playing = self.audio.clock.playing && !held;
            resume = swap && playing;
            if !swap {
                self.audio.no_song();
            } else if playing {
                self.audio.pause();
            }
            if !swap && !keep_canvas && !held && self.opts.bench.is_none() {
                self.env_load_show(true);
            }
            if swap {
                self.swap_resets(false);
            } else {
                self.loads += 1;
                self.serial += 1;
                self.reset_for_new_load(first, false);
            }
        }
        let kept = swap
            .then(|| self.load.as_mut().map(|l| l.loader.take_map()))
            .flatten();
        let source = Source::Live(channel.clone());
        let generation = self.live.as_ref().map_or(0, |l| l.generation());
        let (loader, live) = match phase {
            Phase::Map { summary, .. } => {
                let map = recording_map(Some(&summary));
                let (hash, mode, difficulty) =
                    map.as_ref().map_or(("", "Standard", "ExpertPlus"), |m| {
                        (m.hash.as_str(), m.mode.as_str(), m.difficulty.as_str())
                    });
                let announced = self
                    .live_up_next_for(&summary)
                    .and_then(|n| n.folder.clone().flatten());
                let folder = announced
                    .or_else(|| {
                        self.live
                            .as_ref()
                            .and_then(|l| l.channel.as_ref())
                            .and_then(|c| c.get("map"))
                            .and_then(|m| m.get("song"))
                            .and_then(|s| s.get("mapFolderUrl"))
                            .and_then(Json::as_str)
                            .filter(|f| !f.is_empty())
                            .map(str::to_owned)
                    })
                    .map_or(MapFolder::Unknown, MapFolder::Url);
                let spec = LiveMap {
                    hash,
                    mode,
                    difficulty,
                    folder,
                    info: replay_info(&summary),
                };
                let loader =
                    Loader::live_map(source, spec, kept, staged, &mut self.player, &mut self.net);
                let ready = if staged || from == From::First {
                    STAGE_READY
                } else {
                    delay
                };
                let live = LiveLoad {
                    kind: LiveKind::Map,
                    recording_id: summary.get("id").cloned().unwrap_or(Json::Null),
                    generation,
                    summary: Some(summary),
                    feed: Some(LiveFeed::new(ready)),
                    menu: None,
                    inter: 0,
                    scene: None,
                    from: if staged { From::First } else { from },
                    end_type: None,
                    due_since: None,
                };
                (loader, live)
            }
            Phase::Menu { scene, inter } => {
                let menu = menu_map(&scene, &channel, &name);
                let loader = Loader::live_menu(source, &menu, staged, &mut self.player);
                let live = LiveLoad {
                    kind: LiveKind::Menu,
                    recording_id: Json::Null,
                    generation,
                    summary: None,
                    feed: None,
                    menu: Some(MenuFeed::default()),
                    inter,
                    scene: Some(scene),
                    from: if staged { From::First } else { from },
                    end_type: None,
                    due_since: None,
                };
                (loader, live)
            }
        };
        if staged {
            self.player.stage_focus(false);
        }
        let Some(mut loader) = loader else {
            // the player could not stage it: it loads at its turn
            if let Some(l) = self.live.as_mut() {
                l.unstaged = Some(live.recording_id.clone());
            }
            return None;
        };
        loader.mark("open");
        self.configure_loader(&mut loader, 0.0);
        let gesture = self.plays_at_once(first) || swap;
        let kind = live.kind;
        let load = Load {
            song_ready: swap,
            song_handled: swap,
            gesture,
            keep_song: swap,
            swap,
            resume,
            keep_canvas,
            live: Some(live),
            ..Load::new(loader, 0.0)
        };
        if staged {
            self.pending = Some(load);
        } else {
            self.load = Some(load);
            self.check_unswap();
        }
        self.event(
            "liveLoad",
            json!({"kind": if kind == LiveKind::Map { "map" } else { "menu" }, "staged": staged, "keepCanvas": keep_canvas, "swap": swap}),
        );
        Some(staged)
    }
}
