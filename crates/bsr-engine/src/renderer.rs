//! The game's camera frame as BloomPrePassRendererSO, MirrorRendererSO and PyramidBloomMainEffectSO run it:
//!
//! 1. the bloom pre-pass: the view with the fog fov (130 x 130) into the 512² RGB111110Float light buffer (the light
//!    lines Add then Max, the BeforeBlur non-light renderers), blurred into `_BloomPrePassTexture`, then the AfterBlur
//!    passes (the sky gradient with ACES, the AfterBlur renderers) onto it;
//! 2. the mirror (a Mirror renderer draws and the camera is above its plane): its own pre-pass from the mirrored view
//!    (256²), then the reflected renderers through worldToCamera · reflection with inverted culling;
//! 3. the main pass (8-bit sRGB MSAA, reversed-Z D32 + stencil) in render-queue order, the BloomSkyboxQuad at queue 2100
//!    behind what wrote depth before it;
//! 4. MainEffect: the screen bloom of the resolved frame and the composite onto the output.
//!
//! Every pipeline an environment or the objects can use is drawn once into throwaway targets at load (`warm_up`): the
//! browser compiles a pipeline at its first draw.

use crate::camera::Camera;
use crate::env::{EnvScene, EnvStats, PassKind, PipelineKey, SceneUniforms, TEXTURE_SLOTS, VERTEX_LAYOUT};
use crate::material::{Family, RenderState};
use crate::post::{self, CompositeFrame, FogChain, PostPipelines, ScreenChain};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use std::collections::{BTreeSet, HashMap};

/// The camera target (allowHDR off): every main-pass pipeline is built for it and the renderer's sample count.
pub const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
pub const MAIN_SAMPLES: u32 = 4;
/// BloomPrePassHDBloomTextureEffect / LDBloomTextureEffect buffer sizes; BloomPrePassRendererSO's fog fov.
pub const FOG_SIZE: u32 = 512;
pub const MIRROR_FOG_SIZE: u32 = 256;
const FOG_FOV: f32 = 130.0;
/// ScreenDisplacementHD's GrabPass: captured once, right before the first wall core (queue 3003) draws.
pub const GRAB_QUEUE: i32 = 3003;
/// _CameraDepthTexture (the soft particles' scene depth): single-sampled.
pub const SOFT_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// BloomSkyboxQuad's queue (ZTest LEqual at the far plane, no ZWrite): it fills only the pixels nothing below 2100 wrote
/// depth to, so additive draws below it (the fake-mirror floors at 1970, ...) add onto the black clear, not the sky.
const SKY_QUEUE: i32 = 2100;

/// The main pass's render-queue segments [start, end): the environment's draws of a segment, then the beatmap objects',
/// so both interleave in queue order (the environment first at a tie). The grab is taken before GRAB_QUEUE's segment.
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

/// The first transparent render queue.
const TRANSPARENT_QUEUE: i32 = 2501;

/// The queues of main-pass segment [lo, hi) whose extension module draws the segment encodes. ReeSabers' transparent
/// renderers sort after the game's in the game's captures, whatever their queue: a blade at 3001 is neither in the
/// wall cores' grab nor under the wall cores, nor erased by a note-cut ring (3004). Its transparent draws come after
/// the last segment's, in their queue order.
fn ext_queues(lo: i32, hi: i32) -> std::ops::Range<i32> {
    if lo < TRANSPARENT_QUEUE {
        lo..hi.min(TRANSPARENT_QUEUE)
    } else if hi == i32::MAX {
        TRANSPARENT_QUEUE..hi
    } else {
        0..0
    }
}

/// The main camera's layers for an extension module: the game's mask as CameraUtils sets up a stereo (HMD) or a mono
/// (desktop) camera. Without `debris` (reducedDebris) MainCameraCullingMask takes NoteDebris out; the mirror's mask is
/// within the camera's (MirrorRendererSO), so it goes there too.
fn ext_camera_layers(eye: bsr_ext::Eye, debris: bool) -> u32 {
    let mask = if debris { MAIN_CAMERA_LAYERS } else { MAIN_CAMERA_LAYERS & !(1 << bsr_ext::layer::NOTE_DEBRIS) };
    match eye {
        bsr_ext::Eye::Hmd => bsr_ext::layer::hmd(mask),
        bsr_ext::Eye::Desktop => bsr_ext::layer::desktop(mask),
    }
}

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
    /// _CameraDepthTexture: x = bound (the main view only), y / z = A / B of ndc z = A + B / eye depth
    soft: [f32; 4],
    /// An orthographic view: xyz = its backward axis (every point's view direction), w = 1; zero for a perspective view.
    ortho: [f32; 4],
}

const FRAME_STRIDE: u64 = 512;
/// The game's main camera culling mask before CameraUtils' (every layer: the layers the game's and the mod's renderers
/// take are all in it).
const MAIN_CAMERA_LAYERS: u32 = 0x7fff_ffff;
const F_MAIN: usize = 0;
const F_PRE: usize = 1;
const F_MIRROR: usize = 2;
const F_MIRROR_PRE: usize = 3;
/// The soft-depth pass's frame group: the main view without _CameraDepthTexture (its target).
const G_SOFT: usize = 4;
/// The side views' uniform slot (each view writes it before its own submit) and frame group (black fog texture and
/// reflection, no soft depth).
const F_SIDE: usize = 4;
const G_SIDE: usize = 5;
/// A Vivify prefab camera's uniform slot and frame group, as the side views'.
const F_CAM: usize = 5;
const G_CAM: usize = 6;
const FRAME_SLOTS: u64 = 6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SkyParams {
    tint: [f32; 4],
}

/// lighting.json `background`: BloomPrePassBackgroundColorsGradient (+ FromColorSchemeColors overrides).
struct Background {
    /// BloomPrePassNonLightPass execution time: 1 BeforeBlur, 2 AfterBlur.
    exec: i64,
    tint: [f32; 3],
    elements: Vec<([f32; 4], f32, f32)>,
    /// per element: (loadFromColorScheme, environmentColor, intensity, own color)
    overrides: Vec<(bool, i64, f32, Option<[f32; 4]>)>,
    /// The gradient component's GameObject path and its scene node.
    node: Option<String>,
    node_index: Option<u32>,
}

struct Targets {
    width: u32,
    height: u32,
    samples: u32,
    /// None at 1 sample: the passes draw into `scene`.
    scene_msaa: Option<wgpu::TextureView>,
    scene: wgpu::TextureView,
    scene_tex: wgpu::Texture,
    /// The resolved frame before queue 3003.
    grab: wgpu::Texture,
    depth: wgpu::TextureView,
    screen: ScreenChain,
    soft_depth: wgpu::TextureView,
    /// The MainEffect of a Vivify CreateCamera's image, made at the first frame with such a camera.
    camera_screen: Option<ScreenChain>,
    /// An extension module's screen pass, made at its first pass.
    ext_screen: Option<ExtScreen>,
}

/// The texture an extension module's screen pass draws resolve into, and its composite's group 0 (the grab, that
/// texture, a bilinear clamp sampler).
struct ExtScreen {
    pass: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl ExtScreen {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, grab: &wgpu::Texture, width: u32, height: u32, sampler: &wgpu::Sampler) -> ExtScreen {
        let pass = attachment(device, "ext screen pass", width, height, SCENE_FORMAT, 1, true);
        let grab = grab.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ext screen"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&grab) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&pass) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        ExtScreen { pass, group }
    }
}

/// The environment's static draw lists: recorded once into render bundles (the changing state lives in the buffers
/// they read), or with `direct_draws` encoded every frame from the same lists (the same commands in the same order).
struct Bundles {
    /// each scene pipeline's frame group layout (env_variants)
    variants: Vec<u8>,
    /// the soft-depth pass has casters; the side views' lists exist
    soft: bool,
    side: bool,
    /// None: drawn directly
    rec: Option<Recorded>,
}

/// The recorded render bundles (one per stencil-reference run of a list).
struct Recorded {
    /// by MAIN_SEGMENTS
    main: Vec<Vec<(u32, wgpu::RenderBundle)>>,
    mirror: Vec<Vec<(u32, wgpu::RenderBundle)>>,
    pre: wgpu::RenderBundle,
    mirror_pre: wgpu::RenderBundle,
    soft: Option<wgpu::RenderBundle>,
    after: wgpu::RenderBundle,
    mirror_after: wgpu::RenderBundle,
    /// the side frame group, no sky quad
    side: Option<Vec<Vec<(u32, wgpu::RenderBundle)>>>,
}

/// MirrorRendererSO's mono reflection target; the game takes min(antiAliasing, 2) samples, drawn here with the main
/// pass's count (the reflected objects share its pipelines).
struct MirrorTargets {
    size: u32,
    samples: u32,
    /// None at 1 sample: the pass draws into `resolved`.
    color_msaa: Option<wgpu::TextureView>,
    resolved: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl MirrorTargets {
    fn new(device: &wgpu::Device, size: u32, samples: u32, depth_format: wgpu::TextureFormat) -> MirrorTargets {
        MirrorTargets {
            size,
            samples,
            color_msaa: (samples > 1).then(|| attachment(device, "mirror msaa", size, size, SCENE_FORMAT, samples, false)),
            resolved: attachment(device, "mirror texture", size, size, SCENE_FORMAT, 1, true),
            depth: attachment(device, "mirror depth", size, size, depth_format, samples, false),
        }
    }
}

/// A multisampled view resolving into `resolved`, or `resolved` itself at 1 sample; `store` is the multisampled view's.
fn color_attachment<'a>(msaa: Option<&'a wgpu::TextureView>, resolved: &'a wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>, store: wgpu::StoreOp) -> wgpu::RenderPassColorAttachment<'a> {
    match msaa {
        Some(view) => wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: Some(resolved), ops: wgpu::Operations { load, store } },
        None => wgpu::RenderPassColorAttachment { view: resolved, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } },
    }
}

/// A loaded pack's tables `LightShow::from_tables` reads beside the EnvScene, and how far its texture levels are written
/// (a pack streaming in).
struct PackTables {
    nodes: Vec<bsr_pack::Node>,
    meshes: Vec<bsr_pack::Mesh>,
    materials: Vec<bsr_pack::Material>,
    light_id_table: Option<serde_json::Value>,
    texels: crate::env::TexelUpload,
    /// The texel section offset of the first level not written yet (None: all written).
    texels_next: Option<u64>,
}

pub struct Renderer {
    black_cube: wgpu::TextureView,
    black: wgpu::TextureView,
    probe_sampler: wgpu::Sampler,
    linear_clamp: wgpu::Sampler,
    /// the global _CutoutTex and its repeat / bilinear sampler
    cutout: wgpu::TextureView,
    repeat_linear: wgpu::Sampler,
    blue_noise: wgpu::TextureView,
    noise_size: u32,
    line_mask: wgpu::TextureView,
    /// Debug: every probe bake weight set to this value.
    pub debug_probe_bake: Option<f32>,
    /// The output format the MainEffect composite writes.
    pub format: wgpu::TextureFormat,
    pub depth_format: wgpu::TextureFormat,
    pub bloom_format: wgpu::TextureFormat,
    /// Carries a bundle run's stencil reference to the backend (`run_bundles`).
    stencil_ref_pipeline: wgpu::RenderPipeline,
    pub camera: Camera,
    /// _GlobalRandomValue: one IRandom.NextFloat() per frame; Some(p) = the pcref harness's fixed random.
    pub random_value: Option<f32>,
    /// The legacy Animations' clock, taken at `bind_light_show`.
    anim_clock: crate::legacy_anim::AnimClock,
    /// Taken by the next `bind_light_show`.
    pub mirror_quality: crate::graphics::MirrorQuality,
    /// The viewer's Bloom (false: NoPostProcessMainEffectSO, no screen bloom or dither, _BaseColorBoost 1.05, the tubes'
    /// baked glows); the environment takes it at the next `bind_light_show`, the composite at once.
    pub post_process: bool,
    /// The hidden environment parts per environment name (env_parts.rs keys), taken by the next `bind_light_show`.
    pub hidden_env_parts: HashMap<String, Vec<String>>,
    /// The main pass's (and the reflection's) sample count.
    samples: u32,
    /// Drawn over the composited frame; none by default.
    pub side_views: crate::side_views::SideViews,
    pub cinema: crate::cinema::Cinema,
    /// In place of the main view's BloomSkyboxQuad.
    backdrop: Option<crate::backdrop::Backdrop>,
    /// _Time.y = song time / time scale + offset.
    pub shader_clock_offset: f32,
    /// One frame group layout per FRAME_VARIANTS set, and each one's environment pipeline layout.
    frame_layouts: Vec<wgpu::BindGroupLayout>,
    material_layout: wgpu::BindGroupLayout,
    pipeline_layouts: Vec<wgpu::PipelineLayout>,
    frame_uniforms: wgpu::Buffer,
    scene_uniforms: wgpu::Buffer,
    /// The frame groups by slot (F_MAIN, F_PRE, F_MIRROR, F_MIRROR_PRE, G_SOFT, G_SIDE, G_CAM), each in every
    /// FRAME_VARIANTS layout.
    frame_groups: Vec<Vec<wgpu::BindGroup>>,
    modules: HashMap<(Family, Vec<String>), wgpu::ShaderModule>,
    pipeline_cache: HashMap<PipelineKey, wgpu::RenderPipeline>,
    /// The browser's asynchronous compiles (None natively): `step_env` primes the environment's pipelines at once.
    async_pipelines: Option<crate::async_pipelines::AsyncPipelines>,
    /// Each pipeline key's id in its label (a primed compile is found again by its label).
    pipeline_ids: HashMap<PipelineKey, u32>,
    /// Keys whose asynchronous compile was started and not taken yet.
    primed: std::collections::HashSet<PipelineKey>,
    env_primed: bool,
    /// The environment of `begin_env` draws the classic object style: its object pipelines compile with the
    /// environment's.
    classic_objects_pending: bool,
    /// The startup pipelines are stand-ins still compiling (`finish_startup`).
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
    sky_pipelines: Option<(wgpu::RenderPipeline, wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    bundles: Option<Bundles>,
    /// The environment's draw lists encoded every frame instead of replayed from render bundles.
    direct_draws: bool,
    background: Option<Background>,
    background_tint: Option<[f32; 3]>,
    scheme: Option<bsr_game::lights::LightColorScheme>,
    fog_params: [f32; 4],
    /// The environment's BloomFogEnvironmentParams (attenuation, offset, startY, height) and auto exposure (limit,
    /// legacy): what Chroma's fog customizations start from.
    env_fog: [f32; 4],
    env_exposure: (f32, bool),
    env: Option<EnvScene>,
    pack_tables: Option<PackTables>,
    rng: u32,
    pub objects: crate::objects::ObjectRenderer,
    /// The in-world HUD and debug views, drawn last in the main pass.
    pub overlay: crate::overlay::Overlay,
    /// A Vivify map's prefabs (in the main pass's queues) and Blits (after the MainEffect).
    pub vivify: Option<crate::vivify::VivifyRenderer>,
    /// The viewer's custom models per [`crate::vivify::CustomKind`], drawn like a Vivify map's prefabs.
    pub custom: [Option<crate::vivify::VivifyRenderer>; 3],
    /// An extension module's draws (crates/bsr-ext), and the input of its next frame.
    pub ext: Option<crate::ext::ExtRenderer>,
    /// The replay's game state at the frame, for the extension module's drivers.
    pub ext_game: bsr_ext::GameState,
    /// The camera the main view stands for in the extension module's views: the HMD (the player's view), or the
    /// desktop (the free camera; FPFC's main camera).
    pub ext_eye: bsr_ext::Eye,
    /// Draw count of the environment after the last light-show bind.
    pub stats_draws: usize,
    /// Pipelines that already ran their warm-up draw.
    warmed: std::collections::HashSet<PipelineKey>,
    sky_warmed: bool,
    objects_warmed: bool,
    warm_pending: bool,
    /// `step_env` finished for the environment of `begin_env`.
    env_ready: bool,
    /// _SpectrogramData
    spectrum: [[f32; 4]; 16],
    /// The particle systems of the next `begin_env`: a pcref render (fixed per-run seeds), else `particle_seed` stands
    /// in for the per-run randoms (Environment.TickCount, autoRandomSeed).
    pub particle_harness: bool,
    pub particle_seed: u32,
    /// Stand-ins before an environment / targets exist.
    dummy_particles: wgpu::Buffer,
    dummy_depth: wgpu::TextureView,
    /// The soft-depth pass ran this frame (the main view's _CameraDepthTexture is bound).
    soft_on: bool,
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

fn storage_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, count: None }
}

