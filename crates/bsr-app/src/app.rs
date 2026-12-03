//! The app's core, independent of the window (web/main.js): the load lifecycle, the frame (song time, cameras, render
//! into the scene texture), the settings' calls to bsr-player and the platform services, hit sounds, Vivify, hot
//! reload and held shots.

use std::path::PathBuf;

use bsr_engine::gpu::Gpu;
use bsr_player::Player;
use bsr_shell::camera::{CameraParams, Cameras};
use bsr_shell::hitplan::Choice;
use bsr_shell::json::Json;
use bsr_shell::settings::{self, Settings};
use bsr_shell::settings_apply::{Applier, Call};
use serde_json::{json, Value};

use crate::audio::{Audio, OutputKind, SongEvent};
use crate::data::{Data, Location};
use crate::gpu::{Scene, SCENE_VIEW};
use crate::hits::{self, HitSounds};
use crate::load::{Loader, Song, Source};
use crate::net::{Cache, Net, Reply};
use crate::vivify::VivifyLoad;
use crate::watch::Watch;

#[path = "app_mapview.rs"]
mod mapview;
use mapview::{Art, Leaderboards, MapView};
#[path = "app_mymaps.rs"]
pub mod mymaps_app;
use mymaps_app::MyMaps;
#[path = "app_extras.rs"]
pub mod extras;
use extras::Random;
#[path = "app_cards.rs"]
mod cards;
use cards::CardState;
#[path = "app_cinema.rs"]
mod cinema_app;
#[path = "app_hsv.rs"]
pub mod hsv_app;
#[path = "app_jump.rs"]
pub mod jump;
#[path = "app_mapsettings.rs"]
mod mapsettings;
#[path = "app_playlist.rs"]
pub mod playlist_app;
#[path = "app_speed.rs"]
pub mod speed;
#[path = "app_vivify_video.rs"]
mod vivify_video_app;

#[path = "app_envshots.rs"]
pub mod envshots;

#[path = "app_links.rs"]
pub mod links_app;

#[path = "app_reesabers.rs"]
pub mod reesabers_app;

// state.json keys the page doesn't have: the UI scale (the browser's zoom there), the disk cache cap in MB and VSync
// (kept out of settings.json, so export / import never sees it; absent: on).
const UI_ZOOM_KEY: &str = "bsr.uiZoom";
pub const CACHE_CAP_KEY: &str = "bsr.cacheCapMb";
pub const CACHE_CAP_MB: u64 = 2048;
const VSYNC_KEY: &str = "bsr.vsync";

/// Set first by main: the startup times are measured from it.
pub static PROCESS_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

const SETUP_SLICE_MS: f64 = 10.0;
/// The most frames a held shot waits past its settle for Vivify's video frames.
const VIDEO_SETTLE: u32 = 900;
/// Environment pipelines per setup step.
const ENV_PIPELINES: u32 = 3;
const CAPTURE_FROZEN_FRAMES: u32 = 61;

/// The command line's options.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub source: Option<Source>,
    /// ?t=: the held comparison time.
    pub held: Option<f64>,
    /// ?time= in seconds.
    pub start_time: f64,
    /// ?time= was given: the first load plays at once.
    pub time_param: bool,
    /// ?speed= in percent: kept over the replays' own speed.
    pub speed: Option<f64>,
    /// The game's view (GAME_SETTINGS as the page layer).
    pub game_settings: bool,
    /// Plays at once (the page's gesture / autoplayOnLoad).
    pub play: bool,
    pub audio: Option<OutputKind>,
    pub mix_out: Option<PathBuf>,
    pub master: f32,
    pub data_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub settings_file: Option<PathBuf>,
    /// --set: the page layer, never saved.
    pub set: Vec<(String, Json)>,
    pub camera: CameraParams,
    /// Held shots: (x, y, z, yaw, pitch) poses, fov, frames to settle, the output prefix.
    pub poses: Vec<[f64; 5]>,
    pub fov: f64,
    pub settle: u32,
    pub out: Option<PathBuf>,
    /// URL substrings answered as offline (tests).
    pub offline: Vec<String>,
    pub fail_once: Vec<String>,
    pub net_throttle_mbps: f64,
    /// Cinema's far seeks without range requests.
    pub no_range_seek: bool,
    pub hold_request: Vec<String>,
    /// ?whole=1: downloadFilesFirst.
    pub whole: bool,
    /// ?mirror=0: maps from their zips only.
    pub no_mirror: bool,
    /// ?vivify=0
    pub no_vivify: bool,
    /// ?swap=0: map-view switches load anew.
    pub no_swap: bool,
    /// ?watch=poll
    pub watch_poll: bool,
    /// ?diag=1: the frame line and the main thread's gaps.
    pub diag: bool,
    pub cinema_video: Option<String>,
    pub cinema_yt: Option<String>,
    pub cinema_proxy: Option<String>,
    /// ?bundles=0|1: the environment's render bundles.
    pub draw_bundles: Option<bool>,
    /// ?jd=: the first load's jump distance.
    pub jd: Option<f64>,
    /// --script: actions at song times, or wall times as "w<sec>:<action>".
    pub script: Vec<(f64, String)>,
    pub exit_after: Option<f64>,
    pub report: Option<PathBuf>,
    /// Wider than 600 CSS px: the Back side view's default.
    pub wide: bool,
    /// Per frame [now, ctx, music song time, playing, record start, record tap, record playback, running, speed].
    pub clock_log: Option<PathBuf>,
    /// ?bench=<fps>: the held time swept at fps, to `bench_end` (else the replay's end).
    pub bench: Option<f64>,
    pub bench_end: Option<f64>,
    /// The settings file is read, never written.
    pub no_save: bool,
    /// The decoded song's channel 0 as raw f32.
    pub song_dump: Option<PathBuf>,
    /// The startup pipelines created a second time (the shader compiler's share).
    pub startup_profile: bool,
    /// ?hsvConfig=<id>
    pub hsv_config: Option<String>,
    /// ?reesetup= / ?reesaber=: the link's ReeSabers setup.
    pub reesetup: Option<String>,
    pub reesaber: Option<String>,
    /// Tests: another ReeSabers library than the bundled one, another API base for the presets portal.
    pub reesabers_module: Option<PathBuf>,
    pub reesabers_api: Option<String>,
    /// ?playlist=<id | guid>
    pub playlist: Option<String>,
    /// Else state.json's bsr.cacheCapMb, else 2048.
    pub cache_cap_mb: Option<u64>,
    pub cache_dry: bool,
    /// The start's eviction pass runs this many seconds late.
    pub cache_evict_at: Option<f64>,
    /// Every random environment picture is the first one (the page's Math.random() = 0).
    pub env_shot_first: bool,
    /// Held shots keep the HUD.
    pub shot_hud: bool,
    /// ?env=<pack> next to a replay, over the setting.
    pub env: Option<String>,
    /// My maps' folder for this run, not kept.
    pub maps_folder: Option<PathBuf>,
    /// A test panic after this many seconds.
    pub panic_at: Option<f64>,
    /// This run's VSync over state.json's, not kept.
    pub vsync: Option<bool>,
    /// The launch's refused link: the reason, shown once.
    pub link_refused: Option<String>,
    /// None of the automation switches.
    pub interactive: bool,
    pub instance_name: Option<String>,
    /// The start page's file-association card in an automated run.
    pub assoc_card: bool,
    /// ?zen=1, ?zenWalls=, ?hide=, ?hud=, ?stream=1
    pub view: bsr_shell::query::View,
}

struct Load {
    loader: Loader,
    env: Option<String>,
    env_done: bool,
    song_ready: bool,
    song_handled: bool,
    held_pcm: bool,
    vivify: Option<VivifyLoad>,
    vivify_checked: bool,
    vivify_done: bool,
    /// The played difficulty asks for Vivify content.
    vivify_map: bool,
    session_seen: bool,
    ready: bool,
    started: bool,
    drawn: bool,
    shown: bool,
    gesture: bool,
    start_time: f64,
    keep_song: bool,
    watch: Option<Watch>,
    reload_at: Option<std::time::Instant>,
    /// The replay's end was reached: the song paused; a play restarts.
    finished: bool,
    /// The replay player's profile was handed on, or its request.
    player_seen: bool,
    player_req: Option<u64>,
    /// A preview, or a replay opened from its leaderboard.
    map_view: Option<MapView>,
    /// A switch inside the map view: the map session kept, the song held at the switch and resumed with the new
    /// session when it was playing.
    swap: bool,
    resume: bool,
    /// The score playing in the map view (the leaderboard marks it).
    score_id: Option<String>,
    /// Why the song plays no sound (an MP3 / FLAC song, an unreadable file), shown until then.
    song_note: Option<(String, std::time::Instant)>,
}

enum EnvStage {
    Fetching(u64),
    Stepping,
}

pub struct App {
    pub player: Player,
    pub scene: Scene,
    pub net: Net,
    data: Data,
    pub audio: Audio,
    pub settings: Settings,
    applier: Applier,
    pub cameras: Cameras,
    pub hits: HitSounds,
    load: Option<Load>,
    loads: u32,
    /// The viewer acted: later loads play at once.
    had_gesture: bool,
    /// The session's difficulty is a Chroma map (the settings' Chroma tab shows).
    chroma_map: bool,
    objects: Option<u64>,
    objects_loaded: bool,
    sfx: Option<u64>,
    loaded_env: Option<String>,
    env_loading: Option<(String, EnvStage)>,
    /// The Environment tab's parts and when they were read: re-read each second, as a Chroma show's geometry joins
    /// once bound.
    env_parts: (Option<std::time::Instant>, Vec<(String, String, String)>),
    pub opts: Options,
    last_frame: Option<f64>,
    saved_at: f64,
    pub frames: u64,
    /// CPU ms per frame (prepare + render).
    pub frame_ms: Vec<f32>,
    /// ?diag=1: the last frame's start, the gaps logged, the line (made every 30 frames).
    diag_beat: Option<std::time::Instant>,
    diag_gaps: u32,
    diag_text: Option<String>,
    pub log: Vec<Value>,
    pub exit: bool,
    shot: Option<(usize, u32)>,
    pub shots: Vec<PathBuf>,
    script_at: usize,
    pub first_frame_ms: Option<f64>,
    pub ready_ms: Option<f64>,
    t0: std::time::Instant,
    playing_since: Option<f64>,
    pub reloads: Vec<Value>,
    song_length: f64,
    settings_path: Option<PathBuf>,
    /// This frame's music song time (no sound delay), for the clock log.
    music_t: f64,
    clock_log: Option<std::io::BufWriter<std::fs::File>>,
    bench_frame: u64,
    bench_done: bool,
    /// [t, cpu ms] per frame.
    pub bench: Vec<[f64; 2]>,
    /// The process's CPU seconds at the sweep's start and end.
    bench_cpu: (Option<f64>, Option<f64>),
    /// Its threads' CPU ms by name (platform::thread_cpu) at the sweep's start and end.
    bench_threads: (Vec<(String, u32, f64)>, Vec<(String, u32, f64)>),
    /// [ms since start, URL or path, from, ms, bytes or the error] per reply.
    requests: Vec<Value>,
    /// Startup phases, ms since the process started.
    init_marks: Vec<(String, f64)>,
    /// The map preview's Auto-cut / Pass-through, kept across loads.
    pub pass_through: bool,
    /// The map preview plays in Zen Mode, kept across previews.
    pub zen: bool,
    /// A map-view switch staged beside `load`, which plays on until the switch is made.
    pending: Option<Load>,
    /// Loads opened so far (the UI's per-load state).
    serial: u32,
    cover: Option<(u32, Option<std::sync::Arc<Vec<u8>>>)>,
    /// The last frame's scene time, for the UI.
    ui_time: f64,
    pending_file: Option<(
        crate::platform::FileDialog,
        std::sync::mpsc::Receiver<Vec<PathBuf>>,
    )>,
    /// The hit sound choice a cancelled Custom file dialog goes back to.
    hit_sound_previous: Option<String>,
    /// None when the HUD's assets did not decode.
    overlay: Option<crate::overlay::Overlay>,
    /// HitScoreVisualizer configs on their way: (request, id, shared ?hsvConfig= or the player's).
    hsv_req: Vec<(u64, String, bool)>,
    hsv_ui: hsv_app::HsvApp,
    playlist: playlist_app::PlaylistState,
    cinema: cinema_app::CinemaState,
    vvideos: vivify_video_app::VivifyVideos,
    pub env_shots: envshots::EnvShots,
    assoc: links_app::AssocUi,
    /// The app's own playlists' listing, read at most every 2 s.
    own_playlists: Option<(
        std::time::Instant,
        std::sync::Arc<playlist_app::OwnPlaylists>,
    )>,
    /// The last second's frame times, for the HUD's FPS texts.
    frame_times: std::collections::VecDeque<f64>,
    fps_text: (f64, f64, f64),
    /// Per load serial.
    timeline: Option<(
        u32,
        Option<std::sync::Arc<crate::ui::timeline::TimelineData>>,
    )>,
    /// The start page's trending replays and maps: (fetched at ms, the list); requests are (id, list, cover index).
    start_lists: [Option<(f64, crate::ui::StartList)>; 2],
    start_reqs: Vec<(u64, usize, Option<usize>)>,
    /// The editor bookmarks of the timeline's load.
    bookmarks: Option<std::sync::Arc<Vec<crate::ui::timeline::Bookmark>>>,
    /// The map view's spectrogram: (load serial, its thread's answer, the picture).
    spectrum: Option<(
        u32,
        Option<std::sync::mpsc::Receiver<std::sync::Arc<Vec<u8>>>>,
        Option<std::sync::Arc<Vec<u8>>>,
    )>,
    pub store: crate::store::Store,
    /// The map view's precision boxes: [[n, d], [n, d]].
    pub precision: [[u32; 2]; 2],
    wheel_steps: bsr_shell::mapview::WheelSteps,
    lb_page: u32,
    lb: Leaderboards,
    /// (text, icon, since)
    notice: Option<(String, &'static str, std::time::Instant)>,
    /// What the player's Vivify content was converted for (text drawn, has text): a map-view switch keeps it when it
    /// fits the next replay.
    vivify_content: Option<(bool, bool)>,
    /// The played difficulty's BPM timeline, per load serial.
    timing: Option<(u32, std::sync::Arc<bsr_format::timing::BpmTimeline>)>,
    my_maps: MyMaps,
    /// The bar's cover and the replay player's avatar.
    art: Art,
    random: Random,
    /// The master volume before M muted it.
    muted_volume: Option<f64>,
    /// Minimized: `frame` runs the logic only.
    pub hidden: bool,
    /// The Graphics tab's line about the surface's present modes.
    pub present_text: String,
    card: CardState,
    /// The card the UI asked for last frame (true: the map's).
    cards_wanted: Option<bool>,
    speed: speed::Speed,
    skip: extras::IntroSkip,
    map_settings: mapsettings::MapSettingsState,
    jd: jump::Jd,
    ree: reesabers_app::ReeState,
}

/// The start page's lists: the most viewed replays of the past 14 days' scores, the most played maps of the past 7 days.
fn trending_url(which: usize) -> String {
    let api = bsr_shell::sources::api_url("replayx.beatleader.com");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    const DAY: i64 = 86400;
    if which == 0 {
        format!("{api}/scores/all?sortBy=replaysWatched&order=desc&date_from={}&leaderboardContext=general&count=12", now - 14 * DAY)
    } else {
        format!("{api}/maps?leaderboardContext=general&page=1&type=all&date_from={}&date_range=score&sortBy=playcount&order=desc&count=12&allTypes=0&allRequirements=0&duration_from=40", now - 7 * DAY)
    }
}

/// 1.2k, 34k, 5.6M
fn compact_count(n: f64) -> String {
    if n >= 1e6 {
        format!(
            "{}M",
            bsr_shell::json::js_to_fixed(n / 1e6, if n >= 1e7 { 0 } else { 1 })
        )
    } else if n >= 1e3 {
        format!(
            "{}k",
            bsr_shell::json::js_to_fixed(n / 1e3, if n >= 1e4 { 0 } else { 1 })
        )
    } else {
        bsr_shell::json::js_number(n)
    }
}

fn start_items(which: usize, data: &Value) -> Option<Vec<crate::ui::StartItem>> {
    let list = data["data"].as_array()?;
    let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
    Some(
        list.iter()
            .map(|x| {
                if which == 0 {
                    let (lb, p) = (&x["leaderboard"], &x["player"]);
                    let acc = x["accuracy"].as_f64().unwrap_or(0.0);
                    crate::ui::StartItem {
                        open: x["id"]
                            .as_u64()
                            .map(|i| i.to_string())
                            .unwrap_or_else(|| s(&x["id"])),
                        song: s(&lb["song"]["name"]),
                        sub: s(&lb["song"]["mapper"]),
                        difficulty: s(&lb["difficulty"]["difficultyName"]),
                        mode: s(&lb["difficulty"]["modeName"]),
                        player: s(&p["name"]),
                        acc: if acc > 0.0 {
                            format!("{}%", bsr_shell::json::js_to_fixed(acc * 100.0, 2))
                        } else {
                            String::new()
                        },
                        stat: compact_count(x["replaysWatched"].as_f64().unwrap_or(0.0)),
                        cover_url: s(&lb["song"]["coverImage"]),
                        cover: None,
                    }
                } else {
                    let diffs = x["difficulties"].as_array().map_or(0, Vec::len);
                    let plays: f64 = x["difficulties"].as_array().map_or(0.0, |d| {
                        d.iter().map(|d| d["plays"].as_f64().unwrap_or(0.0)).sum()
                    });
                    crate::ui::StartItem {
                        open: s(&x["hash"]),
                        song: s(&x["name"]),
                        sub: s(&x["mapper"]),
                        difficulty: format!(
                            "{diffs} difficult{}",
                            if diffs == 1 { "y" } else { "ies" }
                        ),
                        mode: String::new(),
                        player: String::new(),
                        acc: String::new(),
                        stat: compact_count(plays),
                        cover_url: s(&x["coverImage"]),
                        cover: None,
                    }
                }
            })
            .collect(),
    )
}

/// The colour presets: every environment's default scheme.
pub fn color_schemes() -> &'static [Value] {
    static SCHEMES: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    SCHEMES.get_or_init(|| {
        serde_json::from_str::<Vec<Value>>(include_str!("../../../web/assets/color-schemes.json"))
            .unwrap_or_default()
    })
}

