//! The game's camera frame as BloomPrePassRendererSO, MirrorRendererSO and PyramidBloomMainEffectSO
//! run it: the bloom pre-pass with the fog fov into the light buffer, blurred into
//! `_BloomPrePassTexture`; the mirror; the main pass in render-queue order; the MainEffect.

use crate::camera::Camera;
use crate::env::{
    EnvScene, EnvStats, PassKind, PipelineKey, SceneUniforms, TEXTURE_SLOTS, VERTEX_LAYOUT,
};
use crate::ext::TRANSPARENT_QUEUE;
use crate::material::{Family, RenderState};
use crate::post::{self, CompositeFrame, FogChain, PostPipelines, ScreenChain};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::collections::{BTreeSet, HashMap};

mod bundles;
mod diagnostics;
mod editor;
mod env_load;
mod extensions;
mod frame;
mod frame_passes;
mod layouts;
mod light_show;
mod mirror;
mod passes;
mod pipelines;
mod setup;
mod side_views;
mod sky;
mod targets;
#[cfg(test)]
mod tests;
mod warm_up;

use bundles::Bundles;
use extensions::{debris_layers, ext_camera_layers, ext_queues, ALL_SORTING_ORDERS};
use layouts::{env_variants, frame_variant, VARIANT_OBJECTS};
pub use layouts::{frame_entries, material_entries, FRAME_VARIANTS};
use pipelines::stencil_ref_pipeline;
use side_views::CameraLayers;
use sky::{parse_background, Background, SkyParams};
use targets::{attachment, color_attachment, ExtScreen, MirrorTargets, Targets};

/// allowHDR off
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const MAIN_SAMPLES: u32 = 4;
/// BloomPrePassHDBloomTextureEffect / LDBloomTextureEffect buffer sizes; BloomPrePassRendererSO's
/// fog fov.
pub const FOG_SIZE: u32 = 512;
pub const MIRROR_FOG_SIZE: u32 = 256;
const FOG_FOV: f32 = 130.0;
/// ScreenDisplacementHD's GrabPass: captured once, right before the first wall core (queue 3003)
/// draws.
pub const GRAB_QUEUE: i32 = 3003;
pub const SOFT_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// BloomSkyboxQuad's queue (ZTest LEqual at the far plane, no ZWrite): additive draws below it (the
/// fake-mirror floors at 1970) add onto the black clear, not the sky.
const SKY_QUEUE: i32 = 2100;

/// The environment's draws of a segment, then the beatmap objects' (the environment first at a
/// tie).
const MAIN_SEGMENTS: [(i32, i32); 9] = [
    (i32::MIN, SKY_QUEUE),
    (SKY_QUEUE, 2501),
    (2501, 2601),
    (2601, GRAB_QUEUE),
    (GRAB_QUEUE, 3004),
    (3004, 3006),
    (3006, 3008),
    (3008, 3502),
    (3502, i32::MAX),
];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    view: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    time: [f32; 4],
    screen: [f32; 4],
    fog: [f32; 4],
    fog_tex: [f32; 4],
    noise: [f32; 4],
    clip_plane: [f32; 4],
    misc: [f32; 4],
    eye: [f32; 4],
    inv_view_proj: [[f32; 4]; 4],
    /// P00, P11, near, far
    proj: [f32; 4],
    /// _CameraDepthTexture: x = bound (the main view only), y / z = A / B of ndc z = A + B / eye
    /// depth
    soft: [f32; 4],
    /// xyz = its backward axis, w = 1; zero for a perspective view.
    ortho: [f32; 4],
    editor: [f32; 4],
}

const FRAME_STRIDE: u64 = 512;
/// Before CameraUtils': every layer.
const MAIN_CAMERA_LAYERS: u32 = 0x7fff_ffff;
const SLOT_MAIN: usize = 0;
const SLOT_PREPASS: usize = 1;
const SLOT_MIRROR: usize = 2;
const SLOT_MIRROR_PREPASS: usize = 3;
/// The main view without _CameraDepthTexture (its target).
const GROUP_SOFT_DEPTH: usize = 4;
/// Black fog texture and reflection, no soft depth.
const SLOT_SIDE: usize = 4;
const GROUP_SIDE: usize = 5;
const SLOT_CAMERA: usize = 5;
const GROUP_CAMERA: usize = 6;
const GROUP_LAYER_CAMERA: usize = 7;
const FRAME_SLOTS: u64 = 6;

struct PackTables {
    nodes: Vec<bsr_pack::Node>,
    meshes: Vec<bsr_pack::Mesh>,
    materials: Vec<bsr_pack::Material>,
    light_id_table: Option<serde_json::Value>,
    texels: crate::env::TexelUpload,
    /// None: all written.
    texels_next: Option<u64>,
}

