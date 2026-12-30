//! Cinema / BeatSaberTheater videos (the pure parts in bsr_shell_play::cinema).
//!   - The config: the map's own files, else BeatLeader's map folder mirror (when a difficulty suggests or requires
//!     Cinema), else the BeatSaver zip's entry.
//!   - The video: the viewer's copy beside a local map, else YouTube through BeatLeader's proxy, else a direct file;
//!     decoded by video.rs and copied into the engine's video texture every frame.
//!   - The still: the YouTube thumbnail cropped to the screen's aspect, shown before the first frame and while a failed
//!     video waits for its retry.

mod config;
mod still;
mod tick;

use bsr_shell_core::json::{self as sj, Json};
use bsr_shell_core::number::{js_number, js_round};
use bsr_shell_play::cinema::{self as c, ScreenOptions, VideoSync};
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::net::Reply;
use crate::video::{Input, VideoElement};
use config::{CinemaCapability, ConfigSearch};
use still::StillState;

/// A failed video's second try after this long.
const RETRY_MS: f64 = 1500.0;

#[derive(Clone)]
enum Reopen {
    Url(String),
    File(std::path::PathBuf),
}

#[derive(Default)]
pub(super) struct CinemaState {
    still: StillState,
    /// The aspect the still is in the engine for.
    still_aspect: Option<f64>,
    still_shown: bool,
    reopen: Option<Reopen>,
    retry_at: Option<f64>,
    /// No video decoder on this platform: the thumbnail only.
    no_decoder: bool,
    /// The main thread's ms in cinema_tick.
    pub(super) tick_ms: f64,
    previous_target: Option<f64>,
    /// A seek's (when, target) until its frame shows.
    seek_landing: Option<(f64, f64)>,
    /// App::serial of the load it belongs to.
    serial: u32,
    map: bool,
    status: String,
    config_search: ConfigSearch,
    capability: Option<CinemaCapability>,
    config: Option<Json>,
    from: String,
    /// The video's download: its URL, when it started (ms), whether its end was logged.
    stream_url: Option<String>,
    stream_at: f64,
    stream_logged: bool,
    first_frame_ms: Option<f64>,
    video: Option<VideoElement>,
    youtube: Option<String>,
    sync: Option<VideoSync>,
    scene: String,
    place_scene: String,
    moved_env: bool,
    screen_aspect: Option<f64>,
    framed: bool,
    /// The frame rules' last want_frames.
    want_frames: bool,
    dead: bool,
    brightness: f64,
    last_ms: Option<f64>,
    settings_signature: String,
    shape_signature: String,
    /// Frames copied, the copies' CPU ms, the sync's seeks.
    copies: u64,
    copy_ms: f64,
    seeks: u64,
    logged_at: f64,
}

fn cinema_element(video: &VideoElement, youtube: bool) -> c::Element {
    let state = video.state();
    c::Element {
        youtube,
        ready: state.ready,
        playing: state.playing,
        seeking: state.seeking,
        ended: state.ended,
        buffered: state.buffered,
        preload_auto: true,
        time: state.time,
    }
}

fn force_environment(config: &Json) -> bool {
    config.get("forceEnvironmentModifications") == Some(&Json::Bool(true))
}

impl App {
    pub(super) fn cinema_reply(&mut self, reply: &Reply) -> bool {
        self.cinema_still_reply(reply) || self.cinema_config_reply(reply)
    }

    fn cinema_status(&mut self, text: &str) {
        if self.cinema.status != text {
            self.cinema.status = text.to_owned();
            self.event("cinema", json!({"status": text}));
        }
    }

    fn cinema_video_name(&self) -> String {
        self.cinema
            .youtube
            .as_ref()
            .map_or_else(|| "video".to_owned(), |id| format!("YouTube video {id}"))
    }

