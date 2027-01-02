//! Unity's GL-device conventions: GL projections, render textures with row 0 at the bottom (the
//! post chain runs its Blits there with `vivify_frame.y = -1`).

use std::collections::HashMap;

use bsr_game::vivify::{BlitOrder, PrefabSlot, PropValue, Target, VivifyShow};
use bsr_vivify::pack::{
    self, AnimTarget, Member, MeshRef, RenderStateDesc, TextureDimension, TextureFormat,
};
pub use bsr_vivify::pack::{Pack, Request};
use bsr_vivify::runtime::clip;
use glam::{Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

mod anim;
mod arrays;
mod audio_link;
mod bindings;
mod blits;
mod cameras;
mod device_errors;
mod diagnostics;
mod draws;
mod frame;
mod game_globals;
mod game_materials;
mod geometry;
mod graphics;
mod halos;
mod instances;
mod layout;
mod lights;
mod load;
mod mirror_view;
mod particles;
mod pipelines;
mod probes;
mod render_textures;
mod reports;
mod resources;
mod screen;
mod setup;
mod shadows;
mod skinning;
mod skins;
mod sky;
#[cfg(test)]
mod tests;
mod texel_readback;
mod uniforms;
pub mod video;

use crate::readback::{ReadState, Readback};
pub use anim::ANIM_COLOR_AB;
use anim::{euler, euler_of};
pub use audio_link::{audio_link_string, audio_link_theme};
use audio_link::{make_audio_link, AUDIO_LINK_TEXTURE, UNKNOWN_USER};
use blits::{BlitDraw, BlitPool, BlitStep, Chain, FLIP_WGSL};
use cameras::{depth_copy_pipeline, GameTargets, LayerCamera, DEPTH_TEXTURES};
pub use cameras::{GameLayers, GAME_LAYERS};
pub(crate) use device_errors::{one_line, scoped};
pub use diagnostics::DebugHide;
use draws::{Draw, MIRROR_BIT};
use frame::FrameInputs;
pub use game_globals::BloomFogValues;
use game_globals::{BloomFogGlobal, GameGlobals, BLOOM_PRE_PASS_TEXTURE};
pub use game_materials::GameMaterialDraw;
use game_materials::GameSlot;
use geometry::{GeometryOutput, GeometryPrepass, TessellationCheck, GEO_IDLE};
use graphics::{GraphicMesh, GraphicValues};
use instances::Instance;
pub use instances::{SaberHistory, SpawnFrames};
use layout::{attr_offset, depth_samplers, is_depth_texture, STRIDE};
pub use layout::{
    compute_entries, program_entries, program_entries_full, program_fits, program_varyings,
    AB_FULL_LAYOUT, PROGRAM_LAYOUT_AB, PROGRAM_TEXTURE_LIMIT,
};
#[cfg(test)]
use lights::f16_bits;
pub use lights::DumpLight;
use lights::{
    make_falloff, make_soft_cookie, AddDraws, Ambient, Fog, Lighting, ObjectLights, VertexLights,
    ADD_FACE, MAX_PIXEL_LIGHTS, PROBE_ADD_FACE,
};
use load::skybox_materials;
#[cfg(feature = "vivify")]
pub use load::{attach, convert_map};
pub use load::{request, required, VivifyLoad};
use particles::{particle_renderer_enabled, renderer_enabled_own, ParticleSlot};
use pipelines::{
    state_key, Background, PipeKey, PipelineEvents, TargetKind, BEFORE_START, STATE_KEY,
};
use probes::{GpuProbe, PROBE_DEPTH};
use render_textures::NamedTexture;
use reports::clock_ms;
use resources::{
    builtin_mesh, builtin_mesh_data, cutout_texture, texture_1x1, texture_fits, upload_mesh,
    upload_texture, Defaults, GpuMesh, GpuProgram, GpuTexture,
};
use screen::{grab_texture_name, screen_texture_format, ScreenTextures};
use shadows::{LOCAL_SHADOW_FACE, SHADOW_FACE, SHADOW_MASK_NAME};
use skinning::SkinnedSlot;
use skins::bound_values;
pub use skins::{
    custom_show, CustomKind, CustomNotes, CustomParts, CustomSources, CustomTrail, CustomWalls,
    ObjectSkins, SkinnedObject, SkinnedTrail, WallValues, MAX_CUSTOM_SOURCES, MAX_LAYER_CAMERAS,
};
use texel_readback::{half_le, read_texels};
use uniforms::{
    d3d_projection, fill_plan, gl_ortho, gl_perspective, write_values, Arena, BlockPlan,
    FrameValues, Override, PropIndex, Region, SpecBoxes, SPEC_DEFAULT,
};

pub struct VivifyRenderer {
    show: VivifyShow,
    pack: Pack,
    material_asset: Vec<Option<String>>,
    meshes: Vec<GpuMesh>,
    builtin: HashMap<i64, usize>,
    game_meshes: HashMap<String, usize>,
    game_mesh_data: Vec<(String, Vec<u8>, Vec<u8>)>,
    bound: Vec<Vec<String>>,
    /// this frame's colors of a .saber2's MaterialColorers, by material
    tints: HashMap<usize, Vec<Override>>,
    textures: Vec<Option<GpuTexture>>,
    texture_arrays: Vec<GpuTexture>,
    array_slots: HashMap<usize, Vec<(Vec<String>, usize)>>,
    defaults: Defaults,
    programs: Vec<Option<GpuProgram>>,
    pipelines: HashMap<PipeKey, usize>,
    pipeline_list: Vec<wgpu::RenderPipeline>,
    pipeline_ids: HashMap<PipeKey, u32>,
    failed_pipelines: std::collections::HashSet<PipeKey>,
    pipe_samples: u32,
    plans: Vec<BlockPlan>,
    /// (program, block, material) -> index into `plans`
    plan_index: HashMap<(usize, usize, Option<usize>), usize>,
    arena: Arena,
    shared_blocks: Vec<(Region, usize, bool)>,
    shared_index: HashMap<String, usize>,
    /// (target, property, a color, the events writing it)
    dynamic_keys: Vec<(Target, String, bool, bsr_game::vivify::Writers)>,
    dynamic_index: HashMap<(Target, String), u16>,
    dynamic_values: Vec<Option<[f32; 4]>>,
    inline_samplers: HashMap<u32, wgpu::Sampler>,
    prop_index: Option<PropIndex>,
    instances: Vec<Instance>,
    clip_keys: Vec<Vec<Vec<f32>>>,
    draws: Vec<Draw>,
    blit_draws: Vec<BlitDraw>,
    blit_of_material: HashMap<usize, Vec<usize>>,
    frame_main: wgpu::Buffer,
    frame_blit: wgpu::Buffer,
    quad: GpuMesh,
    chain: Option<Chain>,
    flip_pipeline: wgpu::RenderPipeline,
    flip_opaque: wgpu::RenderPipeline,
    flip_bgl: wgpu::BindGroupLayout,
    clamp_sampler: wgpu::Sampler,
    scene_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    out_format: wgpu::TextureFormat,
    active: Vec<bool>,
    visible: Vec<bool>,
    order: Vec<usize>,
    /// BeforeMainEffect, AfterMainEffect
    steps: [Vec<BlitStep>; 2],
    named: Vec<NamedTexture>,
    /// target format -> (flip, copy)
    chain_pipes: HashMap<wgpu::TextureFormat, (wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    captures: (f32, Vec<f32>),
    texture_events: Vec<(usize, String)>,
    texture_overrides: HashMap<(usize, String), usize>,
    clamped: HashMap<usize, wgpu::Sampler>,
    inputs: Option<FrameInputs>,
    staged: Option<frame::StagedFrame>,
    last_time: f32,
    pub log: Vec<String>,
    pub limit_skipped: Vec<String>,
    pub report: String,
    pub load_report: serde_json::Value,
    /// Beat Saber's shaders read `_Time.y + _TimeHelperOffset.y`, a map's the raw `_Time.y`; 0 when
    /// unknown.
    pub time_helper_offset: f32,
    pub skins: Option<std::sync::Arc<ObjectSkins>>,
    pools: Vec<Vec<usize>>,
    /// (_WorldSpaceLightPos0, _LightColor0 linear)
    light: Option<([f32; 4], [f32; 4])>,
    ambient: Ambient,
    fog: Fog,
    /// the game's MAIN_EFFECT_ENABLED
    pub(crate) main_effect: bool,
    game: GameGlobals,
    particle_slots: Vec<ParticleSlot>,
    precise_particles: bool,
    /// (instance, node, parameters)
    field_nodes: Vec<(usize, usize, std::rc::Rc<bsr_particles::field::FieldParams>)>,
    /// (instance, node, collider index, shape in the node's space)
    collider_nodes: Vec<(
        usize,
        usize,
        usize,
        std::rc::Rc<bsr_particles::collide::Geom>,
    )>,
    collider_geoms: HashMap<(i64, u64), std::rc::Rc<bsr_particles::collide::Geom>>,
    collision_world: Option<std::rc::Rc<bsr_particles::collide::CollisionWorld>>,
    /// diagnostic (bsr-shot --vivify-no-collisions)
    pub collisions_off: bool,
    /// diagnostic (bsr-shot --vivify-dump-before): keep the image after the BeforeMainEffect Blits,
    /// GL-oriented
    pub dump_before: bool,
    before_dump: Option<wgpu::Texture>,
    /// Vivify sizes CreateScreenTexture textures from the camera's first frame once
    pub screen_base: Option<[u32; 2]>,
    /// diagnostic (bsr-shot --vivify-particle-states <path part>): the matching systems' particles
    /// after the next frame
    pub particle_debug: Option<(String, Vec<String>)>,
    particle_anchored: Vec<(usize, usize)>,
    video_frames: Vec<crate::vivify::video::VideoFrame>,
    particle_expander: Option<crate::vivify::particles::expander::ParticleExpander>,
    /// native only: wasm has no clock here
    pub frame_cost: Vec<(&'static str, f64)>,
    encode_ms: std::cell::Cell<f64>,
    particle_cost: (f64, f64),
    /// diagnostic (bsr-shot --vivify-ab): only the draws and Blits of programs of this shader
    pub only_shader: Option<String>,
    /// diagnostic (bsr-shot --vivify-mpb): AssignObjectPrefab MaterialPropertyBlock values replaced
    /// by name
    pub mpb_override: Vec<(String, [f32; 4])>,
    /// diagnostic (bsr-shot --vivify-ambient r,g,b): a flat linear ambient
    pub ambient_override: Option<[f32; 3]>,
    /// measurement (bsr-shot): the capture's LightManager walk order, settling main light ties
    pub light_order: Option<Vec<DumpLight>>,
    track_ids: Option<(usize, Vec<Vec<u32>>)>,
    /// song time, per event (parent world matrix, root local pose)
    track_roots: (f32, Vec<Option<(Mat4, (Vec3, Quat, Vec3))>>),
    screen_names: Vec<String>,
    screen: Option<ScreenTextures>,
    scene_flip: Option<wgpu::RenderPipeline>,
    /// (position in `order`, index into `screen_names`)
    grabs: Vec<(usize, usize)>,
    skinned: Vec<SkinnedSlot>,
    game_slots: Vec<GameSlot>,
    mirror_view: mirror_view::MirrorView,
    skin_expander: Option<crate::vivify::skinning::SkinExpander>,
    /// (hand, slot, material, granularity) -> (instance, mesh)
    trail_slots: HashMap<(usize, usize, usize, usize), (usize, usize)>,
    graphic_meshes: Vec<GraphicMesh>,
    line_trails: Vec<instances::LineTrail>,
    /// per pool instance, the saber it follows this frame
    follow: Vec<Option<(usize, Mat4)>>,
    /// a world-space instance's sorting position: its bounds' center
    sort_origins: HashMap<usize, Vec3>,
    depth_used: bool,
    depth_now: bool,
    pub env_depth: bool,
    pub(crate) instantiated: bool,
    /// The main camera's culling mask: its draws of nodes on other layers stay out of the main and
    /// side views.
    pub(crate) main_layers: u32,
    depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    depth_sampler: wgpu::Sampler,
    vertex_lights: VertexLights,
    /// per draw, as the main camera sees the lights
    object_lights: Vec<ObjectLights>,
    material_masks: Vec<u32>,
    /// per material, its VERTEXLIGHT_ON switch bit
    vertex_bits: Vec<u32>,
    light_spans: Option<Vec<(f32, f32)>>,
    light_notes: Vec<String>,
    /// prefab instances built (unlit, maybe lit by vertex lights)
    light_tally: [usize; 2],
    building_span: (f32, f32),
    spawn_frames: Option<SpawnFrames>,
    replay_frames: Option<std::sync::Arc<[f32]>>,
    background: Option<Background>,
    pipe_events: PipelineEvents,
    cameras: Vec<(usize, usize)>,
    /// (instance, node, draws, ms)
    camera_frames: Vec<(usize, usize, usize, f64)>,
    camera_content: HashMap<usize, f32>,
    camera_spans: HashMap<(usize, usize), Vec<(f32, f32)>>,
    rt_reads: Option<Vec<(usize, usize)>>,
    camera_depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    blit_pool: BlitPool,
    probes: Vec<GpuProbe>,
    probe_conv: Option<probes::Convolution>,
    cube_draws: Vec<usize>,
    /// (probe, draws, ms, the six fills' ms)
    probe_frames: Vec<(usize, usize, f64, f64)>,
    /// per (draw, cube face)
    probe_groups: HashMap<(usize, u8), (Vec<Region>, wgpu::BindGroup)>,
    probe_own: HashMap<(usize, u8), wgpu::BindGroup>,
    /// (material, sky instance, its pass draws)
    skies: Vec<(usize, usize, Vec<usize>)>,
    main_skies: sky::MainSkies,
    /// diagnostic (bsr-shot --vivify-no-probes)
    pub probes_off: bool,
    /// diagnostic (bsr-shot --vivify-no-stencil, set before the first frame)
    pub stencil_off: bool,
    /// diagnostic (bsr-shot --vivify-hide-materials a,b)
    pub hide_materials: Vec<String>,
    pub debug_hide: DebugHide,
    hold_last: f32,
    hold_keys: Option<(Vec<PipeKey>, f64)>,
    geo_pipes: HashMap<usize, Vec<wgpu::ComputePipeline>>,
    geo_primed: std::collections::HashSet<usize>,
    geo_out: HashMap<usize, GeometryOutput>,
    geo_faces: HashMap<(usize, u8), wgpu::BindGroup>,
    geo_placeholder: wgpu::Buffer,
    geo_bytes: u64,
    tess_check: std::cell::RefCell<TessellationCheck>,
    last_active: Vec<f32>,
    geo_frame: std::cell::Cell<(usize, u64)>,
    /// (the draw count when listed, the geometry draws)
    geo_list: (usize, Vec<usize>),
    geo_main: Vec<usize>,
    shadows_used: bool,
    shadow_bits: Vec<u32>,
    shadow: Option<shadows::ShadowFrame>,
    shadow_map: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2])>,
    shadow_collect: Option<shadows::Collect>,
    /// (casters drawn, ms)
    shadow_stats: (usize, f64),
    /// diagnostic (bsr-shot --vivify-no-shadows)
    pub shadows_off: bool,
    add_draws: std::collections::HashSet<usize>,
    vertex_lit_draws: std::collections::HashSet<usize>,
    vertex_lit_now: std::cell::Cell<bool>,
    /// per draw the per-pixel lights reaching it (indices into `vertex_lights.pixel`)
    add_lit: HashMap<usize, Vec<u8>>,
    adds: AddDraws,
    local_shadows: shadows::LocalShadows,
    /// per instance and node an Animator's ParticleSystemRenderer m_MaxParticleSize
    particle_max_sizes: Vec<Vec<Option<f32>>>,
    falloff: Option<(wgpu::Texture, wgpu::TextureView, wgpu::Sampler)>,
    audio_link: Option<(wgpu::Texture, wgpu::TextureView, wgpu::Sampler)>,
    audio_theme: [[f32; 4]; 4],
    audio_theme_dirty: bool,
    audio_string: [[f32; 4]; 8],
    audio_link_read: Option<Readback>,
    layer_cams: Vec<LayerCamera>,
    layer_depth_copy: Option<(wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    game_targets: HashMap<[u32; 2], GameTargets>,
    game_copy: HashMap<(wgpu::TextureFormat, bool), (wgpu::RenderPipeline, wgpu::BindGroupLayout)>,
    mirror_keys: Vec<(PipeKey, f32)>,
    halos: halos::Halos,
}
