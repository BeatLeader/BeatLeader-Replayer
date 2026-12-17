use std::path::PathBuf;

use bsr_shell_core::json::Json;
use bsr_shell_play::camera::CameraParams;

use crate::audio::OutputKind;
use crate::load::Source;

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
    /// Plays at once (autoplayOnLoad).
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
    /// A phone's whole screen: the phone defaults (the medium mirror).
    pub phone: bool,
    /// Per frame [now, ctx, music song time, playing, record start, record tap, record playback, running, speed].
    pub clock_log: Option<PathBuf>,
    /// ?bench=<fps>: the held time swept at fps, to `bench_end` (else the replay's end).
    pub bench: Option<f64>,
    pub bench_end: Option<f64>,
    /// The settings file is read, never written.
    pub no_save: bool,
    /// A video render (`--render`): playback waits for the whole song and every model.
    pub render: bool,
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
    /// Every random environment picture is the first one.
    pub env_shot_first: bool,
    /// Held shots keep the HUD.
    pub shot_hud: bool,
    /// Held shots keep the trail settings.
    pub shot_trails: bool,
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
    pub view: bsr_shell_core::query::View,
    /// ?liveSocket= (a localhost mock only), ?as= (its login), ?liveDelay= (s behind the newest frame).
    pub live_socket: Option<String>,
    pub live_as: Option<String>,
    pub live_delay: Option<f64>,
}

impl Options {
    pub fn device(&self) -> bsr_shell_core::settings::Device {
        bsr_shell_core::settings::Device {
            wide: self.wide,
            phone: self.phone,
        }
    }
}
