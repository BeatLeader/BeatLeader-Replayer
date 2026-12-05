//! The live view's timeline: which phase plays (a recording's map, the menu between maps), which is staged beside it,
//! and the next one once it ends.

use bsr_player::Player;
use bsr_shell_core::json::Json;
use bsr_shell_live::channel::same_recording_map;
use bsr_shell_live::view::END_LINGER_MS;

use super::{CardKind, From, LiveKind, LiveLoad};
use crate::app::{App, Load};

/// s: a phase within this of its last frame has ended (the live clock holds there).
const END_SLACK: f64 = 0.3;
/// ms a join between maps waits for the announced map's environment before the menu loads without it.
const JOIN_ENV_WAIT_MS: f64 = 1500.0;

fn recording_id(summary: &Json) -> Json {
    summary.get("id").cloned().unwrap_or(Json::Null)
}

fn finished(summary: &Json) -> bool {
    summary.get("finished").is_some_and(Json::truthy)
}

impl LiveLoad {
    /// After another phase: its first frame (the view stays `delay` behind the stream); else `delay` behind its newest.
    pub(in crate::app) fn start_at(&self, delay: f64) -> f64 {
        let (first, last) = match (&self.feed, &self.menu) {
            (Some(f), _) => (f.first_time, f.last_time),
            (None, Some(m)) => (m.first_time, m.last_time),
            _ => return 0.0,
        };
        let Some(last) = last else { return 0.0 };
        let first = first.unwrap_or(0.0);
        if self.from == From::First {
            return first;
        }
        if self.feed.as_ref().is_some_and(|f| f.ended) && last - first < delay {
            return first;
        }
        first.max(last - delay)
    }

    /// The newest frame's time.
    pub(super) fn edge(&self) -> Option<f64> {
        match (&self.feed, &self.menu) {
            (Some(f), _) => f.last_time,
            (None, Some(m)) => m.last_time,
            _ => None,
        }
    }

    pub(super) fn ended(&self) -> bool {
        self.feed.as_ref().is_some_and(|f| f.ended)
    }
}

impl App {
    pub(super) fn live_load(&self, staged: bool) -> Option<&LiveLoad> {
        let load = if staged {
            self.pending.as_ref()
        } else {
            self.load.as_ref()
        };
        load?.live.as_ref()
    }

    /// `f` with the load and the player, a staged load's calls focused on its switch.
    pub(super) fn live_with_load(&mut self, staged: bool, f: impl FnOnce(&mut Load, &mut Player)) {
        let load = if staged {
            self.pending.as_mut()
        } else {
            self.load.as_mut()
        };
        let Some(load) = load else { return };
        if staged {
            self.player.stage_focus(true);
        }
        f(load, &mut self.player);
        if staged {
            self.player.stage_focus(false);
        }
    }

    /// Ids start over after a server restart: the mirror's generation tells them apart.
    pub(super) fn live_is_current(&self, staged: bool, summary: &Json) -> bool {
        let Some(live) = &self.live else { return false };
        self.live_load(staged).is_some_and(|l| {
            l.recording_id == recording_id(summary) && l.generation == live.generation()
        })
    }

    pub(super) fn live_pack_of(&self, scene: &str) -> String {
        self.env_override()
            .unwrap_or_else(|| self.data.pack_of(scene))
    }

    /// The announced next map's scene (its prefetch read it), else the last map's.
    pub(super) fn live_menu_scene(&self) -> String {
        let live = self.live.as_ref();
        live.and_then(|l| l.up_next.next.as_ref())
            .and_then(|n| n.scene.clone())
            .or_else(|| live.and_then(|l| l.last_scene.clone()))
            .unwrap_or_else(|| "DefaultEnvironment".to_owned())
    }

    /// The pack a recording's map plays in when known before its load (the announced map's, a restart's: the map that
    /// plays); None: not known.
    fn live_pack_of_recording(&self, summary: &Json) -> Option<String> {
        if let Some(pack) = self.live_up_next_for(summary).and_then(|n| n.pack.clone()) {
            return Some(pack);
        }
        let l = self.live_load(false)?;
        let same = l.kind == LiveKind::Map
            && l.summary
                .as_ref()
                .is_some_and(|s| same_recording_map(Some(s), Some(summary)));
        if same {
            self.loaded_env.clone()
        } else {
            None
        }
    }