pub struct Renderer {
    black_cube: wgpu::TextureView,
    black: wgpu::TextureView,
    probe_sampler: wgpu::Sampler,
    linear_clamp: wgpu::Sampler,
    cutout: wgpu::TextureView,
    repeat_linear: wgpu::Sampler,
    blue_noise: wgpu::TextureView,
    noise_size: u32,
    line_mask: wgpu::TextureView,
    pub debug_probe_bake: Option<f32>,
    pub debug_hide_env: bool,
    /// A flat colour (linear) in place of the environment's sky, for a showcase; None clears black and draws the sky as
    /// the game does.
    flat_backdrop: Option<[f64; 3]>,
    pub format: wgpu::TextureFormat,
    pub depth_format: wgpu::TextureFormat,
    pub bloom_format: wgpu::TextureFormat,
    stencil_ref_pipeline: wgpu::RenderPipeline,
    pub camera: Camera,
    /// _GlobalRandomValue: one IRandom.NextFloat() per frame; Some(p) = the pcref harness's fixed
    /// random.
    pub random_value: Option<f32>,
    anim_clock: crate::env::legacy_anim::AnimClock,
    /// Taken by the next `bind_light_show`.
    pub mirror_quality: crate::graphics::MirrorQuality,
    /// False: NoPostProcessMainEffectSO, no screen bloom or dither, _BaseColorBoost 1.05, the
    /// tubes' baked glows.
    pub post_process: bool,
    /// Per environment name (env_parts.rs keys), taken by the next `bind_light_show`.
    pub hidden_env_parts: HashMap<String, Vec<String>>,
    samples: u32,
    pub side_views: crate::side_views::SideViews,
    pub cached_preview_rect: Option<[u32; 4]>,
    pub cinema: crate::cinema::Cinema,
    backdrop: Option<crate::backdrop::Backdrop>,
    /// _Time.y = song time / time scale + offset.
    pub shader_clock_offset: f32,
    frame_layouts: Vec<wgpu::BindGroupLayout>,
    material_layout: wgpu::BindGroupLayout,
    pipeline_layouts: Vec<wgpu::PipelineLayout>,
    frame_uniforms: wgpu::Buffer,
    scene_uniforms: wgpu::Buffer,
    /// By slot (SLOT_MAIN, SLOT_PREPASS, SLOT_MIRROR, SLOT_MIRROR_PREPASS, GROUP_SOFT_DEPTH, GROUP_SIDE, GROUP_CAMERA,
    /// GROUP_LAYER_CAMERA), each in every FRAME_VARIANTS layout.
    frame_groups: Vec<Vec<wgpu::BindGroup>>,
    modules: HashMap<(Family, Vec<String>), wgpu::ShaderModule>,
    pipeline_cache: HashMap<PipelineKey, wgpu::RenderPipeline>,
    /// None natively.
    async_pipelines: Option<crate::async_pipelines::AsyncPipelines>,
    /// A primed compile is found again by its label.
    pipeline_ids: HashMap<PipelineKey, u32>,
    primed: std::collections::HashSet<PipelineKey>,
    env_primed: bool,
    classic_objects_pending: bool,
    startup_pending: bool,
    env_pipelines: Vec<wgpu::RenderPipeline>,
    targets: Option<Targets>,
    target_pool: Vec<Targets>,
    target_pool_limit: usize,
    post: PostPipelines,
    fog_main: FogChain,
    fog_mirror: FogChain,
    mirror_targets: MirrorTargets,
    sky_params: wgpu::Buffer,
    sky_group: Option<wgpu::BindGroup>,
    sky_pipelines: Option<(
        wgpu::RenderPipeline,
        wgpu::RenderPipeline,
        wgpu::RenderPipeline,
    )>,
    bundles: Option<Bundles>,
    direct_draws: bool,
    background: Option<Background>,
    background_tint: Option<[f32; 3]>,
    scheme: Option<bsr_game::lights::LightColorScheme>,
    local_player: Option<String>,
    fog_params: [f32; 4],
    /// BloomFogEnvironmentParams (attenuation, offset, startY, height) and auto exposure (limit,
    /// legacy): what Chroma's fog customizations start from.
    env_fog: [f32; 4],
    env_exposure: (f32, bool),
    env: Option<EnvScene>,
    pack_tables: Option<PackTables>,
    rng: u32,
    pub objects: crate::objects::ObjectRenderer,
    pub overlay: crate::overlay::Overlay,
    pub song_view: crate::song_view::SongView,
    pub vivify: Option<crate::vivify::VivifyRenderer>,
    pub custom: [Option<crate::vivify::VivifyRenderer>; crate::vivify::MAX_CUSTOM_SOURCES],
    pub ext: Option<crate::ext::ExtRenderer>,
    /// The module stays loaded but sits out the session: no frames, draws or hidden parts.
    ext_paused: bool,
    pub ext_game: bsr_ext::GameState,
    pub ext_eye: bsr_ext::Eye,
    /// Per side view, its position in the module's frame views this frame (its own camera).
    ext_side: [Option<usize>; crate::side_views::SLOTS],
    /// The canvas the side views are placed on (the main view may render into a quarter).
    side_canvas: [u32; 2],
    pub stats_draws: usize,
    warmed: std::collections::HashSet<PipelineKey>,
    sky_warmed: bool,
    objects_warmed: bool,
    warm_pending: bool,
    env_ready: bool,
    /// _SpectrogramData
    spectrum: [[f32; 4]; 16],
    /// A pcref render (fixed per-run seeds), else `particle_seed` stands in for the per-run randoms
    /// (Environment.TickCount, autoRandomSeed).
    pub particle_harness: bool,
    pub particle_seed: u32,
    /// The game's particle paths, else the viewer's fast noise.
    precise_particles: bool,
    dummy_particles: wgpu::Buffer,
    dummy_depth: wgpu::TextureView,
    soft_on: bool,
}
