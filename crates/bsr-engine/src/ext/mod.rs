use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU32, Ordering};

use bsr_ext as ext;
use ext::{Command, Kind, Target};

mod bridge;
mod commands;
mod convert;
mod draw;
mod events;
mod frames;
mod pipelines;
mod setup;
mod target_fps;
#[cfg(test)]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
pub use bridge::LibraryBridge;
pub use bridge::{AnswerBytes, ExtBridge, TextureWrite};
use commands::checked;
use convert::{
    address_mode, blend_state, buffer_usage, compare, filter_mode, index_format, layout_entry,
    mipmap_filter_mode, texture_format, texture_usage, topology, vertex_format, view_dimension,
};
pub use events::{delivery, game_state, note_events, redeliver, replay_info, ExtEvent};
pub(crate) use frames::history_times;
pub use setup::{
    group_settings, preferences, setup_groups, setup_preferences, SetupGroup, SETUP_LISTS,
    VANILLA_EFFECT_NAMES,
};
pub use target_fps::{
    interquartile_rate, TargetFpsProbe, DEFAULT_TARGET_FPS, MAX_TARGET_FPS, MIN_TARGET_FPS,
};

mod compile;
use compile::{Built, Compiler, Key};

/// Each one's pipeline labels carry its number (the page's compiles are matched by label).
static RENDERERS: AtomicU32 = AtomicU32::new(0);

// bsr-ext's command tags (Command::tag)
const WRITE_BUFFER: u16 = 12;
const WRITE_TEXTURE: u16 = 13;
/// A load's answer never becomes one block of this memory: a wasm page keeps its high-water mark.
const IN_PLACE_CHUNK: usize = 4 << 20;
const IN_PLACE_WINDOW: usize = 1 << 20;

/// Unity's first transparent queue.
pub const TRANSPARENT_QUEUE: i32 = 2501;

/// A draw's place among the scene's queues. Unity sorts sorting orders before queues, in the
/// opaque pass too (ReeSabers' notes at 0, sabers at 20; the game's renderers at 0): a transparent
/// draw sorts by its order and keeps the order given within one, whatever its queue; an opaque one
/// above the game's order comes after all of the game's opaque draws (a platform's ZWrite-off blades
/// at 2001 over the BloomSkyboxQuad at 2100).
fn sort_key(d: &ext::Draw) -> (i32, i32) {
    if d.queue >= TRANSPARENT_QUEUE {
        (TRANSPARENT_QUEUE, d.sorting_order)
    } else if d.sorting_order > 0 {
        (TRANSPARENT_QUEUE - 1, d.sorting_order)
    } else {
        (d.queue, 0)
    }
}

/// The draws of `draws` (sorted by [`sort_key`]) for the view `bit` in `queues`, the transparent
/// ones of the sorting orders `orders` only.
fn scene_draws(
    draws: &[ext::Draw],
    queues: Range<i32>,
    orders: Range<i32>,
    bit: u32,
) -> impl Iterator<Item = &ext::Draw> {
    let a = draws.partition_point(|d| sort_key(d).0 < queues.start);
    let b = draws.partition_point(|d| sort_key(d).0 < queues.end);
    draws[a..b].iter().filter(move |d| {
        d.views & bit != 0 && (d.queue < TRANSPARENT_QUEUE || orders.contains(&d.sorting_order))
    })
}

enum Work {
    Dispatch {
        pipeline: u32,
        groups: Vec<u32>,
        count: [u32; 3],
    },
    Offscreen {
        color: u32,
        clear: Option<[f32; 4]>,
        draws: Vec<ext::Draw>,
    },
    Copy {
        src: u32,
        src_offset: u64,
        dst: u32,
        dst_offset: u64,
        size: u64,
    },
}

struct Pipeline {
    main: wgpu::RenderPipeline,
    /// Front faces flipped (GL.invertCulling). Scene pipelines only.
    mirror: Option<wgpu::RenderPipeline>,
    screen: bool,
    groups: usize,
}

