//! Cinema / BeatSaberTheater videos (web/cinema.js; the pure parts in bsr_shell::cinema).
//!   - The config: the map's own files, else BeatLeader's map folder mirror (when a difficulty suggests or requires
//!     Cinema), else the BeatSaver zip's entry.
//!   - The video: the viewer's copy beside a local map, else YouTube through BeatLeader's proxy, else a direct file;
//!     decoded by video.rs and copied into the engine's video texture every frame.
//!   - The still: the YouTube thumbnail cropped to the screen's aspect, shown before the first frame and while a failed
//!     video waits for its retry.

use bsr_shell::cinema::{self as c, Act, FrameIn, ScreenOptions, Source, Still, Sync};
use bsr_shell::json::{self as sj, Json};
use serde_json::json;

use super::App;
use crate::net::{Cache, Reply};
use crate::video::{Input, VideoElement};

/// Settings that set the video up again.
const SETUP_KEYS: [&str; 4] = [
    "cinemaVideos",
    "cinemaQuality",
    "cinemaOverrideEnvironment",
    "cinemaEnvironmentOverrides",
];
/// Settings that place the screen again.
const SHAPE_KEYS: [&str; 3] = [
    "cinemaCurvedScreen",
    "cinemaTransparency",
    "cinemaCornerRoundness",
];

#[derive(Default)]
enum Look {
    /// The session is not in yet.
    #[default]
    Waiting,
    /// The mirror's CONFIG_NAMES[i] asked for.
    Mirror(usize, u64),
    Zip(u64),
    Done,
}

/// A failed video's second try after this long.
const RETRY_MS: f64 = 1500.0;

#[derive(Clone)]
enum Reopen {
    Url(String),
    File(std::path::PathBuf),
}

/// The YouTube thumbnail names, tried in this order.
const STILL_NAMES: [&str; 3] = ["oar2.jpg", "maxresdefault.jpg", "mqdefault.jpg"];

/// Off: not a YouTube video; Loading / Decoding: STILL_NAMES[i].
#[derive(Default)]
enum StillState {
    #[default]
    Off,
    Loading(usize, u64),
    Decoding(
        usize,
        std::sync::mpsc::Receiver<Option<(std::sync::Arc<Vec<u8>>, u32, u32)>>,
    ),
    None,
    /// `aspect`: the video's, as the thumbnail tells it.
    Image {
        rgba: std::sync::Arc<Vec<u8>>,
        w: u32,
        h: u32,
        aspect: f64,
    },
}

/// The centred (x, y, width, height) of a `w` x `h` picture that covers a screen of `aspect`.
pub fn cover_crop(w: u32, h: u32, aspect: f64) -> (u32, u32, u32, u32) {
    let a = if aspect > 0.0 {
        aspect
    } else {
        w as f64 / h as f64
    };
    let (sw, sh) = if w as f64 / h as f64 > a {
        (((h as f64) * a).round() as u32, h)
    } else {
        (w, ((w as f64) / a).round() as u32)
    };
    let (sw, sh) = (sw.clamp(1, w), sh.clamp(1, h));
    ((w - sw) / 2, (h - sh) / 2, sw, sh)
}

#[cfg(test)]
mod still_tests {
    #[test]
    fn cover_crop_as_the_page() {
        use super::cover_crop;
        assert_eq!(cover_crop(1280, 720, 16.0 / 9.0), (0, 0, 1280, 720));
        assert_eq!(cover_crop(1280, 720, 2.39), (0, 92, 1280, 536));
        assert_eq!(cover_crop(1280, 720, 4.0 / 3.0), (160, 0, 960, 720));
        // Math.floor((w - sw) / 2): an odd remainder rounds down.
        assert_eq!(cover_crop(321, 180, 16.0 / 9.0), (0, 0, 320, 180));
    }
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
    pub tick_ms: f64,
    prev_target: Option<f64>,
    /// A seek's (when, target) until its frame shows.
    land: Option<(f64, f64)>,
    /// App::serial of the load it belongs to.
    serial: u32,
    pub map: bool,
    pub status: String,
    look: Look,
    capability: Option<serde_json::Value>,
    config: Option<Json>,
    from: String,
    /// The video's download: its URL, when it started (ms), whether its end was logged.
    stream_url: Option<String>,
    stream_at: f64,
    stream_logged: bool,
    first_frame_ms: Option<f64>,
    video: Option<VideoElement>,
    youtube: Option<String>,
    sync: Option<Sync>,
    scene: String,
    place_scene: String,
    moved_env: bool,
    screen_aspect: Option<f64>,
    framed: bool,
    dead: bool,
    brightness: f64,
    last_ms: Option<f64>,
    settings_sig: String,
    shape_sig: String,
    /// Frames copied, the copies' CPU ms, the sync's seeks.
    pub copies: u64,
    pub copy_ms: f64,
    pub seeks: u64,
    logged: f64,
}