/// Custom, then every preset by its name.
pub fn color_preset_options() -> &'static [(&'static str, &'static str)] {
    static OPTIONS: std::sync::OnceLock<Vec<(&'static str, &'static str)>> =
        std::sync::OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut o = vec![("custom", "Custom")];
        for p in color_schemes() {
            if let (Some(id), Some(name)) = (p["id"].as_str(), p["name"].as_str()) {
                o.push((id, name));
            }
        }
        o
    })
}

/// Covers come from the BeatLeader and BeatSaver CDNs only.
fn cover_host_ok(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|r| r.split('/').next())
        .unwrap_or("");
    [
        "beatleader.xyz",
        "beatleader.com",
        "beatleader.net",
        "beatsaver.com",
    ]
    .iter()
    .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn hooks() -> bsr_player::Hooks {
    use std::sync::OnceLock;
    static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();
    fn now_ms() -> f64 {
        EPOCH
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
            * 1000.0
    }
    fn random() -> f64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static S: AtomicU64 = AtomicU64::new(0);
        let mut x = S.load(Ordering::Relaxed);
        if x == 0 {
            x = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9e37_79b9, |d| d.as_nanos() as u64)
                | 1;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        S.store(x, Ordering::Relaxed);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    fn warn(s: &str) {
        eprintln!("warn: {s}");
    }
    bsr_player::Hooks {
        now_ms,
        random,
        warn,
    }
}

/// The settings file and the cache folder in the per-user folders.
pub fn default_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    let dirs = crate::platform::user_dirs();
    (dirs.config.map(|r| r.join("settings.json")), dirs.cache)
}

/// A gzipped data file, from its URL or the --data-dir folder.
fn fetch_data(net: &mut Net, location: Location) -> u64 {
    match location {
        Location::Url(u) => net.get(&u, Cache::Immutable, true),
        Location::File(p) => net.file(&p, true),
    }
}

fn rgb(v: [f64; 3]) -> [f32; 3] {
    v.map(|x| x as f32)
}

impl App {
    pub fn new(gpu: Gpu, width: u32, height: u32, opts: Options) -> Result<App, String> {
        // The device is open here.
        let start = *PROCESS_START.get_or_init(std::time::Instant::now);
        let since = || (start.elapsed().as_secs_f64() * 10000.0).round() / 10.0;
        let mut init_marks = vec![("device".to_owned(), since())];
        let mut player = Player::new(gpu, SCENE_VIEW, hooks());
        init_marks.push(("player".to_owned(), since()));
        if opts.startup_profile {
            // wgpu's D3D12 backend caches this device's compiled shaders by their HLSL, so a second Renderer pays
            // everything but the shader compiler.
            let g = player.gpu();
            let t = std::time::Instant::now();
            drop(bsr_engine::renderer::Renderer::new(
                &g.device, &g.queue, SCENE_VIEW,
            ));
            init_marks.push((
                "rendererAgainMs".to_owned(),
                (t.elapsed().as_secs_f64() * 10000.0).round() / 10.0,
            ));
            init_marks.push(("afterProfile".to_owned(), since()));
        }
        let scene = Scene::new(player.gpu(), width, height);
        let (settings_default, cache_default) = default_dirs();
        let net = Net::new(
            opts.cache_dir.clone().or(cache_default),
            opts.offline.clone(),
        );
        net.set_proof_switches(
            opts.fail_once.clone(),
            opts.net_throttle_mbps,
            opts.hold_request.clone(),
        );
        let data = Data::new(opts.data_dir.clone());
        let audio = Audio::new(
            opts.audio.clone().unwrap_or(OutputKind::Null),
            opts.mix_out.clone(),
            opts.master,
        )?;
        init_marks.push(("audio".to_owned(), since()));
        // The settings file (the page's localStorage `settings`) under the page layer.
        let file = opts.settings_file.clone().or(settings_default);
        let stored = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let mut page = if opts.game_settings || opts.held.is_some() {
            settings::game_settings()
        } else {
            Vec::new()
        };
        // The URL's view over GAME_SETTINGS.
        for (k, v) in bsr_shell::query::view_page(&opts.view) {
            bsr_shell::json::obj_set(&mut page, &k, v);
        }
        for (k, v) in &opts.set {
            bsr_shell::json::obj_set(&mut page, k, v.clone());
        }
        let mut settings = Settings::new(stored.as_deref(), page, opts.wide);
        settings.take_dirty();
        if opts.game_settings || opts.held.is_some() {
            player.set_comparison(true);
        }
        // Not ?bench, which sweeps the time as playback does.
        if opts.held.is_some() && opts.bench.is_none() {
            player.set_capture_freeze(Some(CAPTURE_FROZEN_FRAMES));
        }
        let (cameras, calls) = Cameras::new(&mut settings, &opts.camera);
        let mut applier = Applier::new(opts.game_settings || opts.held.is_some());
        applier.query_jd = opts.jd;
        let mut app = App {
            player,
            scene,
            net,
            data,
            audio,
            settings,
            applier,
            cameras,
            hits: HitSounds::new(),
            load: None,
            loads: 0,
            had_gesture: false,
            chroma_map: false,
            objects: None,
            objects_loaded: false,
            sfx: None,
            loaded_env: None,
            env_parts: (None, Vec::new()),
            env_loading: None,
            opts,
            last_frame: None,
            saved_at: 0.0,
            frames: 0,
            frame_ms: Vec::new(),
            diag_beat: None,
            diag_gaps: 0,
            diag_text: None,
            log: Vec::new(),
            exit: false,
            shot: None,
            shots: Vec::new(),
            script_at: 0,
            first_frame_ms: None,
            ready_ms: None,
            t0: *PROCESS_START.get_or_init(std::time::Instant::now),
            playing_since: None,
            reloads: Vec::new(),
            song_length: 0.0,
            settings_path: file,
            music_t: 0.0,
            clock_log: None,
            bench_frame: 0,
            bench_done: false,
            bench: Vec::new(),
            bench_cpu: (None, None),
            bench_threads: (Vec::new(), Vec::new()),
            requests: Vec::new(),
            init_marks,
            pass_through: false,
            zen: false,
            pending: None,
            serial: 0,
            cover: None,
            ui_time: 0.0,
            pending_file: None,
            hit_sound_previous: None,
            overlay: match crate::overlay::Overlay::new() {
                Ok(o) => Some(o),
                Err(e) => {
                    eprintln!("hud: {e}");
                    None
                }
            },
            hsv_req: Vec::new(),
            frame_times: std::collections::VecDeque::new(),
            fps_text: (0.0, 0.0, f64::NEG_INFINITY),
            timeline: None,
            start_lists: [None, None],
            start_reqs: Vec::new(),
            bookmarks: None,
            spectrum: None,
            store: crate::store::Store::open(None, true),
            precision: bsr_shell::mapview::DEFAULT_PRECISION,
            wheel_steps: bsr_shell::mapview::WheelSteps::default(),
            lb_page: 1,
            lb: Leaderboards::default(),
            notice: None,
            vivify_content: None,
            timing: None,
            my_maps: MyMaps::default(),
            art: Art::default(),
            random: Random::default(),
            muted_volume: None,
            hidden: false,
            present_text: String::new(),
            card: CardState::default(),
            cards_wanted: None,
            speed: speed::Speed::default(),
            skip: extras::IntroSkip::default(),
            map_settings: mapsettings::MapSettingsState::default(),
            jd: jump::Jd::default(),
            hsv_ui: hsv_app::HsvApp::default(),
            playlist: playlist_app::PlaylistState::default(),
            cinema: cinema_app::CinemaState::default(),
            vvideos: vivify_video_app::VivifyVideos::default(),
            own_playlists: None,
            env_shots: envshots::EnvShots::default(),
            assoc: links_app::AssocUi::default(),
            ree: reesabers_app::ReeState::default(),
        };
        app.env_shots.first = app.opts.env_shot_first;
        app.zen = app.opts.view.zen;
        app.store = crate::store::Store::open(app.settings_path.as_ref(), app.opts.no_save);
        app.assoc_start();
        app.precision = bsr_shell::mapview::parse_precision(
            app.store.text(bsr_shell::mapview::STORAGE_KEY).as_deref(),
        );
        let cap = app
            .opts
            .cache_cap_mb
            .or_else(|| {
                app.store
                    .get(CACHE_CAP_KEY)
                    .and_then(Json::as_f64)
                    .map(|v| v as u64)
            })
            .unwrap_or(CACHE_CAP_MB);
        app.net.set_cache_cap(
            cap << 20,
            app.opts.cache_dry,
            app.opts
                .cache_evict_at
                .map(std::time::Duration::from_secs_f64),
        );
        // The shared hit score config, never in the game's view.
        if let Some(id) = app
            .opts
            .hsv_config
            .clone()
            .filter(|_| !app.applier.game_view)
        {
            app.hsv_request(&id, true);
            if let Some(o) = &mut app.overlay {
                o.url_config = Some((id, None));
            }
        }
        app.ree_init();
        app.clock_log = app
            .opts
            .clock_log
            .as_ref()
            .and_then(|p| std::fs::File::create(p).ok())
            .map(std::io::BufWriter::new);
        if let Some(s) = app.opts.speed {
            app.speed.from_url = true;
            app.set_speed(s / 100.0);
        }
        app.dispatch(calls);
        if let Some(on) = app.opts.draw_bundles {
            app.player.set_draw_bundles(on);
            app.event("drawBundles", json!({"on": on}));
        }
        let init = app.applier.init(&app.settings);
        app.dispatch(init);
        // The shell's own listeners at the start (pitch compensation, the volumes, the sound).
        let shell: Vec<Call> = app
            .applier
            .changed(&app.settings, None)
            .into_iter()
            .filter(|c| !c.is_player())
            .collect();
        app.dispatch(shell);
        // A load's first frame waits for the objects file.
        app.objects = Some(fetch_data(&mut app.net, app.data.objects()));
        if let Some(s) = app.opts.source.clone() {
            app.open(s);
        }
        // ?playlist= beside a score: the panel with that score's item.
        if let Some(p) = app
            .opts
            .playlist
            .clone()
            .filter(|_| !matches!(app.opts.source, Some(Source::Playlist(_))))
        {
            if let Some(Source::Score(id)) = &app.opts.source {
                app.playlist.want_score = Some(id.clone());
            }
            app.playlist_open(&p);
        }
        if let Some(reason) = app.opts.link_refused.take() {
            app.notify(&format!("Link not opened: {reason}"), "link");
        }
        Ok(app)
    }

