mod audio;
mod camera;
mod cinema;
mod editor;
mod editor_lights;
mod environment;
mod ext;
mod frame;
mod hooks;
mod hud;
mod incoming;
mod inspect;
mod lights;
mod options;
mod session;
mod setup;
mod showcase;
mod song_view;
mod timeline;
mod viewer;
mod vivify;

pub use bsr_engine::viewer::HandTrail;
pub use hooks::Hooks;
pub use hud::msdf_alpha;
pub use options::Switches;
pub use session::map_environment;
pub use showcase::{
    SaberShowcase, SHOWCASE_FOV, SHOWCASE_DIFFICULTY, SHOWCASE_DIFFICULTY_NAME, SHOWCASE_INFO,
    SHOWCASE_MODE,
};
pub use song_view::{SongViewSwitches, SoundChannel};
pub use timeline::PreviewLane;

use audio::AudioLinkState;
use bsr_engine::{Gpu, Renderer};
use bsr_format::package::LoadedMap;
use bsr_game::lights::strobe_filter::EffectsFilter;
use bsr_game::lights::GraphicsQuality;
use bsr_game::{JumpSetting, LightShowSetup, ViewOptions};
use camera::{CameraMode, Fpv, FpvState, PreviewPlayer};
use environment::EnvStream;
use hooks::{set_hooks, Clock};
use incoming::Incoming;
use options::HiddenGroups;
use serde_json::json;
use session::{Session, Setup};
use setup::Staged;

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