#[derive(Clone, Copy)]
enum Host<'p> {
    Offscreen,
    Scene(ext::ViewKind, &'p wgpu::BindGroup),
    Screen(&'p wgpu::BindGroup),
}

pub struct ExtRenderer {
    bridge: Box<dyn ExtBridge>,
    pub name: String,
    pub version: Option<u32>,
    /// Nothing more is sent or drawn.
    pub failed: Option<String>,
    frame_layout: wgpu::BindGroupLayout,
    /// bsr_ext::SCREEN_WGSL
    screen_layout: wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    shaders: HashMap<u32, wgpu::ShaderModule>,
    layouts: HashMap<u32, wgpu::BindGroupLayout>,
    pipeline_commands: HashMap<u32, Vec<u8>>,
    pipelines: HashMap<u32, Pipeline>,
    computes: HashMap<u32, wgpu::ComputePipeline>,
    compute_ids: std::collections::HashSet<u32>,
    buffers: HashMap<u32, wgpu::Buffer>,
    textures: HashMap<u32, wgpu::Texture>,
    views: HashMap<u32, wgpu::TextureView>,
    samplers: HashMap<u32, wgpu::Sampler>,
    groups: HashMap<u32, wgpu::BindGroup>,
    /// Held while it touches something made at or after the oldest pipeline still building.
    work: Vec<(Work, u64)>,
    /// Stable-sorted by queue.
    draws: Vec<ext::Draw>,
    /// The last frame's views, `index` their position.
    frame_views: Vec<ext::View>,
    screen: Option<(Vec<ext::Draw>, Vec<ext::Draw>)>,
    hide: ext::HideVanilla,
    compiler: Compiler,
    /// (creation sequence, the call that asked)
    building: HashMap<Key, (u64, u64)>,
    calls: u64,
    /// One count over every kind.
    seqs: HashMap<(Kind, u32), u64>,
    next_seq: u64,
    tag: u32,
    /// bsr-shot: a capture's frames as the module's answers make them.
    pub sync_pipelines: bool,
    pub last_build: Option<(usize, f64)>,
    pub errors: Vec<String>,
    /// A frame at the previous frame's song time is a game frame with the time stopped (bsr-shot: a
    /// capture's freeze); off on the page, where a pause redraws one game frame.
    pub frozen_frames: bool,
    /// bsr-shot: a capture's crossing frame, whose deltaTime is the whole frame while the harness
    /// trims its song step.
    pub next_dt: Option<f32>,
    /// The game's Time.time (bsr-shot: a pcref run's frame times).
    pub next_clock: Option<f64>,
    /// The replay's speed modifier or practice speed: game seconds = song seconds / time_scale
    /// (Time.timeScale stays 1).
    pub time_scale: f32,
    /// [`ext::FrameInput::target_fps`]: the host's, PluginState's 60 until set.
    pub target_fps: i32,
    /// BeatLeader's replayer poses the sabers in its Tick (SceneKernel.Update, order -9997) at
    /// AudioTimeSyncController.songTime, which moves later in the frame (-5000): a replay shows the
    /// previous frame's poses. Off on the page: live play has no such lag.
    pub pose_lag: bool,
    /// None after a new replay.
    last: Option<f32>,
    frames: u64,
    repeats: usize,
    lag_prev: Option<LaggedPoses>,
    lag_used: Option<LaggedPoses>,
}

type LaggedPoses = ([ext::Hand; 2], ext::Pose, Vec<[ext::Pose; 2]>);

const MAX_ERRORS: usize = 32;
/// Seconds of song time.
const MAX_STEP: f32 = 0.5;

impl ExtRenderer {
    /// An error when the module doesn't answer with this protocol's version.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bridge: Box<dyn ExtBridge>,
        frame_layout: wgpu::BindGroupLayout,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        samples: u32,
    ) -> Result<ExtRenderer, String> {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ext screen"),
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let mut r = ExtRenderer {
            bridge,
            name: String::new(),
            version: None,
            failed: None,
            frame_layout,
            screen_layout,
            color_format,
            depth_format,
            samples,
            shaders: HashMap::new(),
            layouts: HashMap::new(),
            pipeline_commands: HashMap::new(),
            pipelines: HashMap::new(),
            computes: HashMap::new(),
            compute_ids: Default::default(),
            buffers: HashMap::new(),
            textures: HashMap::new(),
            views: HashMap::new(),
            samplers: HashMap::new(),
            groups: HashMap::new(),
            work: Vec::new(),
            draws: Vec::new(),
            frame_views: Vec::new(),
            screen: None,
            hide: ext::HideVanilla::default(),
            compiler: Compiler::new(device),
            building: HashMap::new(),
            calls: 0,
            seqs: HashMap::new(),
            next_seq: 0,
            tag: RENDERERS.fetch_add(1, Ordering::Relaxed),
            sync_pipelines: false,
            last_build: None,
            errors: Vec::new(),
            frozen_frames: false,
            next_dt: None,
            next_clock: None,
            time_scale: 1.0,
            target_fps: DEFAULT_TARGET_FPS,
            pose_lag: false,
            last: None,
            frames: 0,
            repeats: 0,
            lag_prev: None,
            lag_used: None,
        };
        r.send(
            device,
            queue,
            &ext::Message::Hello {
                version: ext::VERSION,
            },
        );
        if let Some(e) = r.failed.take() {
            return Err(e);
        }
        match r.version {
            Some(ext::VERSION) => Ok(r),
            Some(v) => Err(format!(
                "module {:?} speaks protocol {v}, the viewer {}",
                r.name,
                ext::VERSION
            )),
            None => Err("the module didn't answer with its version".into()),
        }
    }

    pub fn active(&self) -> bool {
        self.failed.is_none()
    }

    pub fn ready(&self) -> bool {
        self.compiler.pending() == 0
    }

    pub fn pipelines_pending(&self) -> usize {
        self.compiler.pending()
    }

    pub fn hide(&self) -> ext::HideVanilla {
        self.hide
    }

    fn fail(&mut self, e: String) {
        log::error!("extension {}: {e}", self.name);
        self.failed = Some(e);
        self.draws.clear();
        self.screen = None;
        self.work.clear();
        self.hide = ext::HideVanilla::default();
    }

    fn error(&mut self, e: String) {
        log::warn!("extension {}: {e}", self.name);
        if self.errors.len() >= MAX_ERRORS {
            self.errors.remove(0);
        }
        self.errors.push(e);
    }
}