    pub fn ms(&self) -> f64 {
        self.t0.elapsed().as_secs_f64() * 1000.0
    }

    fn event(&mut self, name: &str, extra: Value) {
        let mut e = json!({"at": (self.ms() * 10.0).round() / 10.0, "event": name});
        if let (Some(o), Some(x)) = (e.as_object_mut(), extra.as_object()) {
            for (k, v) in x {
                o.insert(k.clone(), v.clone());
            }
        }
        println!("{e}");
        self.log.push(e);
    }

    // ---- settings ----

    /// A setting changed (by a key, a script, the cameras): its listeners' calls.
    pub fn set(&mut self, key: &str, value: Json) {
        use bsr_shell::settings_apply::{brighten, SCHEME_KEYS};
        // Custom without a stored sound opens the file dialog; a cancel goes back.
        if key == "hitSoundChoice" {
            let before = self
                .settings
                .get("hitSoundChoice")
                .and_then(Json::as_str)
                .unwrap_or("click")
                .to_owned();
            if value.as_str() == Some("custom") {
                if before != "custom" || self.hit_sound_previous.is_none() {
                    self.hit_sound_previous = Some(before);
                }
                let stored = self
                    .settings
                    .get("hitSound")
                    .and_then(Json::as_str)
                    .is_some_and(|b| !b.is_empty());
                if !stored && self.pending_file.is_none() {
                    let kind = crate::platform::FileDialog::HitSound;
                    self.pending_file =
                        Some((kind, crate::platform::file_dialog(kind, String::new())));
                }
            } else if let Some(v) = value.as_str() {
                self.hit_sound_previous = Some(v.to_owned());
            }
        }
        // A preset sets its scheme and bright event colours; 'custom' or an unknown id changes nothing.
        if key == "colorPreset" {
            let id = value.as_str().unwrap_or("").to_owned();
            let Some(p) = color_schemes()
                .iter()
                .find(|p| p["id"].as_str() == Some(id.as_str()))
            else {
                return;
            };
            for k in SCHEME_KEYS {
                if let Some(v) = p[k].as_str() {
                    self.settings.write(k, Json::str(v));
                }
            }
            for (from, to) in [
                ("redEventColor", "redBrightEventColor"),
                ("blueEventColor", "blueBrightEventColor"),
            ] {
                let c = self
                    .settings
                    .get(from)
                    .map(Json::to_js_string)
                    .unwrap_or_default();
                self.settings.write(to, Json::str(&brighten(&c)));
            }
            self.settings.write("colorPreset", Json::str(&id));
            self.settings.sync();
            let calls = self.applier.changed(&self.settings, Some("colorPreset"));
            self.dispatch(calls);
            return;
        }
        // Background and event colours set their bright variant; a scheme colour makes the preset 'custom'.
        let bright = match key {
            "redBGColor" | "blueBGColor" => Some(key.replace("BG", "BrightBG")),
            "redEventColor" | "blueEventColor" => Some(key.replace("Event", "BrightEvent")),
            _ => None,
        };
        if bright.is_some() || SCHEME_KEYS.contains(&key) {
            let c = value.to_js_string();
            self.settings.write(key, value);
            if let Some(b) = bright {
                self.settings.write(&b, Json::str(&brighten(&c)));
            }
            if SCHEME_KEYS.contains(&key) {
                self.settings.write("colorPreset", Json::str("custom"));
            }
            self.settings.sync();
        } else {
            self.settings.set(key, value);
        }
        let calls = self.applier.changed(&self.settings, Some(key));
        self.dispatch(calls);
        if key == "playlistDifficulties" || key == "playlistPick" {
            self.playlist_difficulties_changed();
        }
    }

    /// ?diag=1: the page's #hud line, made every 30 frames, with the mean frame CPU of the last 120 frames.
    fn diag_line(&mut self) -> Option<String> {
        if !self.opts.diag {
            return None;
        }
        if self.diag_text.is_none() || self.frames % 30 == 0 {
            let n = self.frame_ms.len().min(120);
            let cpu = if n == 0 {
                0.0
            } else {
                self.frame_ms[self.frame_ms.len() - n..]
                    .iter()
                    .map(|c| *c as f64)
                    .sum::<f64>()
                    / n as f64
            };
            let session = self.load.as_ref().and_then(|l| l.loader.session.as_ref());
            let song = session
                .and_then(|s| s["songName"].as_str())
                .unwrap_or("")
                .to_owned();
            let player = self
                .card
                .player
                .as_ref()
                .and_then(|p| p["name"].as_str())
                .map(str::to_owned)
                .or_else(|| {
                    self.load
                        .as_ref()
                        .and_then(|l| l.loader.replay_info.as_ref())
                        .and_then(|r| r["playerName"].as_str())
                        .map(str::to_owned)
                })
                .filter(|p| !p.is_empty());
            let title = if session.is_some() {
                format!(
                    "{song}{}",
                    player.map_or(String::new(), |p| format!(" · {p}"))
                )
            } else {
                String::new()
            };
            let env = self.loaded_env.clone().unwrap_or_default();
            self.diag_text = Some(format!(
                "{env}{} · frame cpu {} ms",
                if title.is_empty() {
                    String::new()
                } else {
                    format!(" · {title}")
                },
                bsr_shell::json::js_to_fixed(cpu, 3)
            ));
        }
        self.diag_text.clone()
    }

    /// The profile colour input: for this replay only (the page saves it only for the logged-in viewer's own).
    fn profile_color(&mut self, i: usize, value: Option<String>) {
        if i >= self.applier.profile.len() {
            return;
        }
        self.applier.profile[i] = value.clone();
        let c = self.applier.colors(&self.settings);
        self.dispatch(vec![c]);
        self.event("profileColor", json!({"key": bsr_shell::settings_apply::PROFILE_KEYS[i], "value": value, "applies": self.applier.profile_applies(&self.settings)}));
    }

    /// Reset colors: the defaults written, the profile scheme unset, then every key applied.
    fn reset_colors(&mut self) {
        for (k, v) in bsr_shell::settings_apply::colors_reset_values() {
            self.settings.write(k, Json::str(v));
        }
        self.applier.profile = Default::default();
        self.settings.sync();
        let calls = self.applier.changed(&self.settings, None);
        self.dispatch(calls);
        self.event("resetColors", json!({}));
    }

    /// Each changed key's listeners.
    fn apply_changed(&mut self, changed: Vec<String>) {
        for k in changed {
            let calls = self.applier.changed(&self.settings, Some(k.as_str()));
            self.dispatch(calls);
        }
    }

    pub fn dispatch(&mut self, calls: Vec<Call>) {
        for c in calls {
            self.call(c);
        }
        for key in self.cameras.take_changed() {
            let calls = self.applier.changed(&self.settings, Some(key));
            for c in calls {
                self.call(c);
            }
        }
    }

    fn call(&mut self, c: Call) {
        let p = &mut self.player;
        let f = |x: f64| x as f32;
        let u = bsr_shell::json::to_uint32;
        match c {
            Call::SetFpv {
                z_offset,
                x_rotation,
                position_smoothing,
                rotation_smoothing,
                force_upright,
                fov,
                upright_tilt,
            } => p.set_fpv(
                f(z_offset),
                f(x_rotation),
                f(position_smoothing),
                f(rotation_smoothing),
                force_upright,
                f(fov),
                f(upright_tilt),
            ),
            Call::SetCameraMode(m) => p.set_camera_mode(u(m)),
            Call::SetFreeCamera {
                x,
                y,
                z,
                yaw,
                pitch,
                fov,
            } => p.set_free_camera(f(x), f(y), f(z), f(yaw), f(pitch), f(fov)),
            Call::SnapCamera => p.snap_camera(),
            Call::SetView {
                no_jumps,
                modifier_visuals,
                smoothing_ms,
                saber_offset,
                tricks,
                highlight_errors,
                highlight_perfect,
            } => p.set_view(
                no_jumps,
                modifier_visuals,
                f(smoothing_ms),
                f(saber_offset),
                tricks,
                highlight_errors,
                highlight_perfect,
            ),
            Call::SetStartJump { kind, value } => p.set_start_jump(u(kind), f(value)),
            Call::SetJump { kind, value } => p.set_jump(u(kind), f(value)),
            Call::SetColors(j) => {
                if let Err(e) = p.set_colors(&j) {
                    eprintln!("colors: {}", e.0);
                }
            }
            Call::SetSwitches {
                debris,
                saber_width,
                game_trail,
            } => p.set_switches(debris, f(saber_width), game_trail),
            Call::SetGameTrail { length, cover } => p.set_game_trail(f(length), f(cover)),
            Call::SetTrailStyle {
                kind,
                length,
                good,
                bad,
                cover,
                tip,
            } => p.set_trail_style(u(kind), f(length), &rgb(good), &rgb(bad), f(cover), tip),
            Call::LoadHeadsetModel => {
                let obj = include_str!("../../../web/assets/models/quest.obj");
                p.set_headset_model(obj);
            }
            Call::SetDebugViews {
                hitboxes,
                axes,
                headset,
                gaze,
                gaze_smoothing_ms,
            } => p.set_debug_views(hitboxes, axes, f(headset), gaze, f(gaze_smoothing_ms)),
            Call::SetGameOptions {
                hide_spawn_effect,
                arc_intensity,
                trail_intensity,
                smoke,
                screen_displacement,
                shockwaves,
                mirror,
                bloom,
            } => p.set_game_options(
                hide_spawn_effect,
                f(arc_intensity),
                f(trail_intensity),
                smoke,
                screen_displacement,
                shockwaves,
                u(mirror),
                bloom,
            ),
            Call::SetAntiAliasing(l) => p.set_anti_aliasing(u(l)),
            Call::SetEffectsFilter(x) => p.set_effects_filter(u(x)),
            Call::SetEnvParts(json) => p.set_env_parts(&json),
            Call::SetSideView {
                index,
                enabled,
                frustum,
                far,
                pan_x,
                pan_y,
            } => p.set_side_view(u(index), enabled, f(frustum), f(far), f(pan_x), f(pan_y)),
            Call::SetSideViewFullscreen(i) => {
                p.set_side_view_fullscreen(bsr_shell::json::to_int32(i))
            }
            Call::SetChroma {
                events_disabled,
                environment_disabled,
                note_colors_disabled,
            } => p.set_chroma(events_disabled, environment_disabled, note_colors_disabled),
            Call::SetNoteStyle {
                scale,
                outline_width,
                gradient_speed,
                outline_glow,
                paints,
            } => p.set_note_style(
                f(scale),
                f(outline_width),
                f(gradient_speed),
                outline_glow,
                &paints,
            ),
            Call::PitchCompensation { enabled, threshold } => {
                self.audio.set_pitch_compensation(enabled, threshold)
            }
            Call::Environment => self.environment_changed(),
            Call::ApplyMap(on) => {
                let changed = self.settings.apply_map(on);
                for k in changed {
                    let calls = self.applier.changed(&self.settings, Some(&k));
                    for c in calls {
                        self.call(c);
                    }
                }
            }
            Call::HitSoundVolume(v) => self.audio.set_hit_volume(v),
            Call::HitSoundTimes => self.refresh_hit_times(),
            Call::HitSoundBuffer => self.refresh_hit_buffer(),
            Call::SongVolume(v) => self.audio.set_song_volume(v),
            Call::MapHotReload => {}
            Call::HitScoreLook => {
                if let Some(o) = &mut self.overlay {
                    o.resolve(&self.settings, self.applier.game_view);
                }
            }
            Call::SetHiddenObjects(m) => p.set_hidden_objects(u(m)),
            Call::ZenWalls => self.zen_walls_changed(),
        }
    }

    /// The replay's BeatLeader player (None between replays) for the card, the avatar, the profile's colors and its hit
    /// score config.
    fn on_player(&mut self, player: Option<&Value>) {
        self.ree_player(player);
        self.card.player = player.cloned();
        self.art.avatar_url = player
            .and_then(|p| p["avatar"].as_str())
            .filter(|a| !a.is_empty())
            .map(str::to_owned);
        let ps = player
            .and_then(|p| p.get("profileSettings"))
            .filter(|v| !v.is_null())
            .map(|v| bsr_shell::json::parse(&v.to_string()).unwrap_or(Json::Null));
        if player.is_none() || ps.is_some() {
            let calls = self.applier.replay_player(&self.settings, ps.as_ref());
            self.dispatch(calls);
        }
        let id = ps
            .as_ref()
            .and_then(|p| p.get("hsvConfigId"))
            .filter(|v| !matches!(v, Json::Null))
            .map(Json::to_js_string);
        let Some(o) = &mut self.overlay else { return };
        if o.player_config.as_ref().map(|(i, _)| i) == id.as_ref() {
            return;
        }
        o.player_config = id.clone().map(|i| (i, None));
        o.resolve(&self.settings, self.applier.game_view);
        if let Some(id) = id.filter(|_| !self.applier.game_view) {
            self.hsv_request(&id, false);
        }
    }

    /// GET /hsvconfig/{id} for the shared config or the replay player's. Without the page's login cookie: public
    /// configs only.
    fn hsv_request(&mut self, id: &str, shared: bool) {
        let url = format!(
            "{}/hsvconfig/{id}",
            bsr_shell::sources::api_url("replayx.beatleader.com")
        );
        let r = self.net.get(&url, Cache::Mutable, false);
        self.hsv_req.push((r, id.to_owned(), shared));
    }

    /// At most once per five minutes, then its covers.
    pub fn load_start_list(&mut self, which: usize) {
        let now = self.ms();
        let fresh = self.start_lists[which]
            .as_ref()
            .is_some_and(|(at, l)| *l != crate::ui::StartList::Failed && now - at < 5.0 * 60_000.0);
        if fresh
            || self
                .start_reqs
                .iter()
                .any(|r| r.1 == which && r.2.is_none())
        {
            return;
        }
        let r = self.net.get(&trending_url(which), Cache::Mutable, false);
        self.start_reqs.push((r, which, None));
        self.start_lists[which] = Some((now, crate::ui::StartList::Loading));
    }