    /// The menu movement after the playing map came (the map ended).
    fn live_menu_after(&self) -> bool {
        let (Some(live), Some(l)) = (&self.live, self.live_load(false)) else {
            return false;
        };
        live.inter
            .as_ref()
            .is_some_and(|i| i.rec == l.recording_id && !i.messages.is_empty() && !i.over)
    }

    /// The channel's recording when it is another one than the load's, not finished.
    fn live_newer(&self) -> Option<Json> {
        let recording = self.live.as_ref()?.channel_recording()?.clone();
        (!finished(&recording) && !self.live_is_current(false, &recording)).then_some(recording)
    }

    fn live_card(&mut self, card: Option<CardKind>) {
        if let Some(live) = &mut self.live {
            live.card = card.map(|k| (k, String::new()));
        }
    }

    /// The channel's activity in the view. A map playing on is not interrupted: its end takes the view on.
    pub(super) fn live_show_activity(&mut self, joined: bool) {
        let Some(live) = &self.live else { return };
        if live.channel.is_none() {
            return;
        }
        let following = live.following;
        let activity = live.activity();
        let recording = live.channel_recording().cloned();
        let missing = live.profile.missing && live.name() == live.player_id;
        let load = self.load.as_ref();
        let l = self.live_load(false);
        let playing = load.is_some_and(|load| {
            !load.finished
                && l.is_some_and(|l| {
                    l.kind == LiveKind::Menu
                        || l.feed
                            .as_ref()
                            .is_some_and(|f| !(f.ended && load.loader.session.is_none()))
                })
        });
        let map_load = l.filter(|l| l.kind == LiveKind::Map);
        if let Some(rec) = recording
            .as_ref()
            .filter(|r| activity.as_deref() == Some("map") && !finished(r))
        {
            if map_load.is_some() && self.live_is_current(false, rec) {
                return self.live_card(None);
            }
            // a phase plays: the new recording waits for its turn (staged meanwhile)
            if playing && !joined {
                return self.live_plan();
            }
            // watching back an earlier recording: stay; the pill offers the new one
            if playing && !following {
                return;
            }
            self.live_card(None);
            self.live_map_load(rec.clone(), false, From::Live);
            return;
        }
        let unfinished_map =
            map_load.is_some_and(|l| l.feed.is_some()) && load.is_some_and(|l| !l.finished);
        if unfinished_map && (following || joined) {
            let ends = recording.as_ref().is_some_and(|r| {
                finished(r)
                    && map_load.is_some_and(|l| !l.ended() && l.recording_id == recording_id(r))
            });
            if ends {
                self.live_with_load(false, |load, player| {
                    if let (Some(feed), loader) = (
                        load.live.as_mut().and_then(|l| l.feed.as_mut()),
                        &mut load.loader,
                    ) {
                        feed.finish(player, loader);
                    }
                });
            }
            return self.live_plan();
        }
        let menu_plays = l.is_some_and(|l| l.kind == LiveKind::Menu);
        let map_plays = map_load.is_some() && load.is_some_and(|l| !l.finished);
        match activity.as_deref() {
            Some("menu") => {
                self.live_card(None);
                if menu_plays {
                    return;
                }
                // joined between maps: the menu in the announced map's environment once its info names it (a moment)
                let up_next = self.live.as_ref().map(|l| &l.up_next);
                let env_coming = up_next.is_some_and(|u| {
                    u.next.as_ref().is_some_and(|n| n.scene.is_none()) && u.join_wait.is_none()
                });
                if self.load.is_none() && env_coming {
                    if let Some(live) = self.live.as_mut() {
                        live.up_next.join_wait = Some(super::wall_ms() + JOIN_ENV_WAIT_MS);
                    }
                    return;
                }
                if self.load.is_none() {
                    self.live_menu_load(false, From::Live);
                } else {
                    self.live_plan();
                }
            }
            Some("offline") => {
                if map_plays {
                    return;
                }
                self.live_card(Some(if missing {
                    CardKind::Missing
                } else {
                    CardKind::Offline
                }));
            }
            _ => {}
        }
    }

