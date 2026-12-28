//! The draw lists follow the game's order: main by render queue, back to front inside transparent
//! queues; mirror = the main list's MirrorRendererSO._reflectLayers renderers; bloom pre-pass
//! non-light renderers in OnEnable order (descending component PathID); the light lines Add then
//! Max in BloomPrePassLight set order.

use crate::graphics::MirrorQuality;
use crate::material::{self, Family, FamilyMaterial, RenderState};
use bsr_pack::{LevelLayout, Pack, TexelFeatures, TexelFormat, Texture, VERTEX_STRIDE};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use tubes::{TubeDef, TubeDyn, TubeStatic, PART_BODY, PART_LINE, PART_SPRITE};
use wgpu::util::DeviceExt;

mod animations;
mod apply;
mod build;
mod collisions;
mod color;
mod editor;
mod encode;
mod fire;
mod gameplay_lights;
mod geometry;
mod hierarchy;
pub mod legacy_anim;
mod lights;
mod load;
mod materials;
pub(crate) mod particles;
pub mod parts;
pub(crate) mod physics;
pub(crate) mod primitives;
mod properties;
mod rig;
mod spectrogram;
#[cfg(test)]
mod tests;
mod textures;
mod tube_rig;
pub(crate) mod tubes;
mod video;

pub use animations::LegacyRig;
use apply::DirtySet;
use collisions::CollisionRig;
use color::linear4;
pub use color::{gamma_to_linear, linear_to_gamma, srgb_to_linear};
pub use editor::EnvBox;
use fire::{fire_roles, fire_start_values, FireFx};
use gameplay_lights::FloorTileRig;
use geometry::GeoScene;
use hierarchy::{trs_normal, CullDyn};
use lights::{dir_light_rig, SDF_POINTS};
pub use lights::{SceneUniforms, COLOR_ARRAY_CAPACITY};
use properties::{
    float_bit, prop_code, FX_ALPHA_GRADIENT_INTENSITY, FX_CUSTOM_PADDING, FX_DISPLACEMENT_AXES,
    FX_MAIN_ST, FX_PROPERTIES, FX_START_TIME, SPEC_PROPERTIES,
};
pub use properties::{
    DrawData, PROP_COLOR, PROP_EMISSION_COLOR, PROP_EMISSION_TEX_COLOR, PROP_PARALLAX_COLOR,
    PROP_PPL_COLOR, PROP_RIM_LIGHT_COLOR, PROP_SECONDARY_COLOR, PROP_SPRITE_COLOR,
};
use rig::{FxBind, InstTwin, RigBinding};
use spectrogram::{eval_unity_curve, SpecRow};
pub(crate) use textures::unsupported_texture;
pub use textures::{runtime_mip_chain, TexelUpload};
use textures::{texel_fallback, texture_format};
use video::VideoScreen;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PassKind {
    Main,
    Mirror,
    Prepass,
    /// _CameraDepthTexture: the opaque queues' ShadowCaster passes.
    SoftDepth,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PipelineKey {
    pub family: Family,
    pub defines: BTreeSet<String>,
    pub state: RenderState,
    pub pass: PassKind,
}

#[derive(Clone, Copy)]
pub struct Draw {
    pub pipeline: u32,
    pub material: u32,
    pub queue: i32,
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: i32,
    /// The draw-data slot (env renderers) or the tube index (tube parts).
    pub instance: u32,
    pub count: u32,
    pub center: Vec3,
    /// Pre-pass order: (registering component PathID, instance index).
    pub rank: (i64, i64),
    /// Indirect over its live particles.
    pub indirect: Option<u32>,
    /// Unity layer (a Vivify prefab camera's culling mask).
    pub layer: u8,
}

struct NodeInfo {
    parent: Option<u32>,
    children: Vec<u32>,
    name: String,
    rest: Mat4,
    mesh: Option<u32>,
    hidden: bool,
    /// Not the serialized-inactive state, which a light-show SetActive overrides.
    hidden_fixed: bool,
    prefab_root: bool,
    inactive: bool,
    layer: u32,
    /// A tube controller's mesh no light of its own drives (the generated parts replace it).
    tube_baked: bool,
    in_tube: bool,
    mirror: bool,
    light_id: bool,
    /// DisableWhenMirrorIsEnabled.
    disable_when_mirror: bool,
    /// An index into `EnvScene::parts` (NO_PART: none); hides the node's own renderers only.
    part: u16,
}

/// Instance 0 is the scene; ring clones (TrackLaneRingsManager spawns) copy a prefab template's
/// subtree.
struct Instance {
    order: Vec<u32>,
    pos: HashMap<u32, u32>,
    /// None = world.
    parent: Option<u32>,
    parent_inst: u32,
    local: Vec<Mat4>,
    world: Vec<Mat4>,
    visible: Vec<bool>,
    alive: Vec<bool>,
    go_active: Vec<bool>,
    go_toggled: Vec<bool>,
    renderer_on: Vec<bool>,
    slot: Vec<Option<u32>>,
    parent_pos: Vec<u32>,
    /// One past the last position of each position's subtree (`order` is preorder).
    end: Vec<u32>,
    /// (instance, position); the instance is an earlier one.
    parent_at: Option<(u32, u32)>,
    child_instances: Vec<u32>,
}

struct TubeInst {
    def: u32,
    unit: u32,
    instance: u32,
    pos: u32,
    /// None: the tube's node.
    box_pos: Option<u32>,
    sprite_pos: Option<u32>,
}

struct MaterialRes {
    fm: FamilyMaterial,
    family: Family,
    queue: i32,
    group: u32,
    entry: Value,
    textures: Vec<Option<u32>>,
}

pub struct MirrorRig {
    pub plane_node: Option<u32>,
}

pub struct EnvScene {
    nodes: Vec<NodeInfo>,
    extras: Vec<Value>,
    materials: Vec<Option<MaterialRes>>,
    material_by_name: HashMap<String, u32>,
    /// per mesh: (material, first_index, index_count, base_vertex, local bounds center)
    prims: Vec<Vec<(u32, u32, u32, i32, Vec3)>>,
    instances: Vec<Instance>,
    draw_data: Vec<DrawData>,
    /// per slot: (code, color) x 2 the light show starts every frame from
    base_props: Vec<([f32; 4], [f32; 4], f32, f32)>,
    binding: RigBinding,
    eye: Vec3,
    pub name: String,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    pub draw_buffer: wgpu::Buffer,
    pub tube_static_buffer: wgpu::Buffer,
    pub tube_dyn_buffer: wgpu::Buffer,
    pub scene: SceneUniforms,
    /// None: the game's black-cube default.
    pub probe_views: [Option<wgpu::TextureView>; 2],
    /// BakedLightDataLoader's _LightMap1 / _LightMap2 (None: black).
    pub lightmap_views: [Option<wgpu::TextureView>; 2],
    pub pipelines: Vec<PipelineKey>,
    pipeline_index: HashMap<PipelineKey, u32>,
    material_groups: Vec<wgpu::BindGroup>,
    /// maincore's TrackMirror without its _NormalTex, for an environment without its own
    track_mirror_fallback: Option<u32>,
    pub main: Vec<Draw>,
    pub mirror: Vec<Draw>,
    /// No rendered mirror: Mirror renderers draw their `_noMirrorMaterial`,
    /// DisableWhenMirrorIsEnabled objects show.
    pub mirror_quality: crate::graphics::MirrorQuality,
    /// MainEffectContainer.PostProcessEnabled: false draws the tubes' baked 3-slice sprites.
    pub post_process: bool,
    main_effect_materials: bool,
    /// "lighting" darkens the directional lights, "sky" the background gradient, "beat-lines" /
    /// "floor-tiles" light none of theirs, "chroma" draws no Chroma geometry.
    pub parts: Vec<crate::env::parts::EnvPart>,
    part_hidden: Vec<bool>,
    hidden_keys: Vec<String>,
    /// Theater's screen light takes the first free.
    pub dir_used: [bool; 5],
    pub prepass_before: Vec<Draw>,
    pub prepass_after: Vec<Draw>,
    /// (pipeline, first tube, tube count) for Add then Max.
    pub lines: Vec<(u32, u32, u32)>,
    tube_defs: Vec<TubeDef>,
    tube_defs_of: HashMap<u32, Vec<u32>>,
    tubes: Vec<TubeInst>,
    tube_dyn: Vec<TubeDyn>,
    /// (first, count) and how many were lit last frame.
    beat_effect_slots: (u32, u32),
    beat_effects_lit: u32,
    /// (first, count) and how many were lit last frame.
    beat_line_slots: (u32, u32),
    beat_lines_lit: u32,
    /// Ice.FloorLightTilesGrid's streak tiles.
    floor_tiles: Option<FloorTileRig>,
    dirty: DirtySet,
    tube_dirty: DirtySet,
    full_upload: bool,
    slot_pos: Vec<(u32, u32)>,
    slot_hidden: Vec<bool>,
    /// CSR, ascending.
    unit_prev: Vec<([f32; 4], bool)>,
    unit_lin: Vec<[f32; 4]>,
    slot_unit_off: Vec<u32>,
    slot_unit_list: Vec<u32>,
    slot_flag: Vec<bool>,
    recompute: Vec<u32>,
    ranges: Vec<(u32, u32, u32)>,
    mirror_slots: Vec<u32>,
    /// (base vertex, first index)
    box_mesh: (i32, u32),
    sprite_mesh: (i32, u32),
    /// by (material, glow texture)
    sprite_groups: HashMap<(u32, Option<u32>), u32>,
    tex_by_file: HashMap<String, u32>,
    views: Vec<wgpu::TextureView>,
    texture_records: Vec<Texture>,
    samplers: HashMap<(u32, u32, u32, u32), wgpu::Sampler>,
    white_view: wgpu::TextureView,
    default_sampler: wgpu::Sampler,
    material_layout: wgpu::BindGroupLayout,
    pub mirror_rig: MirrorRig,
    pub lighting: Value,
    _textures: Vec<wgpu::Texture>,
    pub stats: EnvStats,
    pub particles: Option<crate::env::particles::EnvParticles>,
    /// (base vertex, first index, index count)
    particle_quad: (i32, u32, u32),
    particle_meshes: HashMap<String, (i32, u32, u32)>,
    /// Queue <= 2500 renderers whose shader has a ShadowCaster pass.
    pub soft_depth: Vec<Draw>,
    /// (base vertex, first index, index count) per GeometryType.
    chroma_meshes: [(i32, u32, u32); 7],
    chroma_sources: Value,
    geo: GeoScene,
    /// And _fakeBloomIntensityMultiplier, by tube index.
    tube_statics: Vec<TubeStatic>,
    tube_fake: Vec<f32>,
    /// u32::MAX: none.
    unit_tube: Vec<u32>,
    /// (first entry in the scene's store, length, _ColorsArrayOffset)
    color_array_of: HashMap<u32, (u32, u32, f32)>,
    /// MaterialPropertyBlockPositionUpdater: (draw-data slot, the renderer's position, the
    /// target's).
    target_points: Vec<(u32, u32, u32)>,
    /// -1: none.
    fx_prev: Vec<f32>,
    tube_end_width: Vec<f32>,
    spec_rows: Vec<SpecRow>,
    spectrum: [f32; 64],
    /// TextureIntSwitchEventEffect per rig.tex_switches: (main draws, mirror draws: list index, the
    /// material group per switch value (None: not in the pack), the draw's own group), the value
    /// index drawn now.
    tex_switch_draws: Vec<(
        Vec<(u32, Vec<Option<u32>>, u32)>,
        Vec<(u32, Vec<Option<u32>>, u32)>,
        i32,
    )>,
    fires: Vec<FireFx>,
    /// BloomPrePassBackgroundNonLightInstancedGroupRenderer members' pre-pass slots.
    inst_twins: Vec<InstTwin>,
    /// TextureProcessor3D's `_LookupTexture3D` in the scene store: (first entry, rows, cols,
    /// depth).
    lookup: Option<(u32, u32, u32, u32)>,
    /// (scene position of the node, its _SDFPointArray slot)
    sdf_nodes: Vec<(u32, u32)>,
    sdf_radius: [f32; SDF_POINTS],
    collision: Option<CollisionRig>,
    tube_coll: Vec<[f32; 4]>,
    /// u32::MAX: none.
    tube_hit: Vec<u32>,
    pub collisions_enabled: bool,
    unit_override: Vec<Option<([f32; 4], bool)>>,
    pub bundles_dirty: bool,
    video: Option<VideoScreen>,
    pub legacy: LegacyRig,
    cull_dynamic: Vec<CullDyn>,
    pub pipelines_added: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EnvStats {
    pub nodes: usize,
    pub draws: usize,
    pub simple_lit_draws: usize,
    pub particle_draws: usize,
    pub tube_parts: usize,
    pub tubes: usize,
    pub debug_draws: usize,
    pub skipped_unported: usize,
    pub mirror_draws: usize,
    pub prepass_draws: usize,
    pub hidden_nodes: usize,
    pub textures: usize,
    pub texture_bytes: usize,
    /// No BC / float32 filtering on the device.
    pub fallback_textures: usize,
    pub pipelines: usize,
    pub async_compiles: usize,
    pub shader_modules: usize,
    pub dir_lights: usize,
    pub geometry_objects: usize,
    pub geometry_draws: usize,
}

/// EffectPoolsManualInstaller's BeatEffect pool starts at 24 and grows.
pub const BEAT_EFFECT_SLOTS: u32 = 64;

/// BeatLineManager's active lines: the distinct note keys of the lead window.
pub const BEAT_LINE_SLOTS: u32 = 64;

pub const FLOOR_TILE_SLOTS: u32 = 256;

const DEBUG_UNPORTED: bool = false;

/// binding 2k+1 = texture, 2k+2 = sampler
pub const TEXTURE_SLOTS: u32 = 9;

impl EnvScene {
    pub fn color_array_used(&self) -> usize {
        let arrays = self
            .color_array_of
            .values()
            .map(|&(base, count, _)| (base + count) as usize)
            .max()
            .unwrap_or(0);
        arrays.max(
            self.lookup
                .map_or(0, |(base, r, c, d)| (base + r * c * d) as usize),
        )
    }

    pub fn extras(&self) -> &[Value] {
        &self.extras
    }

    /// Unknown keys are kept for a later part list ("chroma" before a Chroma show binds); applied
    /// by the next refresh / bind.
    pub fn set_hidden_parts(&mut self, keys: &[String]) {
        self.hidden_keys = keys.to_vec();
        self.part_hidden = self
            .parts
            .iter()
            .map(|p| self.hidden_keys.contains(&p.key))
            .collect();
    }

    /// False when the environment has no such part.
    pub fn part_is_hidden(&self, key: &str) -> bool {
        self.parts
            .iter()
            .zip(&self.part_hidden)
            .any(|(p, &h)| h && p.key == key)
    }

    pub fn parts_json(&self) -> String {
        crate::env::parts::to_json(&self.parts)
    }

    pub fn upload(&mut self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.draw_buffer, 0, bytemuck::cast_slice(&self.draw_data));
        self.dirty.clear();
    }

    /// _reflectionPlaneTransform: (point − up·0.001, up).
    pub fn mirror_plane(&self) -> Option<(Vec3, Vec3)> {
        if self.mirror.is_empty() && self.mirror_slots.is_empty() {
            return None;
        }
        let w = match self.mirror_rig.plane_node {
            Some(n) => self.node_world(n)?,
            None => Mat4::IDENTITY,
        };
        let up = w.transform_vector3(Vec3::Y).normalize();
        let p = w.transform_point3(Vec3::ZERO) - up * 0.001;
        Some((p, up))
    }

    /// The TrackMirror CustomNotes' `trackmirror_replace` takes.
    pub fn track_mirror_group(&self) -> Option<&wgpu::BindGroup> {
        let own = self
            .material_by_name
            .get("TrackMirror")
            .and_then(|&mi| self.materials[mi as usize].as_ref())
            .filter(|r| r.family == Family::Mirror)
            .map(|r| r.group);
        own.or(self.track_mirror_fallback)
            .map(|g| &self.material_groups[g as usize])
    }

    pub fn mirrors_drawn(&self) -> bool {
        self.mirror_slots
            .iter()
            .any(|&s| self.draw_data[s as usize].extra[0] > 0.5)
    }
}

pub const VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: VERTEX_STRIDE as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Unorm8x4,
            offset: 40,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 44,
            shader_location: 3,
        },
        // Unity uv2: a data channel (MESH_PACKING ids) or the lightmap uv
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 52,
            shader_location: 4,
        },
        // WaterLit's normal map
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 24,
            shader_location: 5,
        },
        // Unity uv3: a data channel (CustomParticles SPECTROGRAM_COLOR band and threshold)
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 60,
            shader_location: 6,
        },
    ],
};
