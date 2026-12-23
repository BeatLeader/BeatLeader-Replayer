use serde_json::{json, Value};

use super::mapview::MapView;
use super::player_state::{self, AudioLinkState, ChromaCapability};
use super::random_replay::Random;
use super::{App, Load};
use crate::app::setting_keys as keys;
use crate::load::{Loader, PreviewMap, Source};
use crate::local_maps::watch::Watch;

impl Load {
    pub(super) fn new(loader: Loader, start_time: f64) -> Load {
        Load {
            loader,
            env: None,
            env_done: false,
            song_ready: false,
            song_handled: false,
            held_pcm: false,
            vivify: None,
            vivify_checked: false,
            vivify_done: false,
            vivify_map: false,
            session_seen: false,
            ready: false,
            started: false,
            drawn: false,
            shown: false,
            gesture: false,
            start_time,
            keep_song: false,
            watch: None,
            reload_at: None,
            finished: false,
            player_seen: false,
            player_request: None,
            map_view: None,
            swap: false,
            resume: false,
            scrub_paused: false,
            score_id: None,
            song_note: None,
            keep_canvas: false,
            live: None,
        }
    }
}

/// A map's JSON that does not parse yet: an editor's save half written.
fn half_written(files: &[std::path::PathBuf]) -> bool {
    files
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("dat") || e.eq_ignore_ascii_case("json"))
        })
        .any(|p| {
            let Ok(bytes) = std::fs::read(p) else {
                return false;
            };
            let text = String::from_utf8_lossy(&bytes);
            serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).is_err()
        })
}

impl App {
    pub fn open(&mut self, source: Source) {
        self.open_with(source, false);
    }

    /// `keep_song`: a local map reloaded in place.
    fn open_with(&mut self, mut source: Source, keep_song: bool) {
        if let Source::Playlist(id) = &source {
            let id = id.clone();
            self.playlist_open(&id);
            return;
        }
        if let Source::Live(channel) = &source {
            let channel = channel.clone();
            self.open_live(&channel);
            return;
        }
        self.leave_live();
        self.drop_pending();
        self.playlist_note_open(&source);
        let mut cold_view = None;
        if let Source::MapScore { score_id, map } = source {
            cold_view = Some((score_id.clone(), map));
            source = Source::Score(score_id);
        }
        let first = self.loads == 0;
        self.loads += 1;
        self.serial += 1;
        if let Source::Preview { pass_through, .. } = &mut source {
            *pass_through |= self.pass_through;
            self.pass_through = *pass_through;
        }
        let preview = source.is_preview();
        self.reset_for_new_load(first, preview);
        let map_view = match (&source, &cold_view) {
            (Source::Preview { map, .. }, _) => Some(MapView { map: map.clone() }),
            (_, Some((_, map))) => Some(MapView { map: map.clone() }),
            _ => None,
        };
        let mut loader = Loader::new(source, &mut self.player, &mut self.net);
        loader.count_watch = self.counts_watch();
        loader.mark("open");
        // A fresh Zen preview starts once the map's settings request is read (pump: start_zen).
        loader.zen_walls = (preview && self.zen).then(|| self.zen_walls_code());
        loader.zen_hold = loader.zen_walls.is_some();
        let gesture = self.plays_at_once(first);
        self.chroma_map = false;
        let start_time = self.opts.held.unwrap_or(self.opts.start_time);
        self.configure_loader(&mut loader, start_time);
        let score_id = cold_view.map(|(id, _)| id);
        let map_score = score_id.is_some();
        self.load = Some(Load {
            song_ready: keep_song,
            song_handled: keep_song,
            gesture: gesture || keep_song,
            keep_song,
            map_view,
            score_id,
            ..Load::new(loader, start_time)
        });
        self.event(
            "open",
            json!({"preview": preview, "keepSong": keep_song, "mapScore": map_score}),
        );
        if !keep_song && self.opts.held.is_none() && self.opts.bench.is_none() {
            self.env_load_show(true);
        }
    }