    /// The viewer's offsets are kept by the map's hash.
    fn cinema_hash(&self) -> Option<String> {
        let l = self.load.as_ref()?;
        l.loader
            .map_hash
            .clone()
            .or_else(|| {
                l.loader
                    .replay_info
                    .as_ref()
                    .and_then(|r| r["hash"].as_str().map(str::to_owned))
            })
            .filter(|h| !h.is_empty())
    }

    fn cinema_user_offset(&self) -> f64 {
        c::user_offset(
            &self
                .settings
                .get(keys::CINEMA_OFFSETS)
                .cloned()
                .unwrap_or(Json::Null),
            self.cinema_hash().as_deref(),
        )
    }

    fn cinema_map_offset(&self) -> Option<f64> {
        self.cinema.config.as_ref().map(|config| {
            config
                .get("offset")
                .and_then(Json::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        })
    }

    fn cinema_offset_note(&self) -> String {
        if self.cinema_user_offset() == 0.0 {
            return String::new();
        }
        match self.cinema_map_offset() {
            None => "yours".to_owned(),
            Some(map) => format!(
                "map {}{} ms",
                if map > 0.0 { "+" } else { "" },
                js_number(js_round(map))
            ),
        }
    }

    /// 0 resets.
    pub(super) fn cinema_offset(&mut self, delta: f64) {
        self.set_cinema_user_offset(|stored| if delta == 0.0 { 0.0 } else { stored + delta });
    }

    pub(super) fn cinema_total_offset(&mut self, ms: f64) {
        let map = self.cinema_map_offset().unwrap_or(0.0);
        self.set_cinema_user_offset(|_| js_round(ms) - map);
    }

    /// The viewer's offset in ms by the upper-case map hash.
    fn set_cinema_user_offset(&mut self, next: impl FnOnce(f64) -> f64) {
        let Some(hash) = self.cinema_hash() else {
            return;
        };
        let key = hash.to_uppercase();
        let mut all = match self.settings.get(keys::CINEMA_OFFSETS) {
            Some(Json::Obj(o)) => o.clone(),
            _ => Vec::new(),
        };
        let next = next(
            sj::obj_get(&all, &key)
                .and_then(Json::as_f64)
                .unwrap_or(0.0),
        );
        if next == 0.0 {
            sj::obj_remove(&mut all, &key);
        } else {
            sj::obj_set(&mut all, &key, Json::Num(next));
        }
        self.set(keys::CINEMA_OFFSETS, Json::Obj(all));
    }

    pub(super) fn cinema_view(&self) -> (bool, Option<crate::ui::CinemaView>) {
        let status = if self.cinema.status.is_empty() {
            "Off.".to_owned()
        } else {
            self.cinema.status.clone()
        };
        (
            self.cinema.map,
            Some(crate::ui::CinemaView {
                status,
                offset_ms: js_round(
                    self.cinema_map_offset().unwrap_or(0.0) + self.cinema_user_offset(),
                ),
                offset_note: self.cinema_offset_note(),
            }),
        )
    }

    /// The scene Cinema moved the environment to.
    pub(super) fn cinema_moved_scene(&self) -> Option<&str> {
        self.cinema.moved_env.then_some(self.cinema.scene.as_str())
    }

    /// The environment goes back when Cinema moved it.
    fn cinema_close(&mut self, why: &str) {
        let was = self.cinema.config.is_some() || self.cinema.video.is_some();
        self.cinema.video = None;
        self.cinema.sync = None;
        self.cinema.framed = false;
        self.cinema.dead = false;
        self.cinema.screen_aspect = None;
        self.cinema.brightness = 0.0;
        self.player.set_cinema_screen("").ok();
        self.player.set_cinema_env("").ok();
        self.player.set_cinema_video_ready(false);
        self.player.set_cinema_brightness(0.0);
        self.player.set_cinema_still_shown(false);
        self.player.parts_mut().1.cinema.clear_still();
        self.cinema.still_aspect = None;
        self.cinema.still_shown = false;
        if std::mem::take(&mut self.cinema.moved_env) {
            self.cinema_environment(None);
        }
        if was {
            self.event("cinema", json!({"closed": why}));
        }
    }

    /// The replay moves to this scene's pack (None: the map's) unless the viewer chose one. Whether it moved.
    fn cinema_environment(&mut self, scene: Option<&str>) -> bool {
        if self.env_override().is_some() {
            return false;
        }
        let Some(map_scene) = self
            .load
            .as_ref()
            .and_then(|l| l.loader.environment.clone())
        else {
            return false;
        };
        let env = self.data.pack_of(scene.unwrap_or(&map_scene));
        if let Some(l) = &mut self.load {
            l.env = Some(env.clone());
        }
        self.start_env(&env);
        true
    }

    /// The host's refusal ends the video at once; any other failure is tried again once per process and video.
    fn cinema_source_failed(&mut self, why: &str, refused: Option<&str>) {
        static RETRIED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let key = self
            .cinema
            .youtube
            .clone()
            .or_else(|| self.cinema.stream_url.clone())
            .unwrap_or_else(|| "local".into());
        let again = refused.is_none() && !RETRIED.lock().unwrap().contains(&key);
        if !again {
            return self.cinema_failed(refused.unwrap_or(why));
        }
        RETRIED.lock().unwrap().push(key);
        let name = self.cinema_video_name();
        eprintln!("Cinema: the {name} did not load ({why}); trying once more");
        self.cinema.video = None;
        self.player.set_cinema_video_ready(false);
        self.cinema.retry_at = Some(self.ms() + RETRY_MS);
        self.event("cinemaRetry", json!({"why": why}));
        self.cinema_status(&format!("The {name} stopped ({why}): trying once more."));
    }

    /// The scene, and the environment modifications with the screen's placement.
    fn cinema_start(&mut self, video: bool) {
        let Some(config) = self.cinema.config.clone() else {
            return;
        };
        let map_scene = self
            .load
            .as_ref()
            .and_then(|l| l.loader.environment.clone())
            .unwrap_or_default();
        let overrides =
            self.settings.get(keys::CINEMA_ENVIRONMENT_OVERRIDES) != Some(&Json::Bool(false));
        let big_mirror =
            self.settings.get(keys::CINEMA_OVERRIDE_ENVIRONMENT) != Some(&Json::Bool(false));
        let scene = c::cinema_scene(&config, &map_scene, overrides, big_mirror);
        self.cinema.scene = scene.clone();
        if scene != map_scene && self.cinema_environment(Some(&scene)) {
            self.cinema.moved_env = true;
            self.cinema.place_scene = scene;
        } else {
            self.cinema.place_scene = map_scene;
        }
        // The player reads the modifications as serde JSON.
        let to_value = |j: Option<&Json>| {
            j.and_then(|j| serde_json::from_str::<serde_json::Value>(&j.stringify()).ok())
                .unwrap_or(serde_json::Value::Null)
        };
        let env = config.get("environment").filter(|e| e.as_array().is_some());
        let mut mods = json!({"defaults": config.get("disableDefaultModifications") != Some(&Json::Bool(true)), "environment": if env.is_some() { to_value(env) } else { json!([]) }});
        if video {
            // The mod's screen where Chroma's environment enhancement finds it: placed before the video's aspect is known.
            let placed = c::screen_of(
                &config,
                &self.cinema.place_scene,
                16.0 / 9.0,
                None,
                ScreenOptions::default(),
            );
            mods["screen"] = json!({"position": to_value(placed.get("position")), "rotation": to_value(placed.get("rotation"))});
        }
        if let Err(e) = self.player.set_cinema_env(&mods.to_string()) {
            eprintln!("cinema env: {}", e.0);
        }
        self.event("cinema", json!({"scene": self.cinema.scene, "placeScene": self.cinema.place_scene, "moved": self.cinema.moved_env}));
    }

    /// The sync's clock (ms): a render's own, else the app's.
    fn cinema_clock(&self) -> f64 {
        if self.opts.render {
            self.audio.now() * 1000.0
        } else {
            self.ms()
        }
    }

    fn cinema_play(&mut self, input: Input) {
        self.cinema.video = Some(VideoElement::open(input));
        self.cinema.sync = Some(VideoSync::new(self.cinema_clock()));
        self.cinema.framed = false;
        self.player.set_cinema_video_ready(false);
    }

    /// A video that cannot play ends as the mod's without its file: no screen; the modifications only with
    /// forceEnvironmentModifications.
    fn cinema_failed(&mut self, why: &str) {
        self.cinema.dead = true;
        self.cinema.video = None;
        self.player.set_cinema_screen("").ok();
        self.player.set_cinema_brightness(0.0);
        self.player.set_cinema_still_shown(false);
        if !self.cinema.config.as_ref().is_some_and(force_environment) {
            self.player.set_cinema_env("").ok();
            if std::mem::take(&mut self.cinema.moved_env) {
                self.cinema_environment(None);
            }
        }
        let name = self.cinema_video_name();
        eprintln!("Cinema: the {name} did not load ({why})");
        self.cinema_status(&format!("The {name} cannot play: {why}."));
    }

    /// Held shots wait for no video, or for the screen to show the held time's frame with no seek running.
    pub(super) fn cinema_settled(&self) -> bool {
        if self.cinema.dead
            || matches!(self.cinema.config_search, ConfigSearch::Done)
                && self.cinema.config.is_none()
        {
            return true;
        }
        if self.cinema.no_decoder {
            return !matches!(
                self.cinema.still,
                StillState::Loading(..) | StillState::Decoding(..)
            ) && (self.cinema.still_shown
                || !matches!(self.cinema.still, StillState::Image { .. }));
        }
        // No video open yet, or waiting for its retry: the shots' own cap ends the wait.
        let Some(video) = &self.cinema.video else {
            return false;
        };
        if video.failed.is_some() {
            return true;
        }
        let element = cinema_element(video, self.cinema.youtube.is_some());
        self.cinema.framed
            && !element.seeking
            && video
                .last_frame()
                .zip(self.cinema.previous_target)
                .is_some_and(|(ts, t)| (ts - t).abs() < 0.1)
    }

    /// A render starts once the video is open, or there is none to wait for.
    pub(super) fn cinema_render_ready(&self) -> bool {
        if !matches!(self.cinema.config_search, ConfigSearch::Done) {
            return false;
        }
        if self.cinema.dead || self.cinema.no_decoder || self.cinema.config.is_none() {
            return true;
        }
        // a screen showing at the start shows its frame at once, as when a paused playback starts
        match &self.cinema.video {
            Some(video) => {
                video.failed.is_some()
                    || video.ready
                        && (!self.cinema.want_frames
                            || self.cinema.framed && self.cinema.brightness > 0.0)
            }
            None => self.cinema.retry_at.is_none(),
        }
    }

    pub(super) fn cinema_report(&self) -> serde_json::Value {
        let v = self.cinema.video.as_ref();
        let names: Vec<String> = c::CONFIG_NAMES.iter().map(|s| (*s).to_owned()).collect();
        json!({"map": self.cinema.map, "noDecoder": self.cinema.no_decoder, "status": self.cinema.status, "from": self.cinema.from, "scene": self.cinema.scene, "copies": self.cinema.copies, "copyMsMean": if self.cinema.copies > 0 { self.cinema.copy_ms / self.cinema.copies as f64 } else { 0.0 }, "seeks": self.cinema.seeks, "hardware": v.map(|v| v.hardware), "size": v.map(|v| [v.width, v.height]), "duration": v.map(|v| v.duration), "decoded": v.map(|v| v.decoded), "brightness": self.cinema.brightness, "names": names})
    }
}