fn texture_entry(binding: u32, visibility: wgpu::ShaderStages, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false }, count: None }
}

/// The frame group's (group 0, shaders/common.wgsl) layout entry of binding `b`.
fn frame_entry(b: u32) -> wgpu::BindGroupLayoutEntry {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let d2 = wgpu::TextureViewDimension::D2;
    let sampler = wgpu::BindGroupLayoutEntry { binding: b, visibility: vf, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
    match b {
        // the frame uniforms, the scene uniforms
        0 | 2 => uniform_entry(b, vf),
        // the draw data, the tubes' static and per-frame data
        1 | 9 | 12 => storage_entry(b, vf),
        // the reflection probe's two cubemaps
        3 | 4 => texture_entry(b, vf, wgpu::TextureViewDimension::Cube),
        // trilinear clamp, _BloomPrePassTexture's bilinear clamp, the cutout volume's repeat
        5 | 7 | 19 => sampler,
        // _BloomPrePassTexture, _GlobalBlueNoiseTex, _ReflectionTex, the BloomPrePassLine profile, _LightMap1 / _LightMap2
        6 | 8 | 10 | 11 | 13 | 14 => texture_entry(b, vf, d2),
        // the particle systems' head and records
        15 | 16 => storage_entry(b, wgpu::ShaderStages::VERTEX),
        // _CameraDepthTexture
        17 => wgpu::BindGroupLayoutEntry {
            binding: 17,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: d2, multisampled: false },
            count: None,
        },
        // the global _CutoutTex volume
        18 => texture_entry(b, vf, wgpu::TextureViewDimension::D3),
        _ => panic!("frame binding {b}"),
    }
}

/// The frame group's binding sets, a layout each: a pipeline layout holds only the set its programs read, to stay within
/// the WebGPU default of 16 sampled textures per stage.
pub const FRAME_VARIANTS: [u32; 5] = [crate::material::FRAME_SCENE, crate::material::FRAME_MIRROR, crate::material::FRAME_PARTICLES, crate::material::FRAME_LINES, crate::objects::FRAME_OBJECTS];
const V_OBJECTS: usize = 4;

fn frame_variant(mask: u32) -> usize {
    FRAME_VARIANTS.iter().position(|&m| m == mask).unwrap_or_else(|| panic!("frame binding set {mask:#x} is not in FRAME_VARIANTS"))
}

/// The FRAME_VARIANTS index of each of the scene's pipelines.
fn env_variants(env: &EnvScene) -> Vec<u8> {
    env.pipelines.iter().map(|k| frame_variant(k.family.frame_bindings()) as u8).collect()
}

pub fn frame_entries(mask: u32) -> Vec<wgpu::BindGroupLayoutEntry> {
    (0..32).filter(|b| mask & (1 << b) != 0).map(frame_entry).collect()
}

/// The parameter block + TEXTURE_SLOTS texture / sampler pairs.
pub fn material_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let mut entries = vec![uniform_entry(0, vf)];
    for s in 0..TEXTURE_SLOTS {
        entries.push(texture_entry(1 + 2 * s, vf, wgpu::TextureViewDimension::D2));
        entries.push(wgpu::BindGroupLayoutEntry { binding: 2 + 2 * s, visibility: vf, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None });
    }
    entries
}