    pub(super) fn reset_for_new_load(&mut self, first: bool, preview: bool) {
        let calls = self.applier.new_load(&self.settings, first);
        self.dispatch(calls);
        self.hit_sounds.reset(&mut self.audio);
        self.on_player(None);
        self.set_recorded(None);
        let calls = self.applier.set_preview(&self.settings, preview);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, preview);
        self.dispatch(calls);
        self.vivify_content = None;
        self.random = Random::default();
        self.skip.reset();
        self.map_settings_new_load();
        self.jump_new_load();
    }

    /// Not for a load that opened by itself, the game's view or an automated run (test runs would inflate BeatLeader's
    /// view counts).
    pub(super) fn counts_watch(&mut self) -> bool {
        let auto = std::mem::take(&mut self.auto_load);
        !auto && self.opts.interactive && !self.applier.game_view
    }

    pub(super) fn plays_at_once(&self, first: bool) -> bool {
        self.opts.held.is_some()
            || self.opts.play
            || (first && self.opts.time_param)
            || self.had_gesture
            || self.settings.truthy(keys::AUTOPLAY_ON_LOAD)
    }

    pub(super) fn configure_loader(&mut self, loader: &mut Loader, start_time: f64) {
        (loader.custom_levels, loader.hash_cache) = self.custom_levels_lookup();
        loader.stream_replays =
            !(self.settings.truthy(keys::DOWNLOAD_FILES_FIRST) || self.opts.whole);
        loader.stream_songs = loader.stream_replays;
        loader.mirror = !self.opts.no_mirror;
        loader.start_time = start_time;
    }

    /// Once per load when its session is in (at once for a staged switch's commit).
    pub(super) fn session_hooks(&mut self) {
        let Some(load) = self.load.as_mut() else {
            return;
        };
        if load.loader.session.is_none() || load.session_seen {
            return;
        }
        load.session_seen = true;
        let capability: ChromaCapability =
            player_state::parse(&self.player.map_chroma_capability());
        self.chroma_map = capability.required || capability.suggested || capability.legacy;
        let preview = load.loader.is_preview();
        let local = load.loader.local.as_ref().map(|m| m.watched.clone());
        if preview && self.settings.truthy(keys::MAP_HOT_RELOAD) {
            if let Some(files) = local {
                load.watch = Some(Watch::new(files, self.opts.watch_poll));
            }
        }
        if let Some(at) = load.reload_at.take() {
            let ms = at.elapsed().as_secs_f64() * 1000.0;
            let notes = self.player.cut_sounds().len() / bsr_shell_play::hitplan::STRIDE;
            self.reloads.push(json!({"ms": ms, "notes": notes}));
        }
        let session = load.loader.session.clone().unwrap_or(Value::Null);
        self.event("session", session);
        if preview {
            let (pass, zen) = (self.player.preview_mode(), self.player.preview_zen());
            self.event("previewMode", json!({"passThrough": pass, "zenWalls": zen}));
        }
        self.refresh_hit_times();
        // A held shot's song stands.
        if self.opts.held.is_none() {
            self.speed_on_session();
        }
        self.jump_session();
    }

    pub(super) fn maybe_start(&mut self) {
        let held = self.opts.held.is_some();
        let render_waits = self.render_waits();
        let Some(load) = &mut self.load else { return };
        if load.ready
            || render_waits
            || load.loader.session.is_none()
            || !load.env_done
            || !load.song_ready
            || !load.vivify_done
            || !load.shown
        {
            return;
        }
        if held && load.held_pcm {
            let audio_link: AudioLinkState = player_state::parse(&self.player.audio_link_state());
            if audio_link.wanted && audio_link.reads && !audio_link.analysis.exact {
                return;
            }
        }
        // A start past the beginning waits for the decode to reach it, else the voice starts stalled.
        if !held && self.audio.decoding() && self.audio.decoded_seconds() < load.start_time + 1.0 {
            return;
        }
        load.ready = true;
        load.loader.mark("ready");
        self.ready_ms = Some(self.ms());
        self.start_playback();
    }

    pub(super) fn start_playback(&mut self) {
        let held = self.opts.held.is_some();
        let delay = self.live.as_ref().map_or(0.0, |l| l.delay);
        let Some(load) = &mut self.load else { return };
        if load.started || !load.ready {
            return;
        }
        // a live load starts its delay behind the recording's newest frame as it is now
        if let Some(live) = load.live.as_ref().filter(|_| !held) {
            load.start_time = live.start_at(delay);
        }
        if load.keep_song {
            load.started = true;
            // a restarted live map the player kept: the song from the new recording's time
            if load.live.is_some() && !held {
                self.audio.seek(load.start_time);
            }
            if load.swap && load.resume && !held {
                self.audio.resume();
                self.playing_since.get_or_insert(self.audio.now());
            }
            self.hit_sounds.resync();
            load.loader.mark("playback");
            if load.swap {
                let marks = load.loader.marks.clone();
                self.event("playback", json!({"marks": marks, "swap": true}));
            }
            return;
        }
        if !held && !load.gesture {
            return;
        }
        load.started = true;
        let start_time = load.start_time;
        load.loader.mark("playback");
        if !held {
            self.audio.start(start_time);
            self.playing_since = Some(self.audio.now());
        }
        self.hit_sounds.resync();
        let marks = self
            .load
            .as_ref()
            .map(|l| l.loader.marks.clone())
            .unwrap_or_default();
        self.event("playback", json!({"marks": marks}));
    }

    /// Hot reload: the map again in place; the camera and the song stay.
    pub(super) fn check_reload(&mut self) {
        let Some(load) = &mut self.load else { return };
        let Some(watch) = &mut load.watch else {
            return;
        };
        if !watch.take() {
            return;
        }
        let Source::Preview {
            map: PreviewMap::Folder(dir),
            mode,
            difficulty,
            pass_through,
        } = load.loader.source.clone()
        else {
            return;
        };
        if load.loader.session.is_none() {
            return;
        }
        let watched = load
            .loader
            .local
            .as_ref()
            .map(|m| m.watched.clone())
            .unwrap_or_default();
        if half_written(&watched) {
            self.event(
                "notice",
                json!({"text": "The saved map does not read yet: waiting for the next save"}),
            );
            return;
        }
        let mode = mode.or(Some(load.loader.mode.clone()));
        let difficulty = difficulty.or(Some(load.loader.difficulty.clone()));
        let watch = load.watch.take();
        let t = self.current_time();
        let reload_at = std::time::Instant::now();
        self.event("reload", json!({"t": t}));
        let same_map = Source::Preview {
            map: PreviewMap::Folder(dir),
            mode,
            difficulty,
            pass_through,
        };
        let started = self.load.as_ref().is_some_and(|l| l.started);
        self.open_with(same_map, started);
        if let Some(load) = &mut self.load {
            load.watch = watch;
            load.reload_at = Some(reload_at);
            load.start_time = t;
            if load.loader.failed.is_some() {
                eprintln!(
                    "reload: {:?} (waiting for the next save)",
                    load.loader.failed
                );
            }
        }
    }

    /// A load opened from the UI: the parameters' start time, and the song starts without another click.
    pub fn open_query(&mut self, source: Source, params: &bsr_shell_core::query::Params) {
        self.opts.start_time = params
            .get("time")
            .and_then(|t| t.parse::<f64>().ok())
            .map_or(0.0, |ms| ms / 1000.0);
        self.had_gesture = true;
        self.open(source);
        if let Some(load) = &mut self.load {
            load.gesture = true;
        }
    }
}