    fn start_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.start_reqs.iter().position(|(r, _, _)| *r == reply.id) else {
            return false;
        };
        let (_, which, item) = self.start_reqs.remove(k);
        let now = self.ms();
        match item {
            None => {
                let items = reply
                    .result
                    .as_ref()
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                    .and_then(|d| start_items(which, &d));
                match items {
                    Some(items) => {
                        for (i, it) in items.iter().enumerate() {
                            if cover_host_ok(&it.cover_url) {
                                let r = self.net.get(&it.cover_url, Cache::Immutable, false);
                                self.start_reqs.push((r, which, Some(i)));
                            }
                        }
                        self.start_lists[which] = Some((now, crate::ui::StartList::Items(items)));
                    }
                    None => self.start_lists[which] = Some((now, crate::ui::StartList::Failed)),
                }
            }
            Some(i) => {
                if let (Some((_, crate::ui::StartList::Items(items))), Ok(bytes)) =
                    (&mut self.start_lists[which], &reply.result)
                {
                    if let Some(it) = items.get_mut(i) {
                        it.cover = Some(std::sync::Arc::new(bytes.to_vec()));
                    }
                }
            }
        }
        true
    }

    /// GET /hsvconfig/{id}: {name, config}; a usable config plays.
    fn hsv_reply(&mut self, reply: &Reply) -> bool {
        let Some(k) = self.hsv_req.iter().position(|(r, _, _)| *r == reply.id) else {
            return false;
        };
        let (_, id, shared) = self.hsv_req.remove(k);
        let data = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        let config = data
            .as_ref()
            .and_then(|d| d.get("config"))
            .map(|c| bsr_shell::json::parse(&c.to_string()).unwrap_or(Json::Null))
            .map(|c| bsr_shell::hsv::load_config(&c))
            .filter(|r| r.usable)
            .and_then(|r| r.config);
        if config.is_none() {
            eprintln!(
                "hit score config {id}: not usable ({})",
                reply
                    .result
                    .as_ref()
                    .map_or_else(|e| e.to_string(), |b| format!("{} bytes", b.len()))
            );
        }
        // The name for the tab's "Playing" line; the shared config's JSON for its Import.
        let name = data
            .as_ref()
            .and_then(|d| d["name"].as_str())
            .unwrap_or("")
            .to_owned();
        if config.is_some() {
            if shared {
                let json = data
                    .as_ref()
                    .map(|d| bsr_shell::json::parse(&d["config"].to_string()).unwrap_or(Json::Null))
                    .unwrap_or(Json::Null);
                self.hsv_ui.shared = Some((id.clone(), name.clone(), json));
                self.hsv_message_pub(
                    &format!("Shared config \"{name}\" plays on this page (import it to keep it)."),
                    false,
                );
            } else {
                self.hsv_ui.player_name = Some(name);
            }
        } else if shared {
            self.hsv_message_pub(&format!("The shared config {id} could not be loaded"), true);
        }
        if let Some(o) = &mut self.overlay {
            let slot = if shared {
                &mut o.url_config
            } else {
                &mut o.player_config
            };
            if slot.as_ref().is_some_and(|(i, _)| *i == id) {
                *slot = Some((id, config));
                o.resolve(&self.settings, self.applier.game_view);
            }
        }
        true
    }

    fn hit_inputs(&self) -> (f64, bool, bool) {
        (
            if self.settings.num("soundDelay").is_nan() {
                0.0
            } else {
                self.settings.num("soundDelay")
            },
            self.settings.truthy("realHitsounds"),
            self.settings.is("badCutSound", "game"),
        )
    }

    fn refresh_hit_times(&mut self) {
        if !self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let (sound_delay, real, bad_game) = self.hit_inputs();
        let player = &self.player;
        let cut = || player.cut_sounds();
        let times = || player.hit_times(true);
        let envs = || player.cut_sound_envelopes();
        let inputs = hits::Inputs {
            sound_delay,
            real,
            bad_game,
            cut_sounds: &cut,
            hit_times: &times,
            envelopes: &envs,
        };
        self.hits.refresh_times(&mut self.audio, &inputs);
    }

    fn refresh_hit_buffer(&mut self) {
        let choice = Choice::from_setting(
            self.settings
                .get("hitSoundChoice")
                .and_then(Json::as_str)
                .unwrap_or("click"),
        );
        let custom = self
            .settings
            .get("hitSound")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|b64| base64(b64));
        if (choice == Choice::Game || self.settings.is("badCutSound", "game"))
            && self.hits.game.is_none()
            && self.sfx.is_none()
        {
            self.sfx = Some(fetch_data(&mut self.net, self.data.sfx()));
        }
        let r = self.hits.set_choice(choice, custom.as_deref());
        self.event("hitSound", json!({"choice": format!("{choice:?}"), "customBytes": custom.as_ref().map(Vec::len), "ok": r.is_ok()}));
        if let Err(e) = r {
            eprintln!("hit sound: {e}");
            // An undecodable custom sound is dropped; the choice stays.
            if choice == Choice::Custom && custom.is_some() {
                self.notify(
                    &format!("The hit sound file does not play: {e}"),
                    "file-import",
                );
                self.set("hitSound", Json::str(""));
            }
        }
        self.refresh_hit_times();
    }

    // ---- loads ----

    pub fn open(&mut self, source: Source) {
        self.open_with(source, false);
    }

    /// `keep_song`: a local map reloaded in place.
    fn open_with(&mut self, mut source: Source, keep_song: bool) {
        // A playlist opens its panel; its first entry then plays.
        if let Source::Playlist(id) = &source {
            let id = id.clone();
            self.playlist_open(&id);
            return;
        }
        // A newer load replaces a staged switch.
        self.drop_pending();
        self.playlist_note_open(&source);
        // A map-view replay opened cold: the score's replay in the map view of its map.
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
        let calls = self.applier.new_load(&self.settings, first);
        self.dispatch(calls);
        self.hits.reset(&mut self.audio);
        self.on_player(None);
        let preview = source.is_preview();
        let calls = self.applier.set_preview(&self.settings, preview);
        self.dispatch(calls);
        let calls = self.cameras.set_preview(&mut self.settings, preview);
        self.dispatch(calls);
        let map_view = match (&source, &cold_view) {
            (Source::Preview { map, .. }, _) => Some(MapView { map: map.clone() }),
            (_, Some((_, map))) => Some(MapView { map: map.clone() }),
            _ => None,
        };
        // A fresh load converts its own Vivify content.
        self.vivify_content = None;
        self.random = Random::default();
        self.skip = extras::IntroSkip::default();
        self.map_settings_new_load();
        self.jd_new_load();
        let mut loader = Loader::new(source, &mut self.player, &mut self.net);
        loader.mark("open");
        // A fresh Zen preview starts once the map's settings request is read (pump: start_zen).
        loader.zen_walls = (preview && self.zen).then(|| self.zen_walls_code());
        loader.zen_hold = loader.zen_walls.is_some();
        // Held, the first load with ?time=, an earlier gesture or autoplayOnLoad play at once.
        let gesture = self.opts.held.is_some()
            || self.opts.play
            || (first && self.opts.time_param)
            || self.had_gesture
            || self.settings.truthy("autoplayOnLoad");
        self.chroma_map = false;
        let start_time = self.opts.held.unwrap_or(self.opts.start_time);
        loader.stream_replays = !(self.settings.truthy("downloadFilesFirst") || self.opts.whole);
        loader.stream_songs = loader.stream_replays;
        loader.mirror = !self.opts.no_mirror;
        (loader.custom_levels, loader.hash_cache) = self.custom_levels_lookup();
        loader.start_time = start_time;
        let score_id = cold_view.map(|(id, _)| id);
        let map_score = score_id.is_some();
        self.load = Some(Load {
            loader,
            env: None,
            env_done: false,
            song_ready: keep_song,
            song_handled: keep_song,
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
            gesture: gesture || keep_song,
            start_time,
            keep_song,
            watch: None,
            reload_at: None,
            finished: false,
            player_seen: false,
            player_req: None,
            map_view,
            swap: false,
            resume: false,
            score_id,
            song_note: None,
        });
        self.event(
            "open",
            json!({"preview": preview, "keepSong": keep_song, "mapScore": map_score}),
        );
        // The loading screen's picture.
        if !keep_song && self.opts.held.is_none() && self.opts.bench.is_none() {
            self.env_load_show(true);
        }
    }

    /// The scene time: the held time, the start time before playback, else the song's + soundDelay.
    pub fn current_time(&mut self) -> f64 {
        if let Some(h) = self.opts.held {
            return h;
        }
        let Some(l) = &self.load else { return 0.0 };
        if !l.started {
            return l.start_time;
        }
        let delay = self.settings.num("soundDelay");
        let music = self.audio.current_time();
        self.music_t = music;
        let t = (music + if delay.is_nan() { 0.0 } else { delay }).max(0.0);
        // A finished replay stands at its end.
        let finished = self.load.as_ref().is_some_and(|l| l.finished);
        if finished {
            t.min(self.duration())
        } else {
            t
        }
    }

    fn playing(&self) -> bool {
        self.load.as_ref().is_some_and(|l| l.started)
            && self.audio.clock.playing
            && self.opts.held.is_none()
    }

    /// At the song's end or the replay's fail time the replay loops or finishes.
    fn check_end(&mut self, t: f64) {
        let duration = self.duration();
        if !self.playing() || !(duration > 0.0) {
            return;
        }
        let fail = self
            .load
            .as_ref()
            .and_then(|l| l.loader.replay_info.as_ref())
            .and_then(|i| i["failTime"].as_f64())
            .unwrap_or(0.0);
        if t >= duration || (fail > 0.0 && t >= fail) {
            if self.settings.truthy("loopReplays") {
                self.seek(0.0);
            } else {
                if let Some(l) = &mut self.load {
                    l.finished = true;
                }
                self.audio.pause();
                self.event("finished", json!({"t": t}));
            }
        }
    }

    /// Whether the end's RESTART SONG panel (a 1 x 0.27 m plane at (0, 1.1, 2) through the last frame's camera) is
    /// under a point of the `w` x `h` view, CSS px.
    pub fn restart_button_at(&self, x: f64, y: f64, w: f64, h: f64) -> bool {
        if !self.overlay.as_ref().is_some_and(|o| o.button_visible()) || w <= 0.0 || h <= 0.0 {
            return false;
        }
        let c: Vec<f64> = self
            .player
            .camera_state()
            .iter()
            .map(|&v| v as f64)
            .collect();
        let (q, f) = (
            [-c[3], -c[4], -c[5], c[6]],
            1.0 / (c[7] * std::f64::consts::PI / 360.0).tan(),
        );
        let rot = |v: [f64; 3]| {
            let [qx, qy, qz, qw] = q;
            let tx = 2.0 * (qy * v[2] - qz * v[1]);
            let ty = 2.0 * (qz * v[0] - qx * v[2]);
            let tz = 2.0 * (qx * v[1] - qy * v[0]);
            [
                v[0] + qw * tx + (qy * tz - qz * ty),
                v[1] + qw * ty + (qz * tx - qx * tz),
                v[2] + qw * tz + (qx * ty - qy * tx),
            ]
        };
        let mut pts = Vec::new();
        for (u, v) in [(-0.5, 0.135), (0.5, 0.135), (0.5, -0.135), (-0.5, -0.135)] {
            let p = rot([u - c[0], 1.1 + v - c[1], 2.0 - c[2]]);
            if p[2] < 0.05 {
                return false;
            }
            pts.push((
                (f / (w / h)) * p[0] / p[2] * w * 0.5 + w * 0.5,
                -f * p[1] / p[2] * h * 0.5 + h * 0.5,
            ));
        }
        // Inside the convex quad: the same side of every edge.
        let sides: Vec<f64> = (0..4)
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
            })
            .collect();
        sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
    }

    pub fn hover_restart(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let on = self.restart_button_at(x, y, w, h);
        if let Some(o) = &mut self.overlay {
            o.set_button_hover(on);
        }
    }

    /// From the beginning, playing.
    pub fn restart(&mut self) {
        let Some(l) = &mut self.load else { return };
        if !l.started {
            return;
        }
        l.finished = false;
        self.audio.seek(0.0);
        if !self.audio.clock.playing {
            self.audio.resume();
        }
        self.hits.resync();
        let calls = self.cameras.snap();
        self.dispatch(calls);
        self.event("restart", json!({}));
    }

    fn duration(&self) -> f64 {
        if self.audio.clock.duration > 0.0 {
            return self.audio.clock.duration;
        }
        let s = self.load.as_ref().and_then(|l| l.loader.session.as_ref());
        s.map_or(0.0, |s| {
            s["replayEnd"]
                .as_f64()
                .unwrap_or(0.0)
                .max(s["songDuration"].as_f64().unwrap_or(0.0))
        })
    }

    /// Clamped to the song.
    pub fn seek(&mut self, t: f64) {
        let d = self.duration();
        let t = t.max(0.0).min(if d > 0.0 { d } else { f64::INFINITY });
        let Some(l) = &mut self.load else { return };
        if l.loader.session.is_none() {
            return;
        }
        l.finished = false;
        if !l.started {
            l.start_time = t;
        } else {
            self.audio.seek(t);
        }
        self.hits.resync();
        let calls = self.cameras.snap();
        self.dispatch(calls);
        self.event("seek", json!({"t": t}));
    }

    /// The page's togglePlay; the first one is the gesture that starts a waiting load.
    pub fn toggle_play(&mut self) {
        self.had_gesture = true;
        let Some(l) = &mut self.load else { return };
        if !l.started {
            l.gesture = true;
            // A load that became ready before any gesture is past maybe_start, which runs only until `ready`.
            self.start_playback();
            return;
        }
        if l.finished {
            self.restart();
            return;
        }
        if self.audio.clock.playing {
            self.audio.pause();
            self.event("pause", json!({}));
        } else {
            self.audio.resume();
            self.hits.resync();
            self.event("resume", json!({}));
        }
    }

    /// The user's speed, without slow motion.
    pub fn base_speed(&self) -> f64 {
        self.speed.base
    }

    /// ?env= next to a replay, else the Environment setting's 'classic' stage; None: the map's.
    fn env_override(&self) -> Option<String> {
        self.opts.env.clone().or_else(|| {
            (self.settings.get("environment").and_then(Json::as_str) == Some("classic"))
                .then(|| "classic".to_owned())
        })
    }

    /// The playing replay moves to the chosen pack; the player's environment steps set its light show up again.
    fn environment_changed(&mut self) {
        let over = self.env_override();
        let Some(l) = &mut self.load else { return };
        let Some(scene) = l.loader.environment.clone() else {
            return;
        };
        let env = over.unwrap_or_else(|| self.data.pack_of(&scene));
        if self.loaded_env.as_deref() == Some(env.as_str())
            || self.env_loading.as_ref().is_some_and(|(p, _)| *p == env)
        {
            return;
        }
        l.env = Some(env.clone());
        self.event("environment", json!({"pack": env, "changed": true}));
        self.start_env(&env);
    }

    /// An inflated pack into the player; its steps follow in `pump`.
    fn env_bytes(&mut self, pack: String, bytes: &[u8]) {
        self.player.env_stream_begin();
        let pushed = self
            .player
            .env_push(bytes)
            .and_then(|_| self.player.env_stream_end());
        match pushed {
            Ok(()) => self.env_loading = Some((pack, EnvStage::Stepping)),
            Err(e) => {
                eprintln!("environment {pack}: {}", e.0);
                self.env_loading = None;
            }
        }
    }

    fn env_reply(&mut self, reply: &Reply) -> bool {
        let Some((pack, EnvStage::Fetching(id))) = &self.env_loading else {
            return false;
        };
        if *id != reply.id {
            return false;
        }
        let pack = pack.clone();
        match &reply.result {
            Ok(bytes) => self.env_bytes(pack, bytes),
            Err(e) => {
                eprintln!("environment {pack}: {e}");
                self.env_loading = None;
            }
        }
        true
    }

    fn start_env(&mut self, pack: &str) {
        if self.loaded_env.as_deref() == Some(pack)
            || self.env_loading.as_ref().is_some_and(|(p, _)| p == pack)
        {
            return;
        }
        // The classic stage isn't on the data CDN: embedded, or the --data-dir folder's file.
        if pack == crate::data::CLASSIC {
            match self.data.classic_file() {
                Some(p) => {
                    let id = self.net.file(&p, true);
                    self.env_loading = Some((pack.to_owned(), EnvStage::Fetching(id)));
                }
                None => {
                    let mut bytes = Vec::with_capacity(crate::data::CLASSIC_PACK.len() * 4);
                    match std::io::Read::read_to_end(
                        &mut flate2::read::GzDecoder::new(crate::data::CLASSIC_PACK),
                        &mut bytes,
                    ) {
                        Ok(_) => self.env_bytes(pack.to_owned(), &bytes),
                        Err(e) => eprintln!("environment classic: gzip: {e}"),
                    }
                }
            }
            return;
        }
        let Some(loc) = self.data.pack(pack) else {
            eprintln!("no pack {pack}");
            return;
        };
        let id = fetch_data(&mut self.net, loc);
        self.env_loading = Some((pack.to_owned(), EnvStage::Fetching(id)));
    }

    /// Once per frame: the network's and the decode's news, the setup slices, the environment steps, Vivify.
    fn pump(&mut self) {
        self.env_shots_tick();
        for r in self.net.poll() {
            let what = match &r.target {
                crate::net::Target::Url(u) => u.clone(),
                crate::net::Target::File(p) => p.display().to_string(),
            };
            let (bytes, error) = match &r.result {
                Ok(b) => (Some(b.len()), None),
                Err(e) => (None, Some(e.to_string())),
            };
            // "at": ms since the start when it arrived; the request went out "ms" before.
            println!(
                "{}",
                json!({"event": "request", "at": (self.ms() * 10.0).round() / 10.0, "url": what, "from": r.from, "status": r.status, "ms": (r.ms * 10.0).round() / 10.0, "bytes": bytes, "error": error})
            );
            if self.requests.len() < 300 {
                let size = r
                    .result
                    .as_ref()
                    .map_or_else(|e| json!(e.to_string()), |b| json!(b.len()));
                self.requests.push(json!([
                    (self.ms() * 10.0).round() / 10.0,
                    what,
                    r.from,
                    (r.ms * 10.0).round() / 10.0,
                    size
                ]));
            }
            if self.objects == Some(r.id) {
                self.objects = None;
                match &r.result {
                    Ok(bytes) => match self.player.load_objects(bytes) {
                        Ok(_) => self.objects_loaded = true,
                        Err(e) => eprintln!("objects: {}", e.0),
                    },
                    Err(e) => eprintln!("objects: {e}"),
                }
                continue;
            }
            if self.sfx == Some(r.id) {
                match r
                    .result
                    .as_ref()
                    .map_err(|e| e.to_string())
                    .and_then(|b| hits::parse_game_clips(b))
                {
                    Ok(g) => {
                        self.hits.game = Some(g);
                        self.refresh_hit_times();
                    }
                    Err(e) => eprintln!("game clips: {e}"),
                }
                continue;
            }
            if self.env_reply(&r)
                || self.cinema_reply(&r)
                || self.hsv_reply(&r)
                || self.hsv_import_reply(&r)
                || self.playlist_reply(&r)
                || self.start_reply(&r)
                || self.lb_reply(&r)
                || self.cover_reply(&r)
                || self.art_reply(&r)
                || self.random_reply(&r)
                || self.card_reply(&r)
                || self.ree_reply(&r)
            {
                continue;
            }
            if self
                .load
                .as_ref()
                .is_some_and(|l| l.player_req == Some(r.id))
            {
                let p = r
                    .result
                    .as_ref()
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(b).ok())
                    .filter(|p| p.is_object());
                if let Some(p) = p {
                    self.on_player(Some(&p));
                }
                continue;
            }
            let Some(r) = self.pending_reply(r) else {
                continue;
            };
            let Some(l) = &mut self.load else { continue };
            if let Some(v) = &mut l.vivify {
                if v.on_reply(&mut self.player, &mut self.net, &r) {
                    continue;
                }
            }
            l.loader.on_reply(&mut self.player, &mut self.net, r);
            self.check_unswap();
        }
        for e in self.audio.poll() {
            let held = self.opts.held.is_some();
            match e {
                SongEvent::Playable => {
                    if !held {
                        if let Some(l) = &mut self.load {
                            l.song_ready = true;
                            l.loader.mark("songPlayable");
                        }
                    }
                }
                SongEvent::Complete { left, right, rate } => {
                    let seconds = left.len() as f64 / rate as f64;
                    if let Some(p) = &self.opts.song_dump {
                        let bytes: Vec<u8> = left.iter().flat_map(|s| s.to_le_bytes()).collect();
                        let _ = std::fs::write(p, bytes);
                    }
                    let right = self.player.audio_link_wanted().then_some(right);
                    if self.load.as_ref().is_some_and(|l| l.loader.is_preview()) {
                        self.spectrum = Some((
                            self.serial,
                            Some(crate::spectrum::spawn(left.clone(), rate as f64)),
                            None,
                        ));
                    }
                    self.player.set_song_pcm(left, rate, true, right);
                    if let Some(l) = &mut self.load {
                        l.loader.mark("songDecoded");
                        if held {
                            l.held_pcm = seconds > 0.0;
                            self.player.set_song_length(seconds as f32);
                            l.song_ready = true;
                        }
                    }
                }
                SongEvent::Failed(e) => {
                    // Shown in the load's status for 12 s (the app has no MP3 / FLAC decoder).
                    eprintln!("The song does not play: {e}");
                    self.event("songUnplayable", json!({"message": e}));
                    self.audio.no_song();
                    if let Some(l) = &mut self.load {
                        l.song_ready = true;
                        l.song_note = Some((
                            format!("No sound: {e}"),
                            std::time::Instant::now() + std::time::Duration::from_secs(12),
                        ));
                    }
                }
            }
        }
        self.pending_tick();
        // A Zen preview starts with the walls the settings hold then, a map's request included.
        let walls = self.zen_walls_code();
        let Some(l) = &mut self.load else { return };
        if !l.loader.started && l.loader.zen_walls.is_some() {
            l.loader.zen_walls = Some(walls);
        }
        l.loader.poll_replay(&mut self.player, &mut self.net);
        l.loader.poll_downloads(&mut self.player, &mut self.net);
        l.loader.step_setup(&mut self.player, SETUP_SLICE_MS);
        if let Some(f) = l.loader.failed.clone() {
            if !l.ready {
                l.ready = true;
                eprintln!("load failed: {f}");
                self.event("failed", json!({"message": f}));
            }
            return;
        }
        // The replay's player: the score's, else /player/<id> once the replay names it.
        if !l.player_seen {
            let score_player = l
                .loader
                .score
                .as_ref()
                .map(|s| s["player"].clone())
                .filter(Value::is_object);
            let id = l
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
            if let Some(p) = score_player {
                l.player_seen = true;
                self.on_player(Some(&p));
            } else if let Some(id) = id {
                l.player_seen = true;
                let url = format!(
                    "{}/player/{id}",
                    bsr_shell::sources::api_url("replayx.beatleader.com")
                );
                l.player_req = Some(self.net.get(&url, Cache::Mutable, false));
            }
        }
        let over = self.env_override();
        let l = self.load.as_mut().unwrap();
        if l.env.is_none() {
            if let Some(scene) = l.loader.environment.clone() {
                let pack = l
                    .loader
                    .env_override
                    .clone()
                    .or(over)
                    .unwrap_or_else(|| self.data.pack_of(&scene));
                l.env = Some(pack.clone());
                let keep = l.keep_song;
                self.event("environment", json!({"scene": scene, "pack": pack}));
                if !keep {
                    self.env_load_environment(&pack);
                }
                self.start_env(&pack);
            }
        }
        let l = self.load.as_mut().unwrap();
        // The song once the map's files bring it; a streamed one as soon as it starts, and every later stream replacing it.
        if !l.song_handled || l.loader.song_renew || matches!(l.loader.song, Some(Song::Stream(_)))
        {
            if let Some(song) = l.loader.song.take() {
                l.song_handled = true;
                l.loader.song_renew = false;
                match song {
                    Song::Bytes(b) => self.audio.load_song(crate::audio::SongInput::Bytes(b)),
                    Song::Stream(rx) => self.audio.load_song(crate::audio::SongInput::Stream(rx)),
                    Song::None => {
                        self.audio.no_song();
                        l.song_ready = true;
                    }
                }
            }
        }
        if let Some((pack, EnvStage::Stepping)) = &self.env_loading {
            match self.player.step_env(ENV_PIPELINES) {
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
        let l = self.load.as_mut().unwrap();
        if !l.env_done && l.env.is_some() && self.env_loading.is_none() && self.loaded_env == l.env
        {
            l.env_done = true;
            l.loader.mark("envLoaded");
        }
        self.session_hooks();
        let l = self.load.as_mut().unwrap();
        // Vivify, once the session and every map file are in.
        if l.session_seen && !l.vivify_checked && l.loader.map_complete {
            l.vivify_checked = true;
            let version = l
                .loader
                .replay_info
                .as_ref()
                .and_then(|r| r["gameVersion"].as_str().map(str::to_owned));
            // A switch keeps the map's Vivify content when this replay's conversion would be the same.
            if l.swap {
                if crate::vivify::content_fits(self.vivify_content, version.as_deref()) {
                    l.loader.mark("vivifyKept");
                } else {
                    self.player.vivify_reload();
                    self.vivify_content = None;
                }
            }
            l.vivify_map = self.player.vivify_request() != "null";
            l.vivify = if self.opts.no_vivify {
                None
            } else {
                VivifyLoad::open(
                    &self.player,
                    version.as_deref(),
                    l.loader.folder_url.clone(),
                    l.loader.local.as_ref().map(|m| m.dir.clone()),
                    l.loader.cover_zips.clone(),
                )
            };
            if l.vivify_map && self.opts.no_vivify {
                l.loader.mark("vivifyOff");
                println!("{}", json!({"event": "vivifyOff", "vivifyMap": true}));
            }
            if l.vivify.is_none() {
                l.vivify_done = true;
            }
        }
        if let Some(v) = &mut l.vivify {
            if !l.vivify_done && v.tick(&mut self.player, &mut self.net) {
                l.vivify_done = true;
                self.vivify_content = v.content();
                for (k, ms) in v.marks.clone() {
                    l.loader.marks.push((k, ms));
                }
            }
        }
        self.map_settings_tick();
        // A held Zen preview starts now that the map's settings request (_forceZenModeWalls) is read.
        let walls = self.zen_walls_code();
        if let Some(l) = self
            .load
            .as_mut()
            .filter(|l| l.loader.zen_hold && l.loader.map_ready)
        {
            l.loader.start_zen(&mut self.player, walls);
        }
        self.maybe_start();
    }

    /// Once per load when its session is in (at once for a staged switch's commit).
    fn session_hooks(&mut self) {
        let Some(l) = self.load.as_mut() else { return };
        if l.loader.session.is_some() && !l.session_seen {
            l.session_seen = true;
            // The Chroma tab shows while the difficulty requires or suggests Chroma, or names its legacy lighting.
            let c: Value =
                serde_json::from_str(&self.player.map_chroma_capability()).unwrap_or(Value::Null);
            self.chroma_map = ["required", "suggested", "legacy"]
                .iter()
                .any(|k| c[*k].as_bool() == Some(true));
            let preview = l.loader.is_preview();
            let local = l.loader.local.as_ref().map(|m| m.watched.clone());
            if preview && self.settings.truthy("mapHotReload") {
                if let Some(files) = local {
                    l.watch = Some(Watch::new(files, self.opts.watch_poll));
                }
            }
            if let Some(at) = l.reload_at.take() {
                let ms = at.elapsed().as_secs_f64() * 1000.0;
                let notes = self.player.cut_sounds().len() / bsr_shell::hitplan::STRIDE;
                self.reloads.push(json!({"ms": ms, "notes": notes}));
            }
            let session = l.loader.session.clone().unwrap_or(Value::Null);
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
            self.jd_session();
        }
    }

    fn maybe_start(&mut self) {
        let held = self.opts.held.is_some();
        let Some(l) = &mut self.load else { return };
        if l.ready
            || l.loader.session.is_none()
            || !l.env_done
            || !l.song_ready
            || !l.vivify_done
            || !l.shown
        {
            return;
        }
        if held && l.held_pcm {
            let a: Value =
                serde_json::from_str(&self.player.audio_link_state()).unwrap_or(Value::Null);
            if a["wanted"].as_bool() == Some(true)
                && a["reads"].as_bool() == Some(true)
                && a["analysis"]["exact"].as_bool() != Some(true)
            {
                return;
            }
        }
        // A start past the beginning waits for the decode to reach it, else the voice starts stalled.
        if !held && self.audio.decoding() && self.audio.decoded_seconds() < l.start_time + 1.0 {
            return;
        }
        l.ready = true;
        l.loader.mark("ready");
        self.ready_ms = Some(self.ms());
        self.start_playback();
    }

    fn start_playback(&mut self) {
        let held = self.opts.held.is_some();
        let Some(l) = &mut self.load else { return };
        if l.started || !l.ready {
            return;
        }
        if l.keep_song {
            l.started = true;
            // A map-view switch: the song held at the switch plays on from there.
            if l.swap && l.resume && !held {
                self.audio.resume();
                self.playing_since.get_or_insert(self.audio.now());
            }
            self.hits.resync();
            l.loader.mark("playback");
            let swap = l.swap;
            if swap {
                let marks = l.loader.marks.clone();
                self.event("playback", json!({"marks": marks, "swap": true}));
            }
            return;
        }
        if !held && !l.gesture {
            return;
        }
        l.started = true;
        let t = l.start_time;
        l.loader.mark("playback");
        if !held {
            self.audio.start(t);
            self.playing_since = Some(self.audio.now());
        }
        self.hits.resync();
        let marks = self
            .load
            .as_ref()
            .map(|l| l.loader.marks.clone())
            .unwrap_or_default();
        self.event("playback", json!({"marks": marks}));
    }

    /// Hot reload: the map again in place; the camera and the song stay.
    fn check_reload(&mut self) {
        let Some(l) = &mut self.load else { return };
        let Some(w) = &mut l.watch else { return };
        if !w.take() {
            return;
        }
        let Source::Preview {
            map,
            mode,
            difficulty,
            pass_through,
        } = l.loader.source.clone()
        else {
            return;
        };
        let dir = match &map {
            crate::load::PreviewMap::Folder(d) => d.clone(),
            _ => return,
        };
        if l.loader.session.is_none() {
            return;
        }
        // A half-written save waits for the next change.
        let watched = l
            .loader
            .local
            .as_ref()
            .map(|m| m.watched.clone())
            .unwrap_or_default();
        let unreadable = watched
            .iter()
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("dat") || e.eq_ignore_ascii_case("json")
                })
            })
            .any(|p| {
                let Ok(bytes) = std::fs::read(p) else {
                    return false;
                };
                let text = String::from_utf8_lossy(&bytes);
                serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')).is_err()
            });
        if unreadable {
            self.event(
                "notice",
                json!({"text": "The saved map does not read yet: waiting for the next save"}),
            );
            return;
        }
        let Some(l) = &mut self.load else { return };
        let (mode, difficulty) = (
            mode.or(Some(l.loader.mode.clone())),
            difficulty.or(Some(l.loader.difficulty.clone())),
        );
        let watch = l.watch.take();
        let t = self.current_time();
        let at = std::time::Instant::now();
        self.event("reload", json!({"t": t}));
        let keep = Source::Preview {
            map: crate::load::PreviewMap::Folder(dir),
            mode,
            difficulty,
            pass_through,
        };
        let started = self.load.as_ref().is_some_and(|l| l.started);
        self.open_with(keep, started);
        if let Some(l) = &mut self.load {
            l.watch = watch;
            l.reload_at = Some(at);
            l.start_time = t;
            if l.loader.failed.is_some() {
                eprintln!("reload: {:?} (waiting for the next save)", l.loader.failed);
            }
        }
    }

    /// False when the engine held: the scene keeps its frame.
    pub fn frame(&mut self, width: u32, height: u32) -> bool {
        if !self.hidden && (self.scene.width != width.max(1) || self.scene.height != height.max(1))
        {
            self.scene = Scene::new(self.player.gpu(), width, height);
        }
        self.pump();
        self.ree_tick();
        self.check_reload();
        self.run_script();
        // A staged switch is made before the frame it draws.
        self.try_commit();
        let now = self.audio.now();
        let dt = self.last_frame.map_or(0.0, |l| (now - l).min(1.0));
        self.last_frame = Some(now);
        // ?diag=1: up to 50 main-thread gaps over 50 ms.
        if self.opts.diag {
            let at = std::time::Instant::now();
            if let Some(prev) = self.diag_beat.replace(at) {
                let gap = at.duration_since(prev).as_secs_f64() * 1000.0;
                if gap > 50.0 && self.diag_gaps < 50 {
                    self.diag_gaps += 1;
                    self.event("mainGap", json!({"main": gap.round()}));
                }
            }
        }
        let mut t = self.current_time();
        // ?bench sweeps the held time at its fps once playback started.
        // The sweep starts once a ReeSabers setup is on, as the page's bench waits for it.
        let started = self.load.as_ref().is_some_and(|l| l.started) && self.ree_settled();
        if let (Some(fps), Some(held), true, false) =
            (self.opts.bench, self.opts.held, started, self.bench_done)
        {
            let replay_end = self
                .load
                .as_ref()
                .and_then(|l| l.loader.session.as_ref())
                .and_then(|s| s["replayEnd"].as_f64())
                .filter(|e| *e > 0.0);
            let end = self
                .opts
                .bench_end
                .or(replay_end)
                .unwrap_or_else(|| self.duration());
            t = held + self.bench_frame as f64 / fps;
            if self.bench_frame == 0 {
                self.bench_cpu.0 = crate::platform::process_cpu_seconds();
                self.bench_threads.0 = crate::platform::thread_cpu();
            }
            if t > end {
                self.bench_done = true;
                self.exit = true;
                t = end;
                self.bench_cpu.1 = crate::platform::process_cpu_seconds();
                self.bench_threads.1 = crate::platform::thread_cpu();
            }
            self.bench_frame += 1;
            self.player.set_profile(true);
        }
        if let Some(log) = &mut self.clock_log {
            use std::io::Write;
            let r = self.audio.record();
            let ctx = self.audio.ctx();
            let _ = writeln!(
                log,
                "[{now:.6},{ctx:.6},{:.6},{},{},{},{:.6},{},{}]",
                self.music_t,
                self.audio.clock.playing as u8,
                r.start,
                r.tap,
                r.playback,
                r.running as u8,
                self.audio.clock.speed
            );
        }
        self.ui_time = t;
        if let Some((kind, rx)) = &self.pending_file {
            let kind = *kind;
            match rx.try_recv() {
                Ok(paths) => {
                    self.pending_file = None;
                    self.files_chosen(kind, paths);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending_file = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.pump_my_maps();
        let calls = if self.shot.is_some() {
            Vec::new()
        } else {
            self.cameras.update(dt)
        };
        self.dispatch(calls);
        if let Some(i) = self.shot.map(|s| s.0) {
            let p = self.opts.poses[i];
            let fov = self.opts.fov;
            self.player.set_free_camera(
                p[0] as f32,
                p[1] as f32,
                p[2] as f32,
                p[3] as f32,
                p[4] as f32,
                fov as f32,
            );
        }
        // The hit sounds' plan (the page polls every 10 ms).
        let playing = self.load.as_ref().is_some_and(|l| l.started) && self.opts.held.is_none();
        if playing {
            let (sound_delay, real, bad_game) = self.hit_inputs();
            let player = &self.player;
            let cut = || player.cut_sounds();
            let times = || player.hit_times(true);
            let envs = || player.cut_sound_envelopes();
            let inputs = hits::Inputs {
                sound_delay,
                real,
                bad_game,
                cut_sounds: &cut,
                hit_times: &times,
                envelopes: &envs,
            };
            self.hits.plan(&mut self.audio, playing, &inputs);
        }
        if self.opts.held.is_none()
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
        {
            if !self.load.as_ref().is_some_and(|l| l.loader.is_preview()) {
                self.tick_speed(t);
            }
            // A streamed song's duration is the map's songDuration, else its decoded part so far.
            let duration = if self.audio.clock.duration > 0.0 {
                self.audio.clock.duration
            } else {
                let known = self
                    .load
                    .as_ref()
                    .and_then(|l| l.loader.session.as_ref())
                    .and_then(|s| s["songDuration"].as_f64())
                    .unwrap_or(0.0);
                known.max(if self.audio.decoding() {
                    self.audio.decoded_seconds()
                } else {
                    0.0
                })
            };
            self.tick_skip(t, duration);
            self.jd_tick(t);
        }
        let length = self.audio.clock.duration;
        if length > 0.0
            && length != self.song_length
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.session.is_some())
            && self.opts.held.is_none()
        {
            self.song_length = length;
            self.player.set_song_length(length as f32);
        }
        self.check_end(t);
        self.tick_random();
        if let Some(at) = self.opts.panic_at.filter(|at| self.ms() / 1000.0 >= *at) {
            panic!("a test panic (--panic-at {at})");
        }
        if self.load.as_ref().is_some_and(|l| l.finished) {
            t = t.min(self.duration());
        }
        let l = self.load.as_ref();
        let interpolate = self.settings.truthy("interpolateFrames");
        let scene_t = match l {
            Some(l) if l.loader.session.is_some() && !l.loader.is_preview() && !interpolate => {
                self.player.frame_time(t)
            }
            _ => t,
        };
        // The hit scores' quads go before Player.frame; none in a map preview.
        let session = l.is_some_and(|l| l.loader.session.is_some());
        let preview = l.is_some_and(|l| l.loader.is_preview());
        let context = l
            .and_then(|l| l.loader.score.as_ref())
            .and_then(|s| s["validContexts"].as_f64());
        if let Some(o) = &mut self.overlay {
            o.upload(&mut self.player);
            o.hit_scores(
                &mut self.player,
                scene_t,
                session && !preview,
                &self.settings,
                context,
            );
        }
        // Cinema's newest video frame goes before Player.frame too.
        let cinema_playing = self.load.as_ref().is_some_and(|l| l.started)
            && self.audio.clock.playing
            && self.opts.held.is_none();
        let tick_at = std::time::Instant::now();
        self.cinema_tick(t, cinema_playing);
        self.cinema.tick_ms += tick_at.elapsed().as_secs_f64() * 1000.0;
        self.vivify_videos_tick(cinema_playing);
        let a = std::time::Instant::now();
        // A map-view switch holds the last frame until its session is in.
        let hold = self.hidden
            || self
                .load
                .as_ref()
                .is_some_and(|l| l.swap && l.loader.session.is_none());
        let drew = if hold {
            false
        } else {
            match self
                .player
                .prepare(scene_t, self.scene.width, self.scene.height)
            {
                Ok(true) => {
                    self.player.render(
                        &self.scene.view,
                        self.scene.width,
                        self.scene.height,
                        scene_t,
                    );
                    self.player.finish_frame();
                    true
                }
                Ok(false) => false,
                Err(e) => {
                    eprintln!("frame: {}", e.0);
                    false
                }
            }
        };
        let cpu = a.elapsed().as_secs_f64() * 1000.0;
        if self.opts.bench.is_some() && started && drew {
            self.bench.push([t, cpu]);
        }
        // The HUD after the frame; its FPS texts count the last second's frames, every 100 ms.
        let ms = self.ms();
        self.frame_times.push_back(ms);
        while self.frame_times.front().is_some_and(|&f| f <= ms - 1000.0) {
            self.frame_times.pop_front();
        }
        if ms - self.fps_text.2 >= 100.0 {
            let replay_fps = if session {
                self.player.replay_fps(t as f32) as f64
            } else {
                0.0
            };
            self.fps_text = (self.frame_times.len() as f64, replay_fps, ms);
        }
        let playing = self.playing();
        let held = self.opts.held.is_some();
        let (finished, waiting) = self.load.as_ref().map_or((false, false), |l| {
            (l.finished, l.ready && !l.started && !l.gesture)
        });
        let ui = bsr_shell::hud::HudUi {
            session,
            preview,
            paused: session && !held && !playing && !finished && !waiting,
            finished,
            fps: self.fps_text.0,
            replay_fps: self.fps_text.1,
        };
        if let Some(o) = &mut self.overlay {
            o.hud(&mut self.player, &ui, &self.settings);
        }
        if drew {
            // the module gets frames with a session
            if session {
                self.ree_frame_drawn(cpu);
            }
            self.frames += 1;
            if self.frame_ms.len() < 200_000 {
                self.frame_ms.push(cpu as f32);
            }
        }
        // The frame after the first session frame with its environment: that frame has been presented.
        let mut first_shown = false;
        if let Some(l) = &mut self.load {
            if l.drawn && !l.shown {
                l.shown = true;
                first_shown = true;
                l.loader.mark("firstFrame");
                if self.first_frame_ms.is_none() {
                    self.first_frame_ms = Some(self.t0.elapsed().as_secs_f64() * 1000.0);
                }
            }
            if l.loader.session.is_some() && l.env_done && self.objects_loaded && drew && !l.drawn {
                l.drawn = true;
            }
        }
        if first_shown {
            self.env_load_show(false);
        }
        self.take_shots();
        self.save_settings(now, false);
        if let (Some(limit), Some(since)) = (self.opts.exit_after, self.playing_since) {
            if self.audio.now() - since >= limit {
                self.exit = true;
            }
        }
        drew
    }

    /// At most every 0.5 s unless `force`. The time is checked first, so a change within 0.5 s stays dirty for a later
    /// frame.
    fn save_settings(&mut self, now: f64, force: bool) {
        let Some(f) = self.settings_path.as_ref().filter(|_| !self.opts.no_save) else {
            return;
        };
        if (force || now - self.saved_at > 0.5) && self.settings.take_dirty() {
            self.saved_at = now;
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let tmp = f.with_extension("json.part");
            if std::fs::write(&tmp, self.settings.stored_text()).is_ok() {
                let _ = std::fs::rename(&tmp, f);
            }
        }
    }

    /// iOS may end a backgrounded app without telling it.
    #[cfg_attr(not(target_os = "ios"), allow(dead_code))]
    pub fn save_settings_now(&mut self) {
        let now = self.audio.now();
        self.save_settings(now, true);
    }

    /// Held shots: once the load started, the shots' settings, then per pose the free camera pinned, `settle` frames
    /// and the scene read back.
    fn take_shots(&mut self) {
        if self.opts.poses.is_empty() || self.opts.out.is_none() {
            return;
        }
        let ready = self.load.as_ref().is_some_and(|l| l.started);
        if !ready {
            if self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.failed.is_some())
            {
                self.exit = true;
            }
            return;
        }
        match self.shot {
            None => {
                if self.opts.shot_hud && !self.overlay.as_ref().is_some_and(|o| o.settled())
                    || !self.ree_settled()
                {
                    return;
                }
                // The page layer: never saved into the user's settings.
                for (k, v) in [
                    ("showHud", Json::Bool(false)),
                    ("trailType", Json::str("none")),
                    ("reducedDebris", Json::Bool(true)),
                ] {
                    if k == "showHud" && self.opts.shot_hud {
                        continue;
                    }
                    bsr_shell::json::obj_set(&mut self.settings.page, k, v);
                }
                let changed = self.settings.relayer();
                self.apply_changed(changed);
                if self.cameras.active() {
                    let calls = self.cameras.set_pov(&mut self.settings, false, true);
                    self.dispatch(calls);
                }
                self.player.set_camera_mode(0);
                self.shot = Some((0, 0));
            }
            // Vivify's videos and Cinema's screen show their held-time frames first, waiting at most VIDEO_SETTLE frames.
            Some((i, n))
                if n + 1 >= self.opts.settle
                    && (self.vivify_videos_settled() && self.cinema_settled()
                        || n + 1 >= self.opts.settle + VIDEO_SETTLE) =>
            {
                let out = self.opts.out.clone().unwrap();
                let path = PathBuf::from(format!("{}-p{i}.png", out.display()));
                let rgba = self.scene.read_rgba(self.player.gpu());
                let (w, h) = (self.scene.width, self.scene.height);
                // The page's screenshot is an opaque canvas.
                let opaque: Vec<u8> = rgba
                    .chunks_exact(4)
                    .flat_map(|p| [p[0], p[1], p[2], 255])
                    .collect();
                if let Some(d) = path.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                if let Err(e) = image::save_buffer(&path, &opaque, w, h, image::ColorType::Rgba8) {
                    eprintln!("shot {}: {e}", path.display());
                }
                self.shots.push(path.clone());
                self.event(
                    "shot",
                    json!({"pose": i, "path": path.display().to_string()}),
                );
                if i + 1 < self.opts.poses.len() {
                    self.shot = Some((i + 1, 0));
                } else {
                    self.exit = true;
                }
            }
            Some((i, n)) => self.shot = Some((i, n + 1)),
        }
    }

    /// --script: actions at wall times since playback ("seek:<t>", "speed:<r>", "pause", "resume", "set:<key>=<json>").
    fn run_script(&mut self) {
        let Some(since) = self.playing_since else {
            return;
        };
        let wall = self.audio.now() - since;
        while self.script_at < self.opts.script.len() && self.opts.script[self.script_at].0 <= wall
        {
            let action = self.opts.script[self.script_at].1.clone();
            self.script_at += 1;
            let (name, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
            match name {
                "seek" => self.seek(arg.parse().unwrap_or(0.0)),
                "speed" => self.set_speed(arg.parse().unwrap_or(1.0)),
                "pause" | "resume" => self.toggle_play(),
                "set" => {
                    if let Some((k, v)) = arg.split_once('=') {
                        let v = bsr_shell::json::parse(v).unwrap_or_else(|_| Json::str(v));
                        self.set(k, v);
                    }
                }
                _ => eprintln!("script: unknown action {action}"),
            }
        }
    }

    // ---- the UI: the View it reads, the Actions it asks ----

    pub fn has_load(&self) -> bool {
        self.load.is_some()
    }

    /// On unless turned off; --vsync overrides it for a run.
    pub fn vsync(&self) -> bool {
        self.opts
            .vsync
            .unwrap_or_else(|| !matches!(self.store.get(VSYNC_KEY), Some(Json::Bool(false))))
    }

    /// The main thread's ms in Cinema's per-frame work, all frames.
    pub fn cinema_tick_ms(&self) -> f64 {
        self.cinema.tick_ms
    }

    /// A load opened from the UI: the parameters' start time, and the song starts without another click.
    pub fn open_query(&mut self, source: Source, params: &bsr_shell::query::Params) {
        self.opts.start_time = params
            .get("time")
            .and_then(|t| t.parse::<f64>().ok())
            .map_or(0.0, |ms| ms / 1000.0);
        self.had_gesture = true;
        self.open(source);
        if let Some(l) = &mut self.load {
            l.gesture = true;
        }
    }

    /// The app as the UI reads it this frame.
    pub fn view(&mut self, fullscreen: bool) -> crate::ui::View {
        let pov = self.cameras.active();
        let start = [
            self.start_lists[0].as_ref().map(|l| l.1.clone()),
            self.start_lists[1].as_ref().map(|l| l.1.clone()),
        ];
        let notice = self.notice_view();
        let my_maps = self.my_maps_view();
        let (art_cover, avatar) = if self.load.is_some() {
            self.art()
        } else {
            (None, None)
        };
        // The card the UI's last pass asked for.
        let cards = self
            .cards_wanted
            .take()
            .map(|song| std::sync::Arc::new(self.cards(song)));
        let ui_zoom = self
            .store
            .get(UI_ZOOM_KEY)
            .and_then(Json::as_f64)
            .unwrap_or(1.0) as f32;
        let hsv = self.hsv_view();
        self.local_hash_tick();
        self.playlist_tick();
        let playlist = self.playlist_view();
        if self
            .own_playlists
            .as_ref()
            .is_none_or(|o| o.0.elapsed().as_secs_f64() > 2.0)
        {
            self.own_playlists = Some((
                std::time::Instant::now(),
                std::sync::Arc::new(self.own_playlists()),
            ));
        }
        let own_playlists = self.own_playlists.as_ref().map(|o| o.1.clone());
        let add_target = self.add_target_current();
        let cache_cap_mb = self
            .opts
            .cache_cap_mb
            .or_else(|| {
                self.store
                    .get(CACHE_CAP_KEY)
                    .and_then(Json::as_f64)
                    .map(|v| v as u64)
            })
            .unwrap_or(CACHE_CAP_MB);
        let profile_colors = self.applier.profile.clone();
        let profile_applies = self.applier.profile_applies(&self.settings);
        // Not logged in: never the viewer's own replay.
        let profile_note =
            bsr_shell::settings_apply::profile_note(&self.settings, self.applier.game_view, false);
        let diag = self.diag_line();
        let (vsync, present) = (self.vsync(), self.present_text.clone());
        self.assoc_tick();
        let assoc = self.assoc_view();
        let notes = self.notes_choice();
        let hidden = bsr_shell::query::hidden_names(&|k| self.settings.get(k).cloned());
        let stream = self.opts.view.stream;
        let switching = self.pending.is_some();
        let ree = self.ree_view();
        let Some(l) = &self.load else {
            return crate::ui::View {
                pov,
                fullscreen,
                speed: self.speed.base,
                start,
                notice,
                my_maps,
                ui_zoom,
                hsv,
                playlist,
                own_playlists,
                cache_cap_mb,
                profile_colors,
                profile_applies,
                profile_note,
                diag,
                env_bg: self.env_shots.view(),
                vsync,
                present,
                assoc,
                notes,
                hidden,
                stream,
                ree,
                ..Default::default()
            };
        };
        let session = l.loader.session.as_ref();
        // Player.bpm_regions: [start beat, start time, bpm, ...], once per load.
        if session.is_some() && self.timing.as_ref().map(|t| t.0) != Some(self.serial) {
            let r = self.player.bpm_regions();
            let regions: Vec<bsr_format::timing::BpmRegion> = r
                .chunks_exact(3)
                .map(|c| bsr_format::timing::BpmRegion {
                    start_beat: c[0],
                    start_time: c[1],
                    bpm: c[2],
                })
                .collect();
            let start_bpm = regions.first().map_or(120.0, |r| r.bpm);
            self.timing = Some((
                self.serial,
                std::sync::Arc::new(bsr_format::timing::BpmTimeline { start_bpm, regions }),
            ));
        }
        if session.is_some() && self.cover.as_ref().map(|c| c.0) != Some(self.serial) {
            self.cover = Some((
                self.serial,
                self.player.map_cover().map(std::sync::Arc::new),
            ));
        }
        // The timeline's accuracy graph and markers, once per load.
        if session.is_some() && self.timeline.as_ref().map(|t| t.0) != Some(self.serial) {
            let data = (!l.loader.is_preview())
                .then(|| crate::ui::timeline::TimelineData::from_json(&self.player.timeline()))
                .flatten();
            self.timeline = Some((self.serial, data));
            let bm = crate::ui::timeline::bookmarks_from_json(&self.player.map_bookmarks());
            self.bookmarks = (!bm.is_empty()).then(|| std::sync::Arc::new(bm));
        }
        let str_of = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_owned();
        // The profile's name (else the replay's) and the chip's sub line.
        let profile = self.card.player.as_ref();
        let player_sub = match (
            l.loader
                .score
                .as_ref()
                .and_then(|s| s["accuracy"].as_f64())
                .filter(|a| *a != 0.0),
            profile
                .and_then(|p| p["rank"].as_f64())
                .filter(|r| *r != 0.0),
        ) {
            (Some(acc), _) => {
                let pp = l
                    .loader
                    .score
                    .as_ref()
                    .and_then(|s| s["pp"].as_f64())
                    .filter(|p| *p > 0.0);
                format!(
                    "{}%{}",
                    bsr_shell::json::js_to_fixed(acc * 100.0, 2),
                    pp.map_or(String::new(), |p| format!(
                        " · {}pp",
                        bsr_shell::json::js_to_fixed(p, 2)
                    ))
                )
            }
            (None, Some(r)) => format!("#{r}"),
            _ => String::new(),
        };
        let song = session.map(|s| {
            let sub = [str_of(s, "songSubName"), str_of(s, "songAuthor")]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            crate::ui::SongInfo {
                title: str_of(s, "songName"),
                sub,
                difficulty: str_of(s, "difficulty"),
                player: profile
                    .map(|p| str_of(p, "name"))
                    .filter(|p| !p.is_empty())
                    .or_else(|| {
                        l.loader
                            .replay_info
                            .as_ref()
                            .map(|r| str_of(r, "playerName"))
                            .filter(|p| !p.is_empty())
                    }),
                player_sub: player_sub.clone(),
                player_country: profile
                    .and_then(|p| p["country"].as_str())
                    .filter(|c| !c.is_empty())
                    .map(str::to_lowercase),
            }
        });
        // The page's #loading lines.
        let status = {
            let mut lines: Vec<String> = Vec::new();
            if !l.started && !l.loader.status.is_empty() {
                lines.push(l.loader.status.clone());
            }
            if session.is_some() {
                let s: Value =
                    serde_json::from_str(&self.player.replay_status()).unwrap_or(Value::Null);
                if s["framesComplete"].as_bool() == Some(false) {
                    let n = s["framesReceived"].as_u64().unwrap_or(0);
                    lines.push(match s["frameCount"].as_u64().filter(|c| *c > 0) {
                        Some(c) => format!("frames {n} / {c}"),
                        None => format!("frames {n}"),
                    });
                }
                let d = self.duration();
                if self.audio.decoding() && self.audio.decoded_seconds() < d - 1.0 {
                    lines.push(format!(
                        "song {} s decoded",
                        bsr_shell::json::js_to_fixed(self.audio.decoded_seconds(), 0)
                    ));
                }
            } else {
                if !l.loader.is_preview() {
                    if !l
                        .loader
                        .marks
                        .iter()
                        .any(|m| m.0 == "replayHead" || m.0 == "replay")
                    {
                        lines.push("replay…".into());
                    } else if !l.loader.replay_ready {
                        lines.push("replay frames…".into());
                    }
                }
                if !l.loader.map_ready {
                    lines.push("map…".into());
                }
                if let (Some(env), false) = (&l.env, l.env_done) {
                    lines.push(format!("environment {env}…"));
                }
            }
            if l.loader.failed.is_some() {
                lines.clear();
            }
            lines.join("\n")
        };
        let loading_text = if session.is_none() && l.loader.failed.is_none() {
            match (
                l.loader.is_preview(),
                l.loader.map_ready,
                l.loader.replay_ready,
            ) {
                (true, true, _) => "Downloading song...",
                (true, false, _) => "Downloading map...",
                (false, _, false) => "Downloading replay...",
                (false, _, true) => "Downloading song...",
            }
        } else {
            ""
        };
        let gesture_text =
            session.is_some() && l.ready && !l.started && !l.gesture && self.opts.held.is_none();
        // A song without sound says why once the load's own steps are done.
        let status = match &l.song_note {
            Some((note, until))
                if status.is_empty()
                    && l.loader.failed.is_none()
                    && std::time::Instant::now() < *until =>
            {
                note.clone()
            }
            _ => status,
        };
        // How far the streamed frames and the decoded song reach (None: all of both is in), and the track's title.
        let buffered = {
            let d = self.duration();
            let frames = l.loader.frames_to;
            let song = self.audio.decoding().then(|| self.audio.decoded_seconds());
            (session.is_some() && d > 0.0 && (frames.is_some() || song.is_some())).then(|| {
                let mut parts = Vec::new();
                if let Some(f) = frames {
                    parts.push(format!("replay frames to {}", crate::ui::format_seconds(f)));
                }
                if let Some(s) = song {
                    parts.push(format!("song decoded to {}", crate::ui::format_seconds(s)));
                }
                let reach = frames
                    .unwrap_or(f64::INFINITY)
                    .min(song.unwrap_or(f64::INFINITY))
                    .min(d);
                ((reach / d) as f32, format!("Loaded: {}", parts.join(" · ")))
            })
        };
        let (eye_tracking, tricks) = if session.is_some() {
            (self.player.has_eye_tracking(), self.player.has_tricks())
        } else {
            (false, false)
        };
        // `active` follows Disable Chroma events.
        let chroma_status = if self.chroma_map {
            let c: Value =
                serde_json::from_str(&self.player.map_chroma_capability()).unwrap_or(Value::Null);
            let on = |k: &str| c[k].as_bool() == Some(true);
            if on("required") {
                "This difficulty requires Chroma, so Disable Chroma events doesn’t change it."
                    .to_owned()
            } else if on("suggested") {
                if on("active") {
                    "This difficulty suggests Chroma."
                } else {
                    "This difficulty suggests Chroma; Disable Chroma events turns it off."
                }
                .to_owned()
            } else if on("active") {
                "This difficulty uses Chroma’s legacy lighting events.".to_owned()
            } else {
                "This difficulty uses Chroma’s legacy lighting events; Disable Chroma events turns them off.".to_owned()
            }
        } else {
            String::new()
        };
        let (cinema_map, cinema) = self.cinema_view();
        if self
            .env_parts
            .0
            .is_none_or(|t| t.elapsed().as_secs_f32() > 1.0)
        {
            let list: Value = serde_json::from_str(&self.player.env_parts()).unwrap_or(Value::Null);
            let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
            self.env_parts = (
                Some(std::time::Instant::now()),
                list.as_array().map_or_else(Vec::new, |a| {
                    a.iter()
                        .map(|p| (s(&p["key"]), s(&p["name"]), s(&p["group"])))
                        .collect()
                }),
            );
        }
        crate::ui::View {
            assoc,
            buffered,
            eye_tracking,
            tricks,
            chroma_status,
            side_fullscreen: self.applier.fullscreen,
            cinema_map,
            chroma_map: self.chroma_map,
            cinema,
            vsync,
            present,
            has_load: true,
            loaded: session.is_some(),
            playing: l.started && self.opts.held.is_none() && self.audio.clock.playing,
            time: self.ui_time,
            duration: self.duration(),
            speed: self.speed.base,
            modifier_speed: self.speed.modifier,
            slowed: self.speed.slowed,
            skip: self.skip.kind,
            preview: l.loader.is_preview(),
            sets: l.loader.sets.clone(),
            pick: l.loader.pick.clone(),
            song,
            status,
            error: l.loader.failed.clone(),
            pov,
            fullscreen,
            local: l.loader.local.is_some(),
            serial: self.serial,
            cover: art_cover.or_else(|| self.cover.as_ref().and_then(|c| c.1.clone())),
            player_avatar: avatar,
            random: self.random_view(),
            timeline: self
                .timeline
                .as_ref()
                .filter(|t| t.0 == self.serial)
                .and_then(|t| t.1.clone()),
            start,
            bookmarks: self
                .bookmarks
                .clone()
                .filter(|_| self.timeline.as_ref().is_some_and(|t| t.0 == self.serial)),
            spectrum: self
                .spectrum
                .as_mut()
                .filter(|s| s.0 == self.serial)
                .and_then(|s| {
                    if let Some(p) = s.1.as_ref().and_then(|rx| rx.try_recv().ok()) {
                        s.2 = Some(p);
                        s.1 = None;
                    }
                    s.2.clone()
                }),
            map_view: self.map_view_ui(),
            timing: self
                .timing
                .as_ref()
                .filter(|t| t.0 == self.serial && session.is_some())
                .map(|t| t.1.clone()),
            notice,
            map_key: self.map_key(),
            my_maps,
            cards,
            map_settings: self.map_settings_view(),
            jd: self.jd_view(),
            ui_zoom,
            hsv,
            playlist,
            own_playlists,
            add_target,
            cache_cap_mb,
            profile_colors,
            profile_applies,
            profile_note,
            vivify_map: l.vivify_map && !self.opts.no_vivify,
            diag,
            env_bg: self.env_shots.view(),
            loading_text: loading_text.to_owned(),
            gesture_text,
            camera: if loading_text.is_empty() && !gesture_text {
                Vec::new()
            } else {
                self.player.camera_state()
            },
            notes,
            zen_pill: l.loader.is_preview() && self.zen,
            hidden,
            stream,
            switching,
            env_pack: self.loaded_env.clone(),
            env_parts: self.env_parts.1.clone(),
            ree,
        }
    }

    /// False: the window's action (Fullscreen).
    pub fn apply(&mut self, action: crate::ui::Action) -> bool {
        use crate::ui::Action as A;
        match action {
            A::CinemaOffset(d) => self.cinema_offset(d),
            // None: Main's.
            A::SideViewFullscreen(v) => {
                let c = self.applier.toggle_fullscreen(&self.settings, v);
                self.dispatch(vec![c]);
                self.event("sideViewFullscreen", json!({"view": v}));
            }
            A::TogglePlay => self.toggle_play(),
            A::Home => self.go_home(),
            A::Vsync(on) => {
                self.store.set(VSYNC_KEY, Json::Bool(on));
                self.event("vsync", json!({"on": on}));
            }
            A::Seek(t) => self.seek(t),
            A::Speed(r) => self.set_speed(r),
            // The clamped value, stored as a string.
            A::Volume(key, v) => self.set(
                key,
                Json::str(&bsr_shell::json::js_number(
                    bsr_shell::settings_apply::clamp01(v),
                )),
            ),
            A::Set(k, v) => self.set(&k, v),
            A::Open { text, maps } => {
                let mut params = bsr_shell::query::Params::default();
                match crate::load::source_of_text(&text, Some(maps), &mut params) {
                    Ok(Some(s)) => self.open_query(s, &params),
                    Ok(None) => self.event("notice", json!({"text": "Nothing to open"})),
                    Err(e) => self.event("notice", json!({"text": e})),
                }
            }
            A::PassThrough(on) => self.set_pass_through(on),
            A::Notes(choice) => self.set_notes(choice),
            A::Difficulty { mode, difficulty } => {
                let Some(l) = &self.load else { return true };
                let Source::Preview { map, .. } = l.loader.source.clone() else {
                    return true;
                };
                let source = Source::Preview {
                    map,
                    mode: Some(mode),
                    difficulty: Some(difficulty),
                    pass_through: self.pass_through,
                };
                self.open_query(source, &bsr_shell::query::Params::default());
            }
            A::Pov(on) => {
                let calls = self.cameras.set_pov(&mut self.settings, on, false);
                self.dispatch(calls);
            }
            A::CameraPreset(which) => {
                let calls = self.cameras.preset(&mut self.settings, which);
                self.dispatch(calls);
            }
            A::CameraSave => {
                self.cameras.save(&mut self.settings);
                self.dispatch(Vec::new());
            }
            A::CameraRestore => {
                self.cameras.restore_from_settings(&self.settings);
                if self.cameras.active() {
                    let calls = self.cameras.set_pov(&mut self.settings, false, false);
                    self.dispatch(calls);
                }
            }
            A::Fullscreen => return false,
            A::LoadList(which) => self.load_start_list(which.min(1)),
            A::Precision(v) => self.set_precision(v),
            A::Leaderboard(page) => {
                self.lb_page = page.max(1);
                self.lb_want(self.lb_page);
            }
            A::OpenScore(id) => self.open_map_score(id),
            A::BackToPreview => self.back_to_preview(),
            A::Prefetch(id) => self.prefetch(id),
            A::OpenUrl(url) => {
                if url.starts_with("https://beatleader.com/")
                    || url.starts_with("https://beatsaver.com/maps/")
                {
                    crate::platform::open_url(&url);
                }
            }
            A::Cards(song) => self.cards_wanted = Some(song || self.cards_wanted == Some(true)),
            A::Skip => self.skip_now(),
            A::MapSettingsApply(on) => self.map_settings_apply(on),
            A::FileDialog(kind) => {
                if self.pending_file.is_none() {
                    self.pending_file =
                        Some((kind, crate::platform::file_dialog(kind, String::new())));
                }
            }
            A::HsvSelect(id) => self.hsv_select(&id),
            A::HsvAdd {
                name,
                json,
                message,
            } => {
                self.hsv_add(&name, json, None);
                if let Some(m) = message {
                    self.hsv_message_pub(&m, false);
                }
            }
            A::HsvEdit { id, json } => self.hsv_edit(&id, json),
            A::HsvRename { id, name } => self.hsv_rename(&id, &name),
            A::HsvDelete(id) => self.hsv_delete(&id),
            A::HsvUndo => self.hsv_undo(),
            A::HsvMessage { text, error } => self.hsv_message_pub(&text, error),
            A::HsvImportText { text, name } => {
                self.hsv_import_text(&text, &name);
            }
            A::HsvImportUrl(link) => self.hsv_import_url(&link),
            A::HsvImportShared => self.hsv_import_shared(),
            A::HsvExport => self.hsv_export(),
            A::HsvStats => self.hsv_stats_step(),
            A::PlaylistOpen(text) => match bsr_shell::query::parse_playlist_id(&text) {
                Some(id) => self.playlist_open(&id),
                None => self.notify("Not a BeatLeader playlist id or link", "list"),
            },
            A::PlaylistOpenFile { path, own } => self.playlist_open_file(&path, own),
            A::PlaylistPlay(i, key) => self.playlist_play(i, key),
            A::PlaylistStep(dir) => self.playlist_go(dir),
            A::PlaylistClose => self.playlist_close(),
            A::PlaylistAdd { file, new, target } => self.playlist_add(
                file,
                new,
                &target.hash,
                &target.song,
                &target.mapper,
                &target.difficulty,
                &target.mode,
                target.score,
            ),
            A::PlaylistAddFolder { file, new, dir } => self.playlist_add_folder(file, new, &dir),
            A::PlaylistRemove(i) => self.playlist_remove(i),
            A::CacheCap(mb) => {
                self.store.set(CACHE_CAP_KEY, Json::Num(mb as f64));
                self.net.set_cache_cap(mb << 20, self.opts.cache_dry, None);
                self.event("cacheCap", json!({"mb": mb}));
            }
            A::ClearMapsFolder => self.clear_maps_folder(),
            A::ProfileColor(i, v) => self.profile_color(i, v),
            A::ResetColors => self.reset_colors(),
            // main.rs relaunches.
            A::ReloadNoVivify | A::Reload => {}
            A::MapsRefresh => self.refresh_my_maps(),
            A::JdInput(v) => self.jd_input(v),
            A::JdDefault => self.jd_default(),
            A::UiZoom(z) => {
                self.store
                    .set(UI_ZOOM_KEY, Json::Num(((z as f64) * 100.0).round() / 100.0));
                self.notify(
                    &format!("UI scale: {}%", ((z as f64) * 100.0).round()),
                    "expand",
                );
            }
            A::MapsLocal(on) => self.set_maps_local(on),
            A::MapsWip(on) => self.set_maps_wip(on),
            A::WantMyMaps => self.want_my_maps(false),
            A::PickMapsFolder => self.pick_maps_folder(),
            A::MapCover(p) => self.want_cover(p),
            A::Random(what) => self.random_action(what),
            A::CopyLink { time, camera } => self.copy_link(time, camera),
            A::CopyAppLink => self.copy_app_link(),
            A::Assoc(a) => self.assoc_action(a),
            A::Ree(a) => self.ree_action(a),
            A::OpenMap(dir) => self.open_query(
                Source::preview(crate::load::PreviewMap::Folder(dir)),
                &bsr_shell::query::Params::default(),
            ),
        }
        true
    }

    pub fn set_pass_through(&mut self, on: bool) {
        self.pass_through = on;
        let Some(l) = &mut self.load else { return };
        if let Source::Preview { pass_through, .. } = &mut l.loader.source {
            *pass_through = on;
        }
        if !l.loader.is_preview() || l.loader.session.is_none() {
            return;
        }
        self.player.set_preview_pass_through(on);
        self.refresh_hit_times();
        self.hits.resync();
        self.event("passThrough", json!({"on": on}));
    }

    /// --report
    pub fn report(&mut self) -> Value {
        let marks = self
            .load
            .as_ref()
            .map(|l| l.loader.marks.clone())
            .unwrap_or_default();
        let rec = self.audio.record();
        let mut sorted = self.frame_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| {
            sorted
                .get(((sorted.len() as f64 - 1.0) * p).round() as usize)
                .copied()
                .unwrap_or(0.0)
        };
        // per thread name over the sweep, ms per frame, the costliest first
        let bench_threads: Vec<Value> = {
            let (a, b) = &self.bench_threads;
            let n = self.bench.len().max(1) as f64;
            let mut d: Vec<(String, f64)> = b
                .iter()
                .map(|(name, _, ms)| {
                    (
                        name.clone(),
                        (ms - a.iter().find(|x| x.0 == *name).map_or(0.0, |x| x.2)) / n,
                    )
                })
                .filter(|(_, v)| *v > 0.0)
                .collect();
            d.sort_by(|x, y| y.1.total_cmp(&x.1));
            d.into_iter()
                .map(|(name, v)| json!([name, (v * 1000.0).round() / 1000.0]))
                .collect()
        };
        json!({
            "marks": marks,
            "firstFrameMs": self.first_frame_ms,
            "readyMs": self.ready_ms,
            "frames": self.frames,
            "frameCpuMs": {"p50": pct(0.5), "p90": pct(0.9), "p99": pct(0.99), "n": sorted.len()},
            "cinema": self.cinema_report(),
            "vivifyVideos": self.vivify_videos_report(),
            "audio": {"rate": self.audio.rate, "channels": self.audio.channels, "buffers": rec.buffers, "lateFrames": rec.late_frames, "decodeMs": [self.audio.decode_ms.0, self.audio.decode_ms.1], "duration": self.audio.clock.duration, "songRate": self.audio.song_rate()},
            "hits": self.hits.log.len(),
            "hitLog": self.hits.log.iter().take(20000).map(|r| r.to_vec()).collect::<Vec<_>>(),
            "hitTimes": self.hits.times(),
            "hitPitches": self.hits.pitches(),
            "net": self.net.counts.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<String, Value>>(),
            "failed": self.load.as_ref().and_then(|l| l.loader.failed.clone()),
            "reloads": self.reloads,
            "watchPolling": self.load.as_ref().and_then(|l| l.watch.as_ref().map(|w| w.polling())),
            "shots": self.shots.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
            "adapter": self.player.adapter_info(),
            "requests": self.requests,
            "initMarks": self.init_marks,
            "bench": self.bench,
            "processCpuMsPerFrame": match self.bench_cpu {
                (Some(a), Some(b)) if !self.bench.is_empty() => json!((b - a) * 1000.0 / self.bench.len() as f64),
                _ => Value::Null,
            },
            "benchThreadsMsPerFrame": bench_threads,
            "reesabersBuildMs": self.ree.first_frame_ms,
            "frameProfile": serde_json::from_str::<Value>(&self.player.frame_profile()).unwrap_or(Value::Null),
        })
    }
}

/// btoa: standard alphabet with padding.
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                out.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// atob: whitespace skipped, anything else outside the alphabet fails.
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}