fn attachment(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat, samples: u32, sampled: bool) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: if sampled { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// BloomPrePassRendererSO.RenderAndSetData widens the projection to the fog fov; the ratio is
/// _CustomFogTextureToScreenRatio.
fn fog_projection(p: Mat4) -> (Mat4, [f32; 2]) {
    let t = (FOG_FOV * 0.5).to_radians().tan();
    let rx = (1.0 / (t * p.x_axis.x)).min(1.0);
    let ry = (1.0 / (t * p.y_axis.y)).min(1.0);
    let mut q = p;
    q.x_axis.x *= rx;
    q.z_axis.x *= rx;
    q.y_axis.y *= ry;
    q.z_axis.y *= ry;
    (q, [rx, ry])
}

/// The non-light draws' _WorldSpaceCameraPos = viewMatrix.GetColumn(3): Unity's view (camera space −Z forward) is
/// ours with z negated.
fn view_column3(view: Mat4) -> Vec3 {
    Vec3::new(view.w_axis.x, view.w_axis.y, -view.w_axis.z)
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Renderer {
        Self::new_with_samples(device, queue, format, MAIN_SAMPLES)
    }

    pub fn new_with_samples(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, samples: u32) -> Renderer {
        let frame_layouts: Vec<wgpu::BindGroupLayout> =
            FRAME_VARIANTS.iter().map(|&m| device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("frame"), entries: &frame_entries(m) })).collect();
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("material"), entries: &material_entries() });
        let pipeline_layouts: Vec<wgpu::PipelineLayout> = frame_layouts
            .iter()
            .map(|f| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("env"), bind_group_layouts: &[Some(f), Some(&material_layout)], ..Default::default() }))
            .collect();
        let frame_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniforms"),
            size: FRAME_STRIDE * FRAME_SLOTS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene uniforms"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // the game's D3D11 target: reversed D32 float depth with 8-bit stencil
        let depth_format = if device.features().contains(wgpu::Features::DEPTH32FLOAT_STENCIL8) {
            wgpu::TextureFormat::Depth32FloatStencil8
        } else {
            wgpu::TextureFormat::Depth24PlusStencil8
        };
        // RGB111110Float where renderable, else half floats (the passes quantize to it)
        let bloom_format = if device.features().contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE) { wgpu::TextureFormat::Rg11b10Ufloat } else { wgpu::TextureFormat::Rgba16Float };
        // _blackCubemap: an environment without a probe
        let black_cube = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("black cube"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 6 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() });
        // _blackTexture (the pre-pass's own fog texture, a skipped reflection)
        let black = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("black"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let probe_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("trilinear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let linear_clamp = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("bilinear clamp"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        // Noise3DTexturesGenerator's global _CutoutTex
        let cutout = {
            let n = crate::objects::noise::SIZE as u32;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("_CutoutTex"),
                size: wgpu::Extent3d { width: n, height: n, depth_or_array_layers: n },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                tex.as_image_copy(),
                &crate::objects::noise::cutout_volume(),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n), rows_per_image: Some(n) },
                tex.size(),
            );
            tex.create_view(&Default::default())
        };
        let repeat_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bilinear repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (blue_noise, noise_size) = post::blue_noise(device, queue);
        let line_mask = post::line_mask(device, queue);
        // the browser compiles the startup pipelines asynchronously: stand-ins until `finish_startup`; natively they
        // compile on worker threads
        let async_pipelines = crate::async_pipelines::AsyncPipelines::new(device);
        if let Some(a) = &async_pipelines {
            a.prime(true);
        }
        let objects_layout = &frame_layouts[V_OBJECTS];
        let post_and_fogs = || {
            let post = PostPipelines::new(device, bloom_format, format);
            let fog_main = FogChain::new(device, &post, FOG_SIZE, false, 1000.0, false, &blue_noise);
            let fog_mirror = FogChain::new(device, &post, MIRROR_FOG_SIZE, true, 1000.0, false, &blue_noise);
            (post, fog_main, fog_mirror)
        };
        let objects_of = || crate::objects::ObjectRenderer::new(device, queue, SCENE_FORMAT, depth_format, samples, SOFT_DEPTH_FORMAT, objects_layout);
        #[cfg(not(target_arch = "wasm32"))]
        let ((post, fog_main, fog_mirror), objects, stencil_ref_pipeline) = std::thread::scope(|s| {
            let objects = s.spawn(objects_of);
            let stencil = s.spawn(|| stencil_ref_pipeline(device, depth_format, samples));
            let pf = post_and_fogs();
            (pf, objects.join().expect("the objects' pipelines"), stencil.join().expect("the stencil pipeline"))
        });
        #[cfg(target_arch = "wasm32")]
        let ((post, fog_main, fog_mirror), objects, stencil_ref_pipeline) = (post_and_fogs(), objects_of(), stencil_ref_pipeline(device, depth_format, samples));
        // the reflection shares the frame's formats and sample count (the objects draw it with the same pipelines)
        let mirror_targets = MirrorTargets::new(device, crate::graphics::MirrorQuality::High.mono_size(), samples, depth_format);
        let sky_params = device.create_buffer(&wgpu::BufferDescriptor { label: Some("sky params"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        if let Some(a) = &async_pipelines {
            a.prime(false);
        }
        Renderer {
            startup_pending: async_pipelines.is_some(),
            async_pipelines,
            stats_draws: 0,
            warmed: std::collections::HashSet::new(),
            sky_warmed: false,
            objects_warmed: false,
            warm_pending: false,
            env_ready: false,
            spectrum: [[0.0; 4]; 16],
            particle_harness: false,
            particle_seed: 0x2545_f491,
            dummy_particles: device.create_buffer(&wgpu::BufferDescriptor { label: Some("no particles"), size: 512, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }),
            dummy_depth: attachment(device, "no soft depth", 1, 1, SOFT_DEPTH_FORMAT, 1, true),
            soft_on: false,
            objects,
            overlay: crate::overlay::Overlay::default(),
            vivify: None,
            custom: [None, None, None],
            ext: None,
            ext_game: Default::default(),
            ext_eye: bsr_ext::Eye::Hmd,
            black_cube,
            black,
            probe_sampler,
            linear_clamp,
            cutout,
            repeat_linear,
            blue_noise,
            noise_size,
            line_mask,
            debug_probe_bake: None,
            format,
            stencil_ref_pipeline,
            depth_format,
            bloom_format,
            camera: Camera::default(),
            random_value: None,
            anim_clock: crate::legacy_anim::AnimClock::default(),
            mirror_quality: crate::graphics::MirrorQuality::High,
            post_process: true,
            hidden_env_parts: HashMap::new(),
            samples: samples,
            side_views: crate::side_views::SideViews::default(),
            cinema: Default::default(),
            backdrop: None,
            shader_clock_offset: 0.0,
            frame_layouts,
            material_layout,
            pipeline_layouts,
            frame_uniforms,
            scene_uniforms,
            frame_groups: Vec::new(),
            modules: HashMap::new(),
            pipeline_cache: HashMap::new(),
            pipeline_ids: HashMap::new(),
            primed: std::collections::HashSet::new(),
            env_primed: false,
            classic_objects_pending: false,
            env_pipelines: Vec::new(),
            targets: None,
            target_pool: Vec::new(),
            target_pool_limit: 0,
            post,
            fog_main,
            fog_mirror,
            mirror_targets,
            sky_params,
            sky_group: None,
            sky_pipelines: None,
            bundles: None,
            direct_draws: false,
            background: None,
            background_tint: None,
            scheme: None,
            fog_params: [0.0, 0.0, -300.0, 10.0],
            env_fog: [0.0, 0.0, -300.0, 10.0],
            env_exposure: (1000.0, false),
            env: None,
            pack_tables: None,
            rng: 0x9e37_79b9,
        }
    }

    fn pipeline(&mut self, device: &wgpu::Device, key: &PipelineKey) -> Result<wgpu::RenderPipeline, String> {
        if let Some(p) = self.pipeline_cache.get(key) {
            return Ok(p.clone());
        }
        let shared_key = format!("{:016x}:{}:{:?}:{:?}", crate::shared_assets::hash(key), self.samples, self.bloom_format, self.depth_format);
        if let Some(p) = crate::shared_assets::pipeline(device, &shared_key) {
            self.pipeline_cache.insert(key.clone(), p.clone());
            return Ok(p);
        }
        // a primed key: the call below returns its asynchronously compiled pipeline
        self.primed.remove(key);
        let pipeline = self.create_pipeline(device, key)?;
        crate::shared_assets::store_pipeline(device, shared_key, pipeline.clone());
        self.pipeline_cache.insert(key.clone(), pipeline.clone());
        Ok(pipeline)
    }

    /// Whether the startup pipelines are real: in the browser they are stand-ins until every started compile resolved,
    /// then created again (each call takes its compiled pipeline).
    fn finish_startup(&mut self, device: &wgpu::Device) -> bool {
        if !self.startup_pending {
            return true;
        }
        if let Some(a) = &self.async_pipelines {
            if a.pending() > 0 {
                return false;
            }
            let failures = a.take_failures();
            if !failures.is_empty() {
                log::warn!("asynchronous pipeline compiles failed (created synchronously): {failures}");
            }
        }
        self.post.recreate(device);
        self.objects.recreate_pipelines(device);
        self.stencil_ref_pipeline = stencil_ref_pipeline(device, self.depth_format, self.samples);
        self.startup_pending = false;
        true
    }

    /// 1 or 4 (the reflection takes the same). A change creates every main-pass and reflection pipeline again,
    /// synchronously.
    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        let samples = if samples >= 4 { 4 } else { 1 };
        if samples == self.samples {
            return;
        }
        self.samples = samples;
        // the pre-pass and soft-depth pipelines are single-sampled
        self.pipeline_cache.retain(|k, _| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.primed.retain(|k| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.warmed.retain(|k| !matches!(k.pass, PassKind::Main | PassKind::Mirror));
        self.sky_pipelines = None;
        self.sky_warmed = false;
        self.objects.set_samples(device, samples);
        self.objects_warmed = false;
        if let Some(x) = &mut self.ext {
            x.set_samples(device, samples);
        }
        self.stencil_ref_pipeline = stencil_ref_pipeline(device, self.depth_format, samples);
        self.mirror_targets = MirrorTargets::new(device, self.mirror_targets.size, samples, self.depth_format);
        // targets at the next render; an environment still loading creates its pipelines in step_env
        self.targets = None;
        if self.env_ready {
            self.env_pipelines.clear();
            if let Err(e) = self.build_pipelines(device).and_then(|()| self.ensure_sky_pipelines(device)) {
                log::error!("pipelines: {e}");
            }
            self.rebuild_frame_groups(device);
            self.warm_pending = true;
        }
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    pub fn async_pipelines(&self) -> Option<&crate::async_pipelines::AsyncPipelines> {
        self.async_pipelines.as_ref()
    }

    /// MainEffectContainer.PostProcessEnabled: the composite and the objects at once, the environment at the next
    /// `bind_light_show`.
    pub fn set_post_process(&mut self, on: bool) {
        self.post_process = on;
        self.objects.post_process_enabled = on;
    }

    /// Starts the asynchronous compile of every key not created or started yet (the priming calls' handles are dropped
    /// stand-ins); their `pipeline` calls later take the compiled pipelines.
    fn prime_pipelines(&mut self, device: &wgpu::Device, keys: &[PipelineKey]) -> Result<(), String> {
        let Some(a) = self.async_pipelines.take() else { return Ok(()) };
        let mut result = Ok(());
        for key in keys {
            if self.pipeline_cache.contains_key(key) || self.primed.contains(key) {
                continue;
            }
            a.prime(true);
            let made = self.create_pipeline(device, key);
            a.prime(false);
            match made {
                Ok(_stand_in) => {
                    self.primed.insert(key.clone());
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.async_pipelines = Some(a);
        result
    }

    /// The label carries the key's id, the same in every call for that key.
    fn create_pipeline(&mut self, device: &wgpu::Device, key: &PipelineKey) -> Result<wgpu::RenderPipeline, String> {
        let id = self.prepare_pipeline(device, key)?;
        Ok(self.pipeline_context().build(device, key, id))
    }

    /// The key's label id, and its shader module created once per family and defines.
    fn prepare_pipeline(&mut self, device: &wgpu::Device, key: &PipelineKey) -> Result<u32, String> {
        let next = self.pipeline_ids.len() as u32;
        let id = *self.pipeline_ids.entry(key.clone()).or_insert(next);
        let (_, mod_key, defines) = pipeline_blend(key);
        if !self.modules.contains_key(&mod_key) {
            let src = key.family.wgsl(&defines).map_err(|e| format!("{:?} {:?}: {e}", key.family, defines))?;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&format!("{:?}", key.family)), source: wgpu::ShaderSource::Wgsl(src.into()) });
            self.modules.insert(mod_key, module);
        }
        Ok(id)
    }

    fn pipeline_context(&self) -> PipelineContext<'_> {
        PipelineContext { modules: &self.modules, layouts: &self.pipeline_layouts, samples: self.samples, bloom_format: self.bloom_format, depth_format: self.depth_format }
    }

    /// Every pipeline of `keys` not created yet, compiled on worker threads and cached.
    #[cfg(not(target_arch = "wasm32"))]
    fn create_pipelines_parallel(&mut self, device: &wgpu::Device, keys: &[PipelineKey]) -> Result<usize, String> {
        let mut todo: Vec<(PipelineKey, u32)> = Vec::new();
        for key in keys {
            if self.pipeline_cache.contains_key(key) || todo.iter().any(|(k, _)| k == key) {
                continue;
            }
            let id = self.prepare_pipeline(device, key)?;
            todo.push((key.clone(), id));
        }
        let ctx = self.pipeline_context();
        let made = crate::post::par_map(&todo, |(key, id)| ctx.build(device, key, *id));
        let n = made.len();
        for ((key, _), p) in todo.into_iter().zip(made) {
            self.pipeline_cache.insert(key, p);
        }
        Ok(n)
    }
}

/// The blend, the module's key and the defines: the 8-bit targets fold destination-independent blends
/// (material::gpu_blend); the float pre-pass keeps its blends (the blend unit's round-toward-zero stores).
fn pipeline_blend(key: &PipelineKey) -> (Option<wgpu::BlendState>, (Family, Vec<String>), BTreeSet<String>) {
    let (blend, fold) = match key.pass {
        PassKind::Main | PassKind::Mirror => crate::material::gpu_blend(key.family, &key.state),
        PassKind::Prepass | PassKind::SoftDepth => (key.state.blend, None),
    };
    let mut defines = key.defines.clone();
    defines.extend(fold.map(str::to_string));
    let mod_key = (key.family, defines.iter().cloned().collect::<Vec<_>>());
    (blend, mod_key, defines)
}

/// What a pipeline's descriptor reads of the renderer (shared with worker threads).
struct PipelineContext<'a> {
    modules: &'a HashMap<(Family, Vec<String>), wgpu::ShaderModule>,
    layouts: &'a [wgpu::PipelineLayout],
    samples: u32,
    bloom_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
}

impl PipelineContext<'_> {
    fn build(&self, device: &wgpu::Device, key: &PipelineKey, _id: u32) -> wgpu::RenderPipeline {
        let (blend, mod_key, _) = pipeline_blend(key);
        let module = &self.modules[&mod_key];
        let s = key.state;
        let stencil = match s.stencil {
            Some(st) => {
                let face = wgpu::StencilFaceState { compare: st.compare, fail_op: st.fail, depth_fail_op: st.depth_fail, pass_op: st.pass };
                wgpu::StencilState { front: face, back: face, read_mask: st.read_mask, write_mask: st.write_mask }
            }
            None => wgpu::StencilState::default(),
        };
        let (color_format, samples, depth) = match key.pass {
            PassKind::Main | PassKind::Mirror => (SCENE_FORMAT, self.samples, true),
            PassKind::Prepass => (self.bloom_format, 1, false),
            PassKind::SoftDepth => (SCENE_FORMAT, 1, true),
        };
        let soft_depth = key.pass == PassKind::SoftDepth;
        let depth_format = if soft_depth { SOFT_DEPTH_FORMAT } else { self.depth_format };
        // the light buffer has no alpha: blends that read the destination alpha see 1
        let buffers: &[Option<wgpu::VertexBufferLayout>] = if key.family.vertex_buffer() { &[Some(VERTEX_LAYOUT)] } else { &[] };
        let color_targets = [Some(wgpu::ColorTargetState { format: color_format, blend, write_mask: if s.color_write { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() } })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            // a primed descriptor is found again by its label: it names the sample count too
            label: Some(&format!("{:?} {:?} {:?} x{samples} #{:016x} {:?} {:?}", key.family, key.defines, key.pass, crate::shared_assets::hash(key), self.bloom_format, self.depth_format)),
            layout: Some(&self.layouts[frame_variant(key.family.frame_bindings())]),
            vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers },
            // D3D clockwise front faces; the mirrored view flips the winding and GL.invertCulling flips it back
            primitive: wgpu::PrimitiveState {
                front_face: if key.pass == PassKind::Mirror { wgpu::FrontFace::Ccw } else { wgpu::FrontFace::Cw },
                cull_mode: s.cull,
                ..Default::default()
            },
            depth_stencil: depth.then(|| wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(s.depth_write),
                depth_compare: Some(s.depth_compare),
                stencil,
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            // the soft-depth pass writes depth only through an empty fs_none: Safari rejects a pipeline without a
            // fragment stage in a render bundle
            fragment: Some(if soft_depth {
                wgpu::FragmentState { module, entry_point: Some("fs_none"), compilation_options: Default::default(), targets: &[] }
            } else {
                wgpu::FragmentState { module, entry_point: Some(key.family.fragment_entry(&key.defines)), compilation_options: Default::default(), targets: &color_targets }
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl Renderer {
    /// Replaces the environment with a `.bsenv` pack, all at once.
    pub fn load_env(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> Result<EnvStats, String> {
        // one blocking call: no asynchronous compiles (their promises resolve only when the page's task ends)
        let async_pipelines = self.async_pipelines.take();
        // startup pipelines still compiling: created synchronously now
        self.finish_startup(device);
        let result = self.begin_env(device, queue, bytes).and_then(|()| loop {
            if let Some(stats) = self.step_env(device, queue, usize::MAX)? {
                break Ok(stats);
            }
        });
        self.async_pipelines = async_pipelines;
        result
    }

    /// Starts replacing the environment, for loading across frames: builds the scene; `step_env` then creates the
    /// pipelines and finishes (frames draw nothing meanwhile). Bind a light show only once `step_env` returned the stats.
    pub fn begin_env(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> Result<(), String> {
        let pack = bsr_pack::Pack::read(bytes).map_err(|e| e.to_string())?;
        self.begin_env_pack(device, queue, pack)
    }

    /// `begin_env` on a parsed pack, whose tables the renderer keeps (`env_tables`). The pack may still be arriving
    /// (`Pack::read_partial`): the rest of its levels come through `env_texels`, and `step_env` finishes only once every
    /// level is written.
    pub fn begin_env_pack(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mut pack: bsr_pack::Pack<'_>) -> Result<(), String> {
        let mut env = EnvScene::load(device, queue, &mut pack, &self.material_layout, self.camera.position);
        let mut texels = crate::env::TexelUpload::default();
        let texels_next = env.upload_texels(device, queue, &mut texels, pack.texels, 0);
        let light_id_table = pack.env_data.get_mut("lightIdTable").map(serde_json::Value::take);
        self.pack_tables = Some(PackTables { nodes: pack.nodes, meshes: pack.meshes, materials: pack.materials, light_id_table, texels, texels_next });
        env.setup_particles(device, self.particle_harness, self.particle_seed);
        // BloomFogEnvironmentParams (lighting.json fog) and the fog chains' auto exposure
        let fog = &env.lighting["fog"];
        let g = |k: &str, d: f64| fog[k].as_f64().unwrap_or(d) as f32;
        self.fog_params = if fog.is_object() { [g("attenuation", 0.0), g("offset", 0.0), g("heightFogStartY", -300.0), g("heightFogHeight", 10.0)] } else { [0.0, 0.0, -300.0, 10.0] };
        self.env_fog = self.fog_params;
        let limit = g("autoExposureLimit", 1000.0);
        let legacy = fog["legacyAutoExposure"].as_bool().unwrap_or(false);
        self.env_exposure = (limit, legacy);
        self.fog_main = FogChain::new(device, &self.post, FOG_SIZE, false, limit, legacy, &self.blue_noise);
        self.fog_mirror = FogChain::new(device, &self.post, MIRROR_FOG_SIZE, true, limit, legacy, &self.blue_noise);
        self.background = parse_background(&env.lighting);
        if let Some(bg) = &mut self.background {
            bg.node_index = bg.node.as_deref().and_then(|p| env.find_path(p));
        }
        self.objects.set_beat_effect_environment(&env.lighting);
        self.objects.set_floor_tiles(env.floor_tile_params());
        // with asynchronous compiles the classic style's pipelines start with the environment's and are set with them
        let classic = env.lighting["objectStyle"].as_str() == Some("classic");
        self.classic_objects_pending = false;
        match self.async_pipelines.take() {
            Some(a) if classic => {
                self.objects.set_classic(device, false);
                a.prime(true);
                self.objects.prime_classic(device);
                a.prime(false);
                self.classic_objects_pending = true;
                self.async_pipelines = Some(a);
            }
            a => {
                self.async_pipelines = a;
                self.objects.set_classic(device, classic);
            }
        }
        self.background_tint = None;
        self.scheme = bsr_game::lights::LightColorScheme::from_lighting(&env.lighting["colorScheme"]);
        // the AudioLink stand-in's theme colours
        if let (Some(v), Some(s)) = (self.vivify.as_mut(), self.scheme.as_ref()) {
            v.set_audio_link_scheme(s);
        }
        self.env = Some(env);
        self.env_pipelines.clear();
        self.bundles = None;
        self.env_ready = false;
        self.env_primed = false;
        // the sky and the frame bind groups now: the steps' warm-up draws through them
        self.build_sky(device, queue)?;
        if self.async_pipelines.is_none() {
            self.ensure_sky_pipelines(device)?;
        }
        if let Some(env) = &mut self.env {
            env.upload(queue);
        }
        self.write_scene(queue);
        self.rebuild_frame_groups(device);
        Ok(())
    }

    /// More of a partial pack's texel section, from section offset `base` (at most the offset the previous call
    /// returned). Returns the offset of the first level still to write, None once every level is written.
    pub fn env_texels(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, texels: &[u8], base: u64) -> Result<Option<u64>, String> {
        let (Some(env), Some(t)) = (&self.env, &mut self.pack_tables) else { return Err("no environment loading".into()) };
        if t.texels_next.is_some() {
            t.texels_next = env.upload_texels(device, queue, &mut t.texels, texels, base);
        }
        Ok(t.texels_next)
    }

    /// The loaded environment's tables for `LightShow::from_tables`.
    pub fn env_tables(&self) -> Option<bsr_game::lights::EnvTables<'_>> {
        let (env, t) = (self.env.as_ref()?, self.pack_tables.as_ref()?);
        Some(bsr_game::lights::EnvTables { nodes: &t.nodes, extras: Some(env.extras()), meshes: &t.meshes, materials: &t.materials, lighting: &env.lighting, light_id_table: t.light_id_table.as_ref() })
    }

    /// Continues `begin_env`: creates and warms up to `max_pipelines` new pipelines; after the last, the draw bundles.
    /// Returns the stats once the environment draws (None: call again next frame).
    pub fn step_env(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, max_pipelines: usize) -> Result<Option<EnvStats>, String> {
        let Some(env) = &self.env else { return Err("no environment loading".into()) };
        if self.env_ready {
            return Ok(Some(env.stats));
        }
        let mut max_pipelines = max_pipelines;
        if self.async_pipelines.is_some() {
            // every pipeline starts compiling in the first step; the steps wait until all resolved, then create them
            if !self.env_primed {
                let mut keys = env.pipelines.clone();
                keys.extend(self.sky_keys());
                let before = self.primed.len();
                self.prime_pipelines(device, &keys)?;
                self.env_primed = true;
                let started = self.primed.len() - before;
                if let Some(env) = &mut self.env {
                    env.stats.async_compiles = started;
                }
            }
            let a = self.async_pipelines.as_ref().unwrap();
            let failures = a.take_failures();
            if !failures.is_empty() {
                log::warn!("asynchronous pipeline compiles failed (created synchronously): {failures}");
            }
            if a.pending() > 0 || !self.finish_startup(device) {
                return Ok(None);
            }
            self.ensure_sky_pipelines(device)?;
            if std::mem::take(&mut self.classic_objects_pending) {
                self.objects.set_classic(device, true);
            }
            max_pipelines = usize::MAX;
        }
        // a pack still streaming in waits for its last level
        if self.pack_tables.as_ref().is_none_or(|t| t.texels_next.is_some()) {
            return Ok(None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.async_pipelines.is_none() && !self.env_primed {
            let mut keys = self.env.as_ref().map(|e| e.pipelines.clone()).unwrap_or_default();
            keys.extend(self.sky_keys());
            self.create_pipelines_parallel(device, &keys)?;
            self.env_primed = true;
        }
        let done = self.build_pipelines_step(device, max_pipelines)?;
        self.warm_up(device, queue);
        if !done {
            return Ok(None);
        }
        self.rebuild_bundles(device);
        self.env_ready = true;
        let modules = self.modules.len();
        let env = self.env.as_mut().unwrap();
        env.stats.shader_modules = modules;
        Ok(Some(env.stats))
    }

    pub fn env_ready(&self) -> bool {
        self.env.is_some() && self.env_ready
    }

    /// The browser compiles a pipeline at its first draw (up to a second's stall in Chrome mid-song): one throwaway draw
    /// with every pipeline not warmed yet into small targets of the passes' formats.
    fn warm_up(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.frame_groups.is_empty() {
            return;
        }
        let Some(env) = &self.env else { return };
        let (mut main, mut pre, mut soft) = (Vec::new(), Vec::new(), Vec::new());
        for (i, k) in env.pipelines.iter().enumerate().take(self.env_pipelines.len()) {
            if !self.warmed.contains(k) {
                match k.pass {
                    PassKind::Prepass => pre.push(i),
                    PassKind::SoftDepth => soft.push(i),
                    _ => main.push(i),
                }
            }
        }
        let Some(sky_group) = &self.sky_group else { return };
        let sky = !self.sky_warmed && self.sky_pipelines.is_some();
        let objects = !self.objects_warmed && self.objects.ready();
        if main.is_empty() && pre.is_empty() && soft.is_empty() && !sky && !objects {
            return;
        }
        let tex = |label: &str, format: wgpu::TextureFormat, samples: u32| attachment(device, label, 8, 8, format, samples, false);
        let color = tex("warm-up color", SCENE_FORMAT, self.samples);
        let depth = tex("warm-up depth", self.depth_format, self.samples);
        let bloom = tex("warm-up bloom", self.bloom_format, 1);
        let grab_view = attachment(device, "warm-up grab", 1, 1, SCENE_FORMAT, 1, true);
        let grab = self.objects.grab_group_for(device, &grab_view);
        let variants = env_variants(env);
        let sky_variant = frame_variant(Family::Sky.frame_bindings());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("pipeline warm-up") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &color, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                }),
                ..Default::default()
            });
            env.warm_up(&mut pass, &self.env_pipelines, &main, sky_group, &self.frame_groups[F_MAIN], &variants);
            if let (true, Some((_, sky_main, sky_mirror))) = (sky, &self.sky_pipelines) {
                pass.set_bind_group(0, &self.frame_groups[F_MAIN][sky_variant], &[]);
                pass.set_bind_group(1, sky_group, &[]);
                for p in [sky_main, sky_mirror] {
                    pass.set_pipeline(p);
                    pass.draw(0..3, 0..1);
                }
            }
            if objects {
                pass.set_bind_group(0, &self.frame_groups[F_MAIN][V_OBJECTS], &[]);
                self.objects.warm_up(&mut pass, &grab);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up pre-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &bloom, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard } })],
                ..Default::default()
            });
            env.warm_up(&mut pass, &self.env_pipelines, &pre, sky_group, &self.frame_groups[F_PRE], &variants);
            if let (true, Some((sky_gradient, _, _))) = (sky, &self.sky_pipelines) {
                pass.set_bind_group(0, &self.frame_groups[F_PRE][sky_variant], &[]);
                pass.set_bind_group(1, sky_group, &[]);
                pass.set_pipeline(sky_gradient);
                pass.draw(0..3, 0..1);
            }
        }
        if !soft.is_empty() || objects {
            let depth = tex("warm-up soft depth", SOFT_DEPTH_FORMAT, 1);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up soft depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
                ..Default::default()
            });
            env.warm_up(&mut pass, &self.env_pipelines, &soft, sky_group, &self.frame_groups[G_SOFT], &variants);
            if objects {
                pass.set_bind_group(0, &self.frame_groups[G_SOFT][V_OBJECTS], &[]);
                self.objects.warm_up_soft(&mut pass);
            }
        }
        queue.submit(Some(encoder.finish()));
        for &i in main.iter().chain(&pre).chain(&soft) {
            self.warmed.insert(env.pipelines[i].clone());
        }
        self.sky_warmed |= sky;
        self.objects_warmed |= objects;
    }

    fn build_pipelines(&mut self, device: &wgpu::Device) -> Result<(), String> {
        self.build_pipelines_step(device, usize::MAX).map(|_| ())
    }

    /// The scene's pipelines past `env_pipelines` (the scene only appends keys), at most `max_new` not cached; true when
    /// every one exists.
    fn build_pipelines_step(&mut self, device: &wgpu::Device, max_new: usize) -> Result<bool, String> {
        let Some(env) = self.env.take() else { return Ok(true) };
        let mut created = 0;
        let mut err = None;
        while self.env_pipelines.len() < env.pipelines.len() {
            let key = &env.pipelines[self.env_pipelines.len()];
            let cached = self.pipeline_cache.contains_key(key);
            if !cached && created >= max_new {
                break;
            }
            match self.pipeline(device, key) {
                Ok(p) => self.env_pipelines.push(p),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
            created += usize::from(!cached);
        }
        let done = self.env_pipelines.len() == env.pipelines.len();
        self.env = Some(env);
        match err {
            Some(e) => Err(e),
            None => Ok(done),
        }
    }

    /// The background's gradient texture (with the scheme's FromColorScheme stops) and the sky pipelines.
    fn build_sky(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let elements: Vec<([f32; 4], f32, f32)> = match &self.background {
            Some(bg) => bg
                .elements
                .iter()
                .enumerate()
                .map(|(i, &(c, t, e))| match bg.overrides.get(i) {
                    // BloomPrePassBackgroundColorsGradientFromColorSchemeColors: environmentColor{0,1}[Boost] x intensity
                    // (the boost getters fall back to the normal colors), alpha kept
                    Some(&(true, which, k, _)) => {
                        let base = self.scheme.as_ref().map_or([0.0; 4], |s| match which {
                            1 => s.color1,
                            2 => if s.supports_boost { s.color0_boost } else { s.color0 },
                            3 => if s.supports_boost { s.color1_boost } else { s.color1 },
                            _ => s.color0,
                        });
                        ([base[0] * k, base[1] * k, base[2] * k, c[3]], t, e)
                    }
                    // SetColorsToElements copies every element's color, a non-scheme one's own serialized color too
                    Some(&(false, _, _, Some(own))) => (own, t, e),
                    _ => (c, t, e),
                })
                .collect(),
            None => Vec::new(),
        };
        let gradient = post::gradient_texture(device, queue, &elements);
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: self.sky_params.as_entire_binding() }];
        let sampler = self.linear_clamp.clone();
        for s in 0..TEXTURE_SLOTS {
            entries.push(wgpu::BindGroupEntry { binding: 1 + 2 * s, resource: wgpu::BindingResource::TextureView(if s == 0 { &gradient } else { &self.black }) });
            entries.push(wgpu::BindGroupEntry { binding: 2 + 2 * s, resource: wgpu::BindingResource::Sampler(&sampler) });
        }
        self.sky_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("sky"), layout: &self.material_layout, entries: &entries }));
        Ok(())
    }

    /// The pre-pass gradient (additive), the BloomSkyboxQuad of the main pass and of the reflection (ZTest LEqual, no
    /// ZWrite, no culling).
    fn sky_keys(&self) -> [PipelineKey; 3] {
        let none = BTreeSet::new();
        let skybox: BTreeSet<String> = ["SKY_BOX".to_string()].into_iter().collect();
        let mut sky_quad = RenderState::OPAQUE;
        sky_quad.depth_write = false;
        sky_quad.depth_compare = wgpu::CompareFunction::GreaterEqual;
        sky_quad.cull = None;
        [
            PipelineKey { family: Family::Sky, defines: none, state: RenderState::additive(wgpu::BlendOperation::Add), pass: PassKind::Prepass },
            PipelineKey { family: Family::Sky, defines: skybox.clone(), state: sky_quad, pass: PassKind::Main },
            PipelineKey { family: Family::Sky, defines: skybox, state: sky_quad, pass: PassKind::Mirror },
        ]
    }

    /// Kept across environments.
    fn ensure_sky_pipelines(&mut self, device: &wgpu::Device) -> Result<(), String> {
        if self.sky_pipelines.is_none() {
            let [gradient_after, main, mirror] = self.sky_keys();
            let gradient_after = self.pipeline(device, &gradient_after)?;
            let main = self.pipeline(device, &main)?;
            let mirror = self.pipeline(device, &mirror)?;
            self.sky_pipelines = Some((gradient_after, main, mirror));
        }
        Ok(())
    }

    /// The light show's resolved scheme, which the background's FromColorScheme stops resolve against.
    pub fn set_color_scheme(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scheme: &bsr_game::lights::LightColorScheme) {
        self.scheme = Some(scheme.clone());
        if let Some(v) = self.vivify.as_mut() {
            v.set_audio_link_scheme(scheme);
        }
        let _ = self.build_sky(device, queue);
        self.rebuild_bundles(device);
    }

    /// The FireEffects' element color streams and the song's length: call after `bind_light_show`.
    pub fn set_fire_events(&mut self, events: &[(i32, Vec<bsr_game::lights::FireColorEvent>)], song_end: f32) {
        if let Some(env) = &mut self.env {
            env.set_fire_events(events, song_end);
        }
    }

    /// The legacy Animations' clock (a pcref shot sets the run's offsets, clone lag and fixed random).
    pub fn set_anim_clock(&mut self, clock: crate::legacy_anim::AnimClock) {
        if let Some(env) = &mut self.env {
            env.legacy.clock = clock.clone();
        }
        self.anim_clock = clock;
    }

    /// The basic event type whose first event would pick the video screen's clip (None: no screen). A map without such
    /// an event shows its cover.
    pub fn video_event_type(&self) -> Option<i32> {
        self.env.as_ref().and_then(|e| e.video_event_type())
    }

    /// The map's cover on the video screen (VideoProjectionEffect without a video event): RGBA8 as stored (rows top
    /// first), width, height; None clears it. Call after the environment is loaded; a later light-show bind keeps it.
    pub fn set_video_cover(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: Option<(&[u8], u32, u32)>) {
        if let Some(env) = &mut self.env {
            env.set_video_cover(device, queue, image);
        }
    }

    /// BasicSpectrogramData.ProcessedSamples (64 bands in 0..1; missing bands are 0). Call once per frame before `render`.
    pub fn set_spectrum(&mut self, queue: &wgpu::Queue, bands: &[f32]) {
        let mut s = [[0.0f32; 4]; 16];
        for (i, v) in bands.iter().take(64).enumerate() {
            s[i / 4][i % 4] = *v;
        }
        self.spectrum = s;
        if let Some(env) = &mut self.env {
            // the spectrogram rows' property blocks follow with the next light frame
            env.set_spectrum(bands);
            queue.write_buffer(&self.scene_uniforms, std::mem::offset_of!(SceneUniforms, spectrum) as u64, bytemuck::cast_slice(&s));
        }
    }

    fn write_scene(&self, queue: &wgpu::Queue) {
        let Some(env) = &self.env else { return };
        let mut scene = env.scene;
        scene.spectrum = self.spectrum;
        if let Some(v) = self.debug_probe_bake {
            scene.probe_bake = [[v; 4]; 6];
        }
        // Theater's screen light in the first LightManager slot the light show leaves free
        if let (Some(l), false) = (self.cinema.light(), env.part_is_hidden("lighting")) {
            if let Some(k) = (0..5).find(|&k| !env.dir_used[k]) {
                scene.dir_direction[k] = [l.direction.x, l.direction.y, l.direction.z, 0.0];
                scene.dir_color[k] = [l.color[0], l.color[1], l.color[2], 1.0];
                scene.dir_pos_radius[k] = [l.position.x, l.position.y, l.position.z, l.radius];
            }
        }
        // _ColorsArray only as far as the environment's arrays reach
        let used = std::mem::offset_of!(SceneUniforms, color_arrays) + env.color_array_used() * 16;
        queue.write_buffer(&self.scene_uniforms, 0, &bytemuck::bytes_of(&scene)[..used]);
    }

    fn rebuild_frame_groups(&mut self, device: &wgpu::Device) {
        let Some(env) = &self.env else { return };
        let probe1 = env.probe_views[0].as_ref().unwrap_or(&self.black_cube);
        let probe2 = env.probe_views[1].as_ref().unwrap_or(&self.black_cube);
        let lightmap1 = env.lightmap_views[0].as_ref().unwrap_or(&self.black);
        let lightmap2 = env.lightmap_views[1].as_ref().unwrap_or(&self.black);
        let (pbuf, phead) = match &env.particles {
            Some(p) => (&p.buffer, p.head_bytes),
            None => (&self.dummy_particles, 256),
        };
        let main_soft = self.targets.as_ref().map_or(&self.dummy_depth, |t| &t.soft_depth);
        // a slot's group in every binding set's layout
        let make = |slot: usize, fog: &wgpu::TextureView, reflection: &wgpu::TextureView, soft: &wgpu::TextureView| -> Vec<wgpu::BindGroup> {
            let all = [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.frame_uniforms, offset: slot as u64 * FRAME_STRIDE, size: wgpu::BufferSize::new(std::mem::size_of::<FrameUniforms>() as u64) }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: env.draw_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.scene_uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(probe1) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(probe2) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.probe_sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(fog) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&self.linear_clamp) },
                wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&self.blue_noise) },
                wgpu::BindGroupEntry { binding: 9, resource: env.tube_static_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(reflection) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::TextureView(&self.line_mask) },
                wgpu::BindGroupEntry { binding: 12, resource: env.tube_dyn_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(lightmap1) },
                wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::TextureView(lightmap2) },
                wgpu::BindGroupEntry { binding: 15, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: pbuf, offset: 0, size: wgpu::BufferSize::new(phead) }) },
                wgpu::BindGroupEntry { binding: 16, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: pbuf, offset: phead, size: None }) },
                wgpu::BindGroupEntry { binding: 17, resource: wgpu::BindingResource::TextureView(soft) },
                wgpu::BindGroupEntry { binding: 18, resource: wgpu::BindingResource::TextureView(&self.cutout) },
                wgpu::BindGroupEntry { binding: 19, resource: wgpu::BindingResource::Sampler(&self.repeat_linear) },
            ];
            FRAME_VARIANTS
                .iter()
                .zip(&self.frame_layouts)
                .map(|(&mask, layout)| {
                    let entries: Vec<wgpu::BindGroupEntry> = all.iter().filter(|e| mask & (1 << e.binding) != 0).cloned().collect();
                    device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("frame"), layout, entries: &entries })
                })
                .collect()
        };
        self.frame_groups = vec![
            make(F_MAIN, &self.fog_main.published, &self.mirror_targets.resolved, main_soft),
            make(F_PRE, &self.black, &self.black, &self.dummy_depth),
            make(F_MIRROR, &self.fog_mirror.published, &self.black, &self.dummy_depth),
            make(F_MIRROR_PRE, &self.black, &self.black, &self.dummy_depth),
            make(F_MAIN, &self.black, &self.black, &self.dummy_depth),
            make(F_SIDE, &self.black, &self.black, &self.dummy_depth),
            make(F_CAM, &self.black, &self.black, &self.dummy_depth),
        ];
        self.rebuild_bundles(device);
    }

    fn rebuild_bundles(&mut self, device: &wgpu::Device) {
        let (Some(env), Some(sky), Some(sky_group)) = (&self.env, &self.sky_pipelines, &self.sky_group) else {
            self.bundles = None;
            return;
        };
        if self.env_pipelines.len() < env.pipelines.len() {
            self.bundles = None;
            return;
        }
        let frame_desc = |samples: u32| wgpu::RenderBundleEncoderDescriptor {
            label: Some("env bundle"),
            color_formats: &[Some(SCENE_FORMAT)],
            depth_stencil: Some(wgpu::RenderBundleDepthStencil { format: self.depth_format, depth_read_only: false, stencil_read_only: false }),
            sample_count: samples,
            multiview: None,
        };
        let pre_desc = wgpu::RenderBundleEncoderDescriptor { label: Some("pre-pass bundle"), color_formats: &[Some(self.bloom_format)], depth_stencil: None, sample_count: 1, multiview: None };
        let variants = env_variants(env);
        if self.direct_draws {
            self.bundles = Some(Bundles { variants, soft: !env.soft_depth.is_empty(), side: self.side_views.any(), rec: None });
            return;
        }
        let sky_variant = frame_variant(Family::Sky.frame_bindings());
        // one bundle per stencil-reference run; `sky_pipeline`: the BloomSkyboxQuad first
        let record = |list: &[crate::env::Draw], frame: &[wgpu::BindGroup], samples: u32, sky_pipeline: Option<&wgpu::RenderPipeline>| -> Vec<(u32, wgpu::RenderBundle)> {
            let mut out = Vec::new();
            let mut runs = env.stencil_runs(list);
            if runs.is_empty() {
                runs.push((0, 0..0));
            }
            for (k, (reference, range)) in runs.into_iter().enumerate() {
                let mut b = device.create_render_bundle_encoder(&frame_desc(samples));
                if k == 0 {
                    if let Some(p) = sky_pipeline {
                        b.set_bind_group(0, &frame[sky_variant], &[]);
                        b.set_bind_group(1, sky_group, &[]);
                        b.set_pipeline(p);
                        b.draw(0..3, 0..1);
                    }
                }
                env.encode_into(&mut b, &list[range], &self.env_pipelines, frame, &variants);
                out.push((reference, b.finish(&wgpu::RenderBundleDescriptor { label: Some("env bundle") })));
            }
            out
        };
        // a list's bundles by MAIN_SEGMENTS (the beatmap objects draw between them); `sky_pipeline` opens SKY_QUEUE's
        let segments = |list: &[crate::env::Draw], frame: &[wgpu::BindGroup], sky_pipeline: Option<&wgpu::RenderPipeline>| -> Vec<Vec<(u32, wgpu::RenderBundle)>> {
            MAIN_SEGMENTS
                .iter()
                .map(|&(lo, hi)| {
                    let a = list.partition_point(|d| d.queue < lo);
                    let b = list.partition_point(|d| d.queue < hi);
                    let sky_first = sky_pipeline.filter(|_| lo == SKY_QUEUE);
                    if sky_first.is_some() || b > a {
                        record(&list[a..b], frame, self.samples, sky_first)
                    } else {
                        Vec::new()
                    }
                })
                .collect()
        };
        let main = segments(&env.main, &self.frame_groups[F_MAIN], self.backdrop.is_none().then_some(&sky.1));
        let mirror = segments(&env.mirror, &self.frame_groups[F_MIRROR], Some(&sky.2));
        // the side views: the main lists through the side frame group, no BloomSkyboxQuad
        let side = self.side_views.any().then(|| segments(&env.main, &self.frame_groups[G_SIDE], None));
        let pre = |frame: &[wgpu::BindGroup]| {
            let mut b = device.create_render_bundle_encoder(&pre_desc);
            self.encode_pre(&mut b, frame, &variants);
            b.finish(&wgpu::RenderBundleDescriptor { label: Some("pre-pass") })
        };
        let after = |frame: &[wgpu::BindGroup]| {
            let mut b = device.create_render_bundle_encoder(&pre_desc);
            self.encode_after(&mut b, frame, &variants);
            b.finish(&wgpu::RenderBundleDescriptor { label: Some("after blur") })
        };
        let soft = (!env.soft_depth.is_empty()).then(|| {
            let mut b = device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
                label: Some("soft depth bundle"),
                color_formats: &[],
                depth_stencil: Some(wgpu::RenderBundleDepthStencil { format: SOFT_DEPTH_FORMAT, depth_read_only: false, stencil_read_only: true }),
                sample_count: 1,
                multiview: None,
            });
            self.encode_soft(&mut b, &variants);
            b.finish(&wgpu::RenderBundleDescriptor { label: Some("soft depth") })
        });
        let rec = Recorded {
            soft,
            main,
            mirror,
            pre: pre(&self.frame_groups[F_PRE]),
            mirror_pre: pre(&self.frame_groups[F_MIRROR_PRE]),
            after: after(&self.frame_groups[F_PRE]),
            mirror_after: after(&self.frame_groups[F_MIRROR_PRE]),
            side,
        };
        self.bundles = Some(Bundles { soft: rec.soft.is_some(), side: rec.side.is_some(), rec: Some(rec), variants });
    }

    /// The pre-pass before the blur: RenderAllLights' light types by rendering priority (Add, then Max), the BeforeBlur
    /// gradient, then the BeforeBlur list.
    fn encode_pre<'a, E: wgpu::util::RenderEncoder<'a>>(&'a self, enc: &mut E, frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        let (Some(env), Some(sky), Some(sky_group)) = (&self.env, &self.sky_pipelines, &self.sky_group) else { return };
        enc.set_bind_group(1, Some(sky_group), &[]);
        env.encode_lines_into(enc, &self.env_pipelines, frame, variants);
        if self.background.as_ref().is_some_and(|b| b.exec == 1) {
            enc.set_bind_group(0, Some(&frame[frame_variant(Family::Sky.frame_bindings())]), &[]);
            enc.set_pipeline(&sky.0);
            enc.draw(0..3, 0..1);
        }
        env.encode_into(enc, &env.prepass_before, &self.env_pipelines, frame, variants);
    }

    /// The AfterBlur gradient, then the AfterBlur list.
    fn encode_after<'a, E: wgpu::util::RenderEncoder<'a>>(&'a self, enc: &mut E, frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        let (Some(env), Some(sky), Some(sky_group)) = (&self.env, &self.sky_pipelines, &self.sky_group) else { return };
        if self.background.as_ref().is_some_and(|b| b.exec == 2) {
            enc.set_bind_group(0, Some(&frame[frame_variant(Family::Sky.frame_bindings())]), &[]);
            enc.set_bind_group(1, Some(sky_group), &[]);
            enc.set_pipeline(&sky.0);
            enc.draw(0..3, 0..1);
        }
        env.encode_into(enc, &env.prepass_after, &self.env_pipelines, frame, variants);
    }

    fn encode_soft<'a, E: wgpu::util::RenderEncoder<'a>>(&'a self, enc: &mut E, variants: &[u8]) {
        if let Some(env) = &self.env {
            env.encode_into(enc, &env.soft_depth, &self.env_pipelines, &self.frame_groups[G_SOFT], variants);
        }
    }

    /// Segment `k` of the main view's (`list` 0), the reflection's (1) or a side view's (2) draw list: its bundles, or
    /// the list encoded directly.
    fn draw_segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, list: usize, k: usize) {
        let Some(b) = &self.bundles else { return };
        if let Some(rec) = &b.rec {
            let runs = match list {
                0 => rec.main.get(k),
                1 => rec.mirror.get(k),
                _ => rec.side.as_ref().and_then(|s| s.get(k)),
            };
            if let Some(runs) = runs {
                run_bundles(pass, runs, &self.stencil_ref_pipeline);
            }
            return;
        }
        let (Some(env), Some(sky), Some(sky_group)) = (&self.env, &self.sky_pipelines, &self.sky_group) else { return };
        let (draws, frame, sky_pipeline) = match list {
            0 => (&env.main, &self.frame_groups[F_MAIN], &sky.1),
            1 => (&env.mirror, &self.frame_groups[F_MIRROR], &sky.2),
            _ => (&env.main, &self.frame_groups[G_SIDE], &sky.1),
        };
        let (lo, hi) = MAIN_SEGMENTS[k];
        let sky_quad = match list {
            0 => self.backdrop.is_none(),
            1 => true,
            _ => false,
        };
        if lo == SKY_QUEUE && sky_quad {
            pass.set_bind_group(0, &frame[frame_variant(Family::Sky.frame_bindings())], &[]);
            pass.set_bind_group(1, sky_group, &[]);
            pass.set_pipeline(sky_pipeline);
            pass.draw(0..3, 0..1);
        }
        let a = draws.partition_point(|d| d.queue < lo);
        let e = draws.partition_point(|d| d.queue < hi);
        if e > a {
            env.encode(pass, &draws[a..e], &self.env_pipelines, frame, &b.variants);
        }
    }

    fn draw_soft<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let Some(b) = &self.bundles else { return };
        match &b.rec {
            Some(rec) => {
                if let Some(soft) = &rec.soft {
                    pass.execute_bundles(std::iter::once(soft));
                }
            }
            None => self.encode_soft(pass, &b.variants),
        }
    }

    /// The pre-pass part before the blur or after it, of the main view or the reflection.
    fn draw_prepass<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, mirror: bool, after: bool) {
        let Some(b) = &self.bundles else { return };
        match (&b.rec, after) {
            (Some(rec), false) => pass.execute_bundles(std::iter::once(if mirror { &rec.mirror_pre } else { &rec.pre })),
            (Some(rec), true) => pass.execute_bundles(std::iter::once(if mirror { &rec.mirror_after } else { &rec.after })),
            (None, false) => self.encode_pre(pass, &self.frame_groups[if mirror { F_MIRROR_PRE } else { F_PRE }], &b.variants),
            (None, true) => self.encode_after(pass, &self.frame_groups[if mirror { F_MIRROR_PRE } else { F_PRE }], &b.variants),
        }
    }

    /// The environment's draw lists encoded every frame (true) or replayed from render bundles (false, the default).
    pub fn set_direct_draws(&mut self, device: &wgpu::Device, on: bool) {
        if self.direct_draws != on {
            self.direct_draws = on;
            self.rebuild_bundles(device);
        }
    }

    pub fn direct_draws(&self) -> bool {
        self.direct_draws
    }

    /// Binds a light show to the loaded environment (ring clones, tubes, driven nodes).
    pub fn bind_light_show(&mut self, device: &wgpu::Device, rig: &bsr_game::LightRig) {
        if let Some(env) = &mut self.env {
            env.mirror_quality = self.mirror_quality;
            env.post_process = self.post_process;
            env.set_main_effect(device, self.post_process);
            env.set_hidden_parts(self.hidden_env_parts.get(&env.name).map_or(&[][..], Vec::as_slice));
            self.objects.mirror_layers = self.mirror_quality.reflect_layers();
            env.bind_rig(device, rig);
            env.legacy.clock = self.anim_clock.clone();
        }
        if let Err(e) = self.build_pipelines(device) {
            log::error!("pipelines: {e}");
        }
        self.rebuild_frame_groups(device);
        if let Some(env) = &self.env {
            self.stats_draws = env.stats.draws;
        }
        // pipelines this bind added (normally none) warm up at the next render
        self.warm_pending = true;
    }

    /// Also hands the AssignObjectPrefab skins to the objects renderer, which hides the objects a prefab replaces.
    /// Starts an extension module (None stops it); its name, or why it was refused.
    pub fn set_ext(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bridge: Option<Box<dyn crate::ext::ExtBridge>>) -> Result<String, String> {
        self.ext = None;
        self.objects.ext_on = false;
        self.objects.ext_hide = Default::default();
        if let Some(t) = self.targets.as_mut() {
            t.ext_screen = None;
        }
        let Some(bridge) = bridge else { return Ok(String::new()) };
        let ext = crate::ext::ExtRenderer::new(device, queue, bridge, self.frame_layouts[V_OBJECTS].clone(), SCENE_FORMAT, self.depth_format, self.samples)?;
        let name = ext.name.clone();
        self.ext = Some(ext);
        self.objects.ext_on = true;
        Ok(name)
    }

    /// A message to the extension module outside the frame (a preset, the replay).
    /// The extension module's frame from the objects' last update without a render (bsr-shot's frames before a shot):
    /// the main view from the camera at `width` x `height`. Its draws give way to the next frame's, its work runs at once
    /// (ExtRenderer::advance).
    pub fn ext_advance(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) {
        let (Some(x), Some(mut input)) = (self.ext.as_mut(), self.objects.ext_frame.take()) else { return };
        input.game = self.ext_game;
        input.main_effect = self.post_process;
        let view = self.camera.view();
        let view_proj = self.camera.projection(width as f32 / height.max(1) as f32) * view;
        let layers = ext_camera_layers(self.ext_eye, self.objects.viewer.debris);
        input.views.push(bsr_ext::View { kind: bsr_ext::ViewKind::Main, index: 0, view: view.to_cols_array_2d(), view_proj: view_proj.to_cols_array_2d(), position: self.camera.position.to_array(), size: [width, height], layers, eye: self.ext_eye });
        x.advance(device, queue, input, &self.objects.ext_events);
        self.objects.ext_hide = x.hide();
    }

    pub fn ext_send(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, message: &bsr_ext::Message<'_>) {
        if let Some(x) = &mut self.ext {
            x.send(device, queue, message);
            self.objects.ext_hide = x.hide();
        }
    }

    pub fn set_backdrop(&mut self, backdrop: Option<crate::backdrop::Backdrop>) {
        self.backdrop = backdrop;
        if let Some(env) = &mut self.env {
            env.bundles_dirty = true;
        }
    }

    pub fn set_custom(&mut self, kind: crate::vivify::CustomKind, model: Option<crate::vivify::VivifyRenderer>) {
        self.objects.custom[kind as usize] = model.as_ref().and_then(|v| v.skins.clone());
        self.custom[kind as usize] = model;
    }

    pub fn set_vivify(&mut self, vivify: Option<crate::vivify::VivifyRenderer>) {
        self.objects.vivify = vivify.as_ref().and_then(|v| v.skins.clone());
        self.vivify = vivify;
        // the AudioLink stand-in's theme colours follow the light scheme
        if let (Some(v), Some(s)) = (self.vivify.as_mut(), self.scheme.as_ref()) {
            v.set_audio_link_scheme(s);
        }
    }

    pub fn particles_mut(&mut self) -> Option<&mut bsr_particles::ParticleScene> {
        self.env.as_mut().and_then(|e| e.particles.as_mut()).map(|p| &mut p.scene)
    }

    /// The beatmap-event particle effects (emission gates, event-spawned systems, recolors): call after `load_env`
    /// (seek-pure). `scheme`: the light show's resolved scheme.
    pub fn set_particle_events(&mut self, events: &bsr_particles::BasicEvents, scheme: &bsr_game::lights::LightColorScheme) {
        if let Some(env) = &mut self.env {
            env.set_particle_events(events, &|name| scheme.slot(name));
        }
    }

    /// Diagnostics: (drawn particle systems, particles drawn last frame).
    pub fn particle_stats(&self) -> (usize, u32) {
        self.env.as_ref().and_then(|e| e.particles.as_ref()).map_or((0, 0), |p| (p.draws.len(), p.drawn))
    }

    /// Diagnostics: (render pipelines, shader modules) created so far.
    pub fn pipeline_counts(&self) -> (usize, usize) {
        (self.pipeline_cache.len(), self.modules.len())
    }

    /// Diagnostics: the frame group binds of the main, reflection and pre-pass lists (one per frame layout change, the
    /// bundles' stencil-run splits ignored).
    pub fn frame_binds(&self) -> [usize; 3] {
        let Some(env) = &self.env else { return [0; 3] };
        let variants = env_variants(env);
        let count = |list: &[crate::env::Draw]| {
            let mut cur = u8::MAX;
            list.iter().filter(|d| std::mem::replace(&mut cur, variants[d.pipeline as usize]) != variants[d.pipeline as usize]).count()
        };
        let lines = env.lines_pipelines().map(|p| variants[p as usize]).collect::<std::collections::BTreeSet<_>>().len();
        [count(&env.main), count(&env.mirror), lines + count(&env.prepass_before) + count(&env.prepass_after)]
    }

    /// Diagnostics: this frame's BloomFog parameters (attenuation, offset, height-fog start y, height).
    pub fn fog_params(&self) -> [f32; 4] {
        self.fog_params
    }

    /// Debugging: the main view's pre-pass light buffer and published fog texture of the last frame.
    pub fn read_fog(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> [(u32, u32, Vec<[f32; 3]>); 2] {
        [post::read_bloom(device, queue, &self.fog_main.light, self.bloom_format), post::read_bloom(device, queue, &self.fog_main.published, self.bloom_format)]
    }

    pub fn tube_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], u32, [f32; 4])> {
        self.env.as_ref().map_or(Vec::new(), |e| e.tube_debug())
    }

    pub fn reflection_debug(&self) -> Vec<String> {
        self.env.as_ref().map_or(Vec::new(), |e| e.reflection_debug())
    }

    pub fn debug_set_collisions(&mut self, on: bool) {
        if let Some(e) = self.env.as_mut() {
            e.collisions_enabled = on;
        }
    }

    pub fn collision_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], String)> {
        self.env.as_ref().map_or(Vec::new(), |e| e.collision_debug())
    }

    pub fn node_world(&self, node: u32) -> Option<glam::Mat4> {
        self.env.as_ref().and_then(|e| e.node_world(node))
    }

    /// Hides the scene nodes whose name contains `filter` (before bind_light_show).
    pub fn debug_hide_nodes(&mut self, filter: &str) -> usize {
        self.env.as_mut().map_or(0, |e| e.debug_hide(filter))
    }

    pub fn fire_debug(&self, now: f32) -> Vec<String> {
        self.env.as_ref().map_or(Vec::new(), |e| e.fire_debug(now))
    }

    /// Moves the scene nodes named `name` (before bind_light_show).
    pub fn debug_set_local_position(&mut self, name: &str, p: Vec3) -> usize {
        self.env.as_mut().map_or(0, |e| e.debug_set_local_position(name, p))
    }

    /// The mirror plane (point, up) and whether a Mirror renderer draws this frame.
    pub fn debug_mirror(&self) -> (Option<(Vec3, Vec3)>, bool) {
        self.env.as_ref().map_or((None, false), |e| (e.mirror_plane(), e.mirrors_drawn()))
    }

    /// [{key, name, group, count}]; "[]" before an environment.
    pub fn env_parts_json(&self) -> String {
        self.env.as_ref().map_or_else(|| "[]".into(), |e| e.parts_json())
    }

    /// The pack name (the key of `hidden_env_parts`).
    pub fn env_name(&self) -> Option<&str> {
        self.env.as_ref().map(|e| e.name.as_str())
    }

    /// Whether a scene node is active in the hierarchy now.
    pub fn node_active(&self, node: u32) -> bool {
        self.env.as_ref().is_some_and(|e| e.node_active(node))
    }

    pub fn env_stats(&self) -> Option<EnvStats> {
        self.env.as_ref().map(|e| e.stats)
    }

    /// Applies one light-show frame to the environment (call before `render`).
    pub fn apply_light_frame(&mut self, queue: &wgpu::Queue, rig: &bsr_game::LightRig, frame: &bsr_game::LightFrame) {
        if let Some(env) = &mut self.env {
            env.apply(queue, rig, frame);
        }
        // _SpawnRotation and the BeatLines' light id color, read by the next objects update
        self.objects.light_frame(frame);
        if self.objects.ext_on {
            self.objects.ext_light_layers = bsr_game::lights::light_layers(rig, frame);
        }
        // Chroma's copies of Cinema's screen
        self.cinema.set_copies(&frame.cinema_screens);
        self.background_tint = frame.background_tint;
        // BloomFogSO's parameters with Chroma's customizations: BloomPrePassRendererSO calls UpdateShaderParams every frame
        let fog = &frame.fog;
        self.fog_params = [0, 1, 2, 3].map(|i| fog.params[i].unwrap_or(self.env_fog[i]));
        let exposure = if fog.transition { (1000.0, false) } else { self.env_exposure };
        self.fog_main.set_auto_exposure(queue, exposure.0, exposure.1);
        self.fog_mirror.set_auto_exposure(queue, exposure.0, exposure.1);
        self.write_scene(queue);
    }

    /// Keep up to `limit` inactive sizes for a host rendering several perspectives of one player.
    pub fn set_target_pool_limit(&mut self, limit: usize) { self.target_pool_limit = limit.min(3); self.target_pool.truncate(self.target_pool_limit); }

    /// Release perspective-sized attachments when a host hides or relayouts a player.
    pub fn release_targets(&mut self) { self.targets = None; self.target_pool.clear(); }

    fn ensure_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let mirror_size = self.mirror_quality.mono_size();
        if self.mirror_targets.size != mirror_size || self.mirror_targets.samples != self.samples {
            self.mirror_targets = MirrorTargets::new(device, mirror_size, self.samples, self.depth_format);
            if self.env.is_some() {
                self.rebuild_frame_groups(device);
            }
        }
        if matches!(&self.targets, Some(t) if t.width == width && t.height == height && t.samples == self.samples) {
            return;
        }
        if let Some(index) = self.target_pool.iter().position(|t| t.width == width && t.height == height && t.samples == self.samples) {
            let target = self.target_pool.swap_remove(index);
            if let Some(old) = self.targets.replace(target) { self.target_pool.push(old); }
            let target = self.targets.as_ref().unwrap();
            self.objects.set_grab_texture(device, Some(&target.grab.create_view(&Default::default())));
            if self.env.is_some() { self.rebuild_frame_groups(device); }
            return;
        }
        if let Some(old) = self.targets.take() {
            if self.target_pool_limit > 0 {
                if self.target_pool.len() == self.target_pool_limit { self.target_pool.remove(0); }
                self.target_pool.push(old);
            }
        }
        let tex = |label: &str, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SCENE_FORMAT,
                usage,
                view_formats: &[],
            })
        };
        let scene_tex = tex("scene", wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let grab = tex("grab", wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
        let scene = scene_tex.create_view(&Default::default());
        self.objects.set_grab_texture(device, Some(&grab.create_view(&Default::default())));
        let screen = ScreenChain::new(device, &self.post, &scene, width, height, &self.blue_noise, self.noise_size);
        self.targets = Some(Targets {
            width,
            height,
            samples: self.samples,
            scene_msaa: (self.samples > 1).then(|| attachment(device, "scene msaa", width, height, SCENE_FORMAT, self.samples, false)),
            scene,
            scene_tex,
            grab,
            depth: attachment(device, "depth", width, height, self.depth_format, self.samples, false),
            screen,
            soft_depth: attachment(device, "soft depth", width, height, SOFT_DEPTH_FORMAT, 1, true),
            camera_screen: None,
            ext_screen: None,
        });
        // the main view's frame group binds the new _CameraDepthTexture
        if self.env.is_some() {
            self.rebuild_frame_groups(device);
        }
    }

    fn next_random(&mut self) -> f32 {
        if let Some(v) = self.random_value {
            return v;
        }
        // xorshift: a per-frame stand-in for IRandom.NextFloat()
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Records and submits one frame: the main view, then the side views over it (with a fullscreen side view the main
    /// view renders into its own quarter-size target, placed on a black canvas).
    pub fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, width: u32, height: u32, time: f32) {
        let Some(rect) = self.side_views.main_rect(width, height) else {
            if let Some(main) = self.render_frame(device, queue, target, width, height, time) {
                if self.side_views.any() {
                    self.render_side_views(device, queue, target, width, height, &main);
                }
            }
            return;
        };
        let quarter = self.side_views.main_target(device, [rect[2], rect[3]], self.format);
        let Some(main) = self.render_frame(device, queue, &quarter, rect[2], rect[3], time) else {
            return;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("main view placement") });
        self.side_views.place_main(&mut encoder, target, rect);
        queue.submit(Some(encoder.finish()));
        self.render_side_views(device, queue, target, width, height, &main);
    }

    /// The main view's frame; returns its frame uniforms (the side views start from them), None while the startup
    /// pipelines compile.
    fn render_frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, width: u32, height: u32, time: f32) -> Option<FrameUniforms> {
        if !self.finish_startup(device) {
            return None;
        }
        if self.warm_pending || (!self.objects_warmed && self.objects.ready()) {
            // a light show bound since, or the objects' assets came in after the environment
            self.warm_pending = false;
            self.warm_up(device, queue);
        }
        self.ensure_targets(device, width, height);
        // a mirrored renderer's draws moved to a pipeline key registered after the load: created before the bundles
        if self.env.as_mut().is_some_and(|e| std::mem::take(&mut e.pipelines_added)) {
            if let Err(e) = self.build_pipelines(device) {
                log::error!("pipelines: {e}");
            }
        }
        // a TextureIntSwitchEventEffect swapped a draw's material group, or a side view turned on
        let side_missing = self.side_views.any() && self.bundles.as_ref().is_some_and(|b| !b.side);
        if self.env.as_mut().is_some_and(|e| std::mem::take(&mut e.bundles_dirty)) || side_missing {
            self.rebuild_bundles(device);
        }
        if let Some(env) = &mut self.env {
            env.update_particles(queue, time as f64);
        }
        // DepthTextureController: drawn when a soft particle system or the note-cut ring reads it this frame
        let soft_particles = self.env.as_ref().and_then(|e| e.particles.as_ref()).is_some_and(|p| p.soft_visible) && self.bundles.as_ref().is_some_and(|b| b.soft);
        let mut soft_on = soft_particles || (self.objects.needs_depth_texture() && self.bundles.is_some());
        self.soft_on = soft_on;
        let random = self.next_random();
        let aspect = width as f32 / height.max(1) as f32;
        let view = self.camera.view();
        let proj = self.camera.projection(aspect);
        let (fog_proj, ratio) = fog_projection(proj);
        let eye = self.camera.position;
        let clock = time + self.shader_clock_offset;
        // the MainEffect's PreRender _BaseColorBoost
        let base_color_boost = if self.post_process { 1.0 } else { crate::graphics::NO_POST_PROCESS_BASE_COLOR_BOOST };
        let mirror_size = self.mirror_targets.size;
        let noise_px = |w: u32, h: u32| [w as f32 / self.noise_size as f32, h as f32 / self.noise_size as f32];
        let frame = |vp: Mat4, view: Mat4, cam: Vec3, screen: [u32; 2], prepass: bool, noise: [f32; 2], clip: Option<Vec4>, eye: Vec3| FrameUniforms {
            view_proj: vp.to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            camera_pos: cam.extend(1.0).to_array(),
            time: [clock, time, 0.0, 0.0],
            screen: [screen[0] as f32, screen[1] as f32, 1.0 / screen[0] as f32, 1.0 / screen[1] as f32],
            fog: self.fog_params,
            // BloomPrePass enables ENABLE_BLOOM_FOG for every frame it renders, whatever the fog params
            fog_tex: [if prepass { 1.0 } else { ratio[0] }, if prepass { 1.0 } else { ratio[1] }, 1.0, if prepass { 1.0 } else { 0.0 }],
            noise: [noise[0], noise[1], random, 0.0],
            clip_plane: clip.unwrap_or(Vec4::ZERO).to_array(),
            // _BaseColorBoost, _BaseColorBoostThreshold 0; the line half width: _LineWidth 0.02 of the buffer
            misc: [if clip.is_some() { 1.0 } else { 0.0 }, base_color_boost, 0.0, 0.02 * screen[0] as f32],
            eye: eye.extend(1.0).to_array(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            proj: [proj.x_axis.x, proj.y_axis.y, self.camera.near, self.camera.far],
            soft: [0.0; 4],
            ortho: [0.0; 4],
        };
        let mut frames = [FrameUniforms::zeroed(); 4];
        frames[F_MAIN] = frame(proj * view, view, eye, [width, height], false, noise_px(width, height), None, eye);
        if soft_on {
            // LinearEyeDepth of the reversed-Z depth: ndc z = A + B / eye
            let (n, f) = (self.camera.near, self.camera.far);
            frames[F_MAIN].soft = [1.0, -n / (f - n), n * f / (f - n), 0.0];
        }
        frames[F_PRE] = frame(fog_proj * view, view, view_column3(view), [FOG_SIZE, FOG_SIZE], true, noise_px(width, height), None, eye);
        // the reflection, when the camera is above the plane and a Mirror renderer draws
        let mirror = self.env.as_ref().filter(|e| e.mirrors_drawn()).and_then(|e| e.mirror_plane()).filter(|(p, up)| (eye - *p).dot(*up) > 0.0001);
        if let Some((p, up)) = mirror {
            let d = -up.dot(p);
            // MirrorRendererSO: the reflection matrix about (n, d), worldToCamera · reflection
            let r = Mat4::from_cols(
                Vec4::new(1.0 - 2.0 * up.x * up.x, -2.0 * up.y * up.x, -2.0 * up.z * up.x, 0.0),
                Vec4::new(-2.0 * up.x * up.y, 1.0 - 2.0 * up.y * up.y, -2.0 * up.z * up.y, 0.0),
                Vec4::new(-2.0 * up.x * up.z, -2.0 * up.y * up.z, 1.0 - 2.0 * up.z * up.z, 0.0),
                Vec4::new(-2.0 * d * up.x, -2.0 * d * up.y, -2.0 * d * up.z, 1.0),
            );
            let view_m = view * r;
            let eye_m = r.transform_point3(eye);
            frames[F_MIRROR] = frame(proj * view_m, view_m, eye_m, [mirror_size, mirror_size], false, noise_px(mirror_size, mirror_size), Some(up.extend(d)), eye_m);
            frames[F_MIRROR_PRE] = frame(fog_proj * view_m, view_m, view_column3(view_m), [MIRROR_FOG_SIZE, MIRROR_FOG_SIZE], true, noise_px(mirror_size, mirror_size), None, eye_m);
        }
        let mut bytes = vec![0u8; FRAME_STRIDE as usize * 4];
        for (i, f) in frames.iter().enumerate() {
            bytes[i * FRAME_STRIDE as usize..i * FRAME_STRIDE as usize + std::mem::size_of::<FrameUniforms>()].copy_from_slice(bytemuck::bytes_of(f));
        }
        queue.write_buffer(&self.frame_uniforms, 0, &bytes);
        if let (Some(x), Some(mut input)) = (self.ext.as_mut(), self.objects.ext_frame.take()) {
            input.game = self.ext_game;
            input.main_effect = self.post_process;
            let eye = self.ext_eye;
            let view_of = |kind, f: &FrameUniforms, layers| bsr_ext::View { kind, index: 0, view: f.view, view_proj: f.view_proj, position: [f.camera_pos[0], f.camera_pos[1], f.camera_pos[2]], size: [f.screen[0] as u32, f.screen[1] as u32], layers, eye };
            let camera = ext_camera_layers(eye, self.objects.viewer.debris);
            input.views.push(view_of(bsr_ext::ViewKind::Main, &frames[F_MAIN], camera));
            // the mirror's layers decide what of the module it shows (CameraUtils' SetupMirrorCamera)
            if mirror.is_some() {
                input.views.push(view_of(bsr_ext::ViewKind::Mirror, &frames[F_MIRROR], bsr_ext::layer::mirror(self.mirror_quality.reflect_layers(), camera)));
            }
            x.frame(device, queue, input, &self.objects.ext_events);
            self.objects.ext_hide = x.hide();
        }
        // the gradient's tint: _Color = tintColor through SetColor (rgb sRGB -> linear)
        if let Some(bg) = &self.background {
            let t = self.background_tint.unwrap_or(bg.tint);
            // a BloomPrePassNonLightPass draws while its GameObject is active (Chroma can deactivate it); the hidden
            // "sky" part acts the same
            let on = match (bg.node_index, &self.env) {
                (Some(n), Some(env)) => env.node_active(n),
                _ => true,
            } && !self.env.as_ref().is_some_and(|e| e.part_is_hidden("sky"));
            let t = if on { t } else { [0.0; 3] };
            let p = SkyParams { tint: [crate::env::gamma_to_linear(t[0]), crate::env::gamma_to_linear(t[1]), crate::env::gamma_to_linear(t[2]), if bg.exec == 2 { 1.0 } else { 0.0 }] };
            queue.write_buffer(&self.sky_params, 0, bytemuck::bytes_of(&p));
        }

        // the objects' lights into their tube slots; Chroma's blended geometry back to front from this camera
        if let Some(env) = &mut self.env {
            env.write_beat_effects(queue, self.objects.beat_effect_lights());
            env.write_beat_lines(queue, self.objects.beat_line_lights());
            env.write_floor_tiles(queue, self.objects.floor_tile_lights());
            env.order_geometry(queue, eye);
        }
        self.objects.batch_wall_cores(queue, eye, proj * view);
        self.overlay.prepare(device, queue, (SCENE_FORMAT, self.depth_format, self.samples), proj * view, eye, [width, height]);
        // its texts in the mirror: the UI layer (5) the High preset reflects
        if mirror.is_some() && self.mirror_quality.reflects(5) {
            let m = &frames[F_MIRROR];
            self.overlay.prepare_mirror(device, queue, Mat4::from_cols_array_2d(&m.view_proj), Vec3::new(m.camera_pos[0], m.camera_pos[1], m.camera_pos[2]), mirror_size, m.clip_plane);
        }
        if let Some(v) = &mut self.vivify {
            // the map's ShadowCaster draws join the depth pass; a program sampling `_CameraDepthTexture` turns it on
            v.env_depth = soft_on;
            // for the prefab cameras that see the game's layers
            let game = match (&self.bundles, self.frame_groups.get(G_CAM)) {
                (Some(b), Some(frame)) => Some(CameraLayers { env: self.env.as_ref(), pipelines: &self.env_pipelines, frame, variants: &b.variants, objects: &self.objects, frame_uniforms: &self.frame_uniforms, main: frames[F_MAIN], noise_size: self.noise_size }),
                _ => None,
            };
            v.prepare_samples(device, queue, time, time + self.shader_clock_offset, view, eye, self.camera.fov_y, self.camera.near, self.camera.far, width, height, self.samples, &self.objects.vivify_objects, &self.objects.vivify_trails, game.as_ref().map(|g| g as &dyn crate::vivify::GameLayers));
            if v.depth_now() && self.bundles.is_some() {
                soft_on = true;
                self.soft_on = true;
            }
        }
        for (k, slot) in self.custom.iter_mut().enumerate() {
            let Some(v) = slot else { continue };
            v.env_depth = soft_on;
            let trails: &[crate::vivify::SkinnedTrail] = if k == crate::vivify::CustomKind::Saber as usize { &self.objects.custom_saber_trails } else { &[] };
            v.prepare_samples(device, queue, time, time + self.shader_clock_offset, view, eye, self.camera.fov_y, self.camera.near, self.camera.far, width, height, self.samples, &self.objects.custom_objects[k], trails, None);
            if v.depth_now() && self.bundles.is_some() { soft_on = true; self.soft_on = true; }
        }
        // Cinema's screens and bodies for this camera and the reflection, and a lone screen's glow in the pre-pass
        // (Theater's CustomBloomPrePass)
        let mirror_vp = mirror.is_some().then(|| Mat4::from_cols_array_2d(&frames[F_MIRROR].view_proj));
        let body_fog = crate::cinema::BodyFog { texture: &self.fog_main.published, params: frames[F_MAIN].fog, fog_tex: frames[F_MAIN].fog_tex, eye };
        let glow = crate::cinema::GlowView { view_proj: fog_proj * view, eye, forward: self.camera.rotation * Vec3::Z, fov_y: self.camera.fov_y, size: FOG_SIZE, format: self.bloom_format };
        self.cinema.prepare(device, queue, proj * view, mirror_vp, self.samples, self.depth_format, body_fog, (width, height), Some(glow));
        if let Some(b) = &mut self.backdrop {
            b.prepare(device, self.samples, self.depth_format);
        }
        if let Some(t) = self.targets.as_mut() {
            // the MainEffect of the CreateCamera cameras' images, made once
            if t.camera_screen.is_none() && self.vivify.as_ref().is_some_and(|v| !v.layer_cameras().is_empty()) {
                t.camera_screen = Some(ScreenChain::new(device, &self.post, &t.scene, t.width, t.height, &self.blue_noise, self.noise_size));
            }
            if let (None, Some(x)) = (&t.ext_screen, self.ext.as_ref().filter(|x| x.has_screen_pass())) {
                t.ext_screen = Some(ExtScreen::new(device, x.screen_layout(), &t.grab, t.width, t.height, &self.linear_clamp));
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        if let Some(x) = &mut self.ext {
            x.encode_work(&mut encoder);
        }
        // the Vivify geometry programs' compute pre-pass, first in the frame
        for v in self.vivify.iter().chain(self.custom.iter().flatten()) {
            v.encode_geometry(&mut encoder);
        }
        let t = self.targets.as_ref().unwrap();
        if let (Some(env), true) = (&self.env, self.bundles.is_some()) {
            // 1. the bloom pre-pass of the main view (Cinema's glow after its AfterBlur passes)
            self.prepass(&mut encoder, env, &self.fog_main, false);
            self.cinema.encode_glow(&mut encoder, &self.fog_main.published);
            // 2. the mirror
            let refl = &self.mirror_targets;
            if mirror.is_some() {
                self.prepass(&mut encoder, env, &self.fog_mirror, true);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror"),
                    // alpha cleared to 0: the reflected scene's bloom mask
                    color_attachments: &[Some(color_attachment(refl.color_msaa.as_ref(), &refl.resolved, wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }), wgpu::StoreOp::Discard))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &refl.depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                    }),
                    ..Default::default()
                });
                // segment by segment; Cinema's bodies first and its screens at the main view's split
                self.cinema.encode_mirror_body(&mut pass);
                let split = MAIN_SEGMENTS.iter().position(|s| s.0 == GRAB_QUEUE).unwrap();
                for k in 0..MAIN_SEGMENTS.len() {
                    if k == split {
                        self.cinema.encode_mirror(&mut pass);
                    }
                    self.draw_segment(&mut pass, 1, k);
                    if !self.frame_groups.is_empty() {
                        pass.set_bind_group(0, &self.frame_groups[F_MIRROR][V_OBJECTS], &[]);
                        let (lo, hi) = MAIN_SEGMENTS[k];
                        self.objects.encode_mirror_queues(&mut pass, lo..hi);
                        if let Some(x) = self.ext.as_ref() {
                            x.encode_scene(&mut pass, ext_queues(lo, hi), bsr_ext::ViewKind::Mirror, &self.frame_groups[F_MIRROR][V_OBJECTS]);
                        }
                    }
                }
                self.overlay.encode_mirror(&mut pass);
            } else if env.mirror_plane().is_some() {
                // a skipped reflection shows black (RenderMirrorTexture returns null)
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror skipped"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &refl.resolved, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
                    ..Default::default()
                });
            }
        }
        // Vivify CreateCamera: each live camera's notes with the main view's camera into the main pass's targets (cleared
        // again by the main pass), its MainEffect into its texture, the notes' depth into its depth pass
        if let (Some(v), false) = (&self.vivify, self.frame_groups.is_empty()) {
            // a secondary camera renders before the main one (SecondaryCameraController), outside the BloomPrePass that
            // enables the fog: the main view's frame with the fog off
            let cams = v.layer_cameras();
            if !cams.is_empty() {
                let mut f = frames[F_MAIN];
                f.fog_tex = [1.0, 1.0, 0.0, 0.0];
                queue.write_buffer(&self.frame_uniforms, F_CAM as u64 * FRAME_STRIDE, bytemuck::bytes_of(&f));
            }
            for (k, clear, out, depth) in cams {
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("vivify camera layer"),
                        color_attachments: &[Some(color_attachment(t.scene_msaa.as_ref(), &t.scene, wgpu::LoadOp::Clear(clear), wgpu::StoreOp::Discard))],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &t.depth,
                            depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                            stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                        }),
                        ..Default::default()
                    });
                    pass.set_bind_group(0, &self.frame_groups[G_CAM][V_OBJECTS], &[]);
                    self.objects.encode_layer(&mut pass, k);
                }
                if let Some(cs) = &t.camera_screen {
                    if self.post_process {
                        cs.run(&mut encoder, queue, &self.post, out, &CompositeFrame { random }, self.noise_size, true);
                    } else {
                        cs.run_no_post(&mut encoder, queue, &self.post, out, true);
                    }
                }
                if let Some(d) = depth {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("vivify camera layer depth"),
                        color_attachments: &[],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: d, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
                        ..Default::default()
                    });
                    pass.set_bind_group(0, &self.frame_groups[G_SOFT][V_OBJECTS], &[]);
                    self.objects.encode_layer_depth(&mut pass, k);
                }
                v.finish_layer(device, &mut encoder, k);
            }
        }
        // _CameraDepthTexture: the opaque casters' depth, before the camera's frame (DepthTextureMode.Depth)
        if soft_on {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("soft depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.soft_depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.draw_soft(&mut pass);
            // the beatmap objects' and the Vivify map's ShadowCaster depth
            pass.set_bind_group(0, &self.frame_groups[G_SOFT][V_OBJECTS], &[]);
            self.objects.encode_soft_depth(&mut pass);
            for v in self.vivify.iter().chain(self.custom.iter().flatten()) {
                v.encode_depth(&mut pass);
            }
        }
        // the depth into the Vivify programs' `_CameraDepthTexture`, and the main light's screen-space shadows from it
        for v in self.vivify.iter().chain(self.custom.iter().flatten()).filter(|v| soft_on && v.depth_now()) {
            if v.depth_now() {
                v.copy_depth(device, &mut encoder, &t.soft_depth);
                v.encode_shadow_collect(device, &mut encoder);
            }
        }
        // 3. the main pass, in render passes around the grabs: queues < 3003, the resolved frame copied into the grab
        // texture, then queues >= 3003 over the kept color and depth; a Vivify GrabPass splits a part the same way
        let grab_at = MAIN_SEGMENTS.iter().position(|s| s.0 == GRAB_QUEUE).unwrap();
        let channels = [&self.vivify, &self.custom[0], &self.custom[1], &self.custom[2]];
        let mut vgrabs: Vec<_> = channels.iter().enumerate().flat_map(|(channel, v)| v.iter().flat_map(move |v| v.grab_points().into_iter().map(move |(q, pos, slot)| (q, pos, slot, channel)))).collect();
        vgrabs.sort_by_key(|g| (g.0, g.3, g.1));
        let segment_of = |q: i32| MAIN_SEGMENTS.iter().position(|s| s.0 <= q && q < s.1).unwrap_or(0);
        // the next part starts at segment `k` (its environment and objects already drawn when `env_done`), the Vivify
        // draw order at `vfrom`, the Vivify grabs at `gi`
        let (mut k, mut env_done, mut vfrom, mut gi) = (0usize, false, [0usize; 4], 0usize);
        // the frame's own grab only when something reads it this frame: else the main pass runs as one part (a tile GPU
        // keeps the multisampled targets on chip)
        let own_grab = self.objects.reads_grab();
        let (mut first, mut own_done) = (true, !own_grab);
        // Cinema's screens at their queue (3000), once
        let mut screens_done = false;
        // an extension module's screen pass draws over the main pass's depth
        let ext_screen = match (self.ext.as_ref().filter(|x| x.has_screen_pass()), &t.ext_screen, self.frame_groups.is_empty()) {
            (Some(x), Some(s), false) => Some((x, s)),
            _ => None,
        };
        loop {
            let last = own_done && gi >= vgrabs.len();
            // 0: the frame's end, 1: the frame's own grab, 2: a Vivify grab
            let ending;
            {
                let mut pass = main_pass(&mut encoder, t, first, last, ext_screen.is_some());
                if first {
                    if let Some(b) = &self.backdrop {
                        b.encode(&mut pass);
                    }
                    self.cinema.encode_body(&mut pass);
                }
                loop {
                    if k == MAIN_SEGMENTS.len() {
                        ending = 0;
                        break;
                    }
                    if k == grab_at && !screens_done {
                        self.cinema.encode_before_grab(&mut pass);
                        screens_done = true;
                    }
                    if k == grab_at && !own_done {
                        ending = 1;
                        break;
                    }
                    if !env_done {
                        self.segment(&mut pass, k);
                        env_done = true;
                    }
                    let (lo, hi) = MAIN_SEGMENTS[k];
                    let next = vgrabs.get(gi).filter(|g| segment_of(g.0) == k);
                    if !self.frame_groups.is_empty() {
                        for (channel, v) in channels.iter().enumerate().filter_map(|(i, v)| v.as_ref().map(|v| (i, v))) {
                            let to = next.map_or(usize::MAX, |g| {
                                if g.3 == channel { return g.1; }
                                let end = v.queue_end(g.0);
                                vgrabs[gi..].iter().find(|other| other.3 == channel).map_or(end, |other| end.min(other.1))
                            });
                            v.encode_queues_range(&mut pass, lo..hi, vfrom[channel], to);
                            if next.is_some() { vfrom[channel] = to; }
                        }
                    }
                    if next.is_some() { ending = 2; break; }
                    if let (Some(x), false) = (&self.ext, self.frame_groups.is_empty()) {
                        x.encode_scene(&mut pass, ext_queues(lo, hi), bsr_ext::ViewKind::Main, &self.frame_groups[F_MAIN][V_OBJECTS]);
                    }
                    k += 1;
                    env_done = false;
                }
                if ending == 0 {
                    self.overlay.encode(&mut pass);
                }
            }
            first = false;
            match ending {
                0 => break,
                1 => {
                    encoder.copy_texture_to_texture(t.scene_tex.as_image_copy(), t.grab.as_image_copy(), t.scene_tex.size());
                    own_done = true;
                }
                _ => {
                    if let Some((_, pos, _, channel)) = vgrabs.get(gi).copied() {
                        if let Some(v) = channels[channel] {
                            while gi < vgrabs.len() && vgrabs[gi].1 == pos && vgrabs[gi].3 == channel {
                                v.grab(device, &mut encoder, vgrabs[gi].2, &t.scene);
                                gi += 1;
                            }
                        }
                    }
                }
            }
        }
        // the extension module's screen pass (CameraEvent.BeforeImageEffects): the frame into the grab texture, the
        // pass's draws into the cleared color target over the scene's depth and resolved, then its composite onto the
        // frame
        if let Some((x, s)) = ext_screen {
            encoder.copy_texture_to_texture(t.scene_tex.as_image_copy(), t.grab.as_image_copy(), t.scene_tex.size());
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ext screen pass"),
                    color_attachments: &[Some(color_attachment(t.scene_msaa.as_ref(), &s.pass, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), wgpu::StoreOp::Discard))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &t.depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Discard }),
                    }),
                    ..Default::default()
                });
                x.encode_screen_draws(&mut pass, &self.frame_groups[F_MAIN][V_OBJECTS]);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ext screen composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &t.scene, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            x.encode_screen_composite(&mut pass, &s.group);
        }
        // 4. MainEffect: PyramidBloomMainEffectSO, or with the Bloom off NoPostProcessMainEffectSO (its PostRender fade
        // quad draws nothing at fade 1); a Vivify map's BeforeMainEffect Blits run first, its after-chain reads the
        // composite and ends in `target`
        if let Some(v) = self.vivify.as_mut() {
            if v.has_before_effects() {
                v.run_before(device, queue, &mut encoder, &t.scene, SCENE_FORMAT, width, height);
            }
        }
        let vivify_after = self.vivify.as_ref().is_some_and(|v| v.has_after_effects());
        {
            let output = match (vivify_after, self.vivify.as_mut()) {
                (true, Some(v)) => v.after_input(device, width, height),
                _ => target,
            };
            // the Blit chain reads the composite's alpha: the scene's bloom mask, as Hidden/MainEffect writes it
            if self.post_process {
                t.screen.run(&mut encoder, queue, &self.post, output, &CompositeFrame { random }, self.noise_size, vivify_after);
            } else {
                t.screen.run_no_post(&mut encoder, queue, &self.post, output, vivify_after);
            }
        }
        if let (true, Some(v)) = (vivify_after, self.vivify.as_mut()) {
            v.run_after(device, queue, &mut encoder, target);
        }
        queue.submit(Some(encoder.finish()));
        Some(frames[F_MAIN])
    }

    /// Each enabled side view into its own targets (its uniforms written before its own submit), then laid over `target`.
    fn render_side_views(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::TextureView, width: u32, height: u32, main: &FrameUniforms) {
        if self.bundles.as_ref().is_none_or(|b| !b.side) || self.frame_groups.len() <= G_SIDE {
            return;
        }
        for index in self.side_views.order() {
            let Some(cam) = self.side_views.camera(index, width, height) else { continue };
            let (w, h) = (cam.rect[2], cam.rect[3]);
            // the main view's uniforms with the side camera's: no clip plane, no soft depth, fog texture ratio 1 (black)
            let mut f = *main;
            let vp = cam.proj * cam.view;
            f.view_proj = vp.to_cols_array_2d();
            f.view = cam.view.to_cols_array_2d();
            f.camera_pos = cam.position.extend(1.0).to_array();
            f.eye = cam.position.extend(1.0).to_array();
            f.inv_view_proj = vp.inverse().to_cols_array_2d();
            f.screen = [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32];
            f.noise = [w as f32 / self.noise_size as f32, h as f32 / self.noise_size as f32, main.noise[2], 0.0];
            f.fog_tex = [1.0, 1.0, main.fog_tex[2], 0.0];
            f.misc[0] = 0.0;
            f.proj = [cam.proj.x_axis.x, cam.proj.y_axis.y, cam.near, cam.far];
            f.soft = [0.0; 4];
            // orthographic: every point's view direction is the camera's backward axis
            f.ortho = cam.backward().extend(1.0).to_array();
            queue.write_buffer(&self.frame_uniforms, F_SIDE as u64 * FRAME_STRIDE, bytemuck::bytes_of(&f));
            self.overlay.prepare_side(queue, index, vp, cam.position, cam.backward(), [w, h]);
            self.cinema.prepare_side(device, queue, vp);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("side view") });
            let half = [1.0 / cam.proj.x_axis.x, 1.0 / cam.proj.y_axis.y];
            let vivify_order = match self.vivify.as_mut() {
                Some(v) => v.prepare_side(device, queue, &mut encoder, cam.view, half, cam.near, cam.far, cam.position, [w, h]),
                None => Vec::new(),
            };
            let custom_order: Vec<Vec<usize>> = self.custom.iter_mut().map(|c| match c {
                Some(v) => v.prepare_side(device, queue, &mut encoder, cam.view, half, cam.near, cam.far, cam.position, [w, h]),
                None => Vec::new(),
            }).collect();
            {
                let (msaa, color, depth) = self.side_views.targets(device, index, [w, h], self.samples, SCENE_FORMAT, self.depth_format, self.format);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("side view"),
                    color_attachments: &[Some(color_attachment(msaa, color, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), wgpu::StoreOp::Discard))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                    }),
                    ..Default::default()
                });
                for k in 0..MAIN_SEGMENTS.len() {
                    if MAIN_SEGMENTS[k].0 == GRAB_QUEUE {
                        // Cinema at the screens' queue (3000)
                        self.cinema.encode_side(&mut pass);
                    }
                    self.draw_segment(&mut pass, 2, k);
                    pass.set_bind_group(0, &self.frame_groups[G_SIDE][V_OBJECTS], &[]);
                    let (lo, hi) = MAIN_SEGMENTS[k];
                    self.objects.encode_queues_no_grab(&mut pass, lo..hi);
                    if let Some(v) = &self.vivify {
                        v.encode_side_queues(&mut pass, lo..hi, &vivify_order);
                    }
                    for (v, order) in self.custom.iter().zip(&custom_order) {
                        if let Some(v) = v {
                            v.encode_side_queues(&mut pass, lo..hi, order);
                        }
                    }
                }
                // the overlay's world-space trails as in the main view
                self.overlay.encode_side_trails(&mut pass, index);
            }
            self.side_views.composite(&mut encoder, target, index, cam.rect, self.post_process);
            queue.submit(Some(encoder.finish()));
        }
    }

    /// One main-pass segment: the environment's draws, then the beatmap objects' (a Vivify map's follow in render_frame).
    fn segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize) {
        self.draw_segment(pass, 0, k);
        if !self.frame_groups.is_empty() {
            pass.set_bind_group(0, &self.frame_groups[F_MAIN][V_OBJECTS], &[]);
            let (lo, hi) = MAIN_SEGMENTS[k];
            self.objects.encode_queues(pass, lo..hi);
        }
    }

    /// BloomPrePassRendererSO.RenderAndSetData into `fog`: the BeforeBlur passes, the blur, the AfterBlur passes.
    fn prepass(&self, encoder: &mut wgpu::CommandEncoder, env: &EnvScene, fog: &FogChain, mirror: bool) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom pre-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &fog.light, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            self.draw_prepass(&mut pass, mirror, false);
        }
        fog.blur(encoder, &self.post);
        let after_gradient = self.background.as_ref().is_some_and(|b| b.exec == 2);
        if after_gradient || !env.prepass_after.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom pre-pass after blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &fog.published, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            self.draw_prepass(&mut pass, mirror, true);
        }
    }
}

