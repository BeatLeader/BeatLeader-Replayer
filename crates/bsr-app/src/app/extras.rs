//! Home, the page link, the keys' toggles and steps.

use bsr_shell_core::json::Json;
use serde_json::json;

use super::random_replay::Random;
use super::App;
use crate::app::setting_keys as keys;
use crate::load::{PreviewMap, Source};
use crate::ui::{Action, Icon, VolumeKey};

pub(super) const PAGE_URL: &str = "https://replayx.beatleader.com/";

fn is_web_url(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

impl App {
    /// Home: back to the empty start page in place. The per-load parts start over; Cinema and Vivify's videos close at
    /// their next tick through the new serial.
    pub fn go_home(&mut self) {
        if self.load.is_none() && self.live.is_none() {
            return;
        }
        self.event("home", json!({"serial": self.serial}));
        self.leave_live();
        self.clear_load();
        if self.playlist.active {
            self.playlist.active = false;
            self.event("playlist", json!({"closed": "home"}));
        }
    }

    /// No load: the per-load parts start over.
    pub(super) fn clear_load(&mut self) {
        self.drop_pending();
        self.load = None;
        self.serial += 1;
        self.env_load_show(false);
        self.audio.pause();
        self.audio.no_song();
        self.player.reset("", "");
        self.hit_sounds.reset(&mut self.audio);
        self.on_player(None);
        self.skip = Default::default();
        self.random = Random::default();
        self.map_settings_new_load();
        self.jump_new_load();
        let calls = self.applier.set_preview(&self.settings, false);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, false);
        self.dispatch(calls);
    }

    /// The page's URL of what plays; None for a local file or folder. The live view's: the channel (no time: it plays
    /// live).
    pub fn copy_url(&mut self, with_time: bool, with_camera: bool) -> Option<String> {
        if let Some(live) = &self.live {
            return Some(format!(
                "{PAGE_URL}?live={}",
                bsr_shell_core::sources::encode_component(&live.player_id)
            ));
        }
        let mut params = self.link_params()?;
        // The JD slider's value once moved, else the URL's.
        if let Some(jump_distance) = self.jump_distance_url_param() {
            params.push(("jd", jump_distance));
        }
        let query = params
            .iter()
            .map(|(key, value)| {
                // URLSearchParams.toString: application/x-www-form-urlencoded.
                let value: String = form_urlencoded::byte_serialize(value.as_bytes()).collect();
                format!("{key}={value}")
            })
            .collect::<Vec<_>>()
            .join("&");
        let mut url = format!("{PAGE_URL}?{query}");
        if with_camera {
            url += &format!("&{}", self.cameras.position_query());
        }
        if with_time {
            url += &format!(
                "&time={}&speed={}",
                (self.current_time() * 1000.0).round(),
                (self.base_speed() * 100.0).round()
            );
        }
        Some(url)
    }

    fn link_params(&self) -> Option<Vec<(&'static str, String)>> {
        let l = self.load.as_ref()?;
        let mut params = Vec::new();
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        // A replay inside the map view: the map's form with its scoreId.
        if let (Some(map_view), Some(id)) = (&l.map_view, &l.score_id) {
            match (&map_view.map, l.loader.map_hash.as_ref()) {
                (PreviewMap::Key(key), _) => params.push(("id", key.clone())),
                (_, Some(hash)) => params.push(("hash", hash.clone())),
                _ => return None,
            }
            params.push(("difficulty", difficulty));
            params.push(("mode", mode));
            params.push(("scoreId", id.clone()));
            return Some(params);
        }
        match &l.loader.source {
            Source::Score(id) => params.push(("scoreId", id.clone())),
            Source::Link(link) if is_web_url(link) => params.push(("link", link.clone())),
            Source::Files { map, bsor } if is_web_url(map) && is_web_url(bsor) => {
                params.push(("map", map.clone()));
                params.push(("bsor", bsor.clone()));
            }
            Source::PlayerScore {
                id,
                hash,
                player_id,
                difficulty,
                mode,
                context,
            } => {
                match (id, hash) {
                    (_, Some(hash)) => params.push(("hash", hash.clone())),
                    (Some(id), None) => params.push(("id", id.clone())),
                    _ => return None,
                }
                params.push(("playerID", player_id.clone()));
                params.push(("difficulty", difficulty.clone()));
                params.push(("mode", mode.clone()));
                params.push(("context", context.clone()));
            }
            Source::Preview { map, .. } => {
                match map {
                    PreviewMap::Key(key) => params.push(("id", key.clone())),
                    PreviewMap::Hash(hash) => params.push(("hash", hash.clone())),
                    PreviewMap::Zip(zip) if is_web_url(zip) => {
                        params.push(("mapLink", zip.clone()))
                    }
                    PreviewMap::Leaderboard(_) => params.push(("hash", l.loader.map_hash.clone()?)),
                    _ => return None,
                }
                if !difficulty.is_empty() {
                    params.push(("difficulty", difficulty));
                    params.push(("mode", mode));
                }
            }
            _ => return None,
        }
        Some(params)
    }

    pub fn copy_link(&mut self, with_time: bool, with_camera: bool) {
        match self.copy_url(with_time, with_camera) {
            Some(url) => {
                crate::platform::set_clipboard_text(&url);
                self.event("copied", json!({"url": url}));
                self.notify("Link copied", Some(Icon::Link));
            }
            None => self.notify("A local file has no link", Some(Icon::Link)),
        }
    }

    /// The time the crash box's Reload starts again at, once the replay played.
    pub fn current_time_after_crash(&self) -> Option<f64> {
        self.load
            .as_ref()
            .filter(|l| l.started)
            .map(|_| self.ui_time)
    }

    pub fn toggle_loop(&mut self) {
        let on = !self.settings.truthy(keys::LOOP_REPLAYS);
        self.set(keys::LOOP_REPLAYS, Json::Bool(on));
        self.notify(
            if on {
                "Loop Replays: On"
            } else {
                "Loop Replays: Off"
            },
            Some(Icon::Repeat),
        );
    }

    /// The master by 0.05 (fine: 0.025).
    pub fn volume_step(&mut self, up: bool, fine: bool) {
        let master = bsr_shell_play::settings_apply::volume_levels(&self.settings).master;
        let volume = bsr_shell_play::settings_apply::step_volume(master, up, fine);
        self.apply(Action::Volume(VolumeKey::Master, volume));
        self.notify(
            &format!("Volume: {}%", (volume * 100.0).round()),
            Some(if up { Icon::VolumeUp } else { Icon::VolumeDown }),
        );
    }

    /// The master only.
    pub fn toggle_mute(&mut self) {
        match self.muted_volume.take() {
            None => {
                self.muted_volume =
                    Some(bsr_shell_play::settings_apply::volume_levels(&self.settings).master);
                self.apply(Action::Volume(VolumeKey::Master, 0.0));
                self.notify("Muted", Some(Icon::VolumeMute));
            }
            Some(master) => {
                self.apply(Action::Volume(VolumeKey::Master, master));
                self.notify("Unmuted", Some(Icon::VolumeUp));
            }
        }
    }

    /// A beat (fine: 0.1 beat) through the map's BPM changes.
    pub fn beat_step(&mut self, forward: bool, fine: bool) {
        if !self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let step = if fine { 0.1 } else { 1.0 } * if forward { 1.0 } else { -1.0 };
        let t = self.current_time();
        let to = self
            .player
            .beat_to_time((self.player.time_to_beat(t as f32) as f64 + step) as f32)
            as f64;
        self.seek(to.max(0.0));
        self.notify(
            &format!(
                "{}{}",
                if forward { "+" } else { "-" },
                if fine { "0.1 Beat" } else { "1 Beat" }
            ),
            Some(if forward {
                Icon::StepForward
            } else {
                Icon::StepBackward
            }),
        );
    }

    pub fn toggle_slow_mo(&mut self) {
        let on = !self.settings.truthy(keys::AUTO_SPEED_CONTROLS);
        self.set(keys::AUTO_SPEED_CONTROLS, Json::Bool(on));
        self.notify(
            if on {
                "Slow-mo on mistakes: On"
            } else {
                "Slow-mo on mistakes: Off"
            },
            Some(Icon::Robot),
        );
    }
}
