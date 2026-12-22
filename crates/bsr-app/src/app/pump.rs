use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{App, EnvStage, Spectrogram, ENV_PIPELINES_PER_STEP, SETUP_SLICE_MS};
use crate::audio::hit_sounds;
use crate::audio::{SongEvent, SongInput};
use crate::load::Song;
use crate::net::{Cache, Reply, Target};
use crate::vivify::VivifyLoad;

const MAX_LOGGED_REQUESTS: usize = 300;
/// The app has no MP3 / FLAC decoder: the load's status says so for a while.
const SONG_NOTE_SECONDS: u64 = 12;

fn tenth(ms: f64) -> f64 {
    (ms * 10.0).round() / 10.0
}

impl App {
    /// Once per frame: the network's and the decode's news, the setup slices, the environment steps, Vivify.
    pub(super) fn pump(&mut self) {
        self.env_shots_tick();
        self.account_tick();
        self.render_queue_tick();
        self.clip_tick();
        self.profile_saves_tick();
        self.hsv_server_tick();
        for reply in self.net.poll() {
            self.log_request(&reply, None);
            self.route_reply(reply);
        }
        self.live_pump();
        self.pump_song_events();
        self.pending_tick();
        self.pump_load();
    }

    /// `aside`: the request's purpose when it is not the load's.
    pub(super) fn log_request(&mut self, reply: &Reply, aside: Option<&str>) {
        let what = match &reply.target {
            Target::Url(u) => u.clone(),
            Target::File(p) => p.display().to_string(),
        };
        let (bytes, error) = match &reply.result {
            Ok(b) => (Some(b.len()), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let at = tenth(self.ms());
        let mut line = json!({"event": "request", "at": at, "url": what, "from": reply.from, "status": reply.status, "ms": tenth(reply.ms), "bytes": bytes, "error": error});
        if let Some(aside) = aside {
            line["aside"] = json!(aside);
        }
        println!("{line}");
        if self.requests.len() < MAX_LOGGED_REQUESTS {
            let size = reply
                .result
                .as_ref()
                .map_or_else(|e| json!(e.to_string()), |b| json!(b.len()));
            self.requests
                .push(json!([at, what, reply.from, tenth(reply.ms), size]));
        }
    }

    fn route_reply(&mut self, reply: Reply) {
        if self.objects == Some(reply.id) {
            self.objects = None;
            match &reply.result {
                Ok(bytes) => match self.player.load_objects(bytes) {
                    Ok(_) => self.objects_loaded = true,
                    Err(e) => eprintln!("objects: {}", e.0),
                },
                Err(e) => eprintln!("objects: {e}"),
            }
            return;
        }
        if self.sfx == Some(reply.id) {
            match reply
                .result
                .as_ref()
                .map_err(|e| e.to_string())
                .and_then(|b| hit_sounds::parse_game_clips(b))
            {
                Ok(clips) => {
                    self.hit_sounds.game = Some(clips);
                    self.refresh_hit_times();
                }
                Err(e) => eprintln!("game clips: {e}"),
            }
            return;
        }
        if self.account_reply(&reply)
            || self.hsv_server_reply(&reply)
            || self.reesabers_profile_reply(&reply)
            || self.env_reply(&reply)
            || self.cinema_reply(&reply)
            || self.hsv_reply(&reply)
            || self.hsv_import_reply(&reply)
            || self.playlist_reply(&reply)
            || self.playlist_picker_reply(&reply)
            || self.start_reply(&reply)
            || self.leaderboard_reply(&reply)
            || self.cover_reply(&reply)
            || self.art_reply(&reply)
            || self.random_reply(&reply)
            || self.card_reply(&reply)
            || self.reesabers_reply(&reply)
            || self.custom_models_reply(&reply)
            || self.live_reply(&reply)
        {
            return;
        }
        if self
            .load
            .as_ref()
            .is_some_and(|l| l.player_request == Some(reply.id))
        {
            let player = reply
                .result
                .as_ref()
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                .filter(Value::is_object);
            if let Some(player) = player {
                self.on_player(Some(&player));
            }
            return;
        }
        let Some(reply) = self.pending_reply(reply) else {
            return;
        };
        let Some(load) = &mut self.load else { return };
        if let Some(vivify) = &mut load.vivify {
            if vivify.on_reply(&mut self.player, &mut self.net, &reply) {
                return;
            }
        }
        load.loader.on_reply(&mut self.player, &mut self.net, reply);
        self.check_unswap();
    }

    fn pump_song_events(&mut self) {
        let held = self.opts.held.is_some();
        for event in self.audio.poll() {
            match event {
                SongEvent::Playable => {
                    if !held {
                        if let Some(load) = &mut self.load {
                            load.song_ready = true;
                            load.loader.mark("songPlayable");
                            // a committed live switch plays on a silent clock until its song can play
                            let silent =
                                self.audio.clock.playing && self.audio.clock.voice().is_none();
                            if load.live.is_some() && load.started && silent {
                                let t = self.audio.current_time();
                                self.audio.start(t);
                            }
                        }
                    }
                }
                SongEvent::Complete { left, right, rate } => {
                    let seconds = left.len() as f64 / rate as f64;
                    if let Some(path) = &self.opts.song_dump {
                        let bytes: Vec<u8> = left.iter().flat_map(|s| s.to_le_bytes()).collect();
                        let _ = std::fs::write(path, bytes);
                    }
                    let right = self.player.audio_link_wanted().then_some(right);
                    if self.load.as_ref().is_some_and(|l| l.loader.is_preview()) {
                        self.spectrogram = Some(Spectrogram {
                            serial: self.serial,
                            pending: Some(crate::audio::spectrogram::spawn(
                                left.clone(),
                                rate as f64,
                            )),
                            picture: None,
                        });
                    }
                    self.player.set_song_pcm(left, rate, true, right);
                    if let Some(load) = &mut self.load {
                        load.loader.mark("songDecoded");
                        if held {
                            load.held_pcm = seconds > 0.0;
                            self.player.set_song_length(seconds as f32);
                            load.song_ready = true;
                        }
                    }
                }
                SongEvent::Failed(e) => {
                    eprintln!("The song does not play: {e}");
                    self.event("songUnplayable", json!({"message": e}));
                    self.audio.no_song();
                    if let Some(load) = &mut self.load {
                        load.song_ready = true;
                        load.song_note = Some((
                            format!("No sound: {e}"),
                            Instant::now() + Duration::from_secs(SONG_NOTE_SECONDS),
                        ));
                    }
                }
            }
        }
    }

    fn pump_load(&mut self) {
        // A Zen preview starts with the walls the settings hold then, a map's request included.
        let walls = self.zen_walls_code();
        let Some(load) = &mut self.load else { return };
        if !load.loader.started && load.loader.zen_walls.is_some() {
            load.loader.zen_walls = Some(walls);
        }
        load.loader.poll_replay(&mut self.player, &mut self.net);
        load.loader.poll_downloads(&mut self.player, &mut self.net);
        load.loader.step_setup(&mut self.player, SETUP_SLICE_MS);
        if let Some(failure) = load.loader.failed.clone() {
            if !load.ready {
                load.ready = true;
                eprintln!("load failed: {failure}");
                self.event("failed", json!({"message": failure}));
            }
            return;
        }
        self.request_replay_player();
        if let Some(recorded) = self.load.as_mut().and_then(|l| l.loader.recorded.take()) {
            self.set_recorded(Some(&recorded));
        }
        self.choose_environment();
        self.hand_song_to_audio();
        self.step_environment();
        self.session_hooks();
        self.open_vivify();
        self.step_vivify();
        self.map_settings_tick();
        // A held Zen preview starts now that the map's settings request (_forceZenModeWalls) is read.
        let walls = self.zen_walls_code();
        if let Some(load) = self
            .load
            .as_mut()
            .filter(|l| l.loader.zen_hold && l.loader.map_ready)
        {
            load.loader.start_zen(&mut self.player, walls);
        }
        self.maybe_start();
    }

    /// The score's player, else /player/<id> once the replay names it.
    fn request_replay_player(&mut self) {
        let Some(load) = &mut self.load else { return };
        if load.player_seen {
            return;
        }
        let score_player = load
            .loader
            .score
            .as_ref()
            .map(|s| s["player"].clone())
            .filter(Value::is_object);
        let id = load
            .loader
            .replay_info
            .as_ref()
            .and_then(|i| {
                i["playerId"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| i["playerId"].as_u64().map(|v| v.to_string()))
            })
            .filter(|i| !i.is_empty());
        if let Some(player) = score_player {
            load.player_seen = true;
            self.on_player(Some(&player));
        } else if let Some(id) = id {
            load.player_seen = true;
            let url = format!(
                "{}/player/{id}",
                bsr_shell_core::sources::api_url("replayer.beatleader.com")
            );
            load.player_request = Some(self.net.get(&url, Cache::Mutable, false));
        }
    }

    fn choose_environment(&mut self) {
        let override_pack = self.env_override();
        let Some(load) = self.load.as_mut() else {
            return;
        };
        if load.env.is_some() {
            return;
        }
        let Some(scene) = load.loader.environment.clone() else {
            return;
        };
        let pack = load
            .loader
            .env_override
            .clone()
            .or(override_pack)
            .unwrap_or_else(|| self.data.pack_of(&scene));
        load.env = Some(pack.clone());
        let keep_song = load.keep_song;
        self.event("environment", json!({"scene": scene, "pack": pack}));
        if !keep_song {
            self.env_load_environment(&pack);
        }
        self.start_env(&pack);
    }

    /// Once the map's files bring the song; a streamed one as soon as it starts, and every later stream replacing it.
    fn hand_song_to_audio(&mut self) {
        let Some(load) = self.load.as_mut() else {
            return;
        };
        if load.song_handled
            && !load.loader.song_renew
            && !matches!(load.loader.song, Some(Song::Stream(_)))
        {
            return;
        }
        let Some(song) = load.loader.song.take() else {
            return;
        };
        load.song_handled = true;
        load.loader.song_renew = false;
        // a committed live switch's clock goes on through the song's load
        let keep_clock = (load.live.is_some() && load.started && self.opts.held.is_none())
            .then(|| (self.audio.current_time(), self.audio.clock.playing));
        match song {
            Song::Bytes(bytes) => self.audio.load_song(SongInput::Bytes(bytes)),
            Song::Stream(rx) => self.audio.load_song(SongInput::Stream(rx)),
            Song::None => {
                self.audio.no_song();
                load.song_ready = true;
            }
        }
        if let Some((t, true)) = keep_clock {
            self.audio.start(t);
        }
    }

    fn step_environment(&mut self) {
        if let Some((pack, EnvStage::Stepping)) = &self.env_loading {
            match self.player.step_env(ENV_PIPELINES_PER_STEP) {
                Ok(Some(_stats)) => {
                    self.loaded_env = Some(pack.clone());
                    self.env_loading = None;
                }
                Ok(None) => {}
                Err(e) => {
                    eprintln!("environment: {}", e.0);
                    self.env_loading = None;
                }
            }
        }
        let Some(load) = self.load.as_mut() else {
            return;
        };
        if !load.env_done
            && load.env.is_some()
            && self.env_loading.is_none()
            && self.loaded_env == load.env
        {
            load.env_done = true;
            load.loader.mark("envLoaded");
        }
    }

    /// Once the session and every map file are in.
    fn open_vivify(&mut self) {
        let Some(load) = self.load.as_mut() else {
            return;
        };
        if !load.session_seen || load.vivify_checked || !load.loader.map_complete {
            return;
        }
        load.vivify_checked = true;
        let version = load
            .loader
            .replay_info
            .as_ref()
            .and_then(|r| r["gameVersion"].as_str().map(str::to_owned));
        // A switch keeps the map's Vivify content when this replay's conversion would be the same.
        if load.swap {
            if self
                .vivify_content
                .is_some_and(|c| c.fits(version.as_deref()))
            {
                load.loader.mark("vivifyKept");
            } else {
                self.player.vivify_reload();
                self.vivify_content = None;
            }
        }
        load.vivify_map = self.player.vivify_request() != "null";
        load.vivify = if self.opts.no_vivify {
            None
        } else {
            VivifyLoad::open(
                &self.player,
                version.as_deref(),
                load.loader.folder_url.clone(),
                load.loader.local.as_ref().map(|m| m.dir.clone()),
                load.loader.cover_zips.clone(),
            )
        };
        if load.vivify_map && self.opts.no_vivify {
            load.loader.mark("vivifyOff");
            println!("{}", json!({"event": "vivifyOff", "vivifyMap": true}));
        }
        if load.vivify.is_none() {
            load.vivify_done = true;
        }
    }

    fn step_vivify(&mut self) {
        let Some(load) = self.load.as_mut() else {
            return;
        };
        let Some(vivify) = &mut load.vivify else {
            return;
        };
        if !load.vivify_done && vivify.tick(&mut self.player, &mut self.net) {
            load.vivify_done = true;
            self.vivify_content = vivify.content();
            for (name, ms) in vivify.marks.clone() {
                load.loader.marks.push((name, ms));
            }
        }
    }
}