/// The environment and the beatmap objects for a Vivify prefab camera that sees the game's layers: the main list
/// encoded directly through G_CAM, filtered by the camera's culling mask, then the objects of its layers (no grab
/// texture), segment by segment; no BloomSkyboxQuad.
struct CameraLayers<'a> {
    env: Option<&'a EnvScene>,
    pipelines: &'a [wgpu::RenderPipeline],
    frame: &'a [wgpu::BindGroup],
    variants: &'a [u8],
    objects: &'a crate::objects::ObjectRenderer,
    frame_uniforms: &'a wgpu::Buffer,
    /// the main view's uniforms this frame
    main: FrameUniforms,
    noise_size: u32,
}

impl crate::vivify::GameLayers for CameraLayers<'_> {
    fn write_frame(&self, queue: &wgpu::Queue, view: Mat4, proj: Mat4, eye: Vec3, size: [u32; 2], near: f32, far: f32, backward: Option<Vec3>) {
        let mut f = self.main;
        let vp = proj * view;
        let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
        f.view_proj = vp.to_cols_array_2d();
        f.view = view.to_cols_array_2d();
        f.camera_pos = eye.extend(1.0).to_array();
        f.eye = eye.extend(1.0).to_array();
        f.inv_view_proj = vp.inverse().to_cols_array_2d();
        f.screen = [w, h, 1.0 / w, 1.0 / h];
        f.noise = [w / self.noise_size as f32, h / self.noise_size as f32, self.main.noise[2], 0.0];
        // ENABLE_BLOOM_FOG off (BloomPrePass.OnPostRender disables it after the main camera)
        f.fog_tex = [1.0, 1.0, 0.0, 0.0];
        f.misc[0] = 0.0;
        f.proj = [proj.x_axis.x, proj.y_axis.y, near, far];
        f.soft = [0.0; 4];
        f.ortho = backward.map_or([0.0; 4], |b| b.extend(1.0).to_array());
        queue.write_buffer(self.frame_uniforms, F_CAM as u64 * FRAME_STRIDE, bytemuck::bytes_of(&f));
    }

    fn segments(&self) -> &[(i32, i32)] {
        &MAIN_SEGMENTS
    }

    fn encode_segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize, mask: u32) {
        let (lo, hi) = MAIN_SEGMENTS[k];
        if let Some(env) = self.env {
            let a = env.main.partition_point(|d| d.queue < lo);
            let b = env.main.partition_point(|d| d.queue < hi);
            if b > a {
                env.encode_masked(pass, &env.main[a..b], self.pipelines, self.frame, self.variants, mask);
            }
        }
        pass.set_bind_group(0, &self.frame[V_OBJECTS], &[]);
        self.objects.encode_queues_layers(pass, lo..hi, mask);
    }
}

