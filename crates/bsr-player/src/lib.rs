//! The player of the page (bsr-web) and the native app (bsr-app): sessions as the replay and the map arrive, the setup
//! in time slices, the map preview, the viewer's settings, and the frame: [`Player::prepare`] (game, light show,
//! objects, camera), then [`Player::render`]. The platform's canvas / window, audio, network and UI stay outside.
//!
//! Loading streams: the platform feeds what it fetches as it arrives and calls [`Player::start`] once the info, the
//! played difficulty and the first seconds of frames are in. Frames keep arriving while it plays.

pub mod viewer;

use bsr_engine::{Gpu, Renderer};
use bsr_format::bsor::{self, CustomDataEntry, Frame, FrameReader, FramesLayout, Replay, ReplayInfo, ReplaySections};
use bsr_format::package::{LoadError, LoadedMap, MapFiles};
use bsr_format::zip::{ZipEntry, ZipStream};
use bsr_game::lights::GraphicsQuality;
use bsr_game::strobe_filter::EffectsFilter;
use bsr_game::{FrameState, Game, GameplayType, JumpSetting, LightFrame, LightOptions, LightShow, LightShowSetup, LevelSetup, Options, ViewOptions};
use glam::{EulerRot, Quat, Vec3};
use serde_json::json;

/// An error of a player call (bsr-web hands the message to the page).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(message: impl Into<String>) -> Error {
        Error(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// What the player needs from its platform: a millisecond clock (performance.now), a uniform random number in [0, 1)
/// (the per-run particle seed) and a warning for the developer (console.warn).
#[derive(Clone, Copy)]
pub struct Hooks {
    pub now_ms: fn() -> f64,
    pub random: fn() -> f64,
    pub warn: fn(&str),
}

impl Default for Hooks {
    fn default() -> Hooks {
        default_hooks()
    }
}

static HOOKS: std::sync::OnceLock<Hooks> = std::sync::OnceLock::new();

/// The platform's hooks for the process (the first set wins).
pub fn set_hooks(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

fn hooks() -> &'static Hooks {
    HOOKS.get_or_init(default_hooks)
}

fn now_ms() -> f64 {
    (hooks().now_ms)()
}

fn random() -> f64 {
    (hooks().random)()
}

fn warn(message: &str) {
    (hooks().warn)(message)
}

/// Natively without a platform's hooks (tests, tools): std's clock, a xorshift seeded from the time, stderr.
#[cfg(not(target_arch = "wasm32"))]
fn default_hooks() -> Hooks {
    use std::sync::atomic::{AtomicU64, Ordering};
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static STATE: AtomicU64 = AtomicU64::new(0);
    fn now() -> f64 {
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    fn rand() -> f64 {
        let mut x = STATE.load(Ordering::Relaxed);
        if x == 0 {
            x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9_7f4a_7c15, |d| d.as_nanos() as u64) | 1;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        STATE.store(x, Ordering::Relaxed);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    fn warn(message: &str) {
        eprintln!("{message}");
    }
    Hooks { now_ms: now, random: rand, warn }
}

/// Placeholders: in the browser the page's hooks are set before anything runs.
#[cfg(target_arch = "wasm32")]
fn default_hooks() -> Hooks {
    fn now() -> f64 {
        0.0
    }
    fn rand() -> f64 {
        0.5
    }
    fn warn(_: &str) {}
    Hooks { now_ms: now, random: rand, warn }
}

/// A replay that plays: the played difficulty, its objects and poses, and (once an environment is loaded) its light
/// show.
struct Session {
    map: LoadedMap,
    /// The difficulty requires the AudioLink mod: the song's channel 1 is kept for its analysis.
    audio_link: bool,
    game: Game,
    frame: FrameState,
    lights: Option<(LightShow, LightFrame)>,
    /// The light show was set up with every frame (its frame-quantized effects read the frame timeline).
    lights_complete: bool,
    /// How many of the replay's frames the light show runs on (past the last its frame-quantized parts are closed forms,
    /// not the game's); [`Player::prepare`] moves it onto the frames there are within [`LIGHT_LEAD`] of that frame.
    lights_frames: usize,
    /// A live recording's light show moving onto the frames received: built a slice per frame while the show plays on,
    /// swapped in once built (with the frame count it runs on).
    light_job: Option<(bsr_game::lights::ExtendJob, usize)>,
    /// The ScoreController over the frames so far, and its state at the last frame.
    scoring: bsr_game::scoring::Scoring,
    score: bsr_game::scoring::ScoreState,
    /// The BSOR frames' (song time, fps) as received (the fps counter shows the replay frame's fps).
    fps: Vec<(f32, u16)>,
    /// EnvironmentSpawnRotation's angle at the last frame (the HUD follows it).
    spawn_rotation: f32,
    /// The song's length (s) for the FireEffects' last continuous segment: the v4 info's songDuration, else the decoded
    /// audio's, infinite until then.
    song_length: f32,
    /// The replay as received, its frames appended as they arrive (a jump distance change sets the level up again).
    replay: Replay,
    /// Heck's base providers' color scheme values, for a level set up again.
    provider_colors: Option<[[f32; 4]; 11]>,
    /// The replay's EyeTracking data, decoded on first use.
    eye_tracking: Option<Option<bsr_format::bsor::EyeTracking>>,
    /// The object colors the renderer has (the viewer's over the map's): the styled trails' blade colors.
    object_colors: bsr_engine::objects::colors::ObjectColors,
    /// Built on the first [`Player::hit_scores`] call.
    hit_scores: Option<bsr_game::hit_scores::HitScores>,
    /// The map the light show and its particle events are set up on under the effects preset `light_preset` (None:
    /// `map` itself).
    light_map: Option<LoadedMap>,
    light_preset: EffectsFilter,
    /// Cinema / BeatSaberTheater's environment modifications the light show is set up with.
    cinema_env: Option<bsr_game::lights::cinema::CinemaEnv>,
}

/// A session being set up: [`Player::start`] begins it with what has arrived, [`Player::setup_step`] advances it a
/// time slice per call.
struct Setup {
    /// Every frame was in at the start.
    complete: bool,
    replay_end: Option<f32>,
    stage: Option<SetupStage>,
}

enum SetupStage {
    Map { replay: Replay, fps: Vec<(f32, u16)>, options: Options },
    Level { map: LoadedMap, replay: Replay, fps: Vec<(f32, u16)>, level: LevelSetup },
    /// A map preview's parse and stand-in replay (then Level as for a replay).
    Preview { options: Options },
    /// The objects' per-level setup, the cut debris, the light show.
    Objects(Session),
    Debris(Session),
    Lights(Session),
}

/// Bytes of customData JSON per [`LevelSetup::step`] (~2 ms natively); setup_step checks its time budget between steps.
const LEVEL_SLICE: usize = 256 << 10;
/// AudioLink's background work per rendered frame (ms): the DFTs a seek's window, the prefix from the level's start and
/// the frames ahead need (at least one DFT a frame). The frame's own texture is outside it.
const AUDIO_LINK_BUDGET_MS: f64 = 2.0;

/// The light show's setup budget per [`Player::step_env`] call (ms) once the environment is ready.
const LIGHT_SLICE_MS: f64 = 10.0;

/// Floats per effect in [`Player::hit_scores`].
const HIT_SCORE_RECORD: usize = 48;

/// The light show's setup budget per frame while it is set up again for the viewer's colors (the old one plays).
const RELIGHT_SLICE_MS: f64 = 6.0;

/// A streamed replay's light show is moved onto the frames received once the song time is within this many seconds of
/// the last frame it runs on: past that frame its laser spins, sin moves and Chroma gradient checks run on closed forms
/// and differ from the whole show (tests/light_frames.rs).
const LIGHT_LEAD: f32 = 1.5;
/// A live recording's: its newest frame stays only the live delay ahead of the song (LIGHT_LEAD would move the show
/// several times a second).
const LIVE_LIGHT_LEAD: f32 = 0.25;
/// A live recording's extension is built in slices of this many ms a frame, begun this many s before the song time
/// reaches the show's last frame (swapped in once built, at the latest at LIVE_LIGHT_LEAD).
const LIVE_LIGHT_SLICE_MS: f64 = 3.0;
const LIVE_LIGHT_BEGIN: f32 = 0.75;

/// The device's uncaptured error / lost state for the page ([`Player::gpu_status`]).
pub static GPU_STATUS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// What has arrived of the replay and the map (before and while the session plays).
#[derive(Default)]
struct Incoming {
    /// The played characteristic and difficulty (the BeatLeader score's, else the replay info's).
    mode: String,
    difficulty: String,
    info: Option<ReplayInfo>,
    layout: Option<FramesLayout>,
    sections: Option<ReplaySections>,
    custom_data: Vec<CustomDataEntry>,
    reader: FrameReader,
    /// Frames received and not handed to the game yet.
    frames: Vec<Frame>,
    frames_received: usize,
    last_frame_time: Option<f32>,
    frames_complete: bool,
    /// The song time of the replay's last frame, when the page fetched it ahead.
    replay_end: Option<f32>,
    map: MapFiles,
    zip: Option<ZipStream>,
    zip_entries: usize,
    /// The song entry of a streamed zip: its name, how many bytes the page has taken, whether it is complete.
    song_name: Option<String>,
    song_sent: usize,
    song_done: bool,
    song_restart: bool,
    /// An open-ended live recording: no frame layout, its events arriving with the frames.
    live: bool,
    /// Revisions of the live events received and of those the session plays.
    live_rev: u64,
    live_applied: u64,
    /// The earliest song time of an event received since the session's last apply.
    live_earliest: Option<f32>,
    /// The 99 section's end type (0 Unknown, 1 Clear, 2 Fail, 3 Restart, 4 Quit, 5 Practice), once in.
    live_end_type: Option<i32>,
    /// Applies made, the last one's ms and the most ms one took.
    live_applies: u32,
    live_last_ms: f64,
    live_max_ms: f64,
    /// The last apply's ms: the level, the scoring, the Game (and the hit scores), the objects, the light show's level.
    live_last_split: [f64; 5],
}

impl Incoming {
    /// Exchanges the map's side (its files, the zip streaming in, the song entry) with `other`'s: a staged switch's
    /// replay side reads the map the player has.
    fn swap_map(&mut self, other: &mut Incoming) {
        std::mem::swap(&mut self.map, &mut other.map);
        std::mem::swap(&mut self.zip, &mut other.zip);
        std::mem::swap(&mut self.zip_entries, &mut other.zip_entries);
        std::mem::swap(&mut self.song_name, &mut other.song_name);
        std::mem::swap(&mut self.song_sent, &mut other.song_sent);
        std::mem::swap(&mut self.song_done, &mut other.song_done);
        std::mem::swap(&mut self.song_restart, &mut other.song_restart);
    }
}

/// A switch staged beside the session that plays ([`Player::stage_replay`]): the next replay's (or the preview's) data
/// as it arrives, its setup to the renderer's stages, its light show set up on the pack's tables. The page feeds it
/// through [`Player::stage_focus`], which exchanges these fields with the player's own for the calls in between;
/// [`Player::stage_commit`] makes it the session.
struct Staged {
    incoming: Incoming,
    /// None outside a focus (the setup holds the session until the commit); the playing session's place while focused.
    session: Option<Box<Session>>,
    setup: Option<Box<Setup>>,
    light_setup: Option<LightShowSetup>,
    preview: Option<bool>,
    preview_zen: Option<u32>,
    head_euler_sum: (f64, f64, u32),
    jump: JumpSetting,
    load_steps: Vec<(&'static str, f64)>,
    kept_map: Option<LoadedMap>,
    staged_objects: Option<(bsr_engine::objects::LevelParts, ViewOptions)>,
    staged_parts: Option<bsr_engine::objects::LevelPartsSetup>,
    /// The player's light / env epochs at the stage's start: a light show input or the pack changed while it was staged
    /// (the commit sets the show up again, or anew on the new pack).
    light_epoch: u64,
    env_epoch: u64,
    /// A fresh load staged ([`Player::stage_load`]): its map's side is its own, not the player's; the commit drops the
    /// playing session's map with it.
    own_map: bool,
}

impl Staged {
    /// Exchanges the staged switch's fields with the player's (the map's side of `incoming` stays with the player; a
    /// staged fresh load's goes with it).
    fn exchange(&mut self, p: &mut Player) {
        std::mem::swap(&mut self.incoming, &mut p.incoming);
        if !self.own_map {
            self.incoming.swap_map(&mut p.incoming);
        }
        std::mem::swap(&mut self.session, &mut p.session);
        std::mem::swap(&mut self.setup, &mut p.setup);
        std::mem::swap(&mut self.light_setup, &mut p.light_setup);
        std::mem::swap(&mut self.preview, &mut p.preview);
        std::mem::swap(&mut self.preview_zen, &mut p.preview_zen);
        std::mem::swap(&mut self.head_euler_sum, &mut p.head_euler_sum);
        std::mem::swap(&mut self.jump, &mut p.jump);
        std::mem::swap(&mut self.load_steps, &mut p.load_steps);
        std::mem::swap(&mut self.kept_map, &mut p.kept_map);
        std::mem::swap(&mut self.staged_objects, &mut p.staged_objects);
        std::mem::swap(&mut self.staged_parts, &mut p.staged_parts);
    }
}

/// Which camera renders: the page's free camera, the first-person camera (the head pose with its offsets and
/// smoothing), or the recorded head pose as it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraMode {
    Free,
    FirstPerson,
    Head,
}

/// The first-person camera settings (cameraZPosition, cameraXRotation, cameraPositionSmoothing, cameraRotationSmoothing,
/// forceForwardLookDirection, fov, cameraUprightTilt: degrees, with Force look upright a tilt about the levelled
/// camera's own X axis).
#[derive(Clone, Copy)]
struct Fpv {
    z_offset: f32,
    x_rotation: f32,
    position_smoothing: f32,
    rotation_smoothing: f32,
    force_upright: bool,
    fov: f32,
    upright_tilt: f32,
}

impl Default for Fpv {
    fn default() -> Fpv {
        Fpv { z_offset: 1.0, x_rotation: 0.0, position_smoothing: 10.0, rotation_smoothing: 4.0, force_upright: false, fov: 60.0, upright_tilt: 0.0 }
    }
}

/// The first-person camera's smoothed state in three.js space.
struct FpvState {
    position: Vec3,
    rotation: Quat,
    /// The camera's last world rotation: its +Z axis is the 360 levels' back direction.
    rig: Quat,
    /// The next frame jumps to its target (a seek).
    snap: bool,
    /// now_ms() of the last first-person frame.
    last: f64,
}

impl Default for FpvState {
    fn default() -> FpvState {
        FpvState { position: Vec3::ZERO, rotation: Quat::IDENTITY, rig: Quat::IDENTITY, snap: true, last: 0.0 }
    }
}

/// three.js Euler.setFromQuaternion(q, 'XYZ') (r95: through the rotation matrix, gimbal threshold 0.99999).
fn three_euler_xyz(q: Quat) -> Vec3 {
    let m = glam::Mat3::from_quat(q);
    let (m11, m12, m13) = (m.x_axis.x, m.y_axis.x, m.z_axis.x);
    let (m22, m23) = (m.y_axis.y, m.z_axis.y);
    let (m32, m33) = (m.y_axis.z, m.z_axis.z);
    let y = m13.clamp(-1.0, 1.0).asin();
    if m13.abs() < 0.99999 {
        Vec3::new((-m23).atan2(m33), y, (-m12).atan2(m11))
    } else {
        Vec3::new(m32.atan2(m22), y, 0.0)
    }
}

/// three.js Quaternion.setFromEuler(Euler(x, y, z, 'XYZ')).
fn three_quat_xyz(e: Vec3) -> Quat {
    Quat::from_rotation_x(e.x) * Quat::from_rotation_y(e.y) * Quat::from_rotation_z(e.z)
}

/// The renderer, the session, its setup, the staged switch and the Vivify load are boxed: tens of KB each, and the
/// platforms move the player by value through their startup frames (Windows' main thread has 1 MB of stack).
pub struct Player {
    gpu: Gpu,
    renderer: Box<Renderer>,
    /// An environment pack was given: the renderer keeps its parsed tables for the light show.
    env_loaded: bool,
    session: Option<Box<Session>>,
    setup: Option<Box<Setup>>,
    incoming: Incoming,
    camera_mode: CameraMode,
    fpv: Fpv,
    fpv_state: FpvState,
    /// The head rotation offset: the sums of the head rotations' Euler x and z over the frames received, and their count.
    head_euler_sum: (f64, f64, u32),
    /// BasicSpectrogramData's bands from the song's channel 0.
    spectrogram: bsr_game::spectrogram::Spectrogram,
    /// The song's channel 1 of the whole decode, for AudioLink's analysis (only when the difficulty requires AudioLink).
    song_right: Option<Vec<f32>>,
    /// AudioLink's analysis (made at the first frame a Vivify program reads `_AudioTexture`) and its texture.
    audio_link: Option<bsr_game::audio_link::AudioLink>,
    audio_link_tex: Vec<f32>,
    /// The texture holds the analysis (false: the silent stand-in).
    audio_link_shown: bool,
    audio_link_diag: AudioLinkDiag,
    view: ViewOptions,
    /// The jump setting the next [`Player::start`] uses, and the session's.
    start_jump: JumpSetting,
    jump: JumpSetting,
    profile: bool,
    profile_sum: [f64; 7],
    profile_frames: u32,
    /// ms per setup step of the last load and jump distance change.
    load_steps: Vec<(&'static str, f64)>,
    /// The session's light show being set up in slices (setup_step's last stage, or step_env once the environment is
    /// ready).
    light_setup: Option<LightShowSetup>,
    /// step_env: the environment is ready (its stats) and the session's light show is still being set up on it.
    env_stats: Option<String>,
    /// The viewer's colors; default = the map's.
    colors: viewer::ViewerColors,
    /// The session's light show is set up again for the viewer's colors (in slices; the old one plays meanwhile).
    relight: bool,
    effects_filter: EffectsFilter,
    debug: viewer::DebugViews,
    headset: Option<viewer::HeadsetMesh>,
    trail_style: viewer::TrailStyle,
    env_stream: Option<EnvStream>,
    /// The arcs' color intensity (arcVisibility) and the quality activators' flags the light show is set up with.
    arc_intensity: f32,
    quality: GraphicsQuality,
    /// Cinema / BeatSaberTheater's environment modifications for the next sessions.
    cinema_env: Option<bsr_game::lights::cinema::CinemaEnv>,
    /// The page's comparison modes: the game's per-run and per-frame randoms fixed.
    comparison: bool,
    /// A held comparison frame is a pcref capture's freeze: the frames frozen after the crossing frame.
    capture_freeze: Option<u32>,
    /// The session's Vivify show and the converter's request until the page hands the pack over, then its load in
    /// slices.
    vivify: Option<(bsr_game::vivify::VivifyShow, bsr_engine::vivify::Request)>,
    vivify_load: Option<Box<bsr_engine::vivify::VivifyLoad>>,
    /// The custom models loading per [`bsr_engine::vivify::CustomKind`].
    custom_load: [Option<Box<bsr_engine::vivify::VivifyLoad>>; 3],
    /// The song time of the last frame: the time the Vivify load's first frame shows (its pipelines gate it).
    vivify_time: f32,
    chroma: bsr_game::ChromaSettings,
    /// A map preview without a replay: Some(pass-through) for the session being set up or playing. No sabers, trails or
    /// headset are drawn.
    preview: Option<bool>,
    /// The map preview is in Zen Mode: Some(its walls' code).
    preview_zen: Option<u32>,
    /// Hidden object groups: (the spawn effect, the shockwaves, everything but the environment).
    hidden_options: (bool, bool, bool),
    /// The frame between [`Player::prepare`] and [`Player::finish_frame`]: its clock and cost split.
    frame_pending: Option<(Clock, [f64; 7])>,
    /// [`Player::swap_replay`]: the played difficulty as the last session parsed it (the same bytes: the same parse),
    /// and whether the session's Vivify content stays for the next session.
    kept_map: Option<LoadedMap>,
    keep_vivify: bool,
    /// A switch set up beside the session that plays, and whether its fields are the player's for the calls of the
    /// moment ([`Player::stage_focus`]: no renderer stage runs then).
    staged: Option<Box<Staged>>,
    staging: bool,
    /// The objects' per-level parts a staged switch built, with the drawing options they read, for its commit's install.
    staged_objects: Option<(bsr_engine::objects::LevelParts, ViewOptions)>,
    /// Those parts while they are being built, a part per setup step.
    staged_parts: Option<bsr_engine::objects::LevelPartsSetup>,
    /// Counters of the light show's inputs changing ([`Player::relight_session`]) and of the pack changing.
    light_epoch: u64,
    env_epoch: u64,
}

/// The comparison modes' per-frame IRandom value (the dither's random): the pcref harness's fixed sample.
const COMPARISON_RANDOM: f32 = 0.25;
/// The comparison modes' particle systems' per-run seed.
const COMPARISON_PARTICLE_SEED: u32 = 0x2545_f491;

/// The particle systems' per-run seed for an environment load: random as in the game (Environment.TickCount,
/// autoRandomSeed), a constant in the comparison modes.
fn particle_seed(comparison: bool) -> u32 {
    if comparison {
        COMPARISON_PARTICLE_SEED
    } else {
        (random() * 4_294_967_296.0) as u32
    }
}

/// A pack streaming in: its first bytes until its tables and geometry are in (`head`), then (the scene begun on them)
/// only the texel bytes not written to their textures yet: `carry`, from texel-section offset `carry_at`.
#[derive(Default)]
struct EnvStream {
    head: Vec<u8>,
    begun: bool,
    carry: Vec<u8>,
    carry_at: u64,
    /// Every texture level is written.
    written: bool,
    received: u64,
    total: Option<u64>,
}

/// AudioLink's state over the page's life, for [`Player::audio_link_state`].
#[derive(Default)]
struct AudioLinkDiag {
    /// set_song_pcm calls while the difficulty requires AudioLink: [now ms, samples, rate, complete (0 / 1), channel 1
    /// samples kept (0: a mono song)]
    pcm: Vec<[f64; 5]>,
    /// now_ms() when the analysis was made, first shown, first exact at the frame's time
    made_at: Option<f64>,
    shown_at: Option<f64>,
    exact_at: Option<f64>,
    /// rendered frames with the analysis; ms of the background work and of the frame's texture: sums, the last frame's,
    /// the most
    frames: u64,
    bg_ms: f64,
    tex_ms: f64,
    last_bg: f64,
    last_tex: f64,
    max_bg: f64,
    max_tex: f64,
    /// DFTs computed by the background work and by the texture
    bg_dfts: u64,
    tex_dfts: u64,
    /// frames the shown analysis went back to the stand-in (a seek's window not yet in)
    drops: u64,
}

/// Millisecond laps for the frame cost split and the time budgets.
struct Clock {
    start: f64,
    last: std::cell::Cell<f64>,
}

impl Clock {
    fn new() -> Clock {
        let now = now_ms();
        Clock { start: now, last: std::cell::Cell::new(now) }
    }

    fn elapsed(&self) -> f64 {
        now_ms() - self.start
    }

    fn lap(&self) -> f64 {
        let now = now_ms();
        now - self.last.replace(now)
    }
}

fn to_err(e: impl std::fmt::Display) -> Error {
    Error::new(e.to_string())
}

fn custom_kind(kind: &str) -> Result<bsr_engine::vivify::CustomKind, Error> {
    bsr_engine::vivify::CustomKind::parse(kind).ok_or_else(|| Error::new(&format!("unknown custom model kind {kind:?}")))
}

/// A live `info` (or `end`) section's ReplayInfo, read as a BSOR file's head (the decoder's own string rules); an error
/// unless the struct ends exactly at the bytes' end.
fn live_info_struct(bytes: &[u8]) -> Result<ReplayInfo, Error> {
    let mut head = Vec::with_capacity(bytes.len() + 11);
    head.extend_from_slice(&bsor::MAGIC.to_le_bytes());
    head.push(1);
    head.push(0);
    head.extend_from_slice(bytes);
    head.push(1);
    head.extend_from_slice(&0i32.to_le_bytes());
    match bsor::decode_head(&head).map_err(to_err)? {
        Some((info, layout)) if layout.frames_at == head.len() - 4 => Ok(info),
        _ => Err(Error::new("a live info section that is not one ReplayInfo")),
    }
}

fn info_json(info: &ReplayInfo, layout: Option<&FramesLayout>) -> serde_json::Value {
    json!({
        "playerName": info.player_name, "playerId": info.player_id, "songName": info.song_name, "mapper": info.mapper,
        "hash": info.hash, "difficulty": info.difficulty, "mode": info.mode, "modifiers": info.modifiers,
        "environment": info.environment, "gameVersion": info.game_version, "platform": info.platform, "hmd": info.hmd,
        "jumpDistance": info.jump_distance, "leftHanded": info.left_handed, "height": info.height,
        "startTime": info.start_time, "failTime": info.fail_time, "speed": info.speed, "score": info.score,
        "framesAt": layout.map(|l| l.frames_at), "frameCount": layout.map(|l| l.frame_count),
        "framesEnd": layout.map(|l| l.frames_end),
    })
}

/// BeatLeader's map folder mirror: the characteristic and difficulty names in the mirror's casing.
const MIRROR_CHARACTERISTICS: [&str; 8] = ["Standard", "OneSaber", "NoArrows", "90Degree", "360Degree", "Lightshow", "Lawless", "Legacy"];
const MIRROR_DIFFICULTIES: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

fn mirror_name(names: &[&str], name: &str) -> String {
    names.iter().find(|n| n.eq_ignore_ascii_case(name)).map_or_else(|| name.to_owned(), |n| (*n).to_owned())
}

/// The page's jump setting: 0 = the replay's recorded jump, 1 = the game's Dynamic with the start beat offset `value`,
/// 2 = the game's Static with the fixed half jump duration `value` (s), 3 = a fixed jump distance `value` (m); anything
/// not usable = the replay's.
fn jump_setting(kind: u32, value: f32) -> JumpSetting {
    match kind {
        1 if value.is_finite() => JumpSetting::BeatOffset(value),
        2 if value > 0.0 && value.is_finite() => JumpSetting::Duration(value),
        3 if value > 0.0 && value.is_finite() => JumpSetting::Distance(value),
        _ => JumpSetting::Replay,
    }
}

/// HUD / flying score quads: 28 floats each (origin + kind, u + opacity, v, uv, color, color2, params; world space).
fn hud_quads(quads: &[f32]) -> impl Iterator<Item = bsr_engine::overlay::HudQuad> + '_ {
    quads.chunks_exact(28).map(|q| {
        let v = |i: usize| [q[i * 4], q[i * 4 + 1], q[i * 4 + 2], q[i * 4 + 3]];
        bsr_engine::overlay::HudQuad { origin: v(0), u: v(1), v: v(2), uv: v(3), color: v(4), color2: v(5), params: v(6) }
    })
}

fn audio_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["egg", "ogg", "wav", "mp3"].iter().any(|ext| n.ends_with(ext))
}

fn same_file(a: &str, b: &str) -> bool {
    let tail = |s: &str| s.replace('\\', "/").rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    tail(a) == tail(b)
}

impl Player {
    /// The player on `gpu`, drawing frames of `format` (an sRGB one: the frame is the game's 8-bit sRGB LDR target).
    /// The first player's `hooks` are kept.
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat, hooks: Hooks) -> Player {
        Self::new_with_samples(gpu, format, hooks, 4)
    }

    /// A player on a shared device, with the initial antialiasing chosen by its host.
    pub fn new_with_samples(gpu: Gpu, format: wgpu::TextureFormat, hooks: Hooks, samples: u32) -> Player {
        set_hooks(hooks);
        let renderer = Box::new(Renderer::new_with_samples(&gpu.device, &gpu.queue, format, samples));
        Player {
            gpu,
            renderer,
            env_loaded: false,
            session: None,
            setup: None,
            incoming: Incoming::default(),
            camera_mode: CameraMode::Head,
            fpv: Fpv::default(),
            fpv_state: FpvState::default(),
            head_euler_sum: (0.0, 0.0, 0),
            spectrogram: bsr_game::spectrogram::Spectrogram::new(),
            song_right: None,
            audio_link: None,
            audio_link_tex: Vec::new(),
            audio_link_shown: false,
            audio_link_diag: AudioLinkDiag::default(),
            view: ViewOptions::default(),
            start_jump: JumpSetting::Replay,
            jump: JumpSetting::Replay,
            profile: false,
            profile_sum: [0.0; 7],
            profile_frames: 0,
            load_steps: Vec::new(),
            light_setup: None,
            env_stats: None,
            colors: viewer::ViewerColors::default(),
            relight: false,
            effects_filter: EffectsFilter::AllEffects,
            debug: viewer::DebugViews::default(),
            headset: None,
            trail_style: viewer::TrailStyle::default(),
            env_stream: None,
            arc_intensity: 1.0,
            quality: GraphicsQuality::default(),
            cinema_env: None,
            comparison: false,
            capture_freeze: None,
            vivify: None,
            vivify_load: None,
            custom_load: [None, None, None],
            vivify_time: 0.0,
            chroma: bsr_game::ChromaSettings::default(),
            preview: None,
            preview_zen: None,
            hidden_options: (false, false, false),
            frame_pending: None,
            kept_map: None,
            keep_vivify: false,
            staged: None,
            staging: false,
            staged_objects: None,
            staged_parts: None,
            light_epoch: 0,
            env_epoch: 0,
        }
    }

    /// The device, for the platforms' own GPU work (surfaces, video frames).
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// The device and the engine at once (a platform's texture handover).
    pub fn parts_mut(&mut self) -> (&Gpu, &mut Renderer) {
        (&self.gpu, &mut self.renderer)
    }

    /// The page's comparison modes: true fixes the randoms the game draws per run and per frame, so one URL loaded twice
    /// draws the same held frame (the per-frame IRandom at the pcref harness's 0.25, the particle systems' per-run seed
    /// at a constant from the next environment load). False keeps them random as in the game.
    pub fn set_comparison(&mut self, on: bool) {
        self.comparison = on;
        self.renderer.random_value = on.then_some(COMPARISON_RANDOM);
    }

    /// The held comparison frame as a pcref capture's freeze shows it: BeatLeader pauses the song's AudioSource at the
    /// capture, so the frame crossing the held time (with its full Time.deltaTime) reads zero samples; then `frozen`
    /// frames at Time.timeScale 0 before the shot. The spectrogram decays once at the crossing frame and a zero delta
    /// leaves it there; AudioLink sees the crossing and the frozen frames. None: normal play.
    pub fn set_capture_freeze(&mut self, frozen: Option<u32>) {
        self.capture_freeze = frozen;
    }

    /// The environment's draw lists replayed from render bundles (true) or encoded on the passes every frame (false).
    pub fn set_draw_bundles(&mut self, on: bool) {
        self.renderer.set_direct_draws(&self.gpu.device, !on);
    }

    /// The setup steps of the last load (and jump distance changes) in order: JSON [[step, ms], ...].
    pub fn load_profile(&self) -> String {
        let steps: Vec<serde_json::Value> = self.load_steps.iter().map(|(k, ms)| json!([k, (ms * 10.0).round() / 10.0])).collect();
        serde_json::Value::Array(steps).to_string()
    }

    /// The song's channel 0 for the spectrogram bands (BasicSpectrogramData): `complete` = the decode at FMOD's mixer
    /// rate (44.1 kHz, what GetSpectrumData reads), else a whole playback decode standing in for it; empty = no song.
    /// `right`: channel 1 of the same decode (absent for a mono song), for AudioLink's analysis; kept only when
    /// [`Player::audio_link_wanted`].
    pub fn set_song_pcm(&mut self, pcm: Vec<f32>, rate: f32, complete: bool, right: Option<Vec<f32>>) {
        self.audio_link = None;
        // empty: a mono song, channel 0 stands in
        self.song_right = self.audio_link_wanted().then(|| right.unwrap_or_default());
        if let Some(r) = &self.song_right {
            self.audio_link_diag.pcm.push([Clock::new().start, pcm.len() as f64, rate as f64, complete as u8 as f64, r.len() as f64]);
        }
        self.spectrogram.set_pcm(pcm, rate, complete);
    }

    /// Channel 0 of a streamed song's playback decode from sample `from` on, standing in until the mixer-rate decode.
    pub fn append_song_pcm(&mut self, pcm: &[f32], rate: f32, from: u32) {
        // the analysis reads the spectrogram's channel 0: made again on the next whole decode
        self.audio_link = None;
        self.spectrogram.append_pcm(pcm, rate, from as usize);
    }

    /// Whether the played difficulty requires the AudioLink mod (Info.dat `_requirements`): the session's, else the
    /// incoming map's, so a song decoded before the session counts. AudioLink's analysis reads both channels.
    pub fn audio_link_wanted(&self) -> bool {
        if let Some(s) = &self.session {
            return s.audio_link;
        }
        let inc = &self.incoming;
        let Some(Ok(info)) = inc.map.info() else { return false };
        info.find_difficulty(&inc.mode, &inc.difficulty).is_some_and(|(_, d)| d.requirements(info.format).iter().any(|r| r == "AudioLink"))
    }

    /// Diagnostics, AudioLink's state: JSON {wanted, session, reads (a Vivify program reads `_AudioTexture`), pcm: [[ms,
    /// samples, rate, complete, channel 1 samples kept], ...], whole (channel 0's samples and rate once whole), right,
    /// analysis: {frames, prefix, computed, dfts, heapMB, shown, exact}, times: {made, shown, exact} (now_ms), cost:
    /// {frames, bgMs, texMs, lastBg, lastTex, maxBg, maxTex, bgDfts, texDfts, drops}}.
    pub fn audio_link_state(&self) -> String {
        let d = &self.audio_link_diag;
        let analysis = self.audio_link.as_ref().map(|al| {
            json!({
                "frames": al.frame_count(), "prefix": al.prefix(), "computed": al.computed(), "dfts": al.dfts,
                "heapMB": (al.heap_bytes() as f64 / 1e4).round() / 100.0, "shown": self.audio_link_shown,
                "exact": al.exact_at(self.vivify_time),
            })
        });
        let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
        json!({
            "wanted": self.audio_link_wanted(),
            "session": self.session.as_ref().map(|s| s.audio_link),
            "reads": self.renderer.vivify.as_ref().is_some_and(|v| v.reads_audio_link()),
            "pcm": d.pcm,
            "whole": self.spectrogram.whole_pcm().map(|(p, r)| json!([p.len(), r])),
            "right": self.song_right.as_ref().map(|r| r.len()),
            "analysis": analysis,
            "times": {"made": d.made_at, "shown": d.shown_at, "exact": d.exact_at},
            "cost": {
                "frames": d.frames, "bgMs": r3(d.bg_ms), "texMs": r3(d.tex_ms), "lastBg": r3(d.last_bg), "lastTex": r3(d.last_tex),
                "maxBg": r3(d.max_bg), "maxTex": r3(d.max_tex), "bgDfts": d.bg_dfts, "texDfts": d.tex_dfts, "drops": d.drops,
            },
        })
        .to_string()
    }

    /// Diagnostics: starts a readback of the AudioLink texture as the programs read it (call between frames); false
    /// without it. [`Player::audio_link_texels`] returns it once mapped.
    pub fn audio_link_read_start(&mut self) -> bool {
        self.renderer.vivify.as_mut().is_some_and(|v| v.audio_link_read_start(&self.gpu.device, &self.gpu.queue))
    }

    /// The readback's texels: 128 x 64 RGBA f32 (AudioLink's row 0 first); empty while on its way or without one.
    pub fn audio_link_texels(&mut self) -> Vec<f32> {
        self.renderer.vivify.as_mut().and_then(|v| v.audio_link_read()).unwrap_or_default()
    }

    /// The score at the last frame: [score, max possible score, multiplier, multiplier progress 0..1, combo, max combo,
    /// mistakes, accuracy 0..1, energy 0..1, full-combo accuracy 0..1]; empty without a session.
    pub fn score_hud(&self) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let c = &s.score;
        vec![
            c.score as f32,
            c.max_score as f32,
            c.multiplier as f32,
            c.multiplier_progress,
            c.combo as f32,
            c.max_combo as f32,
            c.mistakes as f32,
            c.accuracy(),
            c.energy,
            c.fc_accuracy,
        ]
    }

    /// The session's timeline over the frames so far (the accuracy graph and markers): JSON {accuracy: [[note time,
    /// accuracy 0..1 after it], ...], markers: [{type, time, accuracy, ...}], frames} with marker types miss, badCut,
    /// bomb (a hit), wall (+ duration: the head's stay in it), pause (+ duration, s), start (a practice start), fail (the
    /// recorded fail, else where the energy reached 0) and maxStreak (+ count: the longest run of 115 cuts, at its first
    /// note). It grows while frames arrive (`frames`: how many it covers).
    pub fn timeline(&self) -> String {
        let Some(s) = &self.session else { return "{}".into() };
        if self.preview.is_some() {
            return json!({"accuracy": [], "markers": [], "frames": 0}).to_string();
        }
        let level = s.game.level();
        let sc = &s.scoring;
        let acc_at = |t: f32| sc.at(t).accuracy();
        let mut accuracy = Vec::with_capacity(sc.notes.len());
        let mut markers = Vec::new();
        for n in &sc.notes {
            let note = &level.notes[n.note as usize];
            if note.gameplay == bsr_game::GameplayType::Bomb {
                if level.replay.events[n.event as usize].event_type == bsor::NoteEventType::Bomb {
                    markers.push(json!({"type": "bomb", "time": note.time, "accuracy": n.accuracy}));
                }
                continue;
            }
            accuracy.push([note.time, n.accuracy]);
            let kind = match level.replay.events[n.event as usize].event_type {
                bsor::NoteEventType::Miss => "miss",
                bsor::NoteEventType::Bad => "badCut",
                _ => continue,
            };
            markers.push(json!({"type": kind, "time": note.time, "accuracy": n.accuracy}));
        }
        if let Some(sections) = &self.incoming.sections {
            for w in &sections.walls {
                let duration = sc.dwells().iter().find(|d| d.0.to_bits() == w.time.to_bits()).map(|d| d.1 - d.0);
                markers.push(json!({"type": "wall", "time": w.time, "accuracy": acc_at(w.time), "duration": duration}));
            }
            for p in &sections.pauses {
                markers.push(json!({"type": "pause", "time": p.time, "accuracy": acc_at(p.time), "duration": p.duration}));
            }
        }
        if let Some(info) = &self.incoming.info {
            if info.start_time > 0.0 {
                markers.push(json!({"type": "start", "time": info.start_time, "accuracy": acc_at(info.start_time)}));
            }
            let fail = if info.fail_time > 0.0 { Some(info.fail_time) } else { sc.fail_time() };
            if let Some(t) = fail {
                markers.push(json!({"type": "fail", "time": t, "accuracy": acc_at(t)}));
            }
        }
        if let Some((count, t)) = sc.max_streak() {
            markers.push(json!({"type": "maxStreak", "time": t, "accuracy": acc_at(t), "count": count}));
        }
        json!({"accuracy": accuracy, "markers": markers, "frames": level.replay.times.len()}).to_string()
    }

    /// The spectrogram bands of the last frame (diagnostics).
    pub fn spectrum(&self) -> Vec<f32> {
        self.spectrogram.bands().to_vec()
    }

    /// The viewer's drawing options (settings: disableJumps, showNoteModifierVisuals, movementSmoothing, saberOffset (m),
    /// showTreecks, highlightErrors / highlight115s), from the next frame and for the next sessions; the saber trails
    /// take a new smoothing / offset / tricks at once.
    #[allow(clippy::too_many_arguments)]
    pub fn set_view(&mut self, no_jumps: bool, modifier_visuals: bool, smoothing_ms: f32, saber_offset: f32, tricks: bool, highlight_errors: bool, highlight_perfect: bool) {
        let view = ViewOptions {
            no_jumps,
            modifier_visuals,
            smoothing: if smoothing_ms > 0.0 { smoothing_ms / 1000.0 } else { 0.0 },
            saber_offset: if saber_offset.is_finite() { saber_offset } else { 0.0 },
            tricks,
            highlight_errors,
            highlight_perfect,
        };
        if view == self.view {
            return;
        }
        let old = self.view;
        let drawn_sabers = view.smoothing != old.smoothing || view.saber_offset != old.saber_offset || view.tricks != old.tricks;
        self.view = view;
        if let Some(s) = &mut self.session {
            view_data(s, &view, false);
            s.game.set_view(view);
            if drawn_sabers {
                // the trails' blades follow the drawn sabers: placed again
                self.renderer.objects.frames_appended(s.game.level());
            }
        }
    }

    /// The viewer's colors, JSON {saberA, saberB, light0, light1, back0, back1, walls, bombs} of `#rrggbb` or null (the
    /// map's). The object colors change at once, the light show is set up again with them in slices (the current one
    /// plays until it is ready).
    pub fn set_colors(&mut self, json: &str) -> Result<(), Error> {
        let colors = viewer::ViewerColors::parse(json).map_err(to_err)?;
        if colors == self.colors {
            return Ok(());
        }
        let lights_changed = colors.lights != self.colors.lights;
        self.colors = colors;
        self.renderer.objects.viewer.bomb_color = colors.bomb;
        if lights_changed {
            // a staged switch's show was begun with the old colors
            self.light_epoch += 1;
        }
        let Some(s) = &mut self.session else { return Ok(()) };
        if lights_changed && s.lights.is_none() && self.light_setup.is_some() {
            // the light show under way was begun with the old colors: set up again once it is attached
            self.relight = true;
        }
        if s.lights.is_some() {
            if lights_changed {
                // a new light show on the same pack with the override (attach_lights also refreshes the object colors)
                self.light_setup = None;
                self.relight = true;
            } else if let Some(tables) = self.renderer.env_tables() {
                let objects = colors.objects(object_colors(tables.lighting, &s.map));
                let scheme = *s.lights.as_ref().unwrap().0.scheme();
                self.renderer.objects.set_colors(objects);
                s.object_colors = objects;
                let provider = objects.provider_colors(&scheme, s.game.level().mirrored);
                s.game.set_provider_colors(provider);
                s.provider_colors = Some(provider);
            }
        }
        Ok(())
    }

    /// The viewer's switches: `debris` = !reducedDebris, `saber_width` = saberWidth / 100, `game_trail`: trailType
    /// "bright" (the other styles: [`Player::set_trail_style`]).
    pub fn set_switches(&mut self, debris: bool, saber_width: f32, game_trail: bool) {
        self.renderer.objects.viewer.debris = debris;
        self.renderer.objects.viewer.saber_width = if saber_width.is_finite() && saber_width >= 0.0 { saber_width } else { 1.0 };
        self.renderer.objects.show_trails = game_trail;
    }

    /// The Notes tab's look (not the game's): `scale` = noteScale / 100 (the drawn notes, bombs and their debris), the
    /// highlight style of highlightErrors / highlight115s: `outline_width` (units of 6 mm), `gradient_speed` (cycles per
    /// second), `outline_glow` (the outline in the bloom) and `paints`: 9 × 25 floats, per category (miss, bad cut, 115)
    /// its outline, arrow / dot and tint paint as [stop count (0 = off), then 8 × rgb (C# gamma)].
    pub fn set_note_style(&mut self, scale: f32, outline_width: f32, gradient_speed: f32, outline_glow: bool, paints: &[f32]) {
        use bsr_engine::viewer::{HighlightPaint, MAX_STOPS};
        let v = &mut self.renderer.objects.viewer;
        v.note_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let h = &mut v.highlight;
        h.outline_width = if outline_width.is_finite() { outline_width.clamp(0.0, 64.0) } else { 3.0 };
        h.gradient_speed = if gradient_speed.is_finite() { gradient_speed } else { 0.0 };
        h.outline_glow = outline_glow;
        const PAINT: usize = 1 + 3 * MAX_STOPS;
        for (k, slot) in h.paints.iter_mut().flatten().enumerate() {
            *slot = HighlightPaint::default();
            let Some(p) = paints.get(k * PAINT..(k + 1) * PAINT) else { continue };
            let count = if p[0].is_finite() { (p[0].max(0.0) as usize).min(MAX_STOPS) } else { 0 };
            slot.count = count as u32;
            for (s, stop) in slot.stops.iter_mut().take(count).enumerate() {
                *stop = [p[1 + 3 * s], p[2 + 3 * s], p[3 + 3 * s]].map(|c| if c.is_finite() { c.clamp(0.0, 1.0) } else { 0.0 });
            }
        }
    }

    /// The viewer's options of the game's trail: `length` = gameTrailLength (frames at 60 FPS; 24 = the game's
    /// _trailDuration 0.4 s) and `cover` = trailWidth / 100 (the part of the blade it spans from the tip).
    pub fn set_game_trail(&mut self, length: f32, cover: f32) {
        let v = &mut self.renderer.objects.viewer;
        // 24 f is the game's 0.4 s exactly (the default draws SaberTrails::frame)
        v.trail_duration = if !length.is_finite() || length == 24.0 { bsr_game::saber_trail::TRAIL_DURATION } else { (length / 60.0).clamp(1.0 / 60.0, bsr_game::saber_trail::MAX_DURATION) };
        v.trail_cover = if cover.is_finite() { cover.clamp(0.01, 1.0) } else { 1.0 };
    }

    /// The game's options a replay viewer applies: `hide_spawn_effect` (hideNoteSpawnEffect), `arc_intensity`
    /// (arcVisibility: sliderColorIntensity None 0 / Low 0.5 / Standard 1 / High 1.5), `trail_intensity`
    /// (saberTrailIntensity: the trail tint's alpha), `smoke` / `screen_displacement` (the environments'
    /// GraphicSettingsConditionalActivators; the note-cut ShockwaveEffect sits under a screenDisplacement one),
    /// `shockwaves` (maxShockwaveParticles > 0), `mirror` (0 Off, 1 Medium, 2 High) and `bloom` (false: the post-process
    /// main effect off). A smoke / screen displacement / mirror / bloom change sets the light show up again in slices.
    /// (false, 1, 0.5, true, true, true, 2, true) = the pcref harness's settings.
    #[allow(clippy::too_many_arguments)]
    pub fn set_game_options(&mut self, hide_spawn_effect: bool, arc_intensity: f32, trail_intensity: f32, smoke: bool, screen_displacement: bool, shockwaves: bool, mirror: u32, bloom: bool) {
        self.arc_intensity = if arc_intensity.is_finite() { arc_intensity.max(0.0) } else { 1.0 };
        let objects = &mut self.renderer.objects;
        objects.viewer.trail_alpha = if trail_intensity.is_finite() { trail_intensity.clamp(0.0, 1.0) } else { 1.0 };
        // ObstacleMaterialSetter: the wall cores' ObstacleCoreHD (displacement) only with the screen displacement effects
        objects.screen_displacement = screen_displacement;
        self.hidden_options = (hide_spawn_effect, !(shockwaves && screen_displacement), self.hidden_options.2);
        self.apply_hidden();
        let mirror = bsr_engine::graphics::MirrorQuality::from_index(mirror);
        let quality = GraphicsQuality { smoke, screen_displacement, post_process: bloom };
        if quality == self.quality && self.renderer.mirror_quality == mirror {
            return;
        }
        self.quality = quality;
        self.renderer.mirror_quality = mirror;
        self.renderer.set_post_process(bloom);
        // the light show set up again (its quality activators, the bind's mirror materials, layers and baked glows), as
        // for the viewer's colors
        self.relight_session();
    }

    /// The object groups left out of the draws: the game options' ([`Player::set_game_options`]), and in a map preview
    /// the sabers and their trails (there is no player).
    fn apply_hidden(&mut self) {
        let objects = &mut self.renderer.objects;
        objects.unhide_all();
        if self.hidden_options.0 {
            objects.hide_group("beateffect");
        }
        if self.hidden_options.1 {
            objects.hide_group("shockwave");
        }
        if self.preview.is_some() {
            objects.hide_group("sabers");
            objects.hide_group("trails");
        }
        if self.hidden_options.2 {
            for g in ["cubes", "arrows", "glows", "bombs", "outlines", "walls", "arcs", "sabers", "debris", "beateffect", "trails", "shockwave"] {
                objects.hide_group(g);
            }
        }
    }

    /// The environment and its lights only (environment screenshots, tools): no notes, bombs, walls, arcs, sabers,
    /// trails, debris, spawn flashes, shockwaves, HUD or flying scores.
    pub fn set_environment_only(&mut self, on: bool) {
        self.hidden_options.2 = on;
        self.apply_hidden();
        if on {
            self.renderer.overlay.hud.clear();
            self.renderer.overlay.scores.clear();
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    /// The light show set up again on the next frames (a setting it or its bind reads changed): the current one plays
    /// until the new one is attached.
    fn relight_session(&mut self) {
        // a staged switch's show is set up again once it plays
        self.light_epoch += 1;
        if let Some(s) = &self.session {
            if s.lights.is_some() {
                self.light_setup = None;
                self.relight = true;
            } else if self.light_setup.is_some() {
                self.relight = true;
            }
        }
    }

    /// The game's anti-aliasing level (QualitySettings.antiAliasing: 0 Off or 4, the two sample counts WebGPU draws). A
    /// change creates the main-pass pipelines again.
    pub fn set_anti_aliasing(&mut self, level: u32) {
        self.renderer.set_samples(&self.gpu.device, bsr_engine::graphics::main_samples(level));
    }

    /// The game's environment effects filter preset (EnvironmentEffectsFilterPreset): 0 All effects, 1 Strobe filter,
    /// 2 No effects, for every difficulty (the game keeps one for Expert+ and one for the rest). The light show and its
    /// particle events then run on the filtered map.
    pub fn set_effects_filter(&mut self, preset: u32) {
        let preset = match preset {
            1 => EffectsFilter::StrobeFilter,
            2 => EffectsFilter::NoEffects,
            3 => EffectsFilter::Off,
            _ => EffectsFilter::AllEffects,
        };
        if preset == self.effects_filter {
            return;
        }
        self.effects_filter = preset;
        let Some(s) = &mut self.session else { return };
        if apply_effects_filter(s, preset) {
            self.relight_session();
        }
    }

    /// Chroma's player settings (Disable Chroma Events, Disable Environment Enhancements, Disable Note Coloring), for the
    /// session and the next ones. Chroma turning on or off sets the level up again as a load does (in one call) and the
    /// light show in slices; Disable Environment Enhancements sets the light show up again in slices; Disable Note
    /// Coloring takes effect at once.
    pub fn set_chroma(&mut self, events_disabled: bool, environment_disabled: bool, note_colors_disabled: bool) {
        let chroma = bsr_game::ChromaSettings { events_disabled, environment_disabled, note_colors_disabled };
        if chroma == self.chroma {
            return;
        }
        self.chroma = chroma;
        self.apply_chroma();
    }

    /// Chroma on the played difficulty: JSON {required, suggested, legacy ("Chroma Lighting Events"), active (Chroma runs
    /// under the current settings)}, "null" before the info (or without the difficulty).
    pub fn map_chroma_capability(&self) -> String {
        let inc = &self.incoming;
        let Some(Ok(info)) = inc.map.info() else { return "null".into() };
        let Some((_, d)) = info.find_difficulty(&inc.mode, &inc.difficulty) else { return "null".into() };
        let (req, sug) = (d.requirements(info.format), d.suggestions(info.format));
        let required = req.iter().any(|s| s == "Chroma");
        let suggested = sug.iter().any(|s| s == "Chroma");
        let legacy = req.iter().chain(sug.iter()).any(|s| s == "Chroma Lighting Events");
        let active = bsr_game::level::Mods::chroma_runs(&req, &sug, &self.chroma);
        json!({"required": required, "suggested": suggested, "legacy": legacy, "active": active}).to_string()
    }

    /// The environment parts hidden, per environment: JSON {"<pack name>": [part keys]} ([`Player::env_parts`] lists the
    /// loaded environment's). Applied at the light show's bind: a change of the loaded environment's sets it up again.
    pub fn set_env_parts(&mut self, hidden: &str) {
        let map: std::collections::HashMap<String, Vec<String>> = serde_json::from_str(hidden).unwrap_or_default();
        let name = self.renderer.env_name().unwrap_or("").to_string();
        let changed = self.renderer.hidden_env_parts.get(&name) != map.get(&name);
        self.renderer.hidden_env_parts = map;
        if changed {
            self.relight_session();
        }
    }

    /// The loaded environment's parts: JSON [{key, name, group: "lights" | "objects" | "atmosphere", count}] ("[]" before
    /// an environment; "Chroma objects" joins once a Chroma show with geometry is bound).
    pub fn env_parts(&self) -> String {
        self.renderer.env_parts_json()
    }

    /// The orthographic side view `index` (0 Back, 1 Right, 2 Top) and its pan (metres along the view's own right and
    /// up).
    pub fn set_side_view(&mut self, index: u32, enabled: bool, frustum: f32, far: f32, pan_x: f32, pan_y: f32) {
        let ok = |v: f32, d: f32| if v.is_finite() && v > 0.0 { v } else { d };
        let pan = |v: f32| if v.is_finite() { v.clamp(-50.0, 50.0) } else { 0.0 };
        self.renderer.side_views.set(index as usize, bsr_engine::side_views::SideView { enabled, frustum: ok(frustum, 1.8), far: ok(far, 10.0), pan: [pan(pan_x), pan(pan_y)] });
    }

    /// The side view shown fullscreen (0 Back, 1 Right, 2 Top), -1 = the main view. Drawn only while that view is enabled.
    pub fn set_side_view_fullscreen(&mut self, index: i32) {
        self.renderer.side_views.fullscreen = usize::try_from(index).ok().filter(|&i| i < bsr_engine::side_views::VIEW_COUNT);
    }

    /// trailType's overlay styles (1 dim, 2 time dependence, 3 slim; 0 none of them) with trailLength (frames at 60 FPS)
    /// and goodTdColor / badTdColor (rgb 0..1); the game's trail is [`Player::set_switches`]. `cover` = trailWidth / 100,
    /// `tip`: a thin ribbon along the tip's path over any type.
    pub fn set_trail_style(&mut self, kind: u32, length: f32, good: &[f32], bad: &[f32], cover: f32, tip: bool) {
        let c = |v: &[f32]| [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)];
        let cover = if cover.is_finite() { cover.clamp(0.01, 1.0) } else { 1.0 };
        self.trail_style = viewer::TrailStyle { kind: if kind <= 3 { kind } else { 0 }, length: if length.is_finite() { length } else { 20.0 }, good: c(good), bad: c(bad), cover, tip };
        // a style instead of the game's trail: a Vivify map's own trails still draw
        self.renderer.objects.trail_styled = self.trail_style.kind != 0;
        if self.trail_style.kind == 0 && !tip {
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    /// The debug views: showHitboxes, showSaberAxes, headsetOpacity / 100, showEyeTracking and eyeTrackingSmoothing (ms).
    pub fn set_debug_views(&mut self, hitboxes: bool, axes: bool, headset: f32, gaze: bool, gaze_smoothing_ms: f32) {
        self.debug = viewer::DebugViews { hitboxes, axes, headset: headset.clamp(0.0, 1.0), gaze, gaze_smoothing: (gaze_smoothing_ms / 1000.0).max(0.0) };
        if !self.debug.any() {
            self.renderer.overlay.lines.clear();
            self.renderer.overlay.tris.clear();
        }
    }

    /// The headset model (an OBJ text).
    pub fn set_headset_model(&mut self, obj: &str) {
        let mesh = viewer::HeadsetMesh::parse(obj);
        // drawn as one of the objects (the main view, the mirror and the side views)
        self.renderer.objects.set_headset_mesh(&self.gpu.device, &mesh.vertices());
        self.headset = Some(mesh);
    }

    /// Whether the replay has EyeTracking data (the gaze marker's setting is offered then).
    pub fn has_eye_tracking(&mut self) -> bool {
        let Some(s) = &mut self.session else { return false };
        eye_tracking(s).is_some()
    }

    /// Whether the replay has ReeSabers trick data (the showTreecks setting is offered then).
    pub fn has_tricks(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.replay.custom_data("reesabers:tricks-replay").is_some())
    }

    /// The in-world HUD's font atlas (MSDF RGBA pixels).
    pub fn set_hud_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        self.renderer.overlay.set_atlas(width, height, rgba);
    }

    /// The in-world HUD's quads ([`hud_quads`]). Empty = no HUD.
    pub fn set_hud(&mut self, quads: &[f32]) {
        self.renderer.overlay.hud.clear();
        // the environment-only view draws no HUD
        if self.hidden_options.2 {
            return;
        }
        self.renderer.overlay.hud.extend(hud_quads(quads));
    }

    /// The flying score / bad-cut / miss effects whose event frame lies in `[time - window, time]`, [`HIT_SCORE_RECORD`]
    /// floats each: kind (0 good cut, 1 bad cut, 2 miss, 3 bomb hit), gameplay (0 note, 1 chain head, 2 chain link,
    /// 3 bomb), event index, presented at, animation start (song s), position xyz (world), world rotation xyzw, before /
    /// center / after-cut score at `time`, the after-cut score when presented, the final after-cut score, finished at
    /// `time` (0 / 1), finished when presented, the note score definition (max center, min / max before, min / max
    /// after, fixed), cut normal xyz, the note's position at the cut xyz, cut point xyz, saber type ok, direction ok,
    /// speed ok, cut too soon, color type (0 A, 1 B, -1 none), note time, finish time, late (no bad-cut effect), its
    /// HitScoreVisualizer picker turn, the event frame, the JS player's miss frame and position xyz; then the replay's
    /// time scale as the last value. Empty without a session.
    pub fn hit_scores(&mut self, time: f32, window: f32) -> Vec<f32> {
        let Some(s) = &mut self.session else { return Vec::new() };
        let level = s.game.level();
        let hs = s.hit_scores.get_or_insert_with(|| bsr_game::hit_scores::HitScores::new(level, &s.replay));
        let mut list = Vec::new();
        hs.in_range(level, &s.replay, time - window.max(0.0), time, &mut list);
        let mut out = Vec::with_capacity(list.len() * HIT_SCORE_RECORD + 1);
        use bsr_game::GameplayType as G;
        for h in list.iter().filter(|h| h.at <= time) {
            let gameplay = match h.gameplay {
                G::BurstSliderHead => 1.0,
                G::BurstSliderElement => 2.0,
                G::Bomb => 3.0,
                _ => 0.0,
            };
            let d = h.definition.map(|v| v as f32);
            let q = h.world_rotation;
            let b = |v: bool| if v { 1.0 } else { 0.0 };
            let color = match h.color {
                bsr_format::beatmap::ColorType::A => 0.0,
                bsr_format::beatmap::ColorType::B => 1.0,
                bsr_format::beatmap::ColorType::None => -1.0,
            };
            out.extend_from_slice(&[
                h.kind.code(), gameplay, h.event as f32, h.spawn, h.anim_start,
                h.position.x, h.position.y, h.position.z, q.x, q.y, q.z, q.w,
                h.before as f32, h.center as f32, h.after_at(time) as f32, h.after_at(h.spawn) as f32, h.after_final as f32,
                b(h.finished_at(time)), b(h.finished_at(h.spawn)),
                d[0], d[1], d[2], d[3], d[4], d[5],
                h.cut_normal.x, h.cut_normal.y, h.cut_normal.z, h.note_position.x, h.note_position.y, h.note_position.z,
                h.cut_point.x, h.cut_point.y, h.cut_point.z,
                b(h.saber_type_ok), b(h.direction_ok), b(h.speed_ok), b(h.cut_too_soon), color, h.note_time, h.finish, b(h.late),
                h.ordinal as f32, h.at, h.master_at, h.master_position.x, h.master_position.y, h.master_position.z,
            ]);
        }
        out.push(level.replay.time_scale);
        out
    }

    /// The environment's EnvironmentSizeData.floorType (FlyingScoreSpawner: CloseTo0 = AboveGround): 1 CloseTo0, 0
    /// NoFloor, -1 no environment loaded.
    pub fn floor_type(&self) -> i32 {
        self.renderer.env_tables().and_then(|t| t.lighting["environmentSizeData"]["floorType"].as_i64()).map_or(-1, |v| v as i32)
    }

    /// The flying scores' quads (28 floats each, world space), drawn this frame and the next until replaced.
    pub fn set_hit_score_quads(&mut self, quads: &[f32]) {
        self.renderer.overlay.scores.clear();
        self.renderer.overlay.scores.extend(hud_quads(quads));
    }

    /// The jump the next [`Player::start`] sets the level up with ([`jump_setting`]).
    pub fn set_start_jump(&mut self, kind: u32, value: f32) {
        self.start_jump = jump_setting(kind, value);
    }

    /// The session's jump ([`jump_setting`]). The level is set up again with it (spawn times, movement and everything
    /// placed from them); the song time stays.
    pub fn set_jump(&mut self, kind: u32, value: f32) {
        let jump = jump_setting(kind, value);
        let Some(s) = &mut self.session else { return };
        if jump == self.jump {
            return;
        }
        self.jump = jump;
        let clock = Clock::new();
        let steps = &mut self.load_steps;
        steps.retain(|(k, _)| !k.starts_with("jd."));
        s.replay.dropped_frames = self.incoming.reader.dropped;
        s.replay.custom_data.clone_from(&self.incoming.custom_data);
        // the movement and spawn data again over the session's parse; frames still arriving: a streaming level over the
        // frames so far
        let level = s.game.level().with_jump(&s.map, &s.replay, jump);
        steps.push(("jd.level", clock.lap()));
        s.scoring = bsr_game::scoring::Scoring::new(&level, &s.replay);
        // the misses' places and the notes' positions at the cuts move with the jump
        s.hit_scores = None;
        set_game(s, level, &self.view);
        steps.push(("jd.game", clock.lap()));
        // the saber trails do not depend on the jump: kept
        self.renderer.objects.set_level_for_jump(s.game.level());
        steps.push(("jd.objects", clock.lap()));
        self.renderer.objects.set_cut_infos(s.game.level(), &s.replay.notes);
        steps.push(("jd.debris", clock.lap()));
        if let Some((show, _)) = &mut s.lights {
            show.set_level(s.game.level());
        }
        steps.push(("jd.lights", clock.lap()));
    }

    /// The JD slider's values: [the jump distance at `time` (NJS events move it), the map's default (its NJS and beat
    /// offset), the replay's recorded one (0 when not over 5: not used), 1 when the map has NJS events else 0, the
    /// override (0: none)]; empty without a session.
    pub fn jump_info(&self, time: f32) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let level = s.game.level();
        let diff = &s.map.difficulty;
        let njs = bsr_game::movement::note_jump_movement_speed(&diff.difficulty, diff.note_jump_movement_speed);
        let dynamic = bsr_game::MovementModel::new(s.map.info.beats_per_minute, njs, bsr_game::NoteJumpValue::BeatOffset(diff.note_jump_start_beat_offset), Vec::new());
        let recorded = s.replay.info.jump_distance;
        vec![
            level.movement.at(time).jump_distance,
            dynamic.movement_for_njs(njs).jump_distance,
            if recorded > 5.0 { recorded } else { 0.0 },
            if level.movement.njs_events.is_empty() { 0.0 } else { 1.0 },
            match self.jump {
                JumpSetting::Distance(jd) => jd,
                _ => 0.0,
            },
        ]
    }

    /// The game's cut sounds (NoteCutSoundEffectManager), sorted by time, 6 floats each: [note time, colour (0 left /
    /// 1 right), short set (0 / 1), volume multiplier, replay result (0 none, 1 good cut, 2 bad cut, 3 miss), the song
    /// time BeatLeader's replayer delivers the cut (infinity: none)].
    pub fn cut_sounds(&self) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let level = s.game.level();
        let mut sounds = bsr_game::cut_sounds::cut_sounds(level);
        sounds.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.note.cmp(&b.note)));
        let mut out = Vec::with_capacity(sounds.len() * 6);
        for c in sounds {
            let n = &level.notes[c.note as usize];
            let result = match n.result {
                bsr_game::level::NoteResult::Good => 1.0,
                bsr_game::level::NoteResult::Bad => 2.0,
                bsr_game::level::NoteResult::Miss => 3.0,
                _ => 0.0,
            };
            out.extend_from_slice(&[c.time, if c.color == bsr_format::beatmap::ColorType::A { 0.0 } else { 1.0 }, c.short as u8 as f32, c.mult, result, n.cut_at]);
        }
        out
    }

    /// The game's before-cut volume of each cut sound (per replay frame, relative to a good cut's level), in
    /// cut_sounds()' order: per sound [n, then n x (song time, volume)].
    pub fn cut_sound_envelopes(&self) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let level = s.game.level();
        let mut sounds = bsr_game::cut_sounds::cut_sounds(level);
        sounds.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.note.cmp(&b.note)));
        let mut out = Vec::new();
        for env in bsr_game::cut_sounds::before_cut_envelopes(level, &sounds) {
            out.push(env.len() as f32);
            for (t, v) in env {
                out.push(t);
                out.push(v);
            }
        }
        out
    }

    /// The song times the viewer's hit sounds sound at, sorted: `real` (realHitsounds) = when the replay's good and bad
    /// cuts of notes and chain heads are delivered, else every color note's and chain head's time (no fakes).
    pub fn hit_times(&self, real: bool) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let level = s.game.level();
        let sounds = |n: u32| matches!(level.notes[n as usize].gameplay, GameplayType::Normal | GameplayType::BurstSliderHead);
        let mut out: Vec<f32> = if real {
            let events = &level.replay.events;
            (0..events.len())
                .filter(|&e| matches!(events[e].event_type, bsor::NoteEventType::Good | bsor::NoteEventType::Bad) && !events[e].is_bomb)
                .filter(|&e| level.event_note(e).is_some_and(sounds))
                .map(|e| events[e].delivered_at)
                .filter(|t| t.is_finite())
                .collect()
        } else {
            (0..level.notes.len() as u32).filter(|&n| !level.notes[n as usize].fake && sounds(n)).map(|n| level.notes[n as usize].time).collect()
        };
        out.sort_by(f32::total_cmp);
        out
    }

    /// The device's largest 2D texture size (the canvas's limit).
    pub fn max_texture_size(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d
    }

    /// The WebGPU device's state: "" fine, "error: <message>" an uncaptured error since the last call (e.g. an
    /// allocation that ran out of memory; cleared by the call), "lost: <reason> <message>" the device is gone (kept).
    pub fn gpu_status(&self) -> String {
        let Ok(mut s) = GPU_STATUS.lock() else { return String::new() };
        let out = s.clone();
        if out.starts_with("error") {
            s.clear();
        }
        out
    }

    /// After a seek, the frames a Vivify map's CreateScreenTexture textures sampled at `time` hold (a one-frame Blit into
    /// one before `time`): each drawn first into an offscreen target at its song time, oldest first, from the viewer's
    /// current camera. In play the frame itself writes them.
    fn vivify_captures(&mut self, time: f64, width: u32, height: u32) {
        let Some(s) = self.session.as_mut() else { return };
        let mut target: Option<(wgpu::Texture, wgpu::TextureView)> = None;
        for _ in 0..16 {
            let Some(tc) = self.renderer.vivify.as_mut().and_then(|v| v.pending_capture(time as f32, 1.0 / 60.0)) else { return };
            let tc = tc as f64;
            s.game.frame(tc, &mut s.frame);
            if let Some((show, lf)) = &mut s.lights {
                show.frame(tc, lf);
                if let Some(heck) = s.game.level().heck.as_deref() {
                    show.frame_tracks(heck, s.game.track_frame(), lf);
                }
                self.renderer.apply_light_frame(&self.gpu.queue, show.rig(), lf);
            }
            self.renderer.objects.update(&self.gpu.device, &self.gpu.queue, s.game.level(), &s.frame);
            if let Some(v) = self.renderer.vivify.as_mut() {
                v.set_tracks(s.game.level(), s.game.track_frame(), tc as f32);
            }
            let (w, h) = (width.max(1), height.max(1));
            let (_, view) = target.get_or_insert_with(|| {
                let t = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("vivify capture"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.renderer.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let v = t.create_view(&Default::default());
                (t, v)
            });
            self.renderer.render(&self.gpu.device, &self.gpu.queue, view, w, h, tc as f32);
        }
    }

    /// The first part of a frame: the game, the light show, the objects and the camera at song time `time` (seconds)
    /// for a `width` x `height` target. False: nothing to draw (an environment still loading, a Vivify pipeline
    /// hold): the target keeps its last frame; true: [`Player::render`] draws it, then [`Player::finish_frame`]. Frames
    /// that arrived since the last call join the game first.
    pub fn prepare(&mut self, time: f64, width: u32, height: u32) -> Result<bool, Error> {
        self.frame_pending = None;
        let clock = Clock::new();
        let mut split = [0.0f64; 7];
        self.vivify_time = time as f32;
        self.flush_frames();
        // a streamed replay's light show onto the frames received before the song time nears the last frame it runs on
        let live = self.incoming.live;
        if let Some(s) = &mut self.session {
            let times = &s.game.level().replay.times;
            if let (false, Some((show, _))) = (s.lights_complete, &mut s.lights) {
                let horizon = s.lights_frames.checked_sub(1).and_then(|k| times.get(k)).copied();
                if live {
                    // the extension in slices, swapped in once built (at the latest LIVE_LIGHT_LEAD s before the show's
                    // last frame: built to the end then)
                    if s.light_job.is_none() && s.lights_frames < times.len() && horizon.is_some_and(|h| time as f32 + LIVE_LIGHT_BEGIN > h) {
                        s.light_job = show.extend_begin(times).map(|job| (job, times.len()));
                    }
                    let must = horizon.is_some_and(|h| time as f32 + LIVE_LIGHT_LEAD > h);
                    if let Some((job, _)) = &mut s.light_job {
                        let slice = Clock::new();
                        let built = show.extend_step(job, &mut || must || slice.elapsed() < LIVE_LIGHT_SLICE_MS);
                        add_step(&mut self.load_steps, "lights.extendSlices", 1.0);
                        if built || must {
                            let (job, n) = s.light_job.take().expect("light job");
                            show.extend_finish(job);
                            show.set_level(s.game.level());
                            s.lights_frames = n;
                            add_step(&mut self.load_steps, "lights.extends", 1.0);
                        }
                    }
                } else if s.lights_frames < times.len() && horizon.is_some_and(|h| time as f32 + LIGHT_LEAD > h) {
                    show.extend_frames(times);
                    show.set_level(s.game.level());
                    s.lights_frames = times.len();
                    add_step(&mut self.load_steps, "lights.extends", 1.0);
                }
            }
        }
        split[0] = clock.lap();
        if self.env_loaded && (!self.renderer.env_ready() || self.env_stats.is_some()) {
            // an environment is still loading (step_env, its light show included): the canvas keeps its last frame
            return Ok(false);
        }
        // a light show input changed: the show set up again in slices, attached when ready (the old one plays)
        if self.relight {
            if let Some(s) = self.session.as_mut().filter(|s| s.lights.is_some()) {
                if advance_lights(&mut self.renderer, &self.gpu, s, &mut self.light_setup, &mut self.load_steps, RELIGHT_SLICE_MS, &self.colors, self.quality)? {
                    self.relight = false;
                }
            } else if self.session.is_none() {
                self.relight = false;
            }
        }
        // a CreateScreenTexture texture sampled now holds an earlier frame: that frame drawn first, offscreen
        self.vivify_captures(time, width, height);
        if let Some(s) = &mut self.session {
            s.game.frame(time, &mut s.frame);
            // arcVisibility: SliderIntensityEffect's sliderColorIntensity on every arc's color intensity
            if self.arc_intensity != 1.0 {
                s.frame.arcs.iter_mut().for_each(|a| a.intensity *= self.arc_intensity);
            }
            s.score = s.scoring.at(time as f32);
            split[1] = clock.lap();
            // a capture's freeze: the frame crossing the held time, the first of the replay's frames at or after it (none:
            // the time itself)
            let crossing = self.capture_freeze.map(|_| {
                let times = &s.game.level().replay.times;
                times.get(times.partition_point(|&f| f < time as f32)).copied().unwrap_or(time as f32)
            });
            // _SpectrogramData on the replay's frame cadence; a capture's crossing frame reads the paused source
            if self.spectrogram.has_pcm() {
                let replay = &s.game.level().replay;
                let bands = match crossing {
                    Some(c) => self.spectrogram.at_paused(c, &replay.times, replay.time_scale, Some(c)),
                    None => self.spectrogram.at(time as f32, &replay.times, replay.time_scale),
                };
                self.renderer.set_spectrum(&self.gpu.queue, bands);
            }
            if let Some((show, lf)) = &mut s.lights {
                // TransformSpectrogram bars (zeros without the song)
                show.set_spectrum(self.spectrogram.bands());
                show.frame(time, lf);
                split[2] = clock.lap();
                // Chroma environment enhancement's track-driven objects (Heck TransformController)
                if let Some(heck) = s.game.level().heck.as_deref() {
                    show.frame_tracks(heck, s.game.track_frame(), lf);
                }
                split[3] = clock.lap();
                self.renderer.apply_light_frame(&self.gpu.queue, show.rig(), lf);
                split[4] = clock.lap();
            }
            if let Some((_, lf)) = &s.lights {
                s.spawn_rotation = lf.spawn_rotation;
            }
            // the headset model at the head unless the camera is the head
            let head_camera = self.camera_mode != CameraMode::Free;
            self.renderer.objects.headset = viewer::headset_pose(&self.debug, &s.frame, head_camera).filter(|_| self.headset.is_some() && self.preview.is_none());
            // the extension module's main view: the player's HMD, or the desktop for the free camera
            self.renderer.ext_eye = if head_camera { bsr_ext::Eye::Hmd } else { bsr_ext::Eye::Desktop };
            self.renderer.objects.update(&self.gpu.device, &self.gpu.queue, s.game.level(), &s.frame);
            if self.renderer.ext.is_some() {
                self.renderer.ext_game = bsr_engine::ext::game_state(&s.score, &s.replay.walls);
            }
            // Vivify: the prefabs' tracks and the base providers the property events read
            if let Some(v) = self.renderer.vivify.as_mut() {
                v.set_tracks(s.game.level(), s.game.track_frame(), time as f32);
                // AudioLink's analysis on the replay's frames: made once a Vivify program reads `_AudioTexture`, the song is
                // decoded whole and its channel 1 kept
                let pcm = match (self.spectrogram.whole_pcm(), self.song_right.as_deref()) {
                    (Some((left, rate)), Some(right)) if v.reads_audio_link() => Some(bsr_game::audio_link::Pcm { left, right: if right.is_empty() { left } else { right }, rate }),
                    _ => None,
                };
                if let Some(pcm) = pcm {
                    let d = &mut self.audio_link_diag;
                    let al = self.audio_link.get_or_insert_with(|| {
                        d.made_at = Some(clock.start + clock.elapsed());
                        bsr_game::audio_link::AudioLink::new()
                    });
                    let times = &s.game.level().replay.times;
                    if al.frame_count() != times.len() {
                        al.set_frames(times);
                    }
                    // the DFTs under a time budget per frame: after a seek the recent window first (silence until it is
                    // in), then the prefix from the level's start (chronotensity integrates from there), then ahead of the
                    // play head; a capture's freeze: the state after its crossing frame and frozen frames
                    let (t_al, paused) = match (crossing, self.capture_freeze) {
                        (Some(c), Some(n)) => (c, Some(n)),
                        _ => (time as f32, None),
                    };
                    let bg = Clock::new();
                    let dfts = al.dfts;
                    let mut more = || bg.elapsed() < AUDIO_LINK_BUDGET_MS;
                    let window = al.prepare(pcm, t_al, &mut more);
                    if window && paused.is_none() {
                        al.fill_ahead(pcm, &mut more);
                    }
                    let bg_ms = bg.lap();
                    d.bg_dfts += al.dfts - dfts;
                    let dfts = al.dfts;
                    if window {
                        al.texture(pcm, t_al, paused, s.song_length, &[[0.0; 4]; 4], &mut self.audio_link_tex);
                        v.set_audio_link_analysis(&self.gpu.queue, &self.audio_link_tex);
                        if d.shown_at.is_none() {
                            d.shown_at = Some(bg.start + bg.elapsed());
                        }
                        if d.exact_at.is_none() && al.exact_at(time as f32) {
                            d.exact_at = Some(bg.start + bg.elapsed());
                        }
                        self.audio_link_shown = true;
                    } else if self.audio_link_shown {
                        v.set_audio_link_texels(&self.gpu.queue, None);
                        self.audio_link_shown = false;
                        d.drops += 1;
                    }
                    let tex_ms = bg.lap();
                    d.tex_dfts += al.dfts - dfts;
                    d.frames += 1;
                    d.bg_ms += bg_ms;
                    d.tex_ms += tex_ms;
                    d.last_bg = bg_ms;
                    d.last_tex = tex_ms;
                    d.max_bg = d.max_bg.max(bg_ms);
                    d.max_tex = d.max_tex.max(tex_ms);
                } else if self.audio_link.take().is_some() && self.audio_link_shown {
                    v.set_audio_link_texels(&self.gpu.queue, None);
                    self.audio_link_shown = false;
                }
            }
            if self.debug.any() || !self.renderer.overlay.lines.is_empty() || !self.renderer.overlay.tris.is_empty() {
                if self.debug.gaze {
                    eye_tracking(s);
                }
                let gaze = s.eye_tracking.as_ref().and_then(|e| e.as_ref()).filter(|_| self.debug.gaze);
                // old dots: OD, an OldDots mode, or a game version x.y.z with y < 20 (none given: '0.0.0')
                let info = &s.replay.info;
                let version = if info.game_version.is_empty() { "0.0.0" } else { info.game_version.as_str() };
                let parts: Vec<&str> = version.split('.').collect();
                let old_dots = info.modifiers.contains("OD") || info.mode.contains("OldDots") || (parts.len() == 3 && parts[1].parse::<i32>().is_ok_and(|m| m < 20));
                viewer::debug_overlay(&mut self.renderer.overlay, &self.debug, &s.frame, s.game.level(), gaze, &info.modifiers, old_dots, self.renderer.objects.hidden_objects);
            }
            // trailType's styles: both sabers' strips into the overlay, in the saber colors (Chroma's last cut recolor
            // included), with the tip trail over the same strips. None over a Vivify map's own trails, in a map preview
            // or with the sabers hidden
            let vivify_trails = self.renderer.objects.vivify.as_ref().is_some_and(|v| v.sets_trails()) || self.preview.is_some() || self.renderer.objects.hidden_objects & bsr_engine::objects::hidden::SABERS != 0;
            if vivify_trails && self.renderer.overlay.trail_style.is_some() {
                self.renderer.overlay.trails.clear();
                self.renderer.overlay.trail_style = None;
            }
            if (self.trail_style.kind != 0 || self.trail_style.tip) && !vivify_trails {
                let ov = &mut self.renderer.overlay;
                ov.trails.clear();
                let level = s.game.level();
                viewer::styled_trail(&mut ov.trails, level, bsr_game::Tracked::Left, s.frame.song_time, s.frame.left_saber, s.frame.player, self.trail_style.length);
                ov.trail_split = ov.trails.len();
                viewer::styled_trail(&mut ov.trails, level, bsr_game::Tracked::Right, s.frame.song_time, s.frame.right_saber, s.frame.player, self.trail_style.length);
                let scheme = s.object_colors;
                let blade = |k: usize, c: [f32; 4]| s.frame.saber_colors[k].map_or(c, |v| v.to_array());
                let (a, b) = (blade(0, scheme.saber_a), blade(1, scheme.saber_b));
                let t = &self.trail_style;
                ov.trail_style = Some((
                    bsr_engine::overlay::TrailStyle { kind: if t.kind == 0 { bsr_engine::overlay::TrailStyle::TIP_ONLY } else { t.kind }, cover: t.cover, tip: t.tip },
                    [[a[0], a[1], a[2], 1.0], [b[0], b[1], b[2], 1.0]],
                    [t.good[0], t.good[1], t.good[2], 1.0],
                    [t.bad[0], t.bad[1], t.bad[2], 1.0],
                ));
            }
            split[5] = clock.lap();
            if self.camera_mode != CameraMode::Free {
                // the HMD pose is room space: Noodle's player track (AssignPlayerToTrack) draws it at player × room; a
                // Unity camera ignores its transform's scale (worldToCameraMatrix from position and rotation)
                let head = s.frame.head;
                if self.camera_mode == CameraMode::Head {
                    let (position, rotation) = match s.frame.player {
                        Some(p) => (p.transform_point3(head.position), bsr_game::noodle::matrix_rotation(&p) * head.rotation),
                        None => (head.position, head.rotation),
                    };
                    self.renderer.camera.position = position;
                    self.renderer.camera.rotation = rotation;
                } else {
                    // the offsets and smoothing work in room space and the player track places the result, as BeatLeader's
                    // replayer camera does (its processed head pose is ReplayerCore's LOCAL pose under Noodle's player
                    // track root): a teleport of the track moves the camera with it in the same frame
                    let now = now_ms();
                    let level = s.game.level();
                    let upright = (!level.rotation_mode && self.head_euler_sum.2 > 0).then(|| {
                        let n = self.head_euler_sum.2 as f64;
                        ((self.head_euler_sum.0 / n) as f32, (self.head_euler_sum.1 / n) as f32)
                    });
                    first_person_on_track(&mut self.fpv_state, &self.fpv, &mut self.renderer.camera, head, s.frame.player, level.rotation_mode, upright, now);
                }
            }
        }
        for v in self.renderer.custom.iter_mut().flatten() {
            if let Some(s) = &self.session { v.set_tracks(s.game.level(), s.game.track_frame(), time as f32); }
            if v.hold(&self.gpu.device, time as f32) { return Ok(false); }
        }
        // after a seek, pipelines the new time needs still compiling: the canvas keeps its last frame until they are made
        if self.renderer.vivify.as_mut().is_some_and(|v| v.hold(&self.gpu.device, time as f32)) {
            return Ok(false);
        }
        self.frame_pending = Some((clock, split));
        Ok(true)
    }

    /// Draws the frame [`Player::prepare`] made ready into `target` (a view of the format the player was made with).
    pub fn render(&mut self, target: &wgpu::TextureView, width: u32, height: u32, time: f64) {
        self.renderer.render(&self.gpu.device, &self.gpu.queue, target, width, height, time as f32);
    }

    /// The frame is presented: its cost split (the render and the present) joins the profile ([`Player::set_profile`]).
    pub fn finish_frame(&mut self) {
        let Some((clock, mut split)) = self.frame_pending.take() else { return };
        split[6] = clock.lap();
        if self.profile {
            self.profile_sum.iter_mut().zip(split).for_each(|(a, b)| *a += b);
            self.profile_frames += 1;
        }
    }

    /// Starts an extension module drawing through the viewer (None stops it): its name, or why it was refused.
    pub fn set_ext(&mut self, bridge: Option<Box<dyn bsr_engine::ext::ExtBridge>>) -> Result<String, String> {
        let name = self.renderer.set_ext(&self.gpu.device, &self.gpu.queue, bridge)?;
        self.ext_replay();
        Ok(name)
    }

    /// A preset file for the extension module under `key` (the presets portal's file id), sent once however many slots
    /// equip it.
    pub fn ext_asset(&mut self, key: u32, name: &str, data: &[u8]) {
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::Asset { key, name, data });
    }

    /// No slot equips the asset under `key` any more.
    pub fn ext_drop_asset(&mut self, key: u32) {
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::DropAsset { key });
    }

    /// A slot of the mod's equipped lists (`category`: bsr_ext::category; `hand` 0 left / color A, 1 right / color B;
    /// `index` the group's place) takes the asset under `asset` with `settings`: a SetupDocument group as JSON (its
    /// colorSettings, tweaks, ignoreSmoothing and visibility are read; the rest ignored).
    pub fn ext_equip(&mut self, category: u8, hand: u8, index: u8, asset: u32, settings: &str) -> Result<(), String> {
        let settings = bsr_engine::ext::group_settings(&serde_json::from_str(settings).map_err(|e| format!("group settings: {e}"))?);
        let slot = bsr_ext::Slot { category, hand, index };
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::Equip { slot, asset, settings });
        Ok(())
    }

    /// New settings for an equipped slot ([`Player::ext_equip`]'s JSON), its preset kept.
    pub fn ext_settings(&mut self, category: u8, hand: u8, index: u8, settings: &str) -> Result<(), String> {
        let settings = bsr_engine::ext::group_settings(&serde_json::from_str(settings).map_err(|e| format!("group settings: {e}"))?);
        let slot = bsr_ext::Slot { category, hand, index };
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::Settings { slot, settings });
        Ok(())
    }

    /// The slot empty.
    pub fn ext_unequip(&mut self, category: u8, hand: u8, index: u8) {
        let slot = bsr_ext::Slot { category, hand, index };
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::Unequip { slot });
    }

    /// The extension module (JSON): its name, why it stopped, its latest errors, its pipelines still building and the
    /// last wave of them built ([count, ms]); null without one.
    pub fn ext_status(&self) -> String {
        match &self.renderer.ext {
            None => "null".into(),
            Some(x) => json!({ "name": x.name, "failed": x.failed, "errors": x.errors, "building": x.pipelines_pending(), "built": x.last_build.map(|(n, ms)| json!([n, (ms * 10.0).round() / 10.0])) }).to_string(),
        }
    }

    /// No extension module, or its pipelines are all built (it draws): held shots and benches wait for it.
    pub fn ext_ready(&self) -> bool {
        self.renderer.ext.as_ref().is_none_or(|x| x.ready() || x.failed.is_some())
    }

    /// The replay's custom data and timing for the extension module.
    fn ext_replay(&mut self) {
        let (Some(s), true) = (&self.session, self.renderer.ext.is_some()) else { return };
        let scheme = [s.object_colors.saber_a, s.object_colors.saber_b];
        let info = bsr_engine::ext::replay_info(s.game.level(), &s.replay.custom_data, if s.song_length.is_finite() { s.song_length } else { 0.0 }, &s.replay.info.modifiers, scheme, false);
        self.renderer.ext_send(&self.gpu.device, &self.gpu.queue, &bsr_ext::Message::Replay(info));
    }

    /// Frame cost split: true starts summing (and clears), false stops. [`Player::frame_profile`] reads it.
    pub fn set_profile(&mut self, on: bool) {
        self.profile = on;
        self.profile_sum = [0.0; 7];
        self.profile_frames = 0;
    }

    /// Mean ms per frame since [`Player::set_profile`]: JSON {frames, flush, game, lights (the light show), tracks
    /// (Chroma's track-driven environment objects), applyLights, objects, render (surface texture, encode, submit,
    /// present)}.
    pub fn frame_profile(&self) -> String {
        let n = self.profile_frames.max(1) as f64;
        let m = self.profile_sum.map(|v| (v / n * 1000.0).round() / 1000.0);
        json!({
            "frames": self.profile_frames, "flush": m[0], "game": m[1], "lights": m[2], "tracks": m[3], "applyLights": m[4],
            "objects": m[5], "render": m[6],
        })
        .to_string()
    }

    pub fn adapter_info(&self) -> String {
        format!("{:?}", self.gpu.adapter.get_info())
    }

    /// The device's limits the player's layouts depend on (JSON).
    pub fn device_limits(&self) -> String {
        let l = self.gpu.device.limits();
        serde_json::json!({
            "sampledTexturesPerStage": l.max_sampled_textures_per_shader_stage,
            "samplersPerStage": l.max_samplers_per_shader_stage,
            "storageBuffersPerStage": l.max_storage_buffers_per_shader_stage,
            "uniformBuffersPerStage": l.max_uniform_buffers_per_shader_stage,
            "storageTexturesPerStage": l.max_storage_textures_per_shader_stage,
            "bindGroups": l.max_bind_groups,
            "interStageVariables": l.max_inter_stage_shader_variables,
            "colorAttachmentBytesPerSample": l.max_color_attachment_bytes_per_sample,
            "textureDimension2D": l.max_texture_dimension_2d,
            "bufferSize": l.max_buffer_size,
            "storageBufferBindingSize": l.max_storage_buffer_binding_size,
            "uniformBufferBindingSize": l.max_uniform_buffer_binding_size,
        })
        .to_string()
    }

    /// The camera that renders: 0 = the free camera ([`Player::set_free_camera`]), 1 = the first-person camera
    /// ([`Player::set_fpv`]), 2 = the recorded head pose as it is (comparisons).
    pub fn set_camera_mode(&mut self, mode: u32) {
        let mode = match mode {
            0 => CameraMode::Free,
            1 => CameraMode::FirstPerson,
            _ => CameraMode::Head,
        };
        if mode != self.camera_mode {
            self.fpv_state.snap = true;
        }
        self.camera_mode = mode;
    }

    /// The first-person camera's settings ([`Fpv`]; metres and degrees).
    #[allow(clippy::too_many_arguments)]
    pub fn set_fpv(&mut self, z_offset: f32, x_rotation: f32, position_smoothing: f32, rotation_smoothing: f32, force_upright: bool, fov: f32, upright_tilt: f32) {
        let upright_tilt = if upright_tilt.is_finite() { upright_tilt.clamp(-180.0, 180.0) } else { 0.0 };
        self.fpv = Fpv { z_offset, x_rotation, position_smoothing, rotation_smoothing, force_upright, fov: fov.clamp(10.0, 150.0), upright_tilt };
    }

    /// The song's length in seconds once the page has decoded it: the FireEffects' last continuous segment ends there
    /// (maps whose info has no songDuration).
    pub fn set_song_length(&mut self, seconds: f32) {
        let Some(s) = &mut self.session else { return };
        if !(seconds > 0.0) || seconds == s.song_length {
            return;
        }
        s.song_length = seconds;
        if let Some((show, _)) = &s.lights {
            self.renderer.set_fire_events(show.fire_color_events(), seconds);
        }
    }

    /// The first-person camera jumps to its target on the next frame (after a seek).
    pub fn snap_camera(&mut self) {
        self.fpv_state.snap = true;
    }

    /// The camera of the last frame: [x, y, z, qx, qy, qz, qw, vertical fov °] (Unity space), then the HUD's yaw (°,
    /// EnvironmentSpawnRotation's angle on 90 / 360 levels, else 0).
    pub fn camera_state(&self) -> Vec<f32> {
        let c = &self.renderer.camera;
        let hud = self.session.as_ref().map_or(0.0, |s| s.spawn_rotation);
        vec![c.position.x, c.position.y, c.position.z, c.rotation.x, c.rotation.y, c.rotation.z, c.rotation.w, c.fov_y, hud]
    }

    /// The played difficulty's first and last object times (the intro skip's: notes, and walls other than the one-wide
    /// ones in the outer lanes); empty without a session.
    pub fn object_span(&self) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let level = s.game.level();
        let mut span = (f32::INFINITY, f32::NEG_INFINITY);
        let mut add = |t: f32| span = (span.0.min(t), span.1.max(t));
        level.notes.iter().filter(|n| !n.fake).for_each(|n| add(n.time));
        level.obstacles.iter().filter(|o| !o.fake && !((o.line_index == 0 || o.line_index == 3) && o.width == 1)).for_each(|o| add(o.time));
        if span.0 > span.1 {
            return Vec::new();
        }
        vec![span.0, span.1]
    }

    /// The played difficulty's beat at song time `time` (its BPM changes).
    pub fn time_to_beat(&self, time: f32) -> f32 {
        self.session.as_ref().map_or(0.0, |s| s.game.level().timeline.time_to_beat(time))
    }

    pub fn beat_to_time(&self, beat: f32) -> f32 {
        self.session.as_ref().map_or(0.0, |s| s.game.level().timeline.beat_to_time(beat))
    }

    /// The recorded fps of the replay frame at song time `time` (0 without frames).
    pub fn replay_fps(&self, time: f32) -> u32 {
        let Some(s) = &self.session else { return 0 };
        let i = s.fps.partition_point(|f| f.0 <= time);
        s.fps.get(i.saturating_sub(1)).map_or(0, |f| f.1 as u32)
    }

    /// "Interpolate replay frames" off: the song time to draw the scene at for `time`, the recorded frame at or before
    /// it, held until the next one; `time` before the first frame or without a session.
    pub fn frame_time(&self, time: f64) -> f64 {
        let Some(s) = &self.session else { return time };
        let track = &s.game.level().replay;
        match track.times.first() {
            Some(&first) if time as f32 >= first => track.held_time(time as f32) as f64,
            _ => time,
        }
    }

    /// The map's cover image file (a zip's entry or a map folder file the page passed), when it has arrived.
    pub fn map_cover(&self) -> Option<Vec<u8>> {
        let inc = &self.incoming;
        let info = inc.map.info()?.ok()?;
        if info.cover_image_filename.is_empty() {
            return None;
        }
        let name = info.cover_image_filename;
        inc.map.entries().iter().find(|e| same_file(&e.name, &name)).map(|e| e.data.clone())
    }

    /// The map's cover image file name (its info.dat's), once the info is in; empty when it names none.
    pub fn map_cover_name(&self) -> String {
        self.incoming.map.info().and_then(|i| i.ok()).map(|i| i.cover_image_filename).unwrap_or_default()
    }

    /// The environment's video screen (VideoProjectionEffect) for the session: 0 = none (or no session / environment
    /// yet), 1 = it shows the map's cover (no basic event of the screen's `_videoEventType`: [`Player::set_video_cover`]),
    /// 2 = such an event would pick a clip (not drawn: the screen stays empty).
    pub fn video_screen(&self) -> u32 {
        let (Some(s), Some(event_type)) = (&self.session, self.renderer.video_event_type()) else { return 0 };
        if s.map.beatmap.basic_events.iter().any(|e| e.event_type == event_type) {
            2
        } else {
            1
        }
    }

    /// The map's cover on the environment's video screen: the image file's RGBA8 pixels as stored (rows top first, no
    /// colour conversion, no premultiply), its width and height; empty `rgba` clears it (the material's own state). Call
    /// once the environment is loaded; it stays with that environment until set again.
    pub fn set_video_cover(&mut self, rgba: &[u8], width: u32, height: u32) {
        let image = (!rgba.is_empty()).then_some((rgba, width, height));
        self.renderer.set_video_cover(&self.gpu.device, &self.gpu.queue, image);
    }

    /// Cinema / BeatSaberTheater's video screen: JSON {position: [x, y, z],
    /// rotation: [x, y, z] (Unity euler degrees), width, height, curvature: degrees | null (automatic), subsurfaces: n |
    /// null, curveY, vignette: [elliptical, radius, softness], body, cc: {brightness, contrast, saturation, hue, exposure,
    /// gamma} | null, additional: [[position, rotation, scale]...] (the config's additionalScreens)}, or empty: none. The
    /// engine draws every screen from the frames the page draws ([`Player::cinema_video_texture`]) or the still
    /// ([`Player::set_cinema_still`]).
    pub fn set_cinema_screen(&mut self, json: &str) -> Result<(), Error> {
        let screen = if json.trim().is_empty() {
            None
        } else {
            let v: serde_json::Value = serde_json::from_str(json).map_err(to_err)?;
            let v3 = |k: &str| Vec3::new(v[k][0].as_f64().unwrap_or(0.0) as f32, v[k][1].as_f64().unwrap_or(0.0) as f32, v[k][2].as_f64().unwrap_or(0.0) as f32);
            let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d) as f32;
            Some(bsr_engine::cinema::Screen {
                position: v3("position"),
                rotation: v3("rotation"),
                width: f("width", 25.0 * 16.0 / 9.0),
                height: f("height", 25.0),
                curvature: v["curvature"].as_f64().map(|c| c as f32),
                subsurfaces: v["subsurfaces"].as_u64().map(|n| n as u32),
                curve_y: v["curveY"].as_bool().unwrap_or(false),
                vignette: (v["vignette"][0].as_bool().unwrap_or(false), v["vignette"][1].as_f64().unwrap_or(1.0) as f32, v["vignette"][2].as_f64().unwrap_or(0.005) as f32),
                body: v["body"].as_bool().unwrap_or(false),
                cc: v["cc"].is_object().then(|| {
                    let c = |k: &str, d: f64| v["cc"][k].as_f64().unwrap_or(d) as f32;
                    [c("brightness", 1.0), c("contrast", 1.0), c("saturation", 1.0), c("hue", 0.0), c("exposure", 1.0), c("gamma", 1.0)]
                }),
                // additionalScreens: [[position], [rotation], [scale]] each
                additional: v["additional"].as_array().map_or(Vec::new(), |a| {
                    let v3 = |e: &serde_json::Value, d: f32| Vec3::new(e[0].as_f64().map_or(d, |x| x as f32), e[1].as_f64().map_or(d, |x| x as f32), e[2].as_f64().map_or(d, |x| x as f32));
                    a.iter().map(|e| [v3(&e[0], 0.0), v3(&e[1], 0.0), v3(&e[2], 1.0)]).collect()
                }),
                // CustomBloomPrePass.BloomIntensity (the config's `bloom`, else 100 %), 0..2
                bloom: f("bloom", 1.0).clamp(0.0, 2.0),
                // the screen light's intensity and pitch (LightManager.OnGameSceneLoaded's per-environment values)
                light: (v["light"][0].as_f64().unwrap_or(2.0) as f32, v["light"][1].as_f64().unwrap_or(15.0) as f32),
            })
        };
        self.renderer.cinema.set_screen(screen);
        Ok(())
    }

    /// The page drew a frame of the current video into [`Player::cinema_video_texture`] (true), or none of it yet (false:
    /// a new source, a failed one).
    pub fn set_cinema_video_ready(&mut self, ready: bool) {
        if ready {
            // a new presented frame: Theater's light reads its mean colour back
            self.renderer.cinema.video_frame();
        } else {
            self.renderer.cinema.clear_video();
        }
    }

    /// The thumbnail is in the engine's texture (false again after the screens' GPU state was made anew: the page copies
    /// it again).
    pub fn cinema_still_ready(&self) -> bool {
        self.renderer.cinema.still_ready
    }

    /// The screens are drawn from the still (true) or from the video's frames (false).
    pub fn set_cinema_still_shown(&mut self, on: bool) {
        self.renderer.cinema.set_still_shown(on);
    }

    /// The Cinema screen's brightness (the mod's 0.92 x its fades), 0..1: the screen's colour (linearized as
    /// Material.color does); 0 draws no screen, the body shows at full brightness.
    pub fn set_cinema_brightness(&mut self, brightness: f32) {
        self.renderer.cinema.brightness = if brightness.is_finite() { brightness.clamp(0.0, 1.0) } else { 0.0 };
    }

    /// Cinema / BeatSaberTheater's environment modifications: JSON {defaults: bool, environment:
    /// [EnvironmentModification...]}, or empty: none. A change sets the session's light show up again.
    pub fn set_cinema_env(&mut self, json: &str) -> Result<(), Error> {
        let env = if json.trim().is_empty() { None } else { Some(bsr_game::lights::cinema::CinemaEnv::parse(json).map_err(to_err)?) };
        if env == self.cinema_env {
            return Ok(());
        }
        self.cinema_env = env.clone();
        if let Some(Setup { stage: Some(SetupStage::Objects(s) | SetupStage::Debris(s) | SetupStage::Lights(s)), .. }) = self.setup.as_deref_mut() {
            s.cinema_env = env.clone();
            // a light show under way was begun without them
            self.light_setup = None;
        }
        if let Some(s) = &mut self.session {
            s.cinema_env = env;
            self.relight_session();
        }
        Ok(())
    }

    /// A map file by its name next to the info (a zip's entry or a local folder file the page passed: Cinema's
    /// cinema-video.json / theater-video.json), once it has arrived; None when the map has none.
    pub fn map_extra_file(&self, name: &str) -> Option<Vec<u8>> {
        self.incoming.map.resolve(name).map(|e| e.data.clone())
    }

    /// Cinema / BeatSaberTheater's capability ("Cinema" / "Theater", any case) among the difficulties' requirements and
    /// suggestions: JSON {any, played}; "null" before the info.
    pub fn map_cinema_capability(&self) -> String {
        let inc = &self.incoming;
        let Some(Ok(info)) = inc.map.info() else { return "null".into() };
        let has = |d: &bsr_format::info::DifficultyInfo| {
            let Some(cd) = d.custom_data.as_ref().and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok()) else { return false };
            ["_requirements", "_suggestions", "requirements", "suggestions"].iter().any(|k| {
                cd[*k].as_array().is_some_and(|a| a.iter().filter_map(|c| c.as_str()).any(|c| c.eq_ignore_ascii_case("cinema") || c.eq_ignore_ascii_case("theater")))
            })
        };
        let any = info.difficulty_sets.iter().flat_map(|s| s.difficulties.iter()).any(|d| has(d));
        let played = info.find_difficulty(&inc.mode, &inc.difficulty).map(|(_, d)| has(d));
        json!({"any": any, "played": played}).to_string()
    }

    /// Heck's SettingsSetter request of the played difficulty: its info custom data's `_settings` (Heck reads no other
    /// key), raw. JSON {difficulty (the info's name), settings (null without one)}, "null" before the info or without
    /// the difficulty.
    pub fn map_settings(&self) -> String {
        let inc = &self.incoming;
        let Some(Ok(info)) = inc.map.info() else { return "null".into() };
        let Some((_, d)) = info.find_difficulty(&inc.mode, &inc.difficulty) else { return "null".into() };
        let cd = d.custom_data.as_ref().and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok());
        let settings = cd.map(|v| v["_settings"].clone()).unwrap_or(serde_json::Value::Null);
        json!({"difficulty": d.difficulty, "settings": settings}).to_string()
    }

    /// What the attached light show's Cinema modifications did: JSON {moved, toggled, skipped: [...], touched: [...]}, or
    /// "null" without them.
    pub fn cinema_env_status(&self) -> String {
        let applied = self.session.as_ref().and_then(|s| s.lights.as_ref()).and_then(|(show, _)| show.cinema_applied());
        match applied {
            Some(a) => json!({"moved": a.moved, "toggled": a.toggled, "skipped": a.skipped, "touched": a.touched}).to_string(),
            None => "null".into(),
        }
    }

    /// The free camera (Unity space): position, yaw and pitch in degrees (Euler (pitch, yaw, 0): positive pitch looks
    /// down), vertical field of view in degrees.
    pub fn set_free_camera(&mut self, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, fov: f32) {
        let c = &mut self.renderer.camera;
        c.position = Vec3::new(x, y, z);
        c.rotation = Quat::from_euler(EulerRot::YXZ, yaw.to_radians(), pitch.to_radians(), 0.0);
        c.fov_y = fov.clamp(10.0, 150.0);
    }

    /// The recorded head camera, including the player track, without POV smoothing or offsets.
    pub fn recorded_camera(&self) -> Option<bsr_engine::Camera> {
        let s = self.session.as_ref()?;
        let mut camera = self.renderer.camera;
        let head = s.frame.head;
        (camera.position, camera.rotation) = match s.frame.player {
            Some(p) => (p.transform_point3(head.position), bsr_game::noodle::matrix_rotation(&p) * head.rotation),
            None => (head.position, head.rotation),
        };
        Some(camera)
    }

    /// The camera now: [x, y, z, yaw, pitch, fov] (yaw / pitch of its forward axis, degrees).
    pub fn camera_pose(&self) -> Vec<f32> {
        let c = &self.renderer.camera;
        let f = c.rotation * Vec3::Z;
        let yaw = f.x.atan2(f.z).to_degrees();
        let pitch = (-f.y).clamp(-1.0, 1.0).asin().to_degrees();
        vec![c.position.x, c.position.y, c.position.z, yaw, pitch, c.fov_y]
    }

    // ---- loading ----------------------------------------------------------------------------------------------

    /// Starts a new replay: drops the session and everything received. `mode` / `difficulty`: the played
    /// characteristic and difficulty when known before the replay's info (a BeatLeader score), else empty.
    pub fn reset(&mut self, mode: &str, difficulty: &str) {
        self.drop_staged();
        self.session = None;
        self.setup = None;
        self.light_setup = None;
        self.vivify = None;
        self.vivify_load = None;
        self.renderer.set_vivify(None);
        self.load_steps.clear();
        self.kept_map = None;
        self.keep_vivify = false;
        self.incoming = Incoming { mode: mode.to_owned(), difficulty: difficulty.to_owned(), ..Incoming::default() };
        self.preview_zen = None;
        if self.preview.take().is_some() {
            self.apply_hidden();
        }
    }

    /// Another replay, or the map preview, on the map the player has (the map view's switch between the scores of a
    /// difficulty and its preview). As [`Player::reset`] the session and the replay received so far go; the map's files
    /// stay, its played difficulty as the session parsed it, the environment, the song's spectrogram, and the session's
    /// Vivify content once loaded ([`Player::vivify_reload`] drops it when the next replay needs other content). The
    /// page then streams the replay and calls [`Player::start`] or [`Player::start_preview`]; the session equals a fresh
    /// load of that replay on this map. False, and nothing changes, unless `mode` / `difficulty` are the played ones and
    /// the map has their files.
    pub fn swap_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        // a staged switch goes (this swap replaces the session at once)
        self.drop_staged();
        let inc = &self.incoming;
        let same = !inc.mode.is_empty() && inc.mode.eq_ignore_ascii_case(mode) && inc.difficulty.eq_ignore_ascii_case(difficulty);
        if !same || !matches!(inc.map.ready(&inc.mode, &inc.difficulty), Ok(true)) {
            return false;
        }
        // the parsed difficulty: kept from an earlier swap whose setup has not parsed yet, the session's, or the setup's
        let parsed = self.kept_map.take().or_else(|| self.session.take().map(|s| s.map)).or_else(|| match self.setup.take().and_then(|s| s.stage) {
            Some(SetupStage::Level { map, .. }) => Some(map),
            Some(SetupStage::Objects(s) | SetupStage::Debris(s) | SetupStage::Lights(s)) => Some(s.map),
            _ => None,
        });
        self.session = None;
        self.setup = None;
        self.light_setup = None;
        self.load_steps.clear();
        self.kept_map = parsed;
        // a Vivify load still under way belongs to the session that goes: the next one loads its own
        self.keep_vivify = self.renderer.vivify.is_some() && self.vivify_load.is_none() && self.vivify.is_none();
        if !self.keep_vivify {
            self.vivify = None;
            self.vivify_load = None;
            self.renderer.set_vivify(None);
        }
        self.audio_link = None;
        let old = std::mem::take(&mut self.incoming);
        self.incoming = Incoming {
            mode: old.mode,
            difficulty: old.difficulty,
            map: old.map,
            zip: old.zip,
            zip_entries: old.zip_entries,
            song_name: old.song_name,
            song_sent: old.song_sent,
            song_done: old.song_done,
            ..Incoming::default()
        };
        self.preview_zen = None;
        if self.preview.take().is_some() {
            self.apply_hidden();
        }
        true
    }

    /// The Vivify content [`Player::swap_replay`] kept is not the next replay's (the conversion depends on the replay's
    /// game version): dropped, and the session's request made again ([`Player::vivify_request`]). Nothing without a
    /// session or kept content.
    pub fn vivify_reload(&mut self) {
        let Some(s) = &self.session else {
            self.keep_vivify = false;
            return;
        };
        if self.renderer.vivify.is_none() {
            return;
        }
        self.renderer.set_vivify(None);
        self.vivify_load = None;
        self.vivify = bsr_engine::vivify::request(&s.map);
    }

    /// [`Player::swap_replay`] without stopping the session that plays: the next replay (or the map preview) of the same
    /// map and difficulty is staged beside it. The page feeds the staged switch as a load, every call inside a
    /// [`Player::stage_focus`] pair; its setup stops before the renderer's stages (setup_step returns the session JSON
    /// once the level and its light show are set up), while the session drawn plays on. [`Player::stage_commit`] then
    /// makes it the session on one frame; [`Player::stage_cancel`] drops it. The session equals a fresh load of that
    /// replay on this map. A staged switch before this one goes. False, and nothing staged, unless a session plays,
    /// `mode` / `difficulty` are the played ones and their files are in.
    pub fn stage_replay(&mut self, mode: &str, difficulty: &str) -> bool {
        self.drop_staged();
        let inc = &self.incoming;
        let same = !inc.mode.is_empty() && inc.mode.eq_ignore_ascii_case(mode) && inc.difficulty.eq_ignore_ascii_case(difficulty);
        let Some(s) = &self.session else { return false };
        if !same || !matches!(inc.map.ready(&inc.mode, &inc.difficulty), Ok(true)) {
            return false;
        }
        let staged = self.staged_switch(inc.mode.clone(), inc.difficulty.clone(), Some(s.map.clone()));
        self.staged = Some(Box::new(staged));
        true
    }

    /// A staged switch of `mode` / `difficulty`; without a `kept_map` (the playing session's parse) a fresh load with
    /// its own map.
    fn staged_switch(&self, mode: String, difficulty: String, kept_map: Option<LoadedMap>) -> Staged {
        Staged {
            incoming: Incoming { mode, difficulty, ..Incoming::default() },
            session: None,
            setup: None,
            light_setup: None,
            preview: None,
            preview_zen: None,
            head_euler_sum: (0.0, 0.0, 0),
            jump: self.start_jump,
            load_steps: Vec::new(),
            own_map: kept_map.is_none(),
            kept_map,
            staged_objects: None,
            staged_parts: None,
            light_epoch: self.light_epoch,
            env_epoch: self.env_epoch,
        }
    }

    /// A fresh load staged beside the session that plays (the next map of a live stream), then swapped in on one frame.
    /// As [`Player::stage_replay`] the page feeds it through [`Player::stage_focus`] (its map too) and makes it the
    /// session with [`Player::stage_commit`]; unlike it the map is the load's own (any map and difficulty, as
    /// [`Player::reset`] takes them), and the commit drops the map that played and its Vivify content. Its light show is
    /// set up on the loaded environment's tables: the page stages only a map that plays in it. False, and nothing staged,
    /// unless a session plays and an environment is loaded.
    pub fn stage_load(&mut self, mode: &str, difficulty: &str) -> bool {
        self.drop_staged();
        if self.session.is_none() || !self.env_loaded {
            return false;
        }
        self.staged = Some(Box::new(self.staged_switch(mode.to_owned(), difficulty.to_owned(), None)));
        true
    }

    /// `on`: the staged switch's fields become the player's for the calls that follow (the page's loader of the staged
    /// switch); `off`: back. True when it changed. No renderer stage runs while focused, and the frame calls are never
    /// made then.
    pub fn stage_focus(&mut self, on: bool) -> bool {
        if on == self.staging {
            return false;
        }
        let Some(mut st) = self.staged.take() else { return false };
        st.exchange(self);
        self.staged = Some(st);
        self.staging = on;
        true
    }

    /// The staged switch's setup reached the renderer's stages (the session JSON came back from a focused
    /// [`Player::setup_step`]).
    pub fn stage_ready(&self) -> bool {
        let Some(st) = &self.staged else { return false };
        let setup = if self.staging { &self.setup } else { &st.setup };
        matches!(setup.as_ref().and_then(|s| s.stage.as_ref()), Some(SetupStage::Objects(_)))
    }

    /// The staged switch becomes the session (the one that played goes): its objects, cut debris and light show into the
    /// renderer, as the last stages of a load. Returns the [`Player::setup_step`] JSON, None (nothing changes) unless
    /// [`Player::stage_ready`]. As [`Player::swap_replay`], loaded Vivify content stays and AudioLink's analysis starts
    /// over.
    pub fn stage_commit(&mut self) -> Result<Option<String>, Error> {
        if self.staging || !self.stage_ready() {
            return Ok(None);
        }
        let mut st = self.staged.take().expect("staged switch");
        st.exchange(self);
        // the session that played and its replay go with `st`; the map's side stays with the player, unless a staged fresh
        // load's map replaces it
        let (light_epoch, env_epoch, own_map) = (st.light_epoch, st.env_epoch, st.own_map);
        drop(st);
        // another map: the loaded Vivify content was the old map's, and the song's channel 1 the old song's
        self.keep_vivify = !own_map && self.renderer.vivify.is_some() && self.vivify_load.is_none() && self.vivify.is_none();
        if own_map {
            self.song_right = None;
        }
        if !self.keep_vivify {
            self.vivify = None;
            self.vivify_load = None;
            self.renderer.set_vivify(None);
        }
        self.audio_link = None;
        // the playing session's relight ends with it
        self.relight = false;
        self.apply_hidden();
        self.fpv_state.snap = true;
        // the pack changed while staged: its light show anew on this one
        if env_epoch != self.env_epoch {
            self.light_setup = None;
        }
        let mut relight = light_epoch != self.light_epoch;
        if let Some(Setup { stage: Some(SetupStage::Objects(s)), .. }) = self.setup.as_deref_mut() {
            // what changed while it was staged: the custom data that came after its start, the drawing options, the
            // effects preset
            if s.replay.custom_data.len() != self.incoming.custom_data.len() {
                s.replay.custom_data.clone_from(&self.incoming.custom_data);
                s.eye_tracking = None;
                view_data(s, &self.view, true);
                // the trick poses the trails read came with it: the objects' parts built again
                self.staged_objects = None;
            }
            view_data(s, &self.view, false);
            s.game.set_view(self.view);
            relight |= apply_effects_filter(s, self.effects_filter);
            if !s.audio_link {
                self.song_right = None;
            }
        }
        let out = loop {
            if let Some(out) = self.setup_step(f64::INFINITY)? {
                break out;
            }
        };
        if relight {
            self.relight_session();
        }
        Ok(Some(out))
    }

    /// Drops the staged switch. The session plays on.
    pub fn stage_cancel(&mut self) {
        self.drop_staged();
    }

    fn drop_staged(&mut self) {
        if self.staging {
            self.stage_focus(false);
        }
        self.staged = None;
    }

    /// The difficulties of the map's Info.dat once it is in (null before): JSON [{characteristic, difficulties:
    /// [{difficulty, rank, label}]}] in the info's order (`label`: the info's difficulty label, else null).
    pub fn map_difficulties(&self) -> String {
        let Some(Ok(info)) = self.incoming.map.info() else { return "null".into() };
        let sets: Vec<serde_json::Value> = info
            .difficulty_sets
            .iter()
            .map(|set| {
                let diffs: Vec<serde_json::Value> = set
                    .difficulties
                    .iter()
                    .map(|d| {
                        let label = d
                            .custom_data
                            .as_ref()
                            .and_then(|c| serde_json::from_str::<serde_json::Value>(c.get()).ok())
                            .and_then(|v| v.get("_difficultyLabel").or_else(|| v.get("difficultyLabel")).and_then(|l| l.as_str()).map(str::to_owned));
                        json!({"difficulty": d.difficulty, "rank": d.difficulty_rank, "label": label})
                    })
                    .collect();
                json!({"characteristic": set.characteristic, "difficulties": diffs})
            })
            .collect();
        serde_json::Value::Array(sets).to_string()
    }

    /// The characteristic and difficulty to play, once the page picked them from [`Player::map_difficulties`]; before the
    /// session starts.
    pub fn set_played(&mut self, mode: &str, difficulty: &str) {
        // a difficulty parsed for a swap is another one's
        if mode != self.incoming.mode || difficulty != self.incoming.difficulty {
            self.kept_map = None;
        }
        self.incoming.mode = mode.to_owned();
        self.incoming.difficulty = difficulty.to_owned();
    }

    /// Begins a map preview session once the played difficulty's files are in: a stand-in player, the level's perfect
    /// cuts (or with `pass_through` its misses); no sabers. False while a file is missing. [`Player::setup_step`] does the
    /// work as for a replay.
    pub fn start_preview(&mut self, pass_through: bool) -> Result<bool, Error> {
        self.start_preview_with(pass_through, None)
    }

    /// Begins a map preview session in the game's Zen Mode: no note, bomb, chain or arc; `walls`: 0 none (the game's
    /// Zen), 1 the decorative ones only, 2 all (Chroma's Force Zen Mode Walls), 3 strictly non-interactable walls. The stand-in player's frames are
    /// [`Player::start_preview`]'s. A change of the mode or the walls is a new session ([`Player::swap_replay`]).
    pub fn start_preview_zen(&mut self, walls: u32) -> Result<bool, Error> {
        self.start_preview_with(false, Some(bsr_game::preview::ZenMode { walls: bsr_game::preview::ZenWalls::from_code(walls) }))
    }

    fn start_preview_with(&mut self, pass_through: bool, zen: Option<bsr_game::preview::ZenMode>) -> Result<bool, Error> {
        if self.session.is_some() || self.setup.is_some() {
            return Err(Error::new("already started"));
        }
        let inc = &self.incoming;
        if inc.mode.is_empty() || !inc.map.ready(&inc.mode, &inc.difficulty).map_err(to_err)? {
            return Ok(false);
        }
        self.preview = Some(pass_through);
        self.preview_zen = zen.map(|z| z.walls.code());
        // a staged switch's groups at its commit; the playing session's stay drawn
        if !self.staging {
            self.apply_hidden();
        }
        // every frame of the stand-in player is in
        self.incoming.frames_complete = true;
        self.head_euler_sum = (0.0, 0.0, 0);
        let options = Options { jump: self.start_jump, chroma: self.chroma, preview: true, zen, ..Options::default() };
        self.jump = self.start_jump;
        self.setup = Some(Box::new(Setup { complete: true, replay_end: None, stage: Some(SetupStage::Preview { options }) }));
        Ok(true)
    }

    /// A map preview's notes cut perfectly (false, the default) or flying past (true): the level's results set again
    /// from the new note events, and everything built from them (the page asks for the hit sounds again). The song time
    /// stays.
    pub fn set_preview_pass_through(&mut self, pass_through: bool) {
        let Some(s) = &mut self.session else { return };
        // a Zen session has no notes to cut or miss
        if self.preview.is_none_or(|p| p == pass_through) || self.preview_zen.is_some() {
            return;
        }
        self.preview = Some(pass_through);
        s.replay.notes = bsr_game::preview::cut_events(s.game.level(), pass_through);
        let mut level = s.game.level().clone();
        level.rematch(&s.replay);
        s.scoring = bsr_game::scoring::Scoring::new(&level, &s.replay);
        s.hit_scores = None;
        set_game(s, level, &self.view);
        self.renderer.objects.set_level_for_jump(s.game.level());
        self.renderer.objects.set_cut_infos(s.game.level(), &s.replay.notes);
        if let Some((show, _)) = &mut s.lights {
            show.set_level(s.game.level());
        }
    }

    /// The session is a map preview: Some(pass-through), else None (a replay).
    pub fn preview_mode(&self) -> Option<bool> {
        self.preview
    }

    /// The map preview is in Zen Mode: Some(its walls' code), else None.
    pub fn preview_zen(&self) -> Option<u32> {
        self.preview_zen
    }

    /// The viewer's object switches (draw-only: 1 notes, 2 bombs, 4 chains, 8 arcs, 16 walls in the grid, 32 sabers and
    /// their trails, 64 the headset, 128 the decorative walls, 256 every potentially interactable wall): the kinds left out of every view from the next frame,
    /// with their own visuals. The session plays on underneath (cuts, sounds, scores, the environment's reactions).
    /// 0 = everything drawn; kept across sessions.
    pub fn set_hidden_objects(&mut self, hidden: u32) {
        let hidden = hidden & bsr_engine::objects::hidden::ALL;
        self.renderer.objects.hidden_objects = hidden;
        // the viewer's trail styles (the overlay's strips) follow the sabers
        if hidden & bsr_engine::objects::hidden::SABERS != 0 {
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    /// The hidden object kinds ([`Player::set_hidden_objects`]).
    pub fn hidden_objects(&self) -> u32 {
        self.renderer.objects.hidden_objects
    }

    /// The played difficulty's editor bookmarks: JSON [{beat, time, name, color: [r, g, b, a] | null}] in time order;
    /// [] without a session.
    pub fn map_bookmarks(&self) -> String {
        let Some(s) = &self.session else { return "[]".into() };
        let list: Vec<serde_json::Value> = bsr_game::bookmarks::bookmarks(&s.map.beatmap, &s.game.level().timeline, s.map.info.beats_per_minute)
            .into_iter()
            .map(|b| json!({"beat": b.beat, "time": b.time, "name": b.name, "color": b.color}))
            .collect();
        serde_json::Value::Array(list).to_string()
    }

    /// The played difficulty's BPM regions for the page's beat steps: [start beat, start time, bpm, ...]; the start BPM
    /// alone as one region at 0 when the map has no changes; empty without a session.
    pub fn bpm_regions(&self) -> Vec<f32> {
        let Some(s) = &self.session else { return Vec::new() };
        let t = &s.game.level().timeline;
        if t.regions.is_empty() {
            return vec![0.0, 0.0, t.start_bpm];
        }
        t.regions.iter().flat_map(|r| [r.start_beat, r.start_time, r.bpm]).collect()
    }

    /// The replay's first bytes. Returns the info + frames layout as JSON, or None when the info does not end within
    /// `bytes`.
    pub fn replay_head(&mut self, bytes: &[u8]) -> Result<Option<String>, Error> {
        let Some((info, layout)) = bsor::decode_head(bytes).map_err(to_err)? else { return Ok(None) };
        let out = info_json(&info, Some(&layout)).to_string();
        let inc = &mut self.incoming;
        if inc.mode.is_empty() {
            inc.mode = info.mode.clone();
            inc.difficulty = info.difficulty.clone();
        }
        inc.info = Some(info);
        inc.layout = Some(layout);
        if layout.frame_count == 0 {
            inc.frames_complete = true;
        }
        Ok(Some(out))
    }

    /// The sections after the frames (bytes from the frames' end: notes, walls, heights, pauses, controller offsets
    /// and, when the range reaches the end of the file, the custom data).
    pub fn replay_tail(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let mut s = bsor::decode_tail(bytes).map_err(to_err)?;
        let custom = std::mem::take(&mut s.custom_data);
        self.incoming.custom_data.extend(custom);
        self.incoming.sections = Some(s);
        Ok(())
    }

    /// The custom data section, fetched after playback started.
    pub fn replay_custom_data(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let s = bsor::decode_tail(bytes).map_err(to_err)?;
        self.incoming.custom_data.extend(s.custom_data);
        // a session already playing takes it (the gaze marker's and trick poses' sources)
        if let Some(session) = &mut self.session {
            session.replay.custom_data.clone_from(&self.incoming.custom_data);
            session.eye_tracking = None;
            view_data(session, &self.view, true);
        }
        Ok(())
    }

    /// The replay's last frame record (92 bytes the page fetched with the tail): its song time is the replay's end.
    pub fn replay_last_frame(&mut self, bytes: &[u8]) {
        let mut frames = Vec::new();
        FrameReader::new().push(bytes, &mut frames);
        self.incoming.replay_end = frames.last().map(|f| f.time);
    }

    /// Frame bytes as they arrive (any chunking, whole 92-byte records in file order). Returns the song time of the
    /// last frame received so far (-1 without frames).
    pub fn replay_frames(&mut self, bytes: &[u8]) -> f64 {
        let inc = &mut self.incoming;
        let kept = inc.reader.push(bytes, &mut inc.frames);
        inc.frames_received += kept;
        if let Some(f) = inc.frames.last() {
            inc.last_frame_time = Some(f.time);
        }
        if inc.layout.is_some_and(|l| inc.frames_received + inc.reader.dropped >= l.frame_count) {
            inc.frames_complete = true;
        }
        inc.last_frame_time.map_or(-1.0, |t| t as f64)
    }

    /// The frames' range has been read to its end.
    pub fn replay_frames_done(&mut self) {
        self.incoming.frames_complete = true;
    }

    /// A whole BSOR file (the download-first path and local files). Returns the info JSON.
    pub fn replay_whole(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let replay = bsor::decode(bytes).map_err(to_err)?;
        let inc = &mut self.incoming;
        if inc.mode.is_empty() {
            inc.mode = replay.info.mode.clone();
            inc.difficulty = replay.info.difficulty.clone();
        }
        let out = info_json(&replay.info, None).to_string();
        inc.replay_end = replay.frames.last().map(|f| f.time);
        inc.last_frame_time = inc.replay_end;
        inc.frames_received = replay.frames.len();
        inc.frames = replay.frames;
        inc.frames_complete = true;
        inc.info = Some(replay.info);
        inc.custom_data = replay.custom_data;
        inc.sections = Some(ReplaySections {
            notes: replay.notes,
            walls: replay.walls,
            heights: replay.heights,
            pauses: replay.pauses,
            controller_offsets: replay.controller_offsets,
            custom_data: Vec::new(),
        });
        Ok(out)
    }

    /// Replay loading progress: JSON {info, tail, framesReceived, frameCount, lastFrameTime, framesComplete, replayEnd};
    /// a live recording's also `live`: {pending (events received the session does not play yet), applies, lastApplyMs,
    /// maxApplyMs, endType, lastSplit}.
    pub fn replay_status(&self) -> String {
        let inc = &self.incoming;
        let mut out = json!({
            "info": inc.info.is_some(), "tail": inc.sections.is_some(), "framesReceived": inc.frames_received,
            "frameCount": inc.layout.map(|l| l.frame_count), "lastFrameTime": inc.last_frame_time,
            "framesComplete": inc.frames_complete, "replayEnd": inc.replay_end,
        });
        if inc.live {
            out["live"] = json!({
                "pending": inc.live_rev != inc.live_applied, "applies": inc.live_applies, "lastApplyMs": inc.live_last_ms,
                "maxApplyMs": inc.live_max_ms, "endType": inc.live_end_type,
                "lastSplit": {"level": inc.live_last_split[0], "scoring": inc.live_last_split[1], "game": inc.live_last_split[2],
                    "objects": inc.live_last_split[3], "lights": inc.live_last_split[4]},
            });
        }
        out.to_string()
    }

    /// BeatLeader's live streaming (protocol v2): the `info` section's struct (the bytes after its type byte) opens an
    /// open-ended replay. Its frames come through [`Player::replay_frames`] (complete once the page calls
    /// [`Player::replay_frames_done`] at the recording's end), its events through [`Player::live_events`]. The session's
    /// left-handed mirror is the info's (a live start has no note events for the replay match's rule). Returns the info
    /// JSON.
    pub fn live_info(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let info = live_info_struct(bytes)?;
        let out = info_json(&info, None).to_string();
        let inc = &mut self.incoming;
        if inc.mode.is_empty() {
            inc.mode = info.mode.clone();
            inc.difficulty = info.difficulty.clone();
        }
        inc.info = Some(info);
        inc.layout = None;
        inc.sections.get_or_insert_with(ReplaySections::default);
        inc.live = true;
        Ok(out)
    }

    /// A live recording's `notes` (2), `walls` (3), `heights` (4) or `pauses` (5) section, its type byte included. The
    /// events join the replay; the session takes them at [`Player::live_apply`]. A pause comes twice (duration 0 at its
    /// start, the real duration at the resume): the second record replaces the first. Returns how many events the
    /// section held.
    pub fn live_events(&mut self, bytes: &[u8]) -> Result<u32, Error> {
        let kind = *bytes.first().ok_or_else(|| Error::new("an empty live section"))?;
        if !(2..=5).contains(&kind) {
            return Err(Error::new(&format!("not a live event section: type {kind}")));
        }
        let s = bsor::decode_tail(bytes).map_err(to_err)?;
        let inc = &mut self.incoming;
        let sections = inc.sections.get_or_insert_with(ReplaySections::default);
        let mut earliest = f32::INFINITY;
        let count = s.notes.len() + s.walls.len() + s.heights.len() + s.pauses.len();
        for n in s.notes {
            earliest = earliest.min(n.event_time);
            sections.notes.push(n);
        }
        for w in s.walls {
            earliest = earliest.min(w.time);
            sections.walls.push(w);
        }
        for h in s.heights {
            earliest = earliest.min(h.time);
            sections.heights.push(h);
        }
        for p in s.pauses {
            earliest = earliest.min(p.time);
            match sections.pauses.last_mut() {
                Some(last) if last.duration == 0 && last.time.to_bits() == p.time.to_bits() => *last = p,
                _ => sections.pauses.push(p),
            }
        }
        if count > 0 {
            inc.live_rev += 1;
            inc.live_earliest = Some(inc.live_earliest.map_or(earliest, |e| e.min(earliest)));
        }
        Ok(count as u32)
    }

    /// A live recording's `end` (99) section: its final info (the struct after the type byte, up to the end type), the
    /// end type and the fail time (> 0: the info's). The frames' end is [`Player::replay_frames_done`] (a recording can
    /// also end without this section).
    pub fn live_end_info(&mut self, bytes: &[u8], end_type: i32, fail_time: f32) -> Result<(), Error> {
        let mut info = live_info_struct(bytes)?;
        if fail_time > 0.0 {
            info.fail_time = fail_time;
        }
        let inc = &mut self.incoming;
        inc.info = Some(info);
        inc.live_end_type = Some(end_type);
        inc.live_rev += 1;
        inc.live_earliest = Some(f32::NEG_INFINITY);
        Ok(())
    }

    /// The live events received since the session's last apply go into the session when the song `time` is within
    /// `lead` seconds of the earliest of them (`lead` infinite: now): the level assembled again with the replay so far
    /// (as [`Player::set_jump`] does: it equals a fresh streaming level of the same data), then its scoring, objects, cut
    /// debris, hit scores and the light show's level. True when it applied (the page refreshes the hit sounds).
    pub fn live_apply(&mut self, time: f64, lead: f32) -> bool {
        let inc = &self.incoming;
        if !inc.live || inc.live_rev == inc.live_applied || self.session.is_none() {
            return false;
        }
        if !inc.live_earliest.is_some_and(|e| lead.is_infinite() || time as f32 + lead >= e) {
            return false;
        }
        // the frames received so far into the session first (the level is assembled over them)
        self.flush_frames();
        let clock = Clock::new();
        let Some(s) = &mut self.session else { return false };
        let inc = &mut self.incoming;
        let Some(sections) = &inc.sections else { return false };
        s.replay.notes.clone_from(&sections.notes);
        s.replay.walls.clone_from(&sections.walls);
        s.replay.heights.clone_from(&sections.heights);
        s.replay.pauses.clone_from(&sections.pauses);
        if let Some(info) = &inc.info {
            s.replay.info.clone_from(info);
        }
        s.replay.dropped_frames = inc.reader.dropped;
        s.replay.custom_data.clone_from(&inc.custom_data);
        let mut split = [0.0; 5];
        let lap = Clock::new();
        let level = s.game.level().with_jump(&s.map, &s.replay, self.jump);
        split[0] = lap.lap();
        s.scoring = bsr_game::scoring::Scoring::new(&level, &s.replay);
        split[1] = lap.lap();
        set_game(s, level, &self.view);
        // the flying scores resolved so far stay (equal to new ones; new ones would resolve every effect of the drawn
        // window again, each evaluating Heck from the song's start)
        if let Some(h) = &mut s.hit_scores {
            h.level_replaced(s.game.level(), &s.replay);
        }
        split[2] = lap.lap();
        self.renderer.objects.set_level_for_jump(s.game.level());
        self.renderer.objects.set_cut_infos(s.game.level(), &s.replay.notes);
        split[3] = lap.lap();
        if let Some((show, _)) = &mut s.lights {
            show.set_level(s.game.level());
        }
        split[4] = lap.lap();
        inc.live_applied = inc.live_rev;
        inc.live_earliest = None;
        inc.live_last_split = split;
        let ms = clock.lap();
        inc.live_applies += 1;
        inc.live_last_ms = ms;
        inc.live_max_ms = inc.live_max_ms.max(ms);
        true
    }

    /// The map folder's info.dat (BeatLeader's mirror). Returns JSON {files: [[name, mirror path]...], environment,
    /// songFilename, songDuration, songName, bpm, coverImageFilename}: the files the played difficulty needs and where
    /// the mirror keeps them (v4 lightshows at `<Characteristic>/<Difficulty>.lightshow.dat`).
    pub fn map_info(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let inc = &mut self.incoming;
        inc.map.insert(ZipEntry { name: "Info.dat".into(), data: bytes.to_vec(), crc_ok: true });
        let needed = inc.map.needed_files(&inc.mode, &inc.difficulty).ok_or_else(|| Error::new("no info"))?.map_err(to_err)?;
        let info = inc.map.info().unwrap().map_err(to_err)?;
        let base = format!("{}/{}", mirror_name(&MIRROR_CHARACTERISTICS, &needed.characteristic), mirror_name(&MIRROR_DIFFICULTIES, &needed.difficulty));
        let mut files = vec![json!([needed.beatmap, format!("{base}.dat")])];
        if let Some(l) = &needed.lightshow {
            files.push(json!([l, format!("{base}.lightshow.dat")]));
        }
        if let Some(a) = &needed.audio_data {
            files.push(json!([a, "audiodata.dat"]));
        }
        let env = info
            .find_difficulty(&inc.mode, &inc.difficulty)
            .map(|(set, diff)| environment_scene(&info, &set.characteristic, diff.environment_name_idx))
            .unwrap_or_default();
        Ok(json!({
            "files": files, "environment": env, "songFilename": info.song_filename, "songDuration": info.song_duration,
            "songName": info.song_name, "bpm": info.beats_per_minute, "coverImageFilename": info.cover_image_filename,
        })
        .to_string())
    }

    /// Drops the map files received (the map folder failed: the zip follows).
    pub fn map_reset(&mut self) {
        let inc = &mut self.incoming;
        inc.map = MapFiles::new();
        inc.zip = None;
        inc.zip_entries = 0;
        inc.song_name = None;
        inc.song_sent = 0;
        inc.song_done = false;
    }

    /// The environment scene of the played difficulty once the map's info is in (None before; empty = none named).
    pub fn environment(&self) -> Option<String> {
        let inc = &self.incoming;
        if inc.mode.is_empty() {
            return None;
        }
        played_environment(&inc.map, &inc.mode, &inc.difficulty)
    }

    /// One file of the map folder, under the name the info gives it.
    pub fn map_file(&mut self, name: &str, bytes: &[u8]) {
        self.incoming.map.insert(ZipEntry { name: name.to_owned(), data: bytes.to_vec(), crc_ok: true });
    }

    /// Every map file there is has arrived (a file still missing then is missing).
    pub fn map_files_done(&mut self) {
        self.incoming.map.set_complete();
    }

    /// The next bytes of a map zip: entries inflate as their bytes arrive. Returns how many entries are in.
    pub fn map_zip_push(&mut self, bytes: &[u8]) -> Result<u32, Error> {
        let inc = &mut self.incoming;
        let zip = inc.zip.get_or_insert_with(ZipStream::new);
        zip.push(bytes).map_err(to_err)?;
        for e in zip.take_entries() {
            inc.zip_entries += 1;
            inc.map.insert(e);
        }
        inc.track_song();
        Ok(inc.zip_entries as u32)
    }

    /// The zip has been read to its end (entries streaming could not read come from the central directory now).
    pub fn map_zip_end(&mut self) -> Result<(), Error> {
        let inc = &mut self.incoming;
        if let Some(zip) = inc.zip.take() {
            for e in zip.finish().map_err(to_err)? {
                inc.zip_entries += 1;
                inc.map.insert(e);
            }
        }
        inc.map.set_complete();
        inc.track_song();
        Ok(())
    }

    /// A locally converted custom model of `kind` ("saber", "note" or "wall"); the map's own Vivify renderer stays
    /// independent.
    pub fn custom_begin(&mut self, kind: &str, bytes: Vec<u8>) -> Result<(), Error> {
        use bsr_engine::vivify::CustomKind;
        use bsr_game::vivify::{AssignEvent, PrefabSlot, VivifyShow};
        let kind = custom_kind(kind)?;
        let pack = bsr_engine::vivify::Pack::from_vec(bytes).map_err(|e| Error::new(&e))?;
        let t = &pack.tables;
        let held = match kind {
            CustomKind::Saber => t.saber.is_some(),
            CustomKind::Note => t.note.is_some(),
            CustomKind::Wall => t.wall.is_some(),
        };
        if !held {
            return Err(Error::new(&format!("pack is not a custom {}", kind.noun())));
        }
        let mut show = VivifyShow::default();
        if let Some(info) = &t.saber {
            for asset in &info.auxiliary {
                show.prefabs.push(bsr_game::vivify::PrefabEvent { time: 0.0, asset: asset.clone(), id: None, tracks: Vec::new(), transform: Default::default(), destroyed: None });
            }
            // the trails are the renderer's custom trails; a hand without a model keeps the game's saber
            for (hand, slot) in [PrefabSlot::SaberA, PrefabSlot::SaberB].into_iter().enumerate() {
                if let Some(side) = &info.sides[hand] {
                    show.assigns.push(AssignEvent { time: 0.0, ord: hand as u32, slot, tracks: Vec::new(), asset: Some(side.clone()), single: true, trail: None });
                }
            }
        }
        let mut load = bsr_engine::vivify::VivifyLoad::new(&self.gpu.device, &self.gpu.queue, show, pack, &self.renderer);
        load.prime_first_frame(true);
        self.custom_load[kind as usize] = Some(Box::new(load));
        Ok(())
    }

    /// Advances the custom model's load like [`Player::vivify_step`]: 2 once it draws.
    pub fn custom_step(&mut self, kind: &str, ms: f64) -> Result<u32, Error> {
        let kind = custom_kind(kind)?;
        let load = self.custom_load[kind as usize].as_mut().ok_or_else(|| Error::new(&format!("no custom {} loading", kind.noun())))?;
        load.set_time(self.vivify_time);
        let clock = Clock::new();
        if !load.step(&self.gpu.device, &self.gpu.queue, self.renderer.async_pipelines(), &|| clock.elapsed(), ms) {
            return Ok(if load.waiting() { 1 } else { 0 });
        }
        let mut renderer = self.custom_load[kind as usize].take().unwrap().finish();
        renderer.keep_game_parts_without_draws();
        if !renderer.has_model_draws() {
            return Err(Error::new(&format!("the {} has no drawable model on this device: {}", kind.noun(), renderer.report)));
        }
        self.renderer.set_custom(kind, Some(renderer));
        Ok(2)
    }

    pub fn custom_cancel(&mut self, kind: &str) -> Result<(), Error> {
        self.custom_load[custom_kind(kind)? as usize] = None;
        Ok(())
    }

    pub fn custom_clear(&mut self, kind: &str) -> Result<(), Error> {
        let kind = custom_kind(kind)?;
        self.custom_load[kind as usize] = None;
        self.renderer.set_custom(kind, None);
        Ok(())
    }

    /// The custom model's report (JSON; null with none): `model` its kind's table, the conversion's and load's notes.
    pub fn custom_report(&self, kind: &str) -> Result<String, Error> {
        let kind = custom_kind(kind)?;
        Ok(self.renderer.custom[kind as usize].as_ref().map_or_else(|| "null".into(), |v| v.model_report().to_string()))
    }

    /// What the session's Vivify needs (JSON; null when the played difficulty does not require Vivify): the converter's
    /// `request` and whether the map's files hold the bundles (`bundles`: {windows, android}).
    pub fn vivify_request(&self) -> String {
        match &self.vivify {
            Some((_, req)) => {
                let has = |n: &str| self.incoming.map.resolve(n).is_some();
                serde_json::json!({
                    "request": req,
                    "bundles": {"windows": has("bundleWindows2021.vivify"), "android": has("bundleAndroid2021.vivify")},
                })
                .to_string()
            }
            None => "null".into(),
        }
    }

    /// The converted pack of the session's Vivify: parsed now, uploaded by [`Player::vivify_step`] in slices.
    pub fn vivify_begin(&mut self, pack: Vec<u8>) -> Result<(), Error> {
        let (show, _) = self.vivify.take().ok_or_else(|| Error::new("no Vivify request for this session"))?;
        let pack = bsr_engine::vivify::Pack::from_vec(pack).map_err(|e| Error::new(&e))?;
        self.vivify_load = Some(Box::new(bsr_engine::vivify::VivifyLoad::new(&self.gpu.device, &self.gpu.queue, show, pack, &self.renderer)));
        Ok(())
    }

    /// Advances the Vivify load for about `ms` (the pack's tables, textures, meshes, shader modules, draws; then the
    /// pipelines compile asynchronously): 2 once the content draws, 1 while only the compiles are left (the page waits
    /// a frame), 0 with more work to do.
    pub fn vivify_step(&mut self, ms: f64) -> Result<u32, Error> {
        let load = self.vivify_load.as_mut().ok_or_else(|| Error::new("no Vivify load"))?;
        // the frame the load's end shows: its pipelines first, the rest compile after it
        load.set_time(self.vivify_time);
        let clock = Clock::new();
        let now = || clock.elapsed();
        if !load.step(&self.gpu.device, &self.gpu.queue, self.renderer.async_pipelines(), &now, ms) {
            return Ok(if load.waiting() { 1 } else { 0 });
        }
        let v = self.vivify_load.take().unwrap().finish();
        // a program that needs more than this device's limits draws nothing; the rest of the map plays
        for line in &v.limit_skipped {
            warn(&format!("Vivify: {line}"));
        }
        self.renderer.set_vivify(Some(v));
        Ok(2)
    }

    /// What the session's Vivify content controls that the viewer's settings would change otherwise (the map takes
    /// precedence; null without Vivify objects): JSON {trails, sabers, notes, settings}: the map sets the saber trails,
    /// its own sabers, its own notes; `settings` the settings keys that give way ("notes": the Notes tab's keys).
    pub fn vivify_controlled(&self) -> String {
        match &self.renderer.objects.vivify {
            Some(v) => {
                let (trails, sabers, notes) = v.overrides();
                let mut keys: Vec<&str> = Vec::new();
                if trails {
                    keys.extend(["trailType", "trailLength", "gameTrailLength", "trailWidth", "tipTrail", "goodTdColor", "badTdColor"]);
                }
                if sabers {
                    keys.push("saberWidth");
                }
                if notes {
                    keys.push("notes");
                }
                serde_json::json!({ "trails": trails, "sabers": sabers, "notes": notes, "settings": keys }).to_string()
            }
            None => "null".into(),
        }
    }

    /// The Vivify content of the session (JSON: {report, log, load, timings}; null when none is drawn).
    pub fn vivify_report(&self) -> String {
        match &self.renderer.vivify {
            Some(v) => serde_json::json!({ "report": v.report, "log": v.log, "load": v.load_report }).to_string(),
            None => "null".into(),
        }
    }

    /// The Vivify VideoPlayers of the last frame (JSON [[video, texture, time, playing]]): the page plays each clip
    /// ([`Player::vivify_video_clip`]) at `time` and copies its frame into RenderTexture `texture`.
    pub fn vivify_video_frames(&self) -> String {
        let Some(v) = &self.renderer.vivify else { return "[]".into() };
        serde_json::Value::Array(v.video_frames().iter().map(|f| json!([f.video, f.texture, f.time, f.playing])).collect()).to_string()
    }

    /// A Vivify VideoClip's encoded file (WebM / MP4: its container in [`Player::vivify_video_clip_type`]).
    pub fn vivify_video_clip(&self, video: usize) -> Option<Vec<u8>> {
        self.renderer.vivify.as_ref()?.video_clip(video).map(|(_, d)| d.to_vec())
    }

    pub fn vivify_video_clip_type(&self, video: usize) -> Option<String> {
        self.renderer.vivify.as_ref()?.video_clip(video).map(|(c, _)| c.container.clone())
    }

    /// The played difficulty is loadable: Ok(true) when every file it needs is in, Ok(false) while one is still
    /// missing, an error when the map cannot play it. The difficulty is parsed once, by the setup.
    pub fn map_ready(&self) -> Result<bool, Error> {
        let inc = &self.incoming;
        if inc.mode.is_empty() {
            return Ok(false);
        }
        inc.map.ready(&inc.mode, &inc.difficulty).map_err(|e: LoadError| to_err(e))
    }

    /// New bytes of the song entry of a streamed zip (the inflated prefix grows while the zip downloads; the guess
    /// before the info is in is the first audio-looking entry). None when nothing new.
    pub fn song_bytes(&mut self) -> Option<Vec<u8>> {
        let inc = &mut self.incoming;
        let data: &[u8] = match (&inc.song_name, &inc.zip) {
            (Some(name), Some(zip)) => match zip.current_entry() {
                Some((n, data)) if n == name => data,
                _ => inc.map.get(name).map(|e| e.data.as_slice())?,
            },
            (Some(name), None) => inc.map.get(name).map(|e| e.data.as_slice())?,
            _ => return None,
        };
        if data.len() <= inc.song_sent {
            return None;
        }
        let out = data[inc.song_sent..].to_vec();
        inc.song_sent = data.len();
        Some(out)
    }

    /// The song entry is complete (everything [`Player::song_bytes`] gives is the whole file).
    pub fn song_done(&self) -> bool {
        self.incoming.song_done && self.incoming.song_name.as_ref().and_then(|n| self.incoming.map.get(n)).is_some_and(|e| e.data.len() == self.incoming.song_sent)
    }

    /// The streamed song turned out to be the wrong entry (the info names another): the page drops what it decoded
    /// and takes [`Player::song_bytes`] from the start. Clears the flag.
    pub fn song_restart(&mut self) -> bool {
        std::mem::take(&mut self.incoming.song_restart)
    }

    /// Begins setting up the session from what has arrived: the info, the tail, the played difficulty's files and at
    /// least two frames. False while something is missing. With frames still arriving, the level is set up for
    /// streaming. [`Player::setup_step`] does the work.
    pub fn start(&mut self) -> Result<bool, Error> {
        if self.session.is_some() || self.setup.is_some() {
            return Err(Error::new("already started"));
        }
        let inc = &mut self.incoming;
        let (Some(info), Some(sections)) = (&inc.info, &inc.sections) else { return Ok(false) };
        if inc.frames.len() < 2 && !inc.frames_complete {
            return Ok(false);
        }
        if inc.mode.is_empty() || !inc.map.ready(&inc.mode, &inc.difficulty).map_err(to_err)? {
            return Ok(false);
        }
        let replay = Replay {
            info: info.clone(),
            frames: std::mem::take(&mut inc.frames),
            dropped_frames: inc.reader.dropped,
            notes: sections.notes.clone(),
            walls: sections.walls.clone(),
            heights: sections.heights.clone(),
            pauses: sections.pauses.clone(),
            controller_offsets: sections.controller_offsets,
            custom_data: inc.custom_data.clone(),
        };
        let complete = inc.frames_complete;
        let replay_end = inc.replay_end.or_else(|| if complete { replay.frames.last().map(|f| f.time) } else { None });
        self.head_euler_sum = (0.0, 0.0, 0);
        let fps = take_frame_stats(&replay.frames, &mut self.head_euler_sum, Vec::new());
        // a live recording's mirror is its info's left-handed flag (no note events to match at its start); the setup's
        // replay holds the live events received so far
        let mirror = inc.live.then_some(info.left_handed);
        inc.live_applied = inc.live_rev;
        inc.live_earliest = None;
        let options = Options { jump: self.start_jump, chroma: self.chroma, mirror, ..Options::default() };
        self.jump = self.start_jump;
        self.setup = Some(Box::new(Setup { complete, replay_end, stage: Some(SetupStage::Map { replay, fps, options }) }));
        Ok(true)
    }

    /// Advances the setup [`Player::start`] began for about `ms` milliseconds (at least one step; infinity: to the
    /// end). Returns JSON {environment, songName, duration, ...} once the session is set up, else None.
    pub fn setup_step(&mut self, ms: f64) -> Result<Option<String>, Error> {
        let clock = Clock::new();
        loop {
            let setup = self.setup.as_mut().ok_or_else(|| Error::new("no setup"))?;
            let complete = setup.complete;
            let lap = Clock::new();
            let (name, next) = match setup.stage.take().expect("setup stage") {
                SetupStage::Map { replay, fps, options } => {
                    let inc = &self.incoming;
                    // a swapped replay: the difficulty the last session parsed from the same files
                    let map = match self.kept_map.take() {
                        Some(map) => map,
                        None => inc.map.load(&inc.mode, &inc.difficulty).map_err(to_err)?.ok_or_else(|| Error::new("the map's files went missing"))?,
                    };
                    let level = if complete { LevelSetup::new(&map, &replay, &options) } else { LevelSetup::streaming(&map, &replay, &options) };
                    ("map", SetupStage::Level { map, replay, fps, level })
                }
                // a map preview: the stand-in player's replay over the map
                SetupStage::Preview { options } => {
                    let inc = &self.incoming;
                    let map = match self.kept_map.take() {
                        Some(map) => map,
                        None => inc.map.load(&inc.mode, &inc.difficulty).map_err(to_err)?.ok_or_else(|| Error::new("the map's files went missing"))?,
                    };
                    let replay = bsr_game::preview::replay(&map, &inc.mode);
                    let fps = take_frame_stats(&replay.frames, &mut self.head_euler_sum, Vec::new());
                    let level = LevelSetup::new(&map, &replay, &options);
                    ("map", SetupStage::Level { map, replay, fps, level })
                }
                SetupStage::Level { map, mut replay, fps, mut level } => match level.step(&map, &replay, LEVEL_SLICE) {
                    None => ("level", SetupStage::Level { map, replay, fps, level }),
                    Some(mut level) => {
                        // a map preview's note events: the level's own notes cut (or missed), matched again
                        if let Some(pass_through) = self.preview {
                            replay.notes = bsr_game::preview::cut_events(&level, pass_through);
                            level.rematch(&replay);
                        }
                        let scoring = bsr_game::scoring::Scoring::new(&level, &replay);
                        let song_length = if map.info.song_duration > 0.0 { map.info.song_duration } else { f32::INFINITY };
                        let audio_link = map.difficulty.requirements(map.info.format).iter().any(|r| r == "AudioLink");
                        // a staged switch's at its commit: the playing session keeps the song's channels
                        if !audio_link && !self.staging {
                            self.song_right = None;
                        }
                        let mut session = Session {
                            audio_link,
                            game: Game::new(level),
                            frame: FrameState::default(),
                            lights: None,
                            lights_complete: complete,
                            lights_frames: 0,
                            light_job: None,
                            map,
                            scoring,
                            score: Default::default(),
                            fps,
                            spawn_rotation: 0.0,
                            song_length,
                            replay,
                            provider_colors: None,
                            eye_tracking: None,
                            object_colors: Default::default(),
                            hit_scores: None,
                            light_map: None,
                            light_preset: EffectsFilter::AllEffects,
                            cinema_env: self.cinema_env.clone(),
                        };
                        apply_effects_filter(&mut session, self.effects_filter);
                        // a staged switch's camera snaps at its commit, the playing session's camera runs on
                        if !self.staging {
                            self.fpv_state.snap = true;
                        }
                        // the viewer's drawing options before the objects take the level (the trails read the smoothing)
                        view_data(&mut session, &self.view, false);
                        session.game.set_view(self.view);
                        ("level", SetupStage::Objects(session))
                    }
                },
                // a staged switch: the renderer's stages wait for stage_commit (the session drawn plays on); its light
                // show is set up meanwhile on the pack's tables, then the session JSON says it is ready
                SetupStage::Objects(session) if self.staging => {
                    if self.env_loaded && self.renderer.env_ready() {
                        let left = (ms - clock.elapsed()).max(0.0);
                        if !step_lights(&self.renderer, &session, &mut self.light_setup, &mut self.load_steps, left, &self.colors, self.quality)? {
                            setup.stage = Some(SetupStage::Objects(session));
                            add_step(&mut self.load_steps, "slices", 1.0);
                            return Ok(None);
                        }
                    }
                    // the objects' per-level parts a part per step in this call's budget; the commit only installs them
                    if self.staged_objects.is_none() {
                        let level = session.game.level();
                        let parts = self.staged_parts.get_or_insert_with(Default::default);
                        loop {
                            let lap = Clock::new();
                            let Some(name) = self.renderer.objects.prepare_level_step(level, parts) else { break };
                            add_step(&mut self.load_steps, name, lap.lap());
                            if clock.elapsed() >= ms {
                                setup.stage = Some(SetupStage::Objects(session));
                                add_step(&mut self.load_steps, "slices", 1.0);
                                return Ok(None);
                            }
                        }
                        let lap = Clock::new();
                        let parts = self.renderer.objects.finish_level_parts(level, self.staged_parts.take().unwrap_or_default());
                        add_step(&mut self.load_steps, "objects.finish", lap.lap());
                        self.staged_objects = Some((parts, self.view));
                    }
                    let out = session_json(&session, setup.replay_end, !complete);
                    setup.stage = Some(SetupStage::Objects(session));
                    return Ok(Some(out));
                }
                SetupStage::Objects(session) => {
                    // a staged switch's parts, built while another session played, on the same drawing options
                    match self.staged_objects.take() {
                        Some((parts, view)) if view == self.view => self.renderer.objects.install_level(session.game.level(), parts),
                        _ => self.renderer.objects.set_level(session.game.level()),
                    }
                    // Vivify's request when the difficulty requires the mod (the page converts the bundles and hands the
                    // pack to vivify_begin); a swapped replay keeps the content loaded for the same map
                    if !std::mem::take(&mut self.keep_vivify) {
                        self.renderer.set_vivify(None);
                        self.vivify_load = None;
                        self.vivify = bsr_engine::vivify::request(&session.map);
                    }
                    ("objects", SetupStage::Debris(session))
                }
                SetupStage::Debris(session) => {
                    self.renderer.objects.set_cut_infos(session.game.level(), &session.replay.notes);
                    ("debris", SetupStage::Lights(session))
                }
                SetupStage::Lights(mut session) => {
                    // the light show in slices of this call's budget; an environment still loading (step_env) sets it up
                    // when it is ready
                    if self.env_loaded && self.renderer.env_ready() {
                        let left = (ms - clock.elapsed()).max(0.0);
                        if !advance_lights(&mut self.renderer, &self.gpu, &mut session, &mut self.light_setup, &mut self.load_steps, left, &self.colors, self.quality)? {
                            setup.stage = Some(SetupStage::Lights(session));
                            add_step(&mut self.load_steps, "slices", 1.0);
                            return Ok(None);
                        }
                    }
                    let out = session_json(&session, setup.replay_end, !complete);
                    self.setup = None;
                    self.session = Some(Box::new(session));
                    // Chroma's settings changed while it was set up (it took those of the start)
                    self.apply_chroma();
                    self.ext_replay();
                    return Ok(Some(out));
                }
            };
            setup.stage = Some(next);
            add_step(&mut self.load_steps, name, lap.lap());
            if clock.elapsed() >= ms {
                add_step(&mut self.load_steps, "slices", 1.0);
                return Ok(None);
            }
        }
    }

    /// Loads a map zip and a BSOR replay whole and sets the session up in one call. Returns the
    /// [`Player::setup_step`] JSON.
    pub fn load_replay(&mut self, map_zip: &[u8], bsor: &[u8]) -> Result<String, Error> {
        self.reset("", "");
        self.replay_whole(bsor)?;
        self.map_zip_push(map_zip)?;
        self.map_zip_end()?;
        if !self.start()? {
            return Err(Error::new("the map zip lacks the played difficulty"));
        }
        loop {
            if let Some(out) = self.setup_step(f64::INFINITY)? {
                return Ok(out);
            }
        }
    }

    /// The map's song file whole (for the page's audio decode when it does not stream it).
    pub fn take_song(&mut self) -> Option<Vec<u8>> {
        let info = &self.session.as_ref()?.map.info;
        self.incoming.map.song_entry(info).map(|e| e.data.clone())
    }

    /// Loads the objects asset file (note, bomb, wall, arc and saber meshes and textures).
    pub fn load_objects(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let stats = self.renderer.objects.load_assets(&self.gpu.device, &self.gpu.queue, bytes).map_err(|e| Error::new(&e))?;
        if let Some(s) = &self.session {
            self.renderer.objects.set_level(s.game.level());
            if let Some(sections) = &self.incoming.sections {
                self.renderer.objects.set_cut_infos(s.game.level(), &sections.notes);
            }
        }
        Ok(format!("{stats:?}"))
    }

    /// Starts loading a `.bsenv` environment pack that streams in ([`Player::env_push`] its inflated bytes as they
    /// arrive). The environment shown so far stays until the new pack's tables and geometry are in.
    pub fn env_stream_begin(&mut self) {
        self.env_stream = Some(EnvStream::default());
    }

    /// The pack's next bytes. Once its tables and geometry are in (the first few MB: the texel data is the pack's last
    /// and largest section) the scene is begun on them (textures created, the levels in so far written, the page's
    /// `step_env` calls start the pipelines' compiles); later bytes write the texture levels they complete. Returns 0
    /// while the tables are still arriving, 1 once the scene is begun, 2 once every texture level is written.
    pub fn env_push(&mut self, chunk: &[u8]) -> Result<u32, Error> {
        let stream = self.env_stream.as_mut().ok_or_else(|| Error::new("no pack streaming"))?;
        stream.received += chunk.len() as u64;
        let device = &self.gpu.device;
        let queue = &self.gpu.queue;
        let gpu_err = |e: String| Error::new(&e);
        if !stream.begun {
            stream.head.extend_from_slice(chunk);
            if stream.total.is_none() {
                stream.total = bsr_pack::pack_len(&stream.head).map_err(to_err)?;
            }
            let Some(pack) = bsr_pack::Pack::read_partial(&stream.head).map_err(to_err)? else { return Ok(0) };
            let at = bsr_pack::section_table(&stream.head).map_err(to_err)?.and_then(|t| t.iter().find(|s| s.tag == bsr_pack::tag::TEXELS).map(|s| s.offset as usize)).unwrap_or(0);
            self.renderer.particle_seed = particle_seed(self.comparison);
            self.renderer.begin_env_pack(device, queue, pack).map_err(gpu_err)?;
            self.env_loaded = true;
            // a light show being set up read the previous pack (a staged switch's too)
            self.light_setup = None;
            self.env_epoch += 1;
            if let Some(st) = &mut self.staged {
                st.light_setup = None;
            }
            self.env_stats = None;
            stream.begun = true;
            // the levels in the head are written: keep the texel bytes from the first level still to write
            let texels = stream.head.get(at..).unwrap_or(&[]);
            match self.renderer.env_texels(device, queue, texels, 0).map_err(gpu_err)? {
                Some(next) => {
                    stream.carry = texels[(next as usize).min(texels.len())..].to_vec();
                    stream.carry_at = next;
                }
                None => stream.written = true,
            }
            stream.head = Vec::new();
        } else if !stream.written {
            stream.carry.extend_from_slice(chunk);
            match self.renderer.env_texels(device, queue, &stream.carry, stream.carry_at).map_err(gpu_err)? {
                Some(next) => {
                    stream.carry.drain(..(next - stream.carry_at) as usize);
                    stream.carry_at = next;
                }
                None => {
                    stream.written = true;
                    stream.carry = Vec::new();
                }
            }
        }
        Ok(if stream.written { 2 } else { 1 })
    }

    /// The pack has been read to its end: an error when it was cut short.
    pub fn env_stream_end(&mut self) -> Result<(), Error> {
        let stream = self.env_stream.take().ok_or_else(|| Error::new("no pack streaming"))?;
        if !stream.written || stream.total != Some(stream.received) {
            return Err(Error::new(&format!("environment pack truncated: {} of {:?} bytes", stream.received, stream.total)));
        }
        Ok(())
    }

    /// One loading step (up to `max_pipelines` pipelines, then the session's light show in [`LIGHT_SLICE_MS`] slices);
    /// the stats text once the environment is ready and the light show attached.
    pub fn step_env(&mut self, max_pipelines: u32) -> Result<Option<String>, Error> {
        if self.env_stats.is_none() {
            let Some(stats) = self.renderer.step_env(&self.gpu.device, &self.gpu.queue, max_pipelines.max(1) as usize).map_err(|e| Error::new(&e))? else {
                // still loading (texture levels arriving, pipelines compiling): the session's light show is set up
                // meanwhile on the pack's tables, attached once the environment is ready
                if let Some(s) = &self.session {
                    step_lights(&self.renderer, s, &mut self.light_setup, &mut self.load_steps, LIGHT_SLICE_MS, &self.colors, self.quality)?;
                }
                return Ok(None);
            };
            self.env_stats = Some(format!("{stats:?}"));
        }
        if let Some(s) = &mut self.session {
            if !advance_lights(&mut self.renderer, &self.gpu, s, &mut self.light_setup, &mut self.load_steps, LIGHT_SLICE_MS, &self.colors, self.quality)? {
                return Ok(None);
            }
        }
        Ok(self.env_stats.take())
    }

    /// Loads a `.bsenv` environment pack in one call (and, with a session, its light show); returns its stats as text.
    pub fn load_env(&mut self, bytes: &[u8]) -> Result<String, Error> {
        self.renderer.particle_seed = particle_seed(self.comparison);
        let stats = self.renderer.load_env(&self.gpu.device, &self.gpu.queue, bytes).map_err(|e| Error::new(&e))?;
        self.env_loaded = true;
        self.light_setup = None;
        self.env_epoch += 1;
        if let Some(st) = &mut self.staged {
            st.light_setup = None;
        }
        self.env_stats = None;
        if let Some(s) = &mut self.session {
            advance_lights(&mut self.renderer, &self.gpu, s, &mut self.light_setup, &mut self.load_steps, f64::INFINITY, &self.colors, self.quality)?;
        }
        Ok(format!("{stats:?}"))
    }

    /// Session state for the page: JSON {started, framesReceived, framesComplete, lastFrameTime, replayEnd, live notes,
    /// walls and arcs of the last frame, lightsComplete (the light show runs on the whole frame timeline)}.
    pub fn status(&self) -> String {
        let inc = &self.incoming;
        let s = self.session.as_ref();
        json!({
            "started": s.is_some(), "framesReceived": inc.frames_received, "framesComplete": inc.frames_complete,
            "lastFrameTime": inc.last_frame_time, "replayEnd": inc.replay_end,
            "liveNotes": s.map(|s| s.frame.notes.len()), "liveWalls": s.map(|s| s.frame.obstacles.len()),
            "liveArcs": s.map(|s| s.frame.arcs.len()), "lightsComplete": s.map(|s| s.lights_complete),
        })
        .to_string()
    }
}

impl Player {
    /// The session under [`Player::set_chroma`]'s settings (a session set up meanwhile kept those of its start: called
    /// again once it plays).
    fn apply_chroma(&mut self) {
        let chroma = self.chroma;
        let Some(s) = &mut self.session else { return };
        let old = s.game.level().options.chroma;
        if old == chroma {
            return;
        }
        let clock = Clock::new();
        let steps = &mut self.load_steps;
        steps.retain(|(k, _)| !k.starts_with("chroma."));
        let was = s.game.level().mods.chroma;
        let relight = if bsr_game::level::Mods::of(&s.map, &chroma).chroma != was {
            // Chroma's FeaturesModule turns on or off: the level set up as a load does (Heck's parse and the objects'
            // Chroma data only on a difficulty Chroma runs on), over the frames received so far
            s.replay.dropped_frames = self.incoming.reader.dropped;
            s.replay.custom_data.clone_from(&self.incoming.custom_data);
            let options = Options { chroma, ..s.game.level().options.clone() };
            let level = if s.game.level().replay.frames_complete() { bsr_game::Level::new(&s.map, &s.replay, &options) } else { bsr_game::Level::streaming(&s.map, &s.replay, &options) };
            steps.push(("chroma.level", clock.lap()));
            s.scoring = bsr_game::scoring::Scoring::new(&level, &s.replay);
            s.hit_scores = None;
            set_game(s, level, &self.view);
            // the objects' Chroma colors and spawn-flash gates (the saber trails read nothing of Chroma: kept)
            self.renderer.objects.set_level_for_jump(s.game.level());
            self.renderer.objects.set_cut_infos(s.game.level(), &s.replay.notes);
            if let Some((show, _)) = &mut s.lights {
                show.set_level(s.game.level());
            }
            steps.push(("chroma.objects", clock.lap()));
            true
        } else {
            if s.game.set_chroma(chroma) {
                // Disable Note Coloring: the spawn flashes' and the debris' colors
                self.renderer.objects.set_level_for_jump(s.game.level());
                self.renderer.objects.set_cut_infos(s.game.level(), &s.replay.notes);
                steps.push(("chroma.objects", clock.lap()));
            }
            // Disable Environment Enhancements: DelayedStart's environment data (only where Chroma runs)
            was && old.environment_disabled != chroma.environment_disabled
        };
        if relight {
            self.relight_session();
        }
    }

    /// Hands the frames received since the last frame to the game; once the last frame is in, the provisional cut
    /// times settle and the light show's frame-quantized parts move onto the whole frame timeline
    /// (`LightShow::extend_frames`: equal to a setup on every frame, without rebuilding the rest of the show).
    fn flush_frames(&mut self) {
        let Some(s) = &mut self.session else { return };
        let inc = &mut self.incoming;
        let mut appended = false;
        if !inc.frames.is_empty() {
            s.fps = take_frame_stats(&inc.frames, &mut self.head_euler_sum, std::mem::take(&mut s.fps));
            s.replay.frames.extend_from_slice(&inc.frames);
            s.game.append_frames(&inc.frames);
            inc.frames.clear();
            appended = true;
        }
        if inc.frames_complete && !s.game.level().replay.frames_complete() {
            s.game.finish_frames();
            appended = true;
        }
        if appended {
            // the note spawn flashes read the head, the floor frame and the providers at each jump start
            self.renderer.objects.frames_appended(s.game.level());
            s.scoring.extend(s.game.level(), &s.game.level().replay.times);
            if let Some(h) = &mut s.hit_scores {
                h.frames_appended(s.game.level(), &s.replay);
            }
        }
        if inc.frames_complete && !s.lights_complete {
            s.lights_complete = true;
            // a sliced extension under way gives way to the whole timeline's
            s.light_job = None;
            if let Some((show, _)) = &mut s.lights {
                show.extend_frames(&s.game.level().replay.times);
                show.set_level(s.game.level());
                s.lights_frames = s.game.level().replay.times.len();
            }
            // the trick poses map onto every frame now, the highlights see every delivery
            view_data(s, &self.view, true);
            if self.view.tricks {
                self.renderer.objects.frames_appended(s.game.level());
            }
        }
    }
}

impl Incoming {
    /// Follows the song entry of a streamed zip: the info's song file once the info is in, before that the first
    /// audio-looking entry.
    fn track_song(&mut self) {
        let wanted: Option<String> = match self.map.info() {
            Some(Ok(info)) if !info.song_filename.is_empty() => Some(info.song_filename),
            _ => None,
        };
        let current: Option<String> = self.zip.as_ref().and_then(|z| z.current_entry()).map(|(n, _)| n.to_owned());
        let present = |w: &str| self.map.entries().iter().any(|e| same_file(&e.name, w)) || current.as_deref().is_some_and(|n| same_file(n, w));
        if let (Some(name), Some(w)) = (&self.song_name, &wanted) {
            if !same_file(name, w) && present(w) {
                // the guess was another file than the one the info names: start over from that one
                self.song_name = None;
                self.song_sent = 0;
                self.song_restart = true;
            }
        }
        if self.song_name.is_none() {
            // as MapFiles::song_entry: the info's song file, else (once the archive is read) the first audio entry
            let named = wanted.as_deref().filter(|w| present(w));
            let fallback = wanted.is_none() || self.zip.is_none();
            let pick = |n: &str| match named {
                Some(w) => same_file(n, w),
                None => fallback && audio_name(n),
            };
            self.song_name = self.map.entries().iter().map(|e| e.name.clone()).find(|n| pick(n)).or_else(|| current.clone().filter(|n| pick(n)));
        }
        self.song_done = self.song_name.as_ref().is_some_and(|n| self.map.get(n).is_some());
    }
}

/// Sets the session's light show up on the environment pack for about `ms` (a [`LightShowSetup`] in `pending`, begun when
/// none is), and attaches it once it is ready. True when attached. `colors`: the viewer's.
#[allow(clippy::too_many_arguments)]
fn advance_lights(renderer: &mut Renderer, gpu: &Gpu, s: &mut Session, pending: &mut Option<LightShowSetup>, steps: &mut Vec<(&'static str, f64)>, ms: f64, colors: &viewer::ViewerColors, quality: GraphicsQuality) -> Result<bool, Error> {
    if !step_lights(renderer, s, pending, steps, ms, colors, quality)? {
        return Ok(false);
    }
    let setup = pending.take().expect("light setup");
    let setup_frames = setup.frame_count();
    let mut show = setup.finish();
    // the replay's last frames arrived while the show was set up on the frames before them: moved now, as flush_frames
    // does
    let times = &s.game.level().replay.times;
    let mut on = setup_frames;
    if s.lights_complete && setup_frames != times.len() {
        show.extend_frames(times);
        on = times.len();
    }
    attach_lights(renderer, gpu, s, show, steps, colors)?;
    s.lights_frames = on;
    Ok(true)
}

/// `advance_lights` without the attach: on the pack's tables, which are in before the environment is ready (a pack
/// streaming in). True once the setup is done.
fn step_lights(renderer: &Renderer, s: &Session, pending: &mut Option<LightShowSetup>, steps: &mut Vec<(&'static str, f64)>, ms: f64, colors: &viewer::ViewerColors, quality: GraphicsQuality) -> Result<bool, Error> {
    let clock = Clock::new();
    let done = {
        let tables = renderer.env_tables().ok_or_else(|| Error::new("no environment loaded"))?;
        let replay = &s.game.level().replay;
        let setup = pending.get_or_insert_with(|| {
            // Chroma's settings: the level's, which it was set up with
            let options = LightOptions { time_scale: replay.time_scale, scheme_override: colors.scheme(), quality, cinema: s.cinema_env.clone(), chroma: s.game.level().options.chroma, ..LightOptions::default() };
            LightShowSetup::new(s.light_map.as_ref().unwrap_or(&s.map), &replay.times, &options)
        });
        setup.step(s.light_map.as_ref().unwrap_or(&s.map), &tables, &mut || clock.elapsed() < ms)
    };
    let ms_slice = clock.lap();
    add_step(steps, "lights.show", ms_slice);
    add_step(steps, "lights.slices", 1.0);
    match steps.iter_mut().find(|(k, _)| *k == "lights.longest") {
        Some(s) => s.1 = s.1.max(ms_slice),
        None => steps.push(("lights.longest", ms_slice)),
    }
    Ok(done)
}

/// Binds the session's light show: the rig (ring clones, Chroma duplicates, toggles, transforms), the sky gradient's
/// scheme, the object colors (the viewer's over the map's), the lane clamp, and Heck's base providers' color scheme
/// values.
fn attach_lights(renderer: &mut Renderer, gpu: &Gpu, s: &mut Session, mut show: LightShow, steps: &mut Vec<(&'static str, f64)>, viewer_colors: &viewer::ViewerColors) -> Result<(), Error> {
    let clock = Clock::new();
    let tables = renderer.env_tables().ok_or_else(|| Error::new("no environment loaded"))?;
    let replay = &s.game.level().replay;
    let colors = viewer_colors.objects(object_colors(tables.lighting, &s.map));
    // EnvironmentSceneSetup: _TrackLaneYPosition -100 for EnvironmentSizeData.TrackLaneType.None, else 0
    let lane_y = if tables.lighting["environmentSizeData"]["trackLaneType"].as_i64() == Some(0) { -100.0 } else { 0.0 };
    // 90 / 360 lane rotation (EnvironmentSpawnRotation, the HUD yaw) and the chevron clones, before the rig is bound
    show.set_level(s.game.level());
    steps.push(("lights.level", clock.lap()));
    // the legacy Animations' clock: the replay's time scale, normal viewing's lead and clone lag; the environment takes
    // it at the bind
    renderer.set_anim_clock(bsr_engine::legacy_anim::AnimClock { time_scale: replay.time_scale, ..Default::default() });
    renderer.bind_light_show(&gpu.device, show.rig());
    steps.push(("lights.bind", clock.lap()));
    // FireEffect: the fire groups' element color streams, run to the song's end
    renderer.set_fire_events(show.fire_color_events(), s.song_length);
    // environments whose sky gradient takes the scheme's colors
    renderer.set_color_scheme(&gpu.device, &gpu.queue, show.scheme());
    // the beatmap-event particle effects (emission gates, event-spawned systems, event recolors in the resolved scheme)
    // and the replay's time scale (the particle clock runs on real time: song time / timeScale)
    renderer.set_particle_events(&bsr_engine::bsr_particles::BasicEvents::from_map(s.light_map.as_ref().unwrap_or(&s.map)), show.scheme());
    if let Some(p) = renderer.particles_mut() {
        p.set_time_scale(replay.time_scale as f64);
    }
    renderer.objects.set_colors(colors);
    s.object_colors = colors;
    renderer.objects.track_lane_y = lane_y;
    // Heck's base providers read the resolved scheme (baseNote0Color, baseEnvironmentColor0, ...)
    let mirrored = s.game.level().mirrored;
    let provider_colors = colors.provider_colors(show.scheme(), mirrored);
    s.game.set_provider_colors(provider_colors);
    s.provider_colors = Some(provider_colors);
    s.lights = Some((show, LightFrame::default()));
    // an extension under way was building on the show this one replaces
    s.light_job = None;
    steps.push(("lights.rest", clock.lap()));
    Ok(())
}

/// The replay data the view options draw from, made when an option needs it (the trick poses, the highlights);
/// `refresh`: made again (the replay's frames or custom data completed, a level set up again).
fn view_data(s: &mut Session, view: &ViewOptions, refresh: bool) {
    let (has_tricks, has_highlights) = {
        let v = &s.game.level().view;
        (v.tricks.is_some(), v.highlights.is_some())
    };
    if view.tricks && (refresh || !has_tricks) {
        s.game.set_tricks(bsr_game::view::TrickPoses::new(&s.replay).map(std::sync::Arc::new));
    }
    if (view.highlight_errors || view.highlight_perfect) && (refresh || !has_highlights) {
        let h = bsr_game::view::Highlights::new(s.game.level(), &s.scoring.notes, &s.replay.walls);
        s.game.set_highlights(Some(std::sync::Arc::new(h)));
    }
}

/// The session's Game anew on `level`, with the view data, drawing options and provider colors it had.
fn set_game(s: &mut Session, level: bsr_game::Level, view: &ViewOptions) {
    s.game = Game::new(level);
    view_data(s, view, true);
    s.game.set_view(*view);
    if let Some(colors) = s.provider_colors {
        s.game.set_provider_colors(colors);
    }
}

fn eye_tracking(s: &mut Session) -> Option<&bsr_format::bsor::EyeTracking> {
    if s.eye_tracking.is_none() {
        s.eye_tracking = Some(s.replay.custom_data("EyeTracking").and_then(bsor::decode_eye_tracking));
    }
    s.eye_tracking.as_ref().and_then(|e| e.as_ref())
}

/// The [`Player::setup_step`] JSON of a session set up.
fn session_json(session: &Session, replay_end: Option<f32>, streaming: bool) -> String {
    let level = session.game.level();
    let map = &session.map;
    let env = environment_scene(&map.info, &map.characteristic, map.difficulty.environment_name_idx);
    let label = map.difficulty.custom_data.as_ref().and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok()).and_then(|c| {
        let l = c.get("_difficultyLabel").or_else(|| c.get("difficultyLabel"))?;
        l.as_str().map(str::to_owned)
    });
    json!({
        "environment": env, "songName": map.info.song_name, "songSubName": map.info.song_sub_name,
        "songAuthor": map.info.song_author_name, "mapper": map.info.level_author_name, "difficultyLabel": label,
        "characteristic": map.characteristic, "difficulty": map.difficulty.difficulty,
        "songDuration": map.info.song_duration, "replayEnd": replay_end, "notes": level.notes.len(),
        "mirrored": level.mirrored, "unmatchedEvents": level.unmatched_events, "timeScale": level.replay.time_scale,
        "streaming": streaming,
        // the map card's statistics without a BeatLeader score
        "bpm": map.info.beats_per_minute, "njs": map.difficulty.note_jump_movement_speed, "njsOffset": map.difficulty.note_jump_start_beat_offset,
    })
    .to_string()
}

/// Adds `ms` to the load profile's step `name` (a step spread over setup_step calls sums its slices).
fn add_step(steps: &mut Vec<(&'static str, f64)>, name: &'static str, ms: f64) {
    match steps.iter_mut().find(|(k, _)| *k == name) {
        Some(s) => s.1 += ms,
        None => steps.push((name, ms)),
    }
}

/// Note, bomb and wall colors: the environment's scheme, overridden by the beatmap's own scheme (when it overrides
/// notes) and SongCore's colors.
fn object_colors(lighting: &serde_json::Value, map: &LoadedMap) -> bsr_engine::objects::colors::ObjectColors {
    use bsr_game::lights::scheme::{beatmap_scheme, songcore_colors};
    // CustomJSONData ReadAsColor: an absent component is 0
    let game = |c: &bsr_format::info::SchemeColor| [c.r, c.g, c.b, c.a.unwrap_or(0.0)];
    let beatmap = beatmap_scheme(&map.info, &map.difficulty).filter(|b| b.override_notes).map(|b| [game(&b.saber_a), game(&b.saber_b), game(&b.obstacles)]);
    let sc = songcore_colors(&map.info, &map.difficulty);
    bsr_engine::objects::colors::ObjectColors::from_environment(&lighting["colorScheme"]).with_overrides(beatmap, [sc.color_left, sc.color_right, sc.obstacle])
}

/// Appends the frames' (time, fps) to `fps` and adds their head rotations to the head rotation offset sums (three.js
/// Euler 'XYZ' x and z of the recorded rotation as it is).
fn take_frame_stats(frames: &[Frame], sums: &mut (f64, f64, u32), mut fps: Vec<(f32, u16)>) -> Vec<(f32, u16)> {
    fps.reserve(frames.len());
    for f in frames {
        fps.push((f.time, f.fps.clamp(0, u16::MAX as i32) as u16));
        let r = f.head.rotation;
        let e = three_euler_xyz(Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize());
        if e.is_finite() {
            sums.0 += e.x as f64;
            sums.1 += e.z as f64;
            sums.2 += 1;
        }
    }
    fps
}

/// The web player's first-person camera, in three.js space as it computes it: the head at (x, y, -z) with
/// Quaternion(w, z, y, x) of the recorded rotation; the z offset straight back (90 / 360 levels: along the rig's +Z, its
/// horizontal part); Camera2's smoothing (lerp / slerp by min(dt · smoothing, 1)); the X rotation offset (or, "force
/// look upright", the replay's mean head x / z) added to the Euler 'XYZ' angles; the rig at Euler(x, y + π, -z + π)
/// and the camera inside it at rotation "0 0 -1". No player-height shift (the scene keeps the recorded heights). Back
/// to Unity space: z negated, rotation (-x, -y, z, w). In and out in room space (the caller applies the player track).
#[allow(clippy::too_many_arguments)]
fn first_person(st: &mut FpvState, fpv: &Fpv, camera: &mut bsr_engine::Camera, position: Vec3, rotation: Quat, rotation_mode: bool, upright: Option<(f32, f32)>, now: f64) {
    use std::f32::consts::PI;
    let mut target = Vec3::new(position.x, position.y, -position.z);
    let head = Quat::from_xyzw(rotation.w, rotation.z, rotation.y, rotation.x);
    if rotation_mode {
        let back = (st.rig * Vec3::Z).normalize_or_zero() * fpv.z_offset;
        target.x += back.x;
        target.z += back.z;
    } else {
        target.z += fpv.z_offset;
    }
    if st.snap {
        st.position = target;
        st.rotation = head;
        st.snap = false;
    } else {
        let dt = ((now - st.last) / 1000.0).max(0.0) as f32;
        st.position = st.position.lerp(target, (dt * fpv.position_smoothing).min(1.0));
        st.rotation = st.rotation.slerp(head, (dt * fpv.rotation_smoothing).min(1.0));
    }
    st.last = now;
    let mut e = three_euler_xyz(st.rotation);
    let mut tilt = 0.0;
    match upright {
        Some((x, z)) if fpv.force_upright => {
            e.x += x;
            e.z += z;
            // after the levelling, about the camera's own X axis
            tilt = fpv.upright_tilt;
        }
        _ => e.x += fpv.x_rotation * 0.017453,
    }
    st.rig = three_quat_xyz(Vec3::new(e.x, e.y + PI, -e.z + PI));
    if tilt != 0.0 {
        st.rig *= Quat::from_rotation_x(tilt * 0.017453);
    }
    let q = st.rig * Quat::from_rotation_z(-1f32.to_radians());
    camera.position = Vec3::new(st.position.x, st.position.y, -st.position.z);
    camera.rotation = Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize();
    camera.fov_y = fpv.fov;
}

/// The first-person camera of a frame: [`first_person`] on the recorded room-space head pose, then placed by Noodle's
/// player track (None: the room is the world). As in BeatLeader's replayer the track applies after the smoothing: the
/// position through the matrix (scale included, as a child transform's), the rotation by the track's rotation.
#[allow(clippy::too_many_arguments)]
fn first_person_on_track(st: &mut FpvState, fpv: &Fpv, camera: &mut bsr_engine::Camera, head: bsr_game::Pose, player: Option<glam::Mat4>, rotation_mode: bool, upright: Option<(f32, f32)>, now: f64) {
    first_person(st, fpv, camera, head.position, head.rotation, rotation_mode, upright, now);
    if let Some(p) = player {
        camera.position = p.transform_point3(camera.position);
        camera.rotation = (bsr_game::noodle::matrix_rotation(&p) * camera.rotation).normalize();
    }
}

/// The environment effects preset: the session's map for its light show (the Strobe filter's transform, the No effects
/// load, or none). True when the preset changed (the light show is to be set up again).
fn apply_effects_filter(s: &mut Session, preset: EffectsFilter) -> bool {
    if preset == s.light_preset {
        return false;
    }
    let env = environment_scene(&s.map.info, &s.map.characteristic, s.map.difficulty.environment_name_idx);
    s.light_map = bsr_game::strobe_filter::light_map(&s.map, &env, preset);
    s.light_preset = preset;
    true
}

/// The environment scene the game plays this difficulty in (BeatmapLevel.GetEnvironmentName): a v4 info's
/// per-difficulty environment index into its names; 360/90 characteristics play the all-directions environment
/// (GlassDesert by default); otherwise the info's environment. Empty = none named.
fn environment_scene(info: &bsr_format::Info, characteristic: &str, environment_name_idx: Option<i32>) -> String {
    if let Some(idx) = environment_name_idx {
        if let Some(name) = info.environment_names.get(idx.max(0) as usize) {
            return name.clone();
        }
    }
    if characteristic == "360Degree" || characteristic == "90Degree" {
        return if info.all_directions_environment_name.is_empty() { "GlassDesertEnvironment".into() } else { info.all_directions_environment_name.clone() };
    }
    info.environment_name.clone()
}

/// The environment scene of the played characteristic / difficulty once the map's info is among `map`'s files (None
/// before; the info's environment when the difficulty is not listed).
fn played_environment(map: &MapFiles, mode: &str, difficulty: &str) -> Option<String> {
    let info = map.info()?.ok()?;
    Some(match info.find_difficulty(mode, difficulty) {
        Some((set, diff)) => environment_scene(&info, &set.characteristic, diff.environment_name_idx),
        None => info.environment_name.clone(),
    })
}

/// The MSDF atlas as the page's DOM texts draw it (A-Frame's msdf shader with the text default negate at the atlas
/// resolution): alpha = clamp((0.5 − median(r, g, b) / 255) · 4 + 0.5), written in place as white with that alpha
/// rounded as JS's Math.round (the same bytes as the page's JS loop).
pub fn msdf_alpha(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let median = r.min(g).max(r.max(g).min(b)) / 255.0;
        let a = ((0.5 - median) * 4.0 + 0.5).clamp(0.0, 1.0);
        px[..3].fill(255);
        px[3] = (a * 255.0 + 0.5).floor() as u8;
    }
}

/// The environment scene a map folder's info.dat plays `mode` / `difficulty` in (as [`Player::environment`] gives it
/// once the loader fed that info), without a player: the page starts the environment pack's download while the player
/// is still being created. None when the bytes are no info.
pub fn map_environment(info: &[u8], mode: &str, difficulty: &str) -> Option<String> {
    let mut map = MapFiles::new();
    map.insert(ZipEntry { name: "Info.dat".into(), data: info.to_vec(), crc_ok: true });
    played_environment(&map, mode, difficulty)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player track teleporting from x 0 to 4,165,241.5 m between two frames 1/60 s apart: the first-person camera
    /// smooths in room space and the track places it, so the frame after the jump is at the new step.
    #[test]
    fn first_person_follows_a_track_jump_at_once() {
        let fpv = Fpv::default();
        let mut st = FpvState::default();
        let mut camera = bsr_engine::Camera::default();
        let head = bsr_game::Pose { position: Vec3::new(0.1, 1.7, -0.2), rotation: Quat::from_rotation_y(0.3) };
        let far = glam::Mat4::from_translation(Vec3::new(4_165_241.5, 0.0, 0.0));
        // settled at the origin (a snap, then the same pose)
        first_person_on_track(&mut st, &fpv, &mut camera, head, Some(glam::Mat4::IDENTITY), false, None, 1000.0);
        first_person_on_track(&mut st, &fpv, &mut camera, head, Some(glam::Mat4::IDENTITY), false, None, 1016.7);
        let room = camera;
        // the jump: the next frame is at the far step, the room pose unchanged
        first_person_on_track(&mut st, &fpv, &mut camera, head, Some(far), false, None, 1033.3);
        assert!((camera.position.x - (4_165_241.5 + room.position.x)).abs() <= 0.25, "x {}", camera.position.x);
        assert_eq!((camera.position.y, camera.position.z), (room.position.y, room.position.z));
        assert!(camera.rotation.dot(room.rotation).abs() > 0.999_999);
        // and back
        first_person_on_track(&mut st, &fpv, &mut camera, head, Some(glam::Mat4::IDENTITY), false, None, 1050.0);
        assert!((camera.position - room.position).length() < 1e-5);
        // a rotated, scaled track: position through the matrix, rotation by the track's rotation (no scale)
        let track = glam::Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::from_rotation_y(1.0), Vec3::new(10.0, 0.0, 5.0));
        first_person_on_track(&mut st, &fpv, &mut camera, head, Some(track), false, None, 1066.7);
        assert!((camera.position - track.transform_point3(room.position)).length() < 1e-4);
        assert!(camera.rotation.dot(Quat::from_rotation_y(1.0) * room.rotation).abs() > 0.999_999);
        // without a track the room is the world
        let mut st2 = FpvState::default();
        let mut plain = bsr_engine::Camera::default();
        first_person(&mut st2, &fpv, &mut plain, head.position, head.rotation, false, None, 1000.0);
        let mut st3 = FpvState::default();
        let mut on = bsr_engine::Camera::default();
        first_person_on_track(&mut st3, &fpv, &mut on, head, None, false, None, 1000.0);
        assert_eq!((plain.position, plain.rotation), (on.position, on.rotation));
    }
}