pub static GPU_STATUS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Boxed parts: the platforms move the player by value (Windows' main thread has 1 MB of stack).
pub struct Player {
    gpu: Gpu,
    renderer: Box<Renderer>,
    env_loaded: bool,
    session: Option<Box<Session>>,
    setup: Option<Box<Setup>>,
    incoming: Incoming,
    camera_mode: CameraMode,
    follow_360: bool,
    follow_360_state: Option<(f32, f64, f64)>,
    fpv: Fpv,
    fpv_state: FpvState,
    preview_player: PreviewPlayer,
    head_euler_sum: (f64, f64, u32),
    spectrogram: bsr_game::audio::spectrogram::Spectrogram,
    song_right: Option<Vec<f32>>,
    audio_link: AudioLinkState,
    view: ViewOptions,
    start_jump: JumpSetting,
    jump: JumpSetting,
    profile: bool,
    profile_sum: [f64; 7],
    profile_frames: u32,
    load_steps: Vec<(&'static str, f64)>,
    light_setup: Option<LightShowSetup>,
    env_stats: Option<String>,
    colors: viewer::ViewerColors,
    relight: bool,
    effects_filter: EffectsFilter,
    debug: viewer::DebugViews,
    headset: Option<viewer::HeadsetMesh>,
    trail_style: viewer::TrailStyle,
    env_stream: Option<EnvStream>,
    arc_intensity: f32,
    quality: GraphicsQuality,
    cinema_env: Option<bsr_game::lights::cinema::CinemaEnv>,
    comparison: bool,
    capture_freeze: Option<u32>,
    vivify: Option<(bsr_game::vivify::VivifyShow, bsr_engine::vivify::Request)>,
    vivify_load: Option<Box<bsr_engine::vivify::VivifyLoad>>,
    custom_load: [Option<(
        bsr_engine::vivify::CustomKind,
        Box<bsr_engine::vivify::VivifyLoad>,
    )>; bsr_engine::vivify::MAX_CUSTOM_SOURCES],
    vivify_time: f32,
    chroma: bsr_game::ChromaSettings,
    preview: Option<bool>,
    preview_zen: Option<u32>,
    hidden_groups: HiddenGroups,
    /// Before what the inspection hides on top.
    hidden_objects: u32,
    inspect: inspect::Inspection,
    frame_pending: Option<(Clock, [f64; 7])>,
    /// From the presented frames: the page can't read the display's refresh rate.
    target_fps: bsr_engine::ext::TargetFpsProbe,
    frame_clock: Option<f64>,
    kept_map: Option<LoadedMap>,
    keep_vivify: bool,
    staged: Option<Box<Staged>>,
    staging: bool,
    staged_objects: Option<(bsr_engine::objects::LevelParts, ViewOptions)>,
    staged_parts: Option<bsr_engine::objects::LevelPartsSetup>,
    light_epoch: u64,
    env_epoch: u64,
    editor: editor::EditorView,
    song_view: song_view::SongView,
    timeline_preview: Option<timeline::TimelinePreview>,
    preview_cache: Option<timeline::PreviewCache>,
    preview_frame: bsr_game::FrameState,
    saber_showcase: Option<SaberShowcase>,
}

fn to_err(e: impl std::fmt::Display) -> Error {
    Error::new(e.to_string())
}

impl Player {
    pub fn new(gpu: Gpu, format: wgpu::TextureFormat, hooks: Hooks) -> Player {
        Self::new_with_samples(gpu, format, hooks, 4)
    }

    pub fn new_with_samples(
        gpu: Gpu,
        format: wgpu::TextureFormat,
        hooks: Hooks,
        samples: u32,
    ) -> Player {
        set_hooks(hooks);
        let renderer = Box::new(Renderer::new_with_samples(
            &gpu.device,
            &gpu.queue,
            format,
            samples,
        ));
        Player {
            gpu,
            renderer,
            env_loaded: false,
            session: None,
            setup: None,
            incoming: Incoming::default(),
            camera_mode: CameraMode::Head,
            follow_360: true,
            follow_360_state: None,
            fpv: Fpv::default(),
            fpv_state: FpvState::default(),
            preview_player: PreviewPlayer::default(),
            head_euler_sum: (0.0, 0.0, 0),
            spectrogram: bsr_game::audio::spectrogram::Spectrogram::new(),
            song_right: None,
            audio_link: AudioLinkState::default(),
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
            custom_load: std::array::from_fn(|_| None),
            vivify_time: 0.0,
            chroma: bsr_game::ChromaSettings::default(),
            preview: None,
            preview_zen: None,
            hidden_groups: HiddenGroups::default(),
            hidden_objects: 0,
            inspect: inspect::Inspection::default(),
            frame_pending: None,
            target_fps: Default::default(),
            frame_clock: None,
            kept_map: None,
            keep_vivify: false,
            staged: None,
            staging: false,
            staged_objects: None,
            staged_parts: None,
            light_epoch: 0,
            env_epoch: 0,
            editor: editor::EditorView::default(),
            song_view: song_view::SongView::default(),
            timeline_preview: None,
            preview_cache: None,
            preview_frame: bsr_game::FrameState::default(),
            saber_showcase: None,
        }
    }

    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    pub fn parts_mut(&mut self) -> (&Gpu, &mut Renderer) {
        (&self.gpu, &mut self.renderer)
    }

    pub fn load_profile(&self) -> String {
        let steps: Vec<serde_json::Value> = self
            .load_steps
            .iter()
            .map(|(k, ms)| json!([k, (ms * 10.0).round() / 10.0]))
            .collect();
        serde_json::Value::Array(steps).to_string()
    }

    pub fn max_texture_size(&self) -> u32 {
        self.gpu.device.limits().max_texture_dimension_2d
    }

    pub fn gpu_status(&self) -> String {
        let Ok(mut s) = GPU_STATUS.lock() else {
            return String::new();
        };
        let out = s.clone();
        if out.starts_with("error") {
            s.clear();
        }
        out
    }

    pub fn adapter_info(&self) -> String {
        format!("{:?}", self.gpu.adapter.get_info())
    }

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

    pub fn status(&self) -> String {
        let incoming = &self.incoming;
        let session = self.session.as_ref();
        json!({
            "started": session.is_some(), "framesReceived": incoming.frames_received, "framesComplete": incoming.frames_complete,
            "lastFrameTime": incoming.last_frame_time, "replayEnd": incoming.replay_end,
            "liveNotes": session.map(|s| s.frame.notes.len()), "liveWalls": session.map(|s| s.frame.obstacles.len()),
            "liveArcs": session.map(|s| s.frame.arcs.len()), "lightsComplete": session.map(|s| s.lights_complete),
        })
        .to_string()
    }
}