/// A part of the main pass: the `first` clears, the others load; each resolves, and all but the `last` store for the
/// part after their grab (the `last` its depth too with `keep_depth`).
fn main_pass<'e>(encoder: &'e mut wgpu::CommandEncoder, t: &'e Targets, first: bool, last: bool, keep_depth: bool) -> wgpu::RenderPass<'e> {
    let store = if last { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };
    let depth_store = if keep_depth { wgpu::StoreOp::Store } else { store };
    // the camera clear: alpha 0 (the empty bloom mask), reversed-Z far plane 0
    let load = if first { wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }) } else { wgpu::LoadOp::Load };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(if first { "main" } else { "main after grab" }),
        color_attachments: &[Some(color_attachment(t.scene_msaa.as_ref(), &t.scene, load, store))],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &t.depth,
            depth_ops: Some(wgpu::Operations { load: if first { wgpu::LoadOp::Clear(0.0) } else { wgpu::LoadOp::Load }, store: depth_store }),
            stencil_ops: Some(wgpu::Operations { load: if first { wgpu::LoadOp::Clear(0) } else { wgpu::LoadOp::Load }, store: depth_store }),
        }),
        ..Default::default()
    })
}

/// Replays bundle runs, each with its stencil reference. Natively wgpu-core applies the reference only at a pass-level
/// set_pipeline of a stencil-testing pipeline (never a bundle's), so a never-drawing one is set before each run;
/// otherwise every bundled stencil test ran against 0. Browsers apply it as WebGPU specifies.
fn run_bundles(pass: &mut wgpu::RenderPass<'_>, runs: &[(u32, wgpu::RenderBundle)], carrier: &wgpu::RenderPipeline) {
    for (reference, b) in runs {
        pass.set_pipeline(carrier);
        pass.set_stencil_reference(*reference);
        pass.execute_bundles(std::iter::once(b));
    }
}