    /// Stages the next phase beside the one that plays, while following: the intermission's menu once its movement
    /// comes, a newer recording once it started, each only in the environment loaded (else it loads at its turn).
    pub(super) fn live_plan(&mut self) {
        let Some(live) = &self.live else { return };
        if !live.following || live.channel.is_none() || self.opts.no_swap {
            return;
        }
        let Some(l) = self.live_load(false) else {
            return;
        };
        if self
            .load
            .as_ref()
            .is_none_or(|l| l.loader.session.is_none())
        {
            return;
        }
        let kind = l.kind;
        let newer = self.live_newer();
        if kind == LiveKind::Map {
            let menu = self.live_menu_after();
            if let Some(newer) = newer {
                return self.live_stage_map(newer);
            }
            // a menu staged in another environment than the next one is dropped; it loads at this map's end
            let pack = self.live_pack_of(&self.live_menu_scene());
            let staged_menu_scene = self
                .live_load(true)
                .filter(|p| p.kind == LiveKind::Menu)
                .map(|p| p.scene.clone().unwrap_or_default());
            if let Some(scene) = staged_menu_scene {
                if self.live_pack_of(&scene) != pack {
                    self.drop_pending();
                }
                return;
            }
            if menu && self.pending.is_none() && Some(&pack) == self.loaded_env.as_ref() {
                self.live_menu_load(true, From::First);
            }
            return;
        }
        if let Some(newer) = newer {
            self.live_stage_map(newer);
        }
    }

    /// Staged when its map's environment is the one loaded or not known yet (on trust: restage drops it when it is
    /// another); one known to be another loads unstaged at its turn.
    fn live_stage_map(&mut self, newer: Json) {
        if self
            .live_load(true)
            .is_some_and(|p| p.kind == LiveKind::Map)
            && self.live_is_current(true, &newer)
        {
            return;
        }
        let pack = self.live_pack_of_recording(&newer);
        let unstaged = self
            .live
            .as_ref()
            .is_some_and(|l| l.unstaged.as_ref() == Some(&recording_id(&newer)));
        if pack.is_none_or(|p| Some(&p) == self.loaded_env.as_ref()) && !unstaged {
            self.live_map_load(newer, true, From::First);
        }
    }

    /// A staged switch whose map plays in another environment is dropped; it loads unstaged at its turn.
    pub(in crate::app) fn live_restage(&mut self) {
        let Some(id) = self.live_load(true).map(|p| p.recording_id.clone()) else {
            return;
        };
        if let Some(live) = &mut self.live {
            live.unstaged = Some(id);
        }
        self.event("liveRestaged", serde_json::json!({}));
        self.drop_pending();
    }

    /// The phase that plays reached its end (following): its last frame drawn, and for the menu no more frames to come.
    pub(in crate::app) fn live_phase_ended(&mut self) -> bool {
        let t = self.current_time();
        let (Some(live), Some(load)) = (&self.live, &self.load) else {
            return false;
        };
        let Some(l) = &load.live else { return false };
        if !live.following || !load.started {
            return false;
        }
        if l.kind == LiveKind::Map {
            return load.finished;
        }
        if !live
            .inter
            .as_ref()
            .is_some_and(|i| i.over && i.serial == l.inter)
        {
            return false;
        }
        l.menu
            .as_ref()
            .and_then(|m| m.last_time)
            .is_some_and(|last| t >= last - END_SLACK)
    }

    /// The phase after the one that plays when nothing is staged: the intermission's menu, else a newer recording,
    /// else wait (held at the end); an offline channel: its card.
    pub(super) fn live_next_phase(&mut self) {
        let Some(live) = &self.live else { return };
        if live.channel.is_none() {
            return;
        }
        let offline = live.activity().as_deref() == Some("offline");
        let ended_at = live.ended_at.unwrap_or(0.0);
        let Some(kind) = self.live_load(false).map(|l| l.kind) else {
            return;
        };
        let newer = self.live_newer();
        if kind == LiveKind::Map {
            if self.live_menu_after() && newer.is_none() {
                return self.live_menu_load(false, From::First);
            }
            if let Some(newer) = newer {
                return self.live_map_load(newer, false, From::First);
            }
            if offline && self.live_now() - ended_at > END_LINGER_MS {
                self.live_card(Some(CardKind::Offline));
            }
            return;
        }
        if let Some(newer) = newer {
            self.live_map_load(newer, false, From::First);
        }
    }
}