fn names_of(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

impl App {
    fn cinema_sig(&self, keys: &[&str]) -> String {
        keys.iter()
            .map(|k| {
                self.settings
                    .get(k)
                    .map_or_else(|| "undefined".into(), Json::stringify)
            })
            .collect::<Vec<_>>()
            .join("|")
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

    fn cinema_offset_text(&self) -> String {
        let user = c::user_offset(
            &self
                .settings
                .get("cinemaOffsets")
                .cloned()
                .unwrap_or(Json::Null),
            self.cinema_hash().as_deref(),
        );
        let fmt = |ms: f64| {
            format!(
                "{}{} ms",
                if ms > 0.0 { "+" } else { "" },
                sj::js_number(ms.round())
            )
        };
        match self.cinema.config.as_ref().map(|cf| {
            cf.get("offset")
                .and_then(Json::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        }) {
            None if user != 0.0 => format!("{} (yours)", fmt(user)),
            None => fmt(0.0),
            Some(cfg) if user != 0.0 => format!("{} (map {})", fmt(cfg + user), fmt(cfg)),
            Some(cfg) => fmt(cfg),
        }
    }

    /// The viewer's offset in ms by the upper-case map hash; 0 resets.
    pub(super) fn cinema_offset(&mut self, delta: f64) {
        let Some(hash) = self.cinema_hash() else {
            return;
        };
        let key = hash.to_uppercase();
        let mut all = match self.settings.get("cinemaOffsets") {
            Some(Json::Obj(o)) => o.clone(),
            _ => Vec::new(),
        };
        let cur = sj::obj_get(&all, &key)
            .and_then(Json::as_f64)
            .unwrap_or(0.0);
        let next = if delta == 0.0 { 0.0 } else { cur + delta };
        if next == 0.0 {
            sj::obj_remove(&mut all, &key);
        } else {
            sj::obj_set(&mut all, &key, Json::Num(next));
        }
        self.set("cinemaOffsets", Json::Obj(all));
    }

    pub(super) fn cinema_view(&self) -> (bool, Option<crate::ui::CinemaView>) {
        let text = if self.cinema.status.is_empty() {
            "Off.".to_owned()
        } else {
            self.cinema.status.clone()
        };
        (
            self.cinema.map,
            Some(crate::ui::CinemaView {
                status: text,
                offset: self.cinema_offset_text(),
            }),
        )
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

    pub(super) fn cinema_reply(&mut self, r: &Reply) -> bool {
        // The thumbnail decodes on a thread; a name that fails: the next one.
        if let StillState::Loading(i, id) = self.cinema.still {
            if id == r.id {
                match &r.result {
                    Ok(bytes) => {
                        let bytes = bytes.clone();
                        let (tx, rx) = std::sync::mpsc::channel();
                        let _ = std::thread::Builder::new()
                            .name("cinema still".into())
                            .spawn(move || {
                                let img =
                                    image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8());
                                let _ = tx.send(
                                    img.map(|i| (i.width(), i.height(), i.into_raw()))
                                        .map(|(w, h, v)| (std::sync::Arc::new(v), w, h)),
                                );
                            });
                        self.cinema.still = StillState::Decoding(i, rx);
                    }
                    Err(_) => self.cinema_still_next(i + 1),
                }
                return true;
            }
        }
        if let Look::Mirror(i, id) = self.cinema.look {
            if id == r.id {
                match &r.result {
                    Ok(bytes) => self.cinema_found(bytes.clone(), "mirror", c::CONFIG_NAMES[i]),
                    Err(_) => self.cinema_next_mirror(i + 1),
                }
                return true;
            }
        }
        if let Look::Zip(id) = self.cinema.look {
            if id == r.id {
                self.cinema.look = Look::Done;
                let entry = r.result.as_ref().ok().and_then(|zip| {
                    let entries = bsr_format::zip::read_zip(zip).ok()?;
                    c::CONFIG_NAMES.iter().find_map(|n| {
                        entries
                            .iter()
                            .find(|e| e.name.eq_ignore_ascii_case(n))
                            .map(|e| (e.data.clone(), *n))
                    })
                });
                match entry {
                    Some((bytes, name)) => self.cinema_found(bytes, "beatsaver zip", name),
                    None => self.cinema_status("No video config for this map."),
                }
                return true;
            }
        }
        false
    }

    /// STILL_NAMES[i] from i.ytimg.com, or none left.
    fn cinema_still_next(&mut self, i: usize) {
        let Some(id) = self.cinema.youtube.clone() else {
            return;
        };
        match STILL_NAMES.get(i) {
            Some(name) => {
                let url = format!("https://i.ytimg.com/vi/{}/{name}", super::mapview::enc(&id));
                let req = self.net.get(&url, Cache::Immutable, false);
                self.cinema.still = StillState::Loading(i, req);
            }
            None => {
                self.cinema.still = StillState::None;
                println!("Cinema: no thumbnail for {id}");
                self.event("cinemaStill", json!({"none": id}));
            }
        }
    }

    fn cinema_still_input(&self) -> Still {
        match &self.cinema.still {
            StillState::Off => Still::Off,
            StillState::Loading(..) | StillState::Decoding(..) => Still::Loading,
            StillState::None => Still::None,
            StillState::Image { aspect, .. } => Still::Image(*aspect),
        }
    }

    /// The thumbnail cropped to the screen's aspect into the engine's still texture, once that texture exists (else
    /// the next frame).
    fn cinema_still_upload(&mut self) {
        let Some(aspect) = self.cinema.sync.as_ref().and_then(|s| s.aspect) else {
            return;
        };
        let StillState::Image { rgba, w, h, .. } = &self.cinema.still else {
            return;
        };
        let (rgba, w, h) = (rgba.clone(), *w, *h);
        let (x0, y0, cw, ch) = cover_crop(w, h, aspect);
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        for y in y0..y0 + ch {
            let s = ((y * w + x0) * 4) as usize;
            out.extend_from_slice(&rgba[s..s + (cw * 4) as usize]);
        }
        let (gpu, renderer) = self.player.parts_mut();
        let Some(tex) = renderer.cinema.still_texture(&gpu.device, cw, ch) else {
            return;
        };
        gpu.queue.write_texture(
            tex.as_image_copy(),
            &out,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(cw * 4),
                rows_per_image: Some(ch),
            },
            wgpu::Extent3d {
                width: cw,
                height: ch,
                depth_or_array_layers: 1,
            },
        );
        renderer.cinema.still_ready = true;
        self.cinema.still_aspect = Some(aspect);
        self.event(
            "cinemaStill",
            json!({"copied": [cw, ch], "from": [w, h], "aspect": aspect}),
        );
    }

    fn cinema_next_mirror(&mut self, i: usize) {
        let folder = self.load.as_ref().and_then(|l| l.loader.folder_url.clone());
        match (folder, c::CONFIG_NAMES.get(i)) {
            (Some(f), Some(name)) => {
                let id = self.net.get(&format!("{f}{name}"), Cache::Mutable, false);
                self.cinema.look = Look::Mirror(i, id);
            }
            _ => {
                // The BeatSaver zip, whole: its CDNs ignore ranges.
                let zip = self
                    .load
                    .as_ref()
                    .and_then(|l| l.loader.cover_zips.first().cloned());
                match zip {
                    Some(u) => {
                        let id = self.net.get(&u, Cache::Immutable, false);
                        self.cinema.look = Look::Zip(id);
                    }
                    None => {
                        self.cinema.look = Look::Done;
                        self.cinema_status("No video config for this map.");
                    }
                }
            }
        }
    }

    fn cinema_found(&mut self, bytes: Vec<u8>, from: &str, name: &str) {
        self.cinema.look = Look::Done;
        let config = match c::parse_config(&bytes) {
            Ok(Some(cf)) => cf,
            Ok(None) => return self.cinema_status("The video config cannot be read."),
            Err(_) => return self.cinema_status("The video could not be set up."),
        };
        self.cinema.map = true;
        self.cinema.from = format!("{from}: {name}");
        self.event("cinema", json!({"config": from, "name": name}));
        let played = self
            .cinema
            .capability
            .as_ref()
            .map(|cap| (cap["any"].as_bool() == Some(true), cap["played"].as_bool()));
        self.cinema.config = Some(config.clone());
        if let Some((true, Some(false))) = played {
            return self
                .cinema_status("This difficulty has no video (another one of the map has).");
        }
        let local = self
            .load
            .as_ref()
            .and_then(|l| l.loader.local.as_ref().map(|m| m.dir.clone()));
        let quality = self
            .settings
            .get("cinemaQuality")
            .cloned()
            .unwrap_or(Json::Null);
        let mut chosen = None;
        let debug = c::DebugParams {
            video: self.opts.cinema_video.clone(),
            yt: self.opts.cinema_yt.clone(),
            proxy: self.opts.cinema_proxy.clone(),
        };
        for s in c::sources_with(&config, local.is_some(), &quality, &debug) {
            match s {
                Source::Local(names) => {
                    if let Some(p) = local
                        .as_ref()
                        .and_then(|d| names.iter().map(|n| d.join(n)).find(|p| p.is_file()))
                    {
                        chosen = Some((
                            Source::Local(vec![p.display().to_string()]),
                            Some(Input::File(p)),
                        ));
                        break;
                    }
                }
                // A test video's local path.
                Source::File(f) if !f.starts_with("http://") && !f.starts_with("https://") => {
                    let p = std::path::PathBuf::from(&f);
                    chosen = Some((Source::File(f), Some(Input::File(p))));
                    break;
                }
                s => {
                    chosen = Some((s, None));
                    break;
                }
            }
        }
        let force = config.get("forceEnvironmentModifications") == Some(&Json::Bool(true));
        let Some((source, input)) = chosen else {
            if !force {
                return self.cinema_status("The config names no video the viewer can play.");
            }
            self.cinema_start(false);
            return self.cinema_status("Environment changes only (no video).");
        };
        self.cinema.youtube = if let Source::Youtube { id, .. } = &source {
            Some(id.clone())
        } else {
            None
        };
        if self.cinema.youtube.is_some() {
            self.cinema_still_next(0);
        }
        self.cinema_start(true);
        let status = match &source {
            Source::Youtube { id, .. } => format!("YouTube video {id} (config: {from})."),
            _ => format!("Video file (config: {from})."),
        };
        self.cinema_status(&status);
        // No video decoder on this platform (Linux): nothing is downloaded; the frame rules run broken, the still shows.
        if let Some(why) = crate::video::NO_DECODER {
            self.cinema.no_decoder = true;
            self.cinema.sync = Some(Sync::new(self.ms()));
            let name = self.cinema_video_name();
            eprintln!("Cinema: the {name} cannot play here: {why}");
            self.event(
                "cinemaNoVideo",
                json!({"why": why, "video": name, "config": from}),
            );
            return self.cinema_status(&format!(
                "The {name} cannot play: {why} (the thumbnail shows)."
            ));
        }
        match (input, &source) {
            (Some(i), _) => {
                if let Input::File(p) = &i {
                    self.cinema.reopen = Some(Reopen::File(p.clone()));
                }
                self.cinema_play(i)
            }
            (None, Source::Youtube { url, .. } | Source::File(url)) => {
                self.cinema.reopen = Some(Reopen::Url(url.clone()));
                self.cinema_stream(&url.clone());
            }
            _ => {}
        }
    }

    /// Decodes as it downloads; a far seek past the download asks for its bytes with a range request (unless
    /// --no-range-seek).
    fn cinema_stream(&mut self, url: &str) {
        self.cinema.stream_url = Some(url.to_owned());
        self.cinema.stream_at = self.ms();
        self.cinema.stream_logged = false;
        let rx = self.net.stream(url);
        let opener = (!self.opts.no_range_seek).then(|| self.net.opener(url));
        self.cinema_play(Input::Stream(rx, opener));
    }

    /// The host's refusal ends the video at once; any other failure is tried again once per process and video (the
    /// page's `retried` set lives as long as the page).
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
        let overrides = self.settings.get("cinemaEnvironmentOverrides") != Some(&Json::Bool(false));
        let big_mirror = self.settings.get("cinemaOverrideEnvironment") != Some(&Json::Bool(false));
        let scene = c::cinema_scene(&config, &map_scene, overrides, big_mirror);
        self.cinema.scene = scene.clone();
        if scene != map_scene && self.cinema_environment(Some(&scene)) {
            self.cinema.moved_env = true;
            self.cinema.place_scene = scene;
        } else {
            self.cinema.place_scene = map_scene;
        }
        let sv = |j: Option<&Json>| {
            j.and_then(|j| serde_json::from_str::<serde_json::Value>(&j.stringify()).ok())
                .unwrap_or(serde_json::Value::Null)
        };
        let env = config.get("environment").filter(|e| e.as_array().is_some());
        let mut mods = json!({"defaults": config.get("disableDefaultModifications") != Some(&Json::Bool(true)), "environment": if env.is_some() { sv(env) } else { json!([]) }});
        if video {
            // The mod's screen where Chroma's environment enhancement finds it: placed before the video's aspect is known.
            let placed = c::screen_of(
                &config,
                &self.cinema.place_scene,
                16.0 / 9.0,
                None,
                ScreenOptions::default(),
            );
            mods["screen"] = json!({"position": sv(placed.get("position")), "rotation": sv(placed.get("rotation"))});
        }
        if let Err(e) = self.player.set_cinema_env(&mods.to_string()) {
            eprintln!("cinema env: {}", e.0);
        }
        self.event("cinema", json!({"scene": self.cinema.scene, "placeScene": self.cinema.place_scene, "moved": self.cinema.moved_env}));
    }

    fn cinema_play(&mut self, input: Input) {
        self.cinema.video = Some(VideoElement::open(input));
        self.cinema.sync = Some(Sync::new(self.ms()));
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
        let force =
            self.cinema.config.as_ref().is_some_and(|cf| {
                cf.get("forceEnvironmentModifications") == Some(&Json::Bool(true))
            });
        if !force {
            self.player.set_cinema_env("").ok();
            if std::mem::take(&mut self.cinema.moved_env) {
                self.cinema_environment(None);
            }
        }
        let name = self.cinema_video_name();
        eprintln!("Cinema: the {name} did not load ({why})");
        self.cinema_status(&format!("The {name} cannot play: {why}."));
    }

    /// Once per frame, before the player's frame.
    pub(super) fn cinema_tick(&mut self, t: f64, playing: bool) {
        if self.cinema.serial != self.serial {
            self.cinema_close("new load");
            self.cinema = CinemaState {
                serial: self.serial,
                ..CinemaState::default()
            };
            self.cinema.settings_sig = self.cinema_sig(&SETUP_KEYS);
            self.cinema.shape_sig = self.cinema_sig(&SHAPE_KEYS);
        }
        let Some(l) = &self.load else { return };
        if l.loader.session.is_none() || self.opts.held.is_some() && self.opts.bench.is_some() {
            return;
        }
        let sig = self.cinema_sig(&SETUP_KEYS);
        if sig != self.cinema.settings_sig {
            self.cinema.settings_sig = sig;
            self.cinema_close("setting");
            let map = self.cinema.map;
            self.cinema = CinemaState {
                serial: self.serial,
                map,
                settings_sig: self.cinema.settings_sig.clone(),
                shape_sig: self.cinema.shape_sig.clone(),
                ..CinemaState::default()
            };
        }
        let shape = self.cinema_sig(&SHAPE_KEYS);
        if shape != self.cinema.shape_sig {
            self.cinema.shape_sig = shape;
            self.cinema.screen_aspect = None;
            if let Some(s) = &mut self.cinema.sync {
                s.aspect = None;
            }
        }
        // The config: the map's files, the local folder, the mirror, the zip.
        if matches!(self.cinema.look, Look::Waiting) {
            let cap: Option<serde_json::Value> =
                serde_json::from_str(&self.player.map_cinema_capability())
                    .ok()
                    .filter(|v: &serde_json::Value| v.is_object());
            let any = cap
                .as_ref()
                .is_some_and(|c| c["any"].as_bool() == Some(true));
            let own = c::CONFIG_NAMES
                .iter()
                .find_map(|n| self.player.map_extra_file(n).map(|b| (b, *n)));
            self.cinema.map = any || own.is_some();
            self.cinema.capability = cap;
            if !self.settings.truthy("cinemaVideos") {
                self.cinema.look = Look::Done;
                self.cinema_status("Off.");
                return;
            }
            self.cinema_status("Looking for the video config…");
            if let Some((bytes, name)) = own {
                self.cinema_found(bytes, "map", name);
            } else if let Some(dir) = self
                .load
                .as_ref()
                .and_then(|l| l.loader.local.as_ref().map(|m| m.dir.clone()))
            {
                match c::CONFIG_NAMES
                    .iter()
                    .find_map(|n| std::fs::read(dir.join(n)).ok().map(|b| (b, *n)))
                {
                    Some((b, n)) => self.cinema_found(b, "folder", n),
                    None => {
                        self.cinema.look = Look::Done;
                        self.cinema_status("No video config for this map.");
                    }
                }
            } else if any
                && self
                    .load
                    .as_ref()
                    .is_some_and(|l| l.loader.folder_url.is_some())
            {
                self.cinema_next_mirror(0);
            } else {
                self.cinema.look = Look::Done;
                self.cinema_status("No video config for this map.");
            }
        }
        let Some(config) = self.cinema.config.clone() else {
            return;
        };
        if self.cinema.retry_at.is_some_and(|at| self.ms() >= at) {
            self.cinema.retry_at = None;
            match self.cinema.reopen.clone() {
                Some(Reopen::Url(u)) => self.cinema_stream(&u),
                Some(Reopen::File(p)) => self.cinema_play(Input::File(p)),
                None => {}
            }
        }
        if let StillState::Decoding(i, rx) = &self.cinema.still {
            let i = *i;
            match rx.try_recv() {
                Ok(Some((rgba, w, h))) if w > 120 && h > 0 => {
                    let aspect = if STILL_NAMES[i] == "oar2.jpg" {
                        w as f64 / h as f64
                    } else {
                        16.0 / 9.0
                    };
                    self.event(
                        "cinemaStill",
                        json!({"loaded": STILL_NAMES[i], "size": [w, h], "aspect": aspect}),
                    );
                    self.cinema.still = StillState::Image { rgba, w, h, aspect };
                }
                Ok(_) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.cinema_still_next(i + 1)
                }
                Err(_) => {}
            }
        }
        // A failed video waiting for its retry, or no decoder at all: the frame rules run on, broken (the still shows).
        let waiting = self.cinema.video.is_none()
            && (self.cinema.retry_at.is_some() || self.cinema.no_decoder);
        if self.cinema.sync.is_none() || (self.cinema.video.is_none() && !waiting) {
            return;
        }
        let now = self.ms();
        let dt = self.cinema.last_ms.map_or(0.0, |p| (now - p) / 1000.0);
        self.cinema.last_ms = Some(now);
        let youtube = self.cinema.youtube.is_some();
        let user_ms = c::user_offset(
            &self
                .settings
                .get("cinemaOffsets")
                .cloned()
                .unwrap_or(Json::Null),
            self.cinema_hash().as_deref(),
        );
        let speed = self.audio.clock.speed;
        if let Some(e) = self.cinema.video.as_ref().and_then(|v| v.failed.clone()) {
            let refused = self.cinema.video.as_ref().and_then(|v| v.refused.clone());
            return self.cinema_source_failed(&e, refused.as_deref());
        }
        // The newest frame, while the screen is due.
        let frame = self.cinema.video.as_mut().and_then(|v| v.tick(dt));
        let want = self
            .cinema
            .sync
            .as_ref()
            .is_some_and(|s| s.aspect.is_some());
        if let (Some(f), true) = (frame, want) {
            let a = std::time::Instant::now();
            let (gpu, renderer) = self.player.parts_mut();
            if let Some(tex) = renderer
                .cinema
                .video_texture(&gpu.device, f.width, f.height)
            {
                gpu.queue.write_texture(
                    tex.as_image_copy(),
                    &f.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(f.width * 4),
                        rows_per_image: Some(f.height),
                    },
                    wgpu::Extent3d {
                        width: f.width,
                        height: f.height,
                        depth_or_array_layers: 1,
                    },
                );
                self.player.set_cinema_video_ready(true);
                self.cinema.framed = true;
                self.cinema.copies += 1;
                self.cinema.copy_ms += a.elapsed().as_secs_f64() * 1000.0;
                if self.cinema.first_frame_ms.is_none() {
                    let ms = now - self.cinema.stream_at;
                    self.cinema.first_frame_ms = Some(ms);
                    self.event(
                        "cinemaFirstFrame",
                        json!({"msSinceTheVideoWasAsked": (ms * 10.0).round() / 10.0, "ts": f.ts}),
                    );
                }
            }
        }
        // The streamed download's end, logged as the requests are.
        if !self.cinema.stream_logged {
            if let Some((from, status, ms, bytes)) =
                self.cinema.video.as_ref().and_then(|v| v.downloaded)
            {
                self.cinema.stream_logged = true;
                let url = self.cinema.stream_url.clone().unwrap_or_default();
                println!(
                    "{}",
                    json!({"event": "request", "url": url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
                );
            }
        }
        let (duration, aspect, element) = match self.cinema.video.as_mut() {
            Some(video) => (
                c::duration_of(&config, video.duration, false),
                video.aspect(),
                video.element(youtube, true),
            ),
            None => (
                c::duration_of(&config, 0.0, true),
                None,
                c::Element::default(),
            ),
        };
        let still = self.cinema_still_input();
        let still_ready = self.cinema.still_aspect.is_some()
            && self.cinema.still_aspect == self.cinema.sync.as_ref().and_then(|s| s.aspect)
            && self.player.cinema_still_ready();
        let input = FrameIn {
            t,
            playing,
            speed,
            now,
            broken: waiting,
            aspect,
            still,
            still_ready,
            framed: self.cinema.framed && !waiting,
            duration,
            user_ms,
            element,
        };
        let out = self
            .cinema
            .sync
            .as_mut()
            .unwrap()
            .frame(&config, youtube, &input);
        let sync_aspect = self.cinema.sync.as_ref().and_then(|s| s.aspect);
        if let Some(video) = self.cinema.video.as_mut() {
            for a in &out.acts {
                match a {
                    Act::Play => video.play(),
                    Act::Pause => video.pause(),
                    Act::Seek(v) => {
                        video.seek(*v);
                        self.cinema.seeks += 1;
                    }
                    Act::Rate(r) => video.rate(*r),
                    Act::PreloadAuto => {}
                }
            }
        }
        // The screen again for a new aspect, or when the shape settings changed.
        if let Some(aspect) = out.placed.or(self
            .cinema
            .screen_aspect
            .is_none()
            .then_some(sync_aspect)
            .flatten())
        {
            self.cinema.screen_aspect = Some(aspect);
            let s = &self.settings;
            let rn = s.num("cinemaCornerRoundness");
            let o = ScreenOptions {
                curved: s.get("cinemaCurvedScreen") != Some(&Json::Bool(false)),
                transparent: s.get("cinemaTransparency") != Some(&Json::Bool(false)),
                roundness: if rn.is_finite() {
                    rn.clamp(0.0, 100.0) / 100.0
                } else {
                    0.0
                },
            };
            let screen = c::screen_of(
                &config,
                &self.cinema.place_scene,
                aspect,
                c::cc_of(&config).as_ref(),
                o,
            );
            if let Err(e) = self.player.set_cinema_screen(&screen.stringify()) {
                eprintln!("cinema screen: {}", e.0);
            }
            self.event("cinema", json!({"screen": aspect}));
        }
        if out.want_still && !still_ready {
            self.cinema_still_upload();
        }
        if out.still_shown != self.cinema.still_shown {
            self.cinema.still_shown = out.still_shown;
            self.player.set_cinema_still_shown(out.still_shown);
            self.event("cinemaStill", json!({"shown": out.still_shown}));
        }
        if out.brightness != self.cinema.brightness {
            self.cinema.brightness = out.brightness;
            self.player.set_cinema_brightness(out.brightness as f32);
        }
        // A target jump (a seek) is timed until the shown frame is within 0.5 s of it.
        if self
            .cinema
            .prev_target
            .is_some_and(|p| (out.target - p).abs() > 2.0)
        {
            self.cinema.land = Some((now, out.target));
        }
        self.cinema.prev_target = Some(out.target);
        if let Some((since, from)) = self.cinema.land {
            if self
                .cinema
                .video
                .as_ref()
                .and_then(|v| v.last_frame())
                .is_some_and(|ts| (ts - out.target).abs() < 0.5)
            {
                self.cinema.land = None;
                self.event(
                    "cinemaLanded",
                    json!({"ms": ((now - since) * 10.0).round() / 10.0, "target": from}),
                );
            }
        }
        if now - self.cinema.logged >= 1000.0 && self.cinema.video.is_some() {
            self.cinema.logged = now;
            let v = self.cinema.video.as_ref().unwrap();
            let e = v.element(youtube, true);
            self.event("cinemaSync", json!({"t": t, "target": out.target, "video": e.time, "frame": v.last_frame(), "playing": playing, "seeking": e.seeking, "brightness": out.brightness, "copies": self.cinema.copies, "seeks": self.cinema.seeks}));
        }
    }

    /// Held shots wait for no video, or for the screen to show the held time's frame with no seek running.
    pub(super) fn cinema_settled(&self) -> bool {
        if self.cinema.dead
            || matches!(self.cinema.look, Look::Done) && self.cinema.config.is_none()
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
        let Some(v) = &self.cinema.video else {
            return false;
        };
        if v.failed.is_some() {
            return true;
        }
        let e = v.element(self.cinema.youtube.is_some(), true);
        self.cinema.framed
            && !e.seeking
            && v.last_frame()
                .zip(self.cinema.prev_target)
                .is_some_and(|(ts, t)| (ts - t).abs() < 0.1)
    }

    pub(super) fn cinema_report(&self) -> serde_json::Value {
        let v = self.cinema.video.as_ref();
        json!({"map": self.cinema.map, "noDecoder": self.cinema.no_decoder, "status": self.cinema.status, "from": self.cinema.from, "scene": self.cinema.scene, "copies": self.cinema.copies, "copyMsMean": if self.cinema.copies > 0 { self.cinema.copy_ms / self.cinema.copies as f64 } else { 0.0 }, "seeks": self.cinema.seeks, "hardware": v.map(|v| v.hardware), "size": v.map(|v| [v.width, v.height]), "duration": v.map(|v| v.duration), "decoded": v.map(|v| v.decoded), "brightness": self.cinema.brightness, "names": names_of(&c::CONFIG_NAMES)})
    }
}