/// The never-drawing pipeline `run_bundles` sets, for the main / mirror pass's targets.
fn stencil_ref_pipeline(device: &wgpu::Device, depth_format: wgpu::TextureFormat, samples: u32) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("stencil reference carrier"),
        source: wgpu::ShaderSource::Wgsl("@vertex fn vs_main() -> @builtin(position) vec4<f32> { return vec4(0.0); }\n@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4(0.0); }".into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("stencil reference carrier"), bind_group_layouts: &[], ..Default::default() });
    let face = wgpu::StencilFaceState { compare: wgpu::CompareFunction::Equal, fail_op: wgpu::StencilOperation::Keep, depth_fail_op: wgpu::StencilOperation::Keep, pass_op: wgpu::StencilOperation::Keep };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("stencil reference carrier"),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState { front: face, back: face, read_mask: 0xff, write_mask: 0 },
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
        fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: SCENE_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })] }),
        multiview_mask: None,
        cache: None,
    })
}

fn parse_background(lighting: &serde_json::Value) -> Option<Background> {
    let bg = &lighting["background"];
    if bg["type"].as_str() != Some("gradient") {
        return None;
    }
    let f = |v: &serde_json::Value, d: f64| v.as_f64().unwrap_or(d) as f32;
    let col = |v: &serde_json::Value| [0, 1, 2, 3].map(|i| f(&v[i], if i == 3 { 1.0 } else { 0.0 }));
    let elements: Vec<([f32; 4], f32, f32)> = bg["elements"].as_array()?.iter().map(|e| (col(&e["color"]), f(&e["startT"], 0.0), f(&e["exp"], 1.0))).collect();
    if elements.is_empty() {
        return None;
    }
    let overrides = bg["fromColorScheme"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| (o["loadFromColorScheme"].as_bool().unwrap_or(false), o["environmentColor"].as_i64().unwrap_or(0), f(&o["intensity"], 1.0), o["color"].as_array().map(|_| col(&o["color"]))))
                .collect()
        })
        .unwrap_or_default();
    let tint = col(&bg["tintColor"]);
    Some(Background { exec: bg["executionTimeType"].as_i64().unwrap_or(2), tint: [tint[0], tint[1], tint[2]], elements, overrides, node: bg["node"].as_str().map(str::to_string), node_index: None })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::MirrorQuality;

    /// The module's views take NoteDebris where the game's cameras render it, as the viewer draws its own halves: the
    /// main view unless reducedDebris, the mirror at High only and never under reducedDebris.
    #[test]
    fn ext_views_note_debris_layer() {
        let debris = |mask: u32| mask >> bsr_ext::layer::NOTE_DEBRIS & 1 == 1;
        for eye in [bsr_ext::Eye::Hmd, bsr_ext::Eye::Desktop] {
            assert!(debris(ext_camera_layers(eye, true)));
            assert!(!debris(ext_camera_layers(eye, false)));
            assert_eq!(ext_camera_layers(eye, true) & !(1 << bsr_ext::layer::NOTE_DEBRIS), ext_camera_layers(eye, false));
            for (quality, reflected) in [(MirrorQuality::High, true), (MirrorQuality::Medium, false), (MirrorQuality::Off, false)] {
                assert_eq!(debris(bsr_ext::layer::mirror(quality.reflect_layers(), ext_camera_layers(eye, true))), reflected, "{quality:?}");
                assert!(!debris(bsr_ext::layer::mirror(quality.reflect_layers(), ext_camera_layers(eye, false))), "{quality:?}");
                assert_eq!(quality.reflects(9), reflected);
            }
        }
    }
}
