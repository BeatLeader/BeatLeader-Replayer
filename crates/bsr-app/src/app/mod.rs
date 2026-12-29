use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use bsr_player::Player;
use bsr_shell_core::json::Json;
use bsr_shell_core::settings::Settings;
use bsr_shell_play::camera::Cameras;
use bsr_shell_play::environment::EnvironmentLabel;
use bsr_shell_play::settings_apply::Applier;
use serde_json::{json, Value};

use crate::audio::hit_sounds::HitSounds;
use crate::audio::Audio;
use crate::data::Data;
use crate::gpu::Scene;
use crate::load::Loader;
use crate::local_maps::watch::Watch;
use crate::net::Net;
use crate::platform::ThreadGroup;
use crate::ui::Icon;
use crate::vivify::VivifyLoad;
use art::Art;
use cards::CardState;
use leaderboard::Leaderboards;
use mapview::{LocalHash, MapView};
use my_maps::MyMaps;
use random_replay::Random;

pub(crate) mod account;
mod actions;
mod art;
mod cards;
mod cinema;
pub(crate) mod clip;
mod colors;
pub(crate) mod custom_models;
pub(crate) mod env_shots;
mod environment;
mod extras;
pub(crate) mod file_associations;
mod files;
mod frame;
mod hit_sounds;
pub(crate) mod hsv;
pub(crate) mod jump;
mod leaderboard;
mod links;
pub(crate) mod live;
mod map_settings;
mod map_switch;
mod mapview;
mod media_session;
pub(crate) mod my_maps;
mod notes_choice;
mod open;
mod options;
pub(crate) mod own_playlists;
mod playback;
mod player_state;
pub(crate) mod playlist;
pub(crate) mod playlist_edit;
mod playlist_entries;
pub(crate) mod playlist_picker;
mod playlist_replies;
pub(crate) mod playlist_vote;
mod profile;
mod pump;
pub(crate) mod random_replay;
pub(crate) mod reesabers;
mod render;
pub(crate) mod render_queue;
mod report;
mod script;
pub(crate) mod setting_keys;
mod settings;
mod shell_json;
mod shots;
mod skip;
pub(crate) mod speed;
mod start_lists;
mod startup;
mod view;
mod vivify_video;

pub(crate) use actions::URL_PROOF;
pub(crate) use colors::color_preset_options;
pub use options::Options;
pub(crate) use render::RenderLoad;

// state.json, not settings.json: settings export / import never carries these.
const UI_ZOOM_KEY: &str = "bsr.uiZoom";
const CACHE_CAP_KEY: &str = "bsr.cacheCapMb";
const VSYNC_KEY: &str = "bsr.vsync";

const DEFAULT_CACHE_CAP_MB: u64 = 2048;

pub static PROCESS_START: OnceLock<Instant> = OnceLock::new();

const SETUP_SLICE_MS: f64 = 10.0;
const VIVIFY_VIDEO_SETTLE_FRAMES: u32 = 900;
const ENV_PIPELINES_PER_STEP: u32 = 3;
const CAPTURE_FROZEN_FRAMES: u32 = 61;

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
    reload_at: Option<Instant>,
    /// The song paused at the replay's end; a play restarts.
    finished: bool,
    player_seen: bool,
    player_request: Option<u64>,
    map_view: Option<MapView>,
    /// A switch inside the map view: the session is kept, the song held and resumed with the new session.
    swap: bool,
    resume: bool,
    scrub_paused: bool,
    score_id: Option<String>,
    /// Why the song plays no sound (MP3 / FLAC, an unreadable file).
    song_note: Option<(String, Instant)>,
    /// A live phase loaded after one that played: the scene keeps its last frame until the new session draws.
    keep_canvas: bool,
    live: Option<live::LiveLoad>,
}

enum EnvStage {
    Fetching(u64),
    Stepping,
}

/// The preview's spectrogram, drawn off the UI thread for the map of `serial`.
struct Spectrogram {
    serial: u32,
    pending: Option<crate::background::Task<Arc<Vec<u8>>>>,
    picture: Option<Arc<Vec<u8>>>,
}

struct Notice {
    text: String,
    icon: Option<Icon>,
    since: Instant,
}

pub struct App {
    pub player: Player,
    pub scene: Arc<Scene>,
    back_scene: Option<Arc<Scene>>,
    pub net: Net,
    data: Data,
    pub audio: Audio,
    pub settings: Settings,
    applier: Applier,
    pub cameras: Cameras,
    pub hit_sounds: HitSounds,
    load: Option<Load>,
    loads: u32,
    /// Once the viewer acted, later loads play at once.
    had_gesture: bool,
    timeline_pressed: bool,
    chroma_map: bool,
    objects: Option<u64>,
    objects_loaded: bool,
    sfx: Option<u64>,
    loaded_env: Option<String>,
    env_loading: Option<(String, EnvStage)>,
    /// The scene the Environment row last named, and its texts.
    environment_label: Option<(String, EnvironmentLabel)>,
    /// Re-read each second: a Chroma show's geometry joins once bound.
    env_parts: (Option<Instant>, Vec<(String, String, String)>),
    pub opts: Options,
    last_frame: Option<f64>,
    saved_at: f64,
    pub frames: u64,
    pub frame_ms: Vec<f32>,
    diag_beat: Option<Instant>,
    diag_gaps: u32,
    diag_text: Option<String>,
    pub log: Vec<Value>,
    pub exit: bool,
    shot: Option<(usize, u32)>,
    pub shots: Vec<PathBuf>,
    script_at: usize,
    pub first_frame_ms: Option<f64>,
    pub ready_ms: Option<f64>,
    started_at: Instant,
    playing_since: Option<f64>,
    pub reloads: Vec<Value>,
    song_length: f64,
    settings_path: Option<PathBuf>,
    /// Without the sound delay.
    music_time: f64,
    clock_log: Option<std::io::BufWriter<std::fs::File>>,
    bench_frame: u64,
    bench_done: bool,
    /// [song time, cpu ms] per frame.
    pub bench: Vec<[f64; 2]>,
    bench_cpu: (Option<f64>, Option<f64>),
    bench_threads: (Vec<ThreadGroup>, Vec<ThreadGroup>),
    requests: Vec<Value>,
    init_marks: Vec<(String, f64)>,
    pub pass_through: bool,
    pub zen: bool,
    /// A map-view switch staged beside `load`, which plays on until the switch is made.
    pending: Option<Load>,
    serial: u32,
    cover: Option<(u32, Option<Arc<Vec<u8>>>)>,
    ui_time: f64,
    pending_file: Option<(crate::platform::FileDialog, Receiver<Vec<PathBuf>>)>,
    /// The hit sound choice a cancelled Custom file dialog goes back to.
    hit_sound_previous: Option<String>,
    overlay: Option<crate::overlay::Overlay>,
    hsv: hsv::HsvState,
    playlist: playlist::PlaylistState,
    picker: playlist_picker::PickerState,
    cinema: cinema::CinemaState,
    vivify_videos: vivify_video::VivifyVideos,
    pub env_shots: env_shots::EnvShots,
    assoc: file_associations::AssocUi,
    own_playlists: Option<(Instant, Arc<own_playlists::OwnPlaylists>)>,
    frame_times: VecDeque<f64>,
    fps_text: (f64, f64, f64),
    timeline: Option<(u32, Option<Arc<crate::ui::timeline::TimelineData>>)>,
    start_lists: [Option<(f64, crate::ui::StartList)>; 2],
    /// (request, list, cover index)
    start_requests: Vec<(u64, usize, Option<usize>)>,
    bookmarks: Option<Arc<Vec<crate::ui::timeline::Bookmark>>>,
    spectrogram: Option<Spectrogram>,
    pub store: crate::store::Store,
    pub precision: [[u32; 2]; 2],
    pub precision_slot: usize,
    pub follow_360: bool,
    wheel_steps: bsr_shell_play::mapview::WheelSteps,
    leaderboard_page: u32,
    leaderboards: Leaderboards,
    local_hash: Option<LocalHash>,
    notice: Option<Notice>,
    /// What the Vivify content was converted for: a map-view switch keeps it when it fits.
    vivify_content: Option<bsr_vivify::pack::Content>,
    timing: Option<(u32, Arc<bsr_format::timing::BpmTimeline>)>,
    my_maps: MyMaps,
    art: Art,
    random: Random,
    mute: bsr_shell_core::volume::Mute,
    /// Minimized: `frame` runs the logic only.
    pub hidden: bool,
    pub present_text: String,
    card: CardState,
    /// The card the UI asked for last frame (true: the map's).
    cards_wanted: Option<bool>,
    speed: speed::Speed,
    skip: bsr_shell_play::skip::IntroSkip,
    map_settings: map_settings::MapSettingsState,
    jump: jump::JumpState,
    reesabers: reesabers::ReeSabersState,
    custom: custom_models::CustomModels,
    account: account::AccountState,
    render_queue: render_queue::RenderQueueState,
    clip: clip::ClipState,
    /// The next load opens by itself (a countdown's, a playlist's autoplay): its watch is not counted.
    auto_load: bool,
    profile_saves: colors::ProfileSaves,
    /// ?live=: the channel watched.
    live: Option<live::LiveView>,
}

fn image_host_allowed(url: &str) -> bool {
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

impl App {
    pub fn ms(&self) -> f64 {
        self.started_at.elapsed().as_secs_f64() * 1000.0
    }

    fn event(&mut self, name: &str, extra: Value) {
        let mut line = json!({"at": (self.ms() * 10.0).round() / 10.0, "event": name});
        if let (Some(line), Some(extra)) = (line.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                line.insert(key.clone(), value.clone());
            }
        }
        println!("{line}");
        self.log.push(line);
    }

    /// Replaces the shown notice.
    pub fn notify(&mut self, text: &str, icon: Option<Icon>) {
        self.notice = Some(Notice {
            text: text.to_owned(),
            icon,
            since: Instant::now(),
        });
        self.event("notice", json!({"text": text}));
    }

    fn notice_view(&self) -> Option<crate::ui::extras::Notice> {
        let notice = self.notice.as_ref()?;
        let age = notice.since.elapsed().as_secs_f32();
        (age < crate::ui::extras::NOTICE_SECONDS + 0.3).then(|| crate::ui::extras::Notice {
            text: notice.text.clone(),
            icon: notice.icon,
            age,
        })
    }

    pub fn has_load(&self) -> bool {
        self.load.is_some()
    }

    pub fn vsync(&self) -> bool {
        self.opts
            .vsync
            .unwrap_or_else(|| !matches!(self.store.get(VSYNC_KEY), Some(Json::Bool(false))))
    }

    pub fn cinema_tick_ms(&self) -> f64 {
        self.cinema.tick_ms
    }

    /// --cache-cap-mb, else state.json's.
    fn cache_cap_mb(&self) -> u64 {
        self.opts
            .cache_cap_mb
            .or_else(|| {
                self.store
                    .get(CACHE_CAP_KEY)
                    .and_then(Json::as_f64)
                    .map(|v| v as u64)
            })
            .unwrap_or(DEFAULT_CACHE_CAP_MB)
    }
}
