//! An environment pack on the GPU: geometry, textures, node world matrices, materials resolved to shader families, the
//! directional-light rig, the tube lights, and the draw lists of every pass in the game's order:
//! - main: render queue; back to front inside transparent queues;
//! - mirror: the main list's reflected renderers (MirrorRendererSO._reflectLayers), the mirror surfaces left out;
//! - bloom pre-pass BeforeBlur / AfterBlur: the non-light renderers in list order (OnEnable runs in descending component
//!   PathID; instances of a group in its _renderers order);
//! - the pre-pass light lines: Add then Max, one instanced draw each in the BloomPrePassLight set order.
//!
//! Per frame (`apply`) only what the light show changed is recomputed and uploaded, as merged runs of changed slots.

use crate::graphics::MirrorQuality;
use crate::material::{self, Family, FamilyMaterial, RenderState};
use crate::tubes::{self, TubeDef, TubeDyn, TubeStatic, PART_BODY, PART_LINE, PART_SPRITE};
use bsr_pack::{LevelLayout, Pack, TexelFormat, Texture, VERTEX_STRIDE};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use wgpu::util::DeviceExt;

/// DrawData.extra.y / .z property codes (shaders/common.wgsl PROP_*).
pub const PROP_COLOR: f32 = 1.0;
pub const PROP_PPL_COLOR: f32 = 2.0;
pub const PROP_EMISSION_TEX_COLOR: f32 = 3.0;
pub const PROP_EMISSION_COLOR: f32 = 4.0;
pub const PROP_SPRITE_COLOR: f32 = 5.0;
pub const PROP_PARALLAX_COLOR: f32 = 6.0;
pub const PROP_SECONDARY_COLOR: f32 = 7.0;
pub const PROP_RIM_LIGHT_COLOR: f32 = 8.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct DrawData {
    pub world: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 4],
    /// The MaterialPropertyBlock colors of the properties `extra.y` / `extra.z` name (linear: SetColor converts in a
    /// linear-space project).
    pub color: [f32; 4],
    pub color2: [f32; 4],
    /// Per-renderer family data (ParametricBoxFakeGlow: _SizeParams).
    pub params: [f32; 4],
    /// x: drawn, y / z: the property codes of `color` / `color2`, w: the FX_* bits set.
    pub extra: [f32; 4],
    /// FloatFx material floats on the property block (FX_PROPERTIES components 0-3).
    pub fx: [f32; 4],
    /// The spectrogram rows' floats (SPEC_PROPERTIES) and FX_PROPERTIES components 4-7.
    pub fx2: [f32; 4],
    /// _DisplacementAxisMultiplier (FX_DISPLACEMENT_AXES) or _MainTex_ST (FX_MAIN_ST).
    pub vec: [f32; 4],
}

/// The material floats a FloatFx target can set on a renderer: their `fx` / `fx2` component (0-7) and DrawData.extra.w
/// bit (shaders/common.wgsl FX_*). Shared components belong to properties no material has together.
const FX_PROPERTIES: [(&str, usize, u32); 12] = [
    ("_TimeOffset", 0, 1),
    ("_MaskStrength", 1, 2),
    ("_EmissionMaskIntensity", 2, 4),
    ("_SecondaryEmissionMaskIntensity", 3, 8),
    ("_OcclusionDetailIntensity", 1, 256),
    ("_IridescenceColorInfluence", 7, 512),
    ("_DisplacementStrength", 5, 32),
    ("_EmissionGradientPosition", 6, 1024),
    ("_SDFNoiseIntensity", 1, 2048),
    ("_SDFNoiseScale", 7, 4096),
    ("_EmissionBrightness", 2, 8192),
    ("_DissolveProgress", 4, 262144),
];
/// MaterialPropertyBlockColorSetter's _alphaProperty `_EmissionGradientIntensity`: the shader reads the block's
/// _EmissionTexColor.a for it.
const FX_ALPHA_GRADIENT_INTENSITY: u32 = 16384;
/// VertexDisplacementFloatFxGroupEffectTarget's _DisplacementAxisMultiplier: DrawData.vec.
const FX_DISPLACEMENT_AXES: u32 = 32768;
/// CombineGroupIdToVector4FloatFxGroupEffectTarget on CustomParticles blocks: _MainTex_ST in DrawData.vec,
/// _CustomPadding in fx2.xy.
const FX_MAIN_ST: u32 = 65536;
const FX_CUSTOM_PADDING: u32 = 131072;
/// SDFArrayManager's _SDFPointArray capacity.
const SDF_POINTS: usize = 4;
/// The spectrogram rows' properties: their `fx2` component and extra.w bit.
const SPEC_PROPERTIES: [(&str, usize, u32); 3] = [("_DistortionStrength", 0, 16), ("_DisplacementStrength", 1, 32), ("_SpectrogramData", 2, 64)];
/// FireEffect's _StartTime on a flipbook renderer's block: DrawData.fx2.w.
const FX_START_TIME: u32 = 128;

/// A FireEffect (ContinuousFireEffect / BurstFireEffect): its parameters, the segments its element's color events
/// start, and the renderers its roles drive.
struct FireFx {
    burst: bool,
    fade_in: f32,
    fade_out: f32,
    sustain: f32,
    flip_sustain: Option<Vec<[f32; 4]>>,
    bloom_sustain: Option<Vec<[f32; 4]>>,
    flip_fade_out: Option<Vec<[f32; 4]>>,
    bloom_fade_out: Option<Vec<[f32; 4]>>,
    bloom_mul: f32,
    use_emission: bool,
    point_light: [f32; 4],
    /// [start, end) per enabling event (continuous: end = the next event; burst: start + _fadeOutDuration)
    segments: Vec<(f32, f32)>,
    /// (instance, position) of the flipbook / bloom renderers (toggled with the effect) and the draw slots of each role
    toggled: Vec<(u32, u32)>,
    flip_slots: Vec<u32>,
    bloom_slots: Vec<u32>,
    fixture_slots: Vec<u32>,
    /// the last applied (segment, flipbook alpha, bloom alpha, active)
    last: Option<(i32, f32, f32, bool)>,
}

/// SpectrogramRowPropertyAnimator (`property` = multiplier · curve(ProcessedSamples[band]) on its controller's
/// renderers) or SpectrogramRow (the raw sample as _SpectrogramData).
struct SpecRow {
    band: usize,
    component: usize,
    bit: u32,
    /// _multiplier (SpectrogramMultiplierFloatFxEffectTarget.SetMultiplier replaces it)
    multiplier: f32,
    /// the AnimationCurve keys [time, value, inSlope, outSlope]; None: SpectrogramRow's raw sample
    curve: Option<Vec<[f32; 4]>>,
    slots: Vec<u32>,
    /// (instance, position) of the animator's node and its property: what a SpecMul FloatFx target names
    target: (u32, u32),
    property: String,
    last: f32,
}

impl FireFx {
    /// (segment, flipbook alpha, bloom alpha, running) at song time `now`.
    fn state(&self, now: f32) -> (i32, f32, f32, bool) {
        let idx = self.segments.iter().rposition(|s| s.0 <= now).map_or(-1, |i| i as i32);
        if idx < 0 {
            return (-1, 0.0, 0.0, false);
        }
        let (start, end) = self.segments[idx as usize];
        let curve = |c: &Option<Vec<[f32; 4]>>, t: f32, d: f32| c.as_ref().map_or(d, |k| crate::tubes::eval_curve(k, t));
        if self.burst {
            let prog = (now - start) / self.fade_out.max(1e-6);
            if prog > 1.0 {
                return (idx, 0.0, 0.0, false);
            }
            return (idx, curve(&self.flip_fade_out, prog, 1.0), curve(&self.bloom_fade_out, prog, 0.0), true);
        }
        if now > end {
            return (idx, 0.0, 0.0, false);
        }
        let inv = |a: f32, b: f32, v: f32| if b <= a { if v >= b { 1.0 } else { 0.0 } } else { ((v - a) / (b - a)).clamp(0.0, 1.0) };
        let t = inv(start, (start + self.fade_in).min(end), now);
        let t2 = 1.0 - inv((end - self.fade_out).max(start), end, now);
        let out_quad = 1.0 - (1.0 - t) * (1.0 - t);
        let in_out = if t2 < 0.5 { 2.0 * t2 * t2 } else { 1.0 - 2.0 * (1.0 - t2) * (1.0 - t2) };
        let env = out_quad * in_out;
        let st = (now - start) / self.sustain.max(1e-6);
        (idx, env * curve(&self.flip_sustain, st, 1.0), env * curve(&self.bloom_sustain, st, 1.0), true)
    }
}

/// Unity's AnimationCurve.Evaluate over [time, value, inSlope, outSlope] keys: clamped, cubic Hermite, an infinite
/// tangent holds the left key.
fn eval_unity_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    let n = keys.len();
    if n == 0 {
        return t;
    }
    if n == 1 || t <= keys[0][0] {
        return keys[0][1];
    }
    if t >= keys[n - 1][0] {
        return keys[n - 1][1];
    }
    let mut i = 0;
    while i < n - 2 && t > keys[i + 1][0] {
        i += 1;
    }
    let (k0, k1) = (keys[i], keys[i + 1]);
    let dt = k1[0] - k0[0];
    if dt <= 0.0 {
        return k1[1];
    }
    let (m0, m1) = (k0[3] * dt, k1[2] * dt);
    if !m0.is_finite() || !m1.is_finite() {
        return k0[1];
    }
    let u = (t - k0[0]) / dt;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * k0[1] + (u3 - 2.0 * u2 + u) * m0 + (-2.0 * u3 + 3.0 * u2) * k1[1] + (u3 - u2) * m1
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DebugParams {
    color: [f32; 4],
    flags: [f32; 4],
}

/// LightManager's five directional-light slots (_DirectionalLightDirections / Colors / Positions / Radii).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub dir_direction: [[f32; 4]; 5],
    pub dir_color: [[f32; 4]; 5],
    pub dir_pos_radius: [[f32; 4]; 5],
    /// BakedReflectionProbe.Start: _ReflectionProbePosition, _ReflectionProbeBoundsMin/Max (world-axis aligned).
    pub probe_pos: [f32; 4],
    pub probe_min: [f32; 4],
    pub probe_max: [f32; 4],
    /// _LightProbeLightBakeIdA..F (0 at load).
    pub probe_bake: [[f32; 4]; 6],
    /// _LightmapLightBakeIdA..F (linear rgb).
    pub lightmap_bake: [[f32; 4]; 6],
    pub spectrum: [[f32; 4]; 16],
    /// SDFArrayManager's _SDFPointArray: world position and sqrtRadius per SDFPoint.
    pub sdf_points: [[f32; 4]; SDF_POINTS],
    /// Every ColorArrayLightWithIds' _ColorsArray (linear) back to back; a renderer's DrawData.params = (_MeshPackingId,
    /// its array's first entry, _ColorsArrayOffset, length).
    pub color_arrays: [[f32; 4]; COLOR_ARRAY_CAPACITY],
}

/// The game's environments use 136 at most.
pub const COLOR_ARRAY_CAPACITY: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PassKind {
    /// The camera's frame (8-bit sRGB MSAA, depth / stencil).
    Main,
    /// MirrorRendererSO's reflection: the frame's formats through the mirrored view.
    Mirror,
    /// The bloom pre-pass light buffer (RGB111110Float, no depth).
    Prepass,
    /// _CameraDepthTexture: the opaque queues' ShadowCaster passes, depth only, single-sampled.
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
    /// first_instance: the draw-data slot (env renderers) or the tube index (tube parts).
    pub instance: u32,
    /// Instances: 1, or a Chroma geometry group's consecutive slots (one instanced draw for identical objects).
    pub count: u32,
    /// World-space bounds center, for back-to-front order.
    pub center: Vec3,
    /// The non-light list rank (registering component PathID, instance index) of a pre-pass draw.
    pub rank: (i64, i64),
    /// A particle system's draw: its index in the particle draws (indirect over its live particles).
    pub indirect: Option<u32>,
    /// The GameObject's Unity layer (a Vivify prefab camera's culling mask).
    pub layer: u8,
}

struct NodeInfo {
    parent: Option<u32>,
    children: Vec<u32>,
    name: String,
    rest: Mat4,
    mesh: Option<u32>,
    /// Hidden by its own tags (`hidden_by_tags`).
    hidden: bool,
    /// Hidden by its tags other than serialized-inactive, which a light-show SetActive overrides.
    hidden_fixed: bool,
    prefab_root: bool,
    /// activeSelf false.
    inactive: bool,
    layer: u32,
    /// A tube's controller mesh no light of its own drives (the generated parts replace it).
    tube_baked: bool,
    /// A tube node or under one: its neon / sprite meshes are the tube's parts.
    in_tube: bool,
    /// A Mirror component's renderer.
    mirror: bool,
    light_id: bool,
    /// DisableWhenMirrorIsEnabled: hidden while the mirror renders.
    disable_when_mirror: bool,
    /// The environment part (an index into `EnvScene::parts`; NO_PART: none). A hidden part hides the node's own
    /// renderers only, not its subtree.
    part: u16,
}

/// A drawable copy of part of the node tree: instance 0 is the scene; ring clones (TrackLaneRingsManager spawns)
/// copy a prefab template's subtree under their manager node.
struct Instance {
    /// Nodes in parent-before-child order.
    order: Vec<u32>,
    /// node -> position in `order`.
    pos: HashMap<u32, u32>,
    /// The node the subtree hangs under (clones), None = world: a node of instance `parent_inst` (an earlier instance:
    /// the rings of a Chroma copy of a ring manager hang under the copied manager).
    parent: Option<u32>,
    parent_inst: u32,
    local: Vec<Mat4>,
    world: Vec<Mat4>,
    /// `alive` and the node's environment part shown.
    visible: Vec<bool>,
    /// Active in the hierarchy: what the children inherit (hidden parts act on `visible` only).
    alive: Vec<bool>,
    /// Light-show GameObject toggles.
    go_active: Vec<bool>,
    /// A light-show toggle's SetActive replaces the serialized activeSelf.
    go_toggled: Vec<bool>,
    renderer_on: Vec<bool>,
    /// Draw-data slot (nodes with a mesh).
    slot: Vec<Option<u32>>,
    /// The parent's position (u32::MAX: a root of the instance).
    parent_pos: Vec<u32>,
    /// One past the last position of each position's subtree (`order` is preorder: a subtree is a contiguous range).
    end: Vec<u32>,
    /// A clone's parent node: (its instance, its position there; the instance is an earlier one).
    parent_at: Option<(u32, u32)>,
    /// The later instances parented to a node of this one, ascending.
    child_instances: Vec<u32>,
}

struct TubeInst {
    def: u32,
    unit: u32,
    instance: u32,
    pos: u32,
    /// The box / 3-slice sprite controller's own node position (None: the tube's node): its renderer draws while that
    /// GameObject is active.
    box_pos: Option<u32>,
    sprite_pos: Option<u32>,
}

/// Where each light-show table entry lands in the scene.
#[derive(Default)]
struct RigBinding {
    transforms: Vec<Option<(u32, u32)>>,
    toggles: Vec<Option<(u32, u32, bool)>>,
    dir_lights: Vec<Option<(u32, u32)>>,
    /// unit -> (slots it colors, property code)
    units: Vec<(Vec<u32>, f32)>,
    /// ParticleSystemLightWithId(s) units: (unit, the system node)
    particles: Vec<(u32, u32)>,
    /// ColorArrayLightWithIds slots: (unit, its entry in SceneUniforms.color_arrays)
    color_arrays: Vec<(u32, u32)>,
    /// rig.fx -> what its value reaches (None: not applied here)
    fx: Vec<Option<FxBind>>,
}

/// Where a FloatFx target's value lands.
enum FxBind {
    /// A material float on the property blocks of the target's renderers and its subtree's.
    Float { slots: Vec<u32>, component: usize, bit: u32 },
    /// Parametric3SliceSpriteController.widthEnd of the tubes whose baked sprite the target's controller draws.
    WidthEnd { tubes: Vec<u32> },
    /// SpectrogramMultiplierFloatFxEffectTarget: the multiplier of its animator's rows.
    SpecMul { rows: Vec<u32> },
    /// FloatSDFPointScaleEffect: the SDFPoint's sqrtRadius.
    SdfRadius { point: u32 },
    /// VertexDisplacementFloatFxGroupEffectTarget: _DisplacementAxisMultiplier on its controller's renderers.
    Vector { slots: Vec<u32>, bit: u32 },
    /// FloatTextureProcessor3DMaterialSwitchEffectTarget (SetGridMaterial): per draw (list: 0 main, 1 mirror, 2 soft
    /// depth; its index there; the material group of each _materialArray entry).
    MatSwitch { draws: Vec<(u8, u32, Vec<u32>)> },
    /// CombineGroupIdToVector4FloatFxGroupEffectTarget: the whole vector SetVector'd on the renderer block, _MainTex_ST
    /// (DrawData.vec) or _CustomPadding (fx2.xy).
    MatVec4 { slots: Vec<u32>, padding: bool },
}

struct MaterialRes {
    fm: FamilyMaterial,
    family: Family,
    queue: i32,
    group: u32,
    entry: Value,
    /// the texture of each of the family's slots (pack texture index)
    textures: Vec<Option<u32>>,
}

pub struct MirrorRig {
    pub plane_node: Option<u32>,
}

pub struct EnvScene {
    nodes: Vec<NodeInfo>,
    extras: Vec<Value>,
    /// per pack material: its resolution (None: not drawn)
    materials: Vec<Option<MaterialRes>>,
    material_by_name: HashMap<String, u32>,
    /// per mesh: (material, first_index, index_count, base_vertex, local bounds center)
    prims: Vec<Vec<(u32, u32, u32, i32, Vec3)>>,
    instances: Vec<Instance>,
    draw_data: Vec<DrawData>,
    /// the per-slot property state the light show starts every frame from (code, color) x 2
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
    /// The reflection probe's two cubemaps (None: the game's black-cube default).
    pub probe_views: [Option<wgpu::TextureView>; 2],
    /// BakedLightDataLoader's _LightMap1 / _LightMap2 (None: black).
    pub lightmap_views: [Option<wgpu::TextureView>; 2],
    pub pipelines: Vec<PipelineKey>,
    pipeline_index: HashMap<PipelineKey, u32>,
    material_groups: Vec<wgpu::BindGroup>,
    pub main: Vec<Draw>,
    pub mirror: Vec<Draw>,
    /// Without a rendered mirror the next build draws every Mirror renderer with its `_noMirrorMaterial` and the
    /// DisableWhenMirrorIsEnabled objects.
    pub mirror_quality: crate::graphics::MirrorQuality,
    /// MainEffectContainer.PostProcessEnabled: false draws the tubes' baked 3-slice sprites (TubeBloomPrePassLight:
    /// `!_mainEffectPostProcessEnabled || _forceUseBakedGlow`).
    pub post_process: bool,
    /// The materials' MAIN_EFFECT_ENABLED state (on at load).
    main_effect_materials: bool,
    /// The environment's parts, each one's hidden state and the hidden keys it came from: a hidden part's renderers
    /// draw nothing; "lighting" darkens the directional lights, "sky" the background gradient, "beat-lines" /
    /// "floor-tiles" light none of theirs, "chroma" draws no Chroma geometry.
    pub parts: Vec<crate::env_parts::EnvPart>,
    part_hidden: Vec<bool>,
    hidden_keys: Vec<String>,
    /// The LightManager slots the light show's lights take this frame (Theater's screen light takes the first free).
    pub dir_used: [bool; 5],
    pub prepass_before: Vec<Draw>,
    pub prepass_after: Vec<Draw>,
    /// The pre-pass line draws: (pipeline, first tube, tube count) for Add then Max.
    pub lines: Vec<(u32, u32, u32)>,
    tube_defs: Vec<TubeDef>,
    /// node -> its tube records (indices into tube_defs)
    tube_defs_of: HashMap<u32, Vec<u32>>,
    tubes: Vec<TubeInst>,
    tube_dyn: Vec<TubeDyn>,
    /// The note spawn flashes' light slots in the tube buffers: (first, count); and how many were lit last frame.
    beat_effect_slots: (u32, u32),
    beat_effects_lit: u32,
    /// The BeatLines' tube slots (first, count) and how many were lit.
    beat_line_slots: (u32, u32),
    beat_lines_lit: u32,
    /// Ice.FloorLightTilesGrid's streak tiles.
    floor_tiles: Option<FloorTileRig>,
    /// Per-frame dirty tracking (`apply`).
    dirty: DirtySet,
    tube_dirty: DirtySet,
    full_upload: bool,
    slot_pos: Vec<(u32, u32)>,
    slot_hidden: Vec<bool>,
    /// per unit: the color / visibility last applied and its converted (linear) color; per slot: its units (CSR,
    /// ascending), a recompute flag
    unit_prev: Vec<([f32; 4], bool)>,
    unit_lin: Vec<[f32; 4]>,
    slot_unit_off: Vec<u32>,
    slot_unit_list: Vec<u32>,
    slot_flag: Vec<bool>,
    recompute: Vec<u32>,
    ranges: Vec<(u32, u32, u32)>,
    mirror_slots: Vec<u32>,
    /// (box geometry base vertex, first index) of the appended ParametricBox and 3-slice sprite meshes
    box_mesh: (i32, u32),
    sprite_mesh: (i32, u32),
    /// sprite material groups by (material, glow texture)
    sprite_groups: HashMap<(u32, Option<u32>), u32>,
    tex_by_file: HashMap<String, u32>,
    views: Vec<wgpu::TextureView>,
    texture_records: Vec<Texture>,
    samplers: HashMap<(u32, u32, u32, u32), wgpu::Sampler>,
    white_view: wgpu::TextureView,
    default_sampler: wgpu::Sampler,
    material_layout: wgpu::BindGroupLayout,
    pub mirror_rig: MirrorRig,
    /// lighting.json
    pub lighting: Value,
    _textures: Vec<wgpu::Texture>,
    pub stats: EnvStats,
    pub particles: Option<crate::particles::EnvParticles>,
    /// (base vertex, first index, index count) of the billboard quad and the particle meshes in the scene buffers.
    particle_quad: (i32, u32, u32),
    particle_meshes: HashMap<String, (i32, u32, u32)>,
    /// The soft-depth pass's casters (queue <= 2500 renderers whose shader has a ShadowCaster pass).
    pub soft_depth: Vec<Draw>,
    /// Chroma geometry: the primitives' (base vertex, first index, index count) in the scene buffers (GeometryType
    /// order), the pack's environment-material sources, the bound show's objects.
    chroma_meshes: [(i32, u32, u32); 7],
    chroma_sources: Value,
    geo: GeoScene,
    /// The tubes' static blocks and _fakeBloomIntensityMultiplier (the runtime multipliers' defaults), by tube index.
    tube_statics: Vec<TubeStatic>,
    tube_fake: Vec<f32>,
    /// unit -> its tube index (u32::MAX: none), for the per-unit tube multipliers.
    unit_tube: Vec<u32>,
    /// Per ColorArrayLightWithIds node: (its first entry in the scene's store, length, _ColorsArrayOffset).
    color_array_of: HashMap<u32, (u32, u32, f32)>,
    /// MaterialPropertyBlockPositionUpdater renderers: (draw-data slot, the renderer's position, the target's).
    target_points: Vec<(u32, u32, u32)>,
    /// The FloatFx values last applied (per rig.fx) and the FloatFx widthEnd per tube (-1: none).
    fx_prev: Vec<f32>,
    tube_end_width: Vec<f32>,
    spec_rows: Vec<SpecRow>,
    spectrum: [f32; 64],
    /// TextureIntSwitchEventEffect per rig.tex_switches: (main draws, mirror draws: list index, the material group per
    /// switch value (None: not in the pack), the draw's own group), the value index drawn now.
    tex_switch_draws: Vec<(Vec<(u32, Vec<Option<u32>>, u32)>, Vec<(u32, Vec<Option<u32>>, u32)>, i32)>,
    fires: Vec<FireFx>,
    /// BloomPrePassBackgroundNonLightInstancedGroupRenderer members' pre-pass slots.
    inst_twins: Vec<InstTwin>,
    /// TextureProcessor3D's `_LookupTexture3D` after the color arrays in the scene store: (first entry, rows, cols,
    /// depth).
    lookup: Option<(u32, u32, u32, u32)>,
    /// The SDFPoints: (scene position of the node, its _SDFPointArray slot) and each slot's radius.
    sdf_nodes: Vec<(u32, u32)>,
    sdf_radius: [f32; SDF_POINTS],
    /// TubeBloomPrePassLightCollisionEffect / ReflectionEffect, the per-tube collision state they leave and the
    /// hit-point lights' colors (per unit).
    collision: Option<CollisionRig>,
    tube_coll: Vec<[f32; 4]>,
    /// diagnostics: the collider each tube's last raycast hit (u32::MAX: none)
    tube_hit: Vec<u32>,
    /// diagnostics: false leaves the collision effects out
    pub collisions_enabled: bool,
    unit_override: Vec<Option<([f32; 4], bool)>>,
    /// A draw list changed since the bundles were recorded.
    pub bundles_dirty: bool,
    video: Option<VideoScreen>,
    pub legacy: LegacyRig,
    /// Culled renderers under light-show-driven transforms whose mirroring is followed per frame.
    cull_dynamic: Vec<CullDyn>,
    /// A pipeline key was registered after the load: the renderer creates it.
    pub pipelines_added: bool,
}

/// A renderer whose transform's mirroring is followed: whether its draws cull as mirrored now, its draw slot and
/// pre-pass twin slot.
struct CullDyn {
    inst: u32,
    pos: u32,
    mirrored: bool,
    slots: [u32; 2],
}

#[derive(Default)]
pub struct LegacyRig {
    clips: Vec<crate::legacy_anim::Clip>,
    anims: Vec<BoundAnim>,
    pub clock: crate::legacy_anim::AnimClock,
}

/// A bound Animation; per bound transform: (instance position, the clip's curves on it, the base TRS, the matrix last
/// written: the base is read again when something else wrote the local transform).
struct BoundAnim {
    inst: u32,
    clip: u32,
    wrap: u32,
    random_start: bool,
    go_id: i64,
    duplicate: bool,
    targets: Vec<(u32, Vec<u32>, (Vec3, Quat, Vec3), Option<Mat4>)>,
}

/// SongTimeSyncedVideoPlayer + VideoProjectionEffect: the screen's draw slots, its light id, the event type that would
/// pick a clip, the material groups the runtime _MainTex replaces (own -> with the cover) and the alpha last written.
struct VideoScreen {
    light_id: i32,
    event_type: i32,
    slots: Vec<u32>,
    groups: Vec<(u32, u32)>,
    alpha: f32,
}

/// A collision segment's hit point (_showHitPoint): _hitPointGameObject, _hitPointTransform (forward turned onto the
/// surface normal), _hitPointLightWithId (intensity = _hitPointDistanceToAlphaCurve(InverseLerp(0, length, distance))).
struct HitPoint {
    go: Option<(u32, u32)>,
    xform: Option<(u32, u32)>,
    light: Option<(u32, bsr_game::lights::InstancedLight)>,
    curve: Vec<[f32; 4]>,
    /// _hitPointState (false at load)
    state: bool,
    /// the transform's localRotation as last set (None: its rest): FromToRotation(forward, normal) * rotation turns it on
    rot: Option<Quat>,
    /// the light's current _intensity
    intensity: f32,
}

/// TubeBloomPrePassLightCollisionEffect: the ray from its transform along +Y, its tubes, _environmentLayerMask,
/// _useScale's _scaleTransform (its localScale.y read live: a FloatLocalScaleEffect may drive it).
struct CollisionEffect {
    origin: (u32, u32),
    tubes: Vec<u32>,
    mask: u32,
    scale_node: Option<(u32, u32)>,
    hit: Option<HitPoint>,
}

/// A TubeBloomPrePassLightReflectionEffect segment (the main light, then _tubeBloomPrePassLightBounces in order).
struct ReflectionSeg {
    /// the light's GameObject (a bounce: SetActive with the chain, SetPositionAndRotation onto the hit)
    node: (u32, u32),
    tubes: Vec<u32>,
    hit: Option<HitPoint>,
    /// activeSelf (the serialized state until the chain first sets it)
    active: bool,
    /// the light's current _length and _startAlpha (a bounce's SetData)
    length: f32,
    start_alpha: f32,
}

struct ReflectionEffect {
    origin: (u32, u32),
    mask: u32,
    segs: Vec<ReflectionSeg>,
}

#[derive(Default)]
struct CollisionRig {
    colliders: crate::collision::Colliders,
    effects: Vec<CollisionEffect>,
    reflections: Vec<ReflectionEffect>,
    /// ColliderEventEffect.SetValue FloatFx targets: (rig.fx index, the colliders of its node)
    gate_fx: Vec<(u32, Vec<u32>)>,
}

/// A member of a BloomPrePassBackgroundNonLightInstancedGroupRenderer: the group draws instanced and hands over only
/// its `_supportedProperties`, a Color through GetColor into SetVectorArray (so the shader sees the gamma color); other
/// block values are dropped. The pre-pass draw reads `twin`, a filtered copy of the member's slot `main`.
struct InstTwin {
    main: u32,
    twin: u32,
    /// the supported Color properties (PROP_* codes)
    colors: Vec<f32>,
    /// the extra.w FX_* bits of the supported floats
    float_bits: u32,
}

/// The inverse of gamma_to_linear: what MaterialPropertyBlock.GetColor returns for a color SetColor stored linear.
fn linear_to_gamma(l: f32) -> f32 {
    if l <= 0.04045 / 12.92 {
        l * 12.92
    } else if l < 1.0 {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    } else {
        l.powf(1.0 / 2.2)
    }
}

/// The mip chain Unity builds for a runtime image texture (the map's cover: Texture2D.Apply(updateMipmaps)), as
/// UnityPlayer's CreateMipMap: each level from the previous by an 8-bit fixed-point bilinear scale of the ENCODED bytes,
/// in Unity row order (row 0 = the image's bottom row, which decides the phase of an odd size). `rgba`: rows top first.
/// Returns the levels in Unity row order with their sizes.
pub fn runtime_mip_chain(rgba: &[u8], w: u32, h: u32) -> Vec<(Vec<u8>, u32, u32)> {
    let row = (w * 4) as usize;
    let mut base = Vec::with_capacity(row * h as usize);
    for y in (0..h as usize).rev() {
        base.extend_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    let mut levels = vec![(base, w, h)];
    loop {
        let (src, w, h) = levels.last().unwrap();
        let (w, h) = (*w, *h);
        if w <= 1 && h <= 1 {
            break;
        }
        let (dw, dh) = ((w >> 1).max(1), (h >> 1).max(1));
        let sx: u32 = if dw < w { ((w as u64 * 65536) / dw as u64) as u32 } else { 0 };
        let sy: u32 = if dh < h { ((h as u64 * 65536) / dh as u64) as u32 } else { 0 };
        let x0: u32 = if dw < w { (sx >> 1).wrapping_sub(0x8000) } else { 0 };
        let y0: u32 = if dh < h { (sy >> 1).wrapping_sub(0x8000) } else { 0 };
        let mut out = vec![0u8; (dw * dh * 4) as usize];
        for y in 0..dh {
            let v = y0.wrapping_add(y.wrapping_mul(sy));
            let r = v >> 16;
            let r1 = if r + 1 < h { r + 1 } else { r };
            let fy = (v & 0xffff) >> 8;
            for x in 0..dw {
                let u = x0.wrapping_add(x.wrapping_mul(sx));
                let i = u >> 16;
                let fx = (u >> 8) & 255;
                let i1 = if x < dw - 1 || i < w - 1 { i + 1 } else { i };
                let (a, b, c, d) = (((r * w + i) * 4) as usize, ((r * w + i1) * 4) as usize, ((r1 * w + i) * 4) as usize, ((r1 * w + i1) * 4) as usize);
                let o = ((y * dw + x) * 4) as usize;
                for k in 0..4 {
                    let h0 = (src[a + k] as u32 * (256 - fx) + src[b + k] as u32 * fx) >> 8;
                    let h1 = (src[c + k] as u32 * (256 - fx) + src[d + k] as u32 * fx) >> 8;
                    out[o + k] = ((h0 * (256 - fy) + h1 * fy) >> 8) as u8;
                }
            }
        }
        levels.push((out, dw, dh));
    }
    levels
}

fn prop_code(name: &str) -> f32 {
    match name {
        "_Color" => PROP_COLOR,
        "_PrivatePointLightColor" => PROP_PPL_COLOR,
        "_EmissionTexColor" => PROP_EMISSION_TEX_COLOR,
        "_EmissionColor" => PROP_EMISSION_COLOR,
        "_ParallaxColor" => PROP_PARALLAX_COLOR,
        "_SecondaryColor" if !material::engine_ab(material::AB_CP_SECONDARY) => PROP_SECONDARY_COLOR,
        "_RimLightColor" if !material::engine_ab(material::AB_SL_RIM) => PROP_RIM_LIGHT_COLOR,
        _ => 0.0,
    }
}

/// The extra.w FX_* bit of a property-block float.
fn float_bit(name: &str) -> u32 {
    FX_PROPERTIES.iter().chain(SPEC_PROPERTIES.iter()).find(|f| f.0 == name).map_or(if name == "_StartTime" { FX_START_TIME } else { 0 }, |f| f.2)
}

/// A Chroma geometry object.
#[derive(Clone, Copy)]
struct GeoObj {
    /// u32::MAX: not drawn.
    group: u32,
    /// Its draw-data / tube slot while fixed (blended groups re-order their slots per frame).
    slot: u32,
    tube: u32,
    /// The rig unit of its light (u32::MAX: none).
    unit: u32,
    /// BillieWater: the box block's _Color goes to its own WaterLit renderer.
    water_light: bool,
}

/// Identical geometry (one primitive, one material): consecutive draw-data or tube slots, one instanced draw per pass.
struct GeoGroup {
    members: Vec<u32>,
    /// Draw-data slots (draw-data groups) or tube slots (Neon groups), one per member.
    slots: Vec<u32>,
    by_tube: bool,
    blended: bool,
    shape: usize,
    material: u32,
}

struct GeoMat {
    kind: crate::chroma::GeoKind,
    family: Family,
    defines: BTreeSet<String>,
    state: RenderState,
    queue: i32,
    group: u32,
    /// The parameter block (MaterialColorAnimator rewrites its _Color at offset 0), with the color last written.
    ubo: Option<wgpu::Buffer>,
    base_color: [f32; 4],
    current: [f32; 4],
    lightmap: bool,
}

#[derive(Default)]
struct GeoScene {
    objects: Vec<GeoObj>,
    groups: Vec<GeoGroup>,
    materials: Vec<Option<GeoMat>>,
    /// Per object: the last applied (pose, active, light color, multipliers) and its payloads.
    last: Vec<Option<([f32; 10], bool, [f32; 4], [f32; 4])>>,
    draw_payload: Vec<DrawData>,
    tube_payload: Vec<TubeDyn>,
    changed: Vec<bool>,
    /// Water-light objects' tube slots (line only), assigned in bind_tubes.
    water_tubes: Vec<u32>,
    draws: usize,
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
    /// Textures uploaded through the CPU fallback (no BC / float32 filtering on the device).
    pub fallback_textures: usize,
    pub pipelines: usize,
    /// This load's pipelines compiled asynchronously, and the shader modules the renderer holds after it.
    pub async_compiles: usize,
    pub shader_modules: usize,
    pub dir_lights: usize,
    /// Chroma geometry objects drawn and their instanced draws (main pass).
    pub geometry_objects: usize,
    pub geometry_draws: usize,
}

fn texture_format(f: TexelFormat) -> wgpu::TextureFormat {
    use wgpu::TextureFormat as W;
    use TexelFormat::*;
    match f {
        Rgba8Unorm => W::Rgba8Unorm,
        Rgba8UnormSrgb => W::Rgba8UnormSrgb,
        R8Unorm => W::R8Unorm,
        R16Float => W::R16Float,
        Rg16Float => W::Rg16Float,
        R32Float => W::R32Float,
        Rg32Float => W::Rg32Float,
        Bc1RgbaUnorm => W::Bc1RgbaUnorm,
        Bc1RgbaUnormSrgb => W::Bc1RgbaUnormSrgb,
        Bc3RgbaUnorm => W::Bc3RgbaUnorm,
        Bc3RgbaUnormSrgb => W::Bc3RgbaUnormSrgb,
        Bc4RUnorm => W::Bc4RUnorm,
        Bc5RgUnorm => W::Bc5RgUnorm,
        Bc7RgbaUnorm => W::Bc7RgbaUnorm,
        Bc7RgbaUnormSrgb => W::Bc7RgbaUnormSrgb,
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Mathf.GammaToLinearSpace (exact sRGB below 1, a 2.2 power from 1 up): SetColor's conversion in a linear-space project.
pub fn gamma_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else if c < 1.0 {
        ((c + 0.055) / 1.055).powf(2.4)
    } else {
        c.powf(2.2)
    }
}

fn linear4(c: [f32; 4]) -> [f32; 4] {
    [gamma_to_linear(c[0]), gamma_to_linear(c[1]), gamma_to_linear(c[2]), c[3]]
}

/// A material parameter block zero-padded to a non-empty multiple of 16 bytes.
fn param_block(params: &[u8]) -> Vec<u8> {
    let mut p = params.to_vec();
    while p.len() < 16 || p.len() % 16 != 0 {
        p.push(0);
    }
    p
}

/// The normal matrix of a TRS: rotation · scale⁻¹ (a zero axis stays 0).
fn trs_normal(scale: Vec3, rotation: Quat) -> [[f32; 4]; 4] {
    let inv = |x: f32| if x == 0.0 { 0.0 } else { 1.0 / x };
    Mat4::from_scale_rotation_translation(Vec3::new(inv(scale.x), inv(scale.y), inv(scale.z)), rotation, Vec3::ZERO).to_cols_array_2d()
}

/// Changed elements of a GPU array, uploaded as runs (neighbours within GAP elements merged into one write).
#[derive(Default)]
struct DirtySet {
    flags: Vec<bool>,
    list: Vec<u32>,
}

impl DirtySet {
    const GAP: u32 = 8;

    fn new(n: usize) -> DirtySet {
        DirtySet { flags: vec![false; n], list: Vec::new() }
    }

    fn mark(&mut self, i: u32) {
        if let Some(f) = self.flags.get_mut(i as usize) {
            if !*f {
                *f = true;
                self.list.push(i);
            }
        }
    }

    fn clear(&mut self) {
        for &i in &self.list {
            self.flags[i as usize] = false;
        }
        self.list.clear();
    }

    fn upload<T: Pod>(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer, data: &[T]) {
        self.list.sort_unstable();
        let size = std::mem::size_of::<T>();
        let mut k = 0;
        while k < self.list.len() {
            let start = self.list[k];
            let mut end = start + 1;
            k += 1;
            while k < self.list.len() && self.list[k] <= end + Self::GAP {
                end = self.list[k] + 1;
                k += 1;
            }
            queue.write_buffer(buffer, (start as usize * size) as u64, bytemuck::cast_slice(&data[start as usize..end as usize]));
        }
        self.clear();
    }
}

/// Light slots for the note spawn flashes (EffectPoolsManualInstaller's BeatEffect pool starts at 24 and grows).
pub const BEAT_EFFECT_SLOTS: u32 = 64;

/// Tube slots for BeatLineManager's active lines (the distinct note keys of the lead window).
pub const BEAT_LINE_SLOTS: u32 = 64;

/// Draw-data and tube slots for the FloorLightTile instances alive at once.
pub const FLOOR_TILE_SLOTS: u32 = 256;

/// The floor-light tiles: the grid node (BeatmapFloorLightTilesGrid: its position anchors the grid, its activity gates
/// the effect), the FloorLightTile prefab's quad and bloom tube relative to a tile, and their slots.
struct FloorTileRig {
    grid_node: u32,
    params: bsr_game::floor_tiles::FloorTileParams,
    /// The prefab root's rotation · scale, then the quad's / bloom light's local matrix under the root.
    quad: Mat4,
    bloom: Mat4,
    first_slot: u32,
    /// The prefab's bloom light node and the tiles' bloom tube slots (first, count).
    bloom_node: Option<u32>,
    tubes: (u32, u32),
    /// How many slots were lit last frame.
    lit: u32,
}

/// The BeatEffect prefabs' Light TubeBloomPrePassLight as its line sees it (no box, no baked sprite); `fog_mul`:
/// _bloomFogIntensityMultiplier.
fn beat_effect_static(fog_mul: f32) -> TubeStatic {
    use bsr_game::beat_effects::{LIGHT_CENTER, LIGHT_LENGTH, LIGHT_WIDTH};
    let id = Mat4::IDENTITY.to_cols_array_2d();
    TubeStatic {
        box_local: id,
        sprite_local: id,
        geom: [LIGHT_LENGTH, LIGHT_CENTER, LIGHT_WIDTH, LIGHT_LENGTH],
        line_a: [1.0; 4],
        line_b: [fog_mul, 1.0, 0.0, 0.0],
        box_a: [1.0; 4],
        box_b: [1.0, 0.0, 0.0, 0.0],
        spr_a: [1.0; 4],
        spr_b: [1.0, 0.0, 0.1, 0.25],
        spr_c: [LIGHT_LENGTH, LIGHT_CENTER, 1.0, 1.0],
    }
}

/// Draw unported opaque materials with the placeholder shader (debugging).
const DEBUG_UNPORTED: bool = false;

/// Texture slots per material bind group (binding 2k+1 = texture, 2k+2 = sampler).
pub const TEXTURE_SLOTS: u32 = 9;

/// The FireEffect roles a node carries: (effect id, flipbook / bloom / pointLight / emissionColor).
fn fire_roles(extras: &Value) -> impl Iterator<Item = (i64, &str)> {
    extras["fire"].as_array().into_iter().flatten().filter_map(|r| Some((r["id"].as_i64()?, r["role"].as_str()?)))
}

/// Per FireEffect id, the color SetInitialValues writes to the fixture: _pointLightColor · the start bloom alpha (all
/// four channels; ContinuousFireEffect: 0, BurstFireEffect: _bloomFadeOutCurve.Evaluate(1)).
fn fire_start_values(extras: &[Value]) -> HashMap<i64, [f32; 4]> {
    let mut out = HashMap::new();
    for ex in extras {
        let fe = &ex["fireEffect"];
        let Some(id) = fe["id"].as_i64() else { continue };
        let bloom = if fe["type"].as_str() == Some("burst") { crate::tubes::curve(&fe["bloomFadeOutCurve"]).map_or(0.0, |k| crate::tubes::eval_curve(&k, 1.0)) } else { 0.0 };
        // the serialized default: Color.yellow
        let yellow = [1.0, 0.921_568_6, 0.015_686_275, 1.0];
        let plc = [0, 1, 2, 3].map(|i| fe["pointLightColor"].get(i).and_then(Value::as_f64).map_or(yellow[i], |v| v as f32));
        out.insert(id, plc.map(|c| c * bloom));
    }
    out
}

/// Nodes Unity doesn't render: prefab source assets serialized next to the scene (spawner and ring templates), the
/// in-game HUD, serialized-inactive GameObjects (deactivation hides the subtree).
fn hidden_by_tags(extras: &Value) -> bool {
    hidden_by_fixed_tags(extras) || extras["inactive"].as_bool() == Some(true)
}

/// [`hidden_by_tags`] less the serialized-inactive state (which a GameObject toggle overrides).
fn hidden_by_fixed_tags(extras: &Value) -> bool {
    extras["prefabRoot"].as_bool() == Some(true) || extras["gameHud"].as_bool() == Some(true)
}

fn sampler_for(device: &wgpu::Device, t: &Texture, cache: &mut HashMap<(u32, u32, u32, u32), wgpu::Sampler>) -> wgpu::Sampler {
    let key = (t.filter, t.wrap_u, t.wrap_v, t.aniso.min(16));
    cache
        .entry(key)
        .or_insert_with(|| {
            let wrap = |w: u32| match w {
                0 => wgpu::AddressMode::Repeat,
                1 => wgpu::AddressMode::ClampToEdge,
                // Unity Mirror; MirrorOnce has no WebGPU equivalent (mirror-repeat is the closest)
                _ => wgpu::AddressMode::MirrorRepeat,
            };
            let (mag, min, mip) = match t.filter {
                0 => (wgpu::FilterMode::Nearest, wgpu::FilterMode::Nearest, wgpu::MipmapFilterMode::Nearest),
                1 => (wgpu::FilterMode::Linear, wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Nearest),
                _ => (wgpu::FilterMode::Linear, wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Linear),
            };
            let aniso = if t.filter == 2 && t.aniso > 1 { t.aniso.min(16) as u16 } else { 1 };
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("env sampler"),
                address_mode_u: wrap(t.wrap_u),
                address_mode_v: wrap(t.wrap_v),
                mag_filter: mag,
                min_filter: min,
                mipmap_filter: mip,
                anisotropy_clamp: aniso,
                ..Default::default()
            })
        })
        .clone()
}

/// Which family draws a material; None = not drawn (unported).
fn resolve_material(m: &bsr_pack::Material) -> Option<(Family, FamilyMaterial, i32)> {
    let entry = m.entry.as_ref();
    let queue = entry.and_then(|e| e["renderQueue"].as_i64()).unwrap_or(2000) as i32;
    let shader = entry.and_then(|e| e["shader"].as_str()).unwrap_or("");
    let has = |slot: &str| m.textures.contains_key(slot) || (slot == "_MainTex" && m.main_texture.is_some());
    let fm = match (Family::of(shader), entry) {
        (Some(Family::SimpleLit), Some(e)) => (Family::SimpleLit, material::simple_lit(e, has)),
        (Some(Family::CustomParticles), Some(e)) => (Family::CustomParticles, material::custom_particles(e, has, has("_MainTex"))),
        (Some(Family::FakeGlow), Some(e)) => (Family::FakeGlow, material::fake_glow(e, has("_MainTex"))),
        (Some(Family::Mirror), Some(e)) => (Family::Mirror, material::mirror(e, has)),
        (Some(Family::DepthOnly), Some(e)) => (Family::DepthOnly, material::depth_only(e)),
        (Some(Family::Neon), Some(e)) => (Family::Neon, material::neon(e)),
        (Some(Family::Sprite3), Some(e)) => (Family::Sprite3, material::sprite3(e)),
        (Some(Family::Spectrogram), Some(e)) => (Family::Spectrogram, material::spectrogram(e)),
        (Some(Family::WaterLit), Some(e)) => (Family::WaterLit, material::water_lit(e, has)),
        (Some(Family::Clouds), Some(e)) => (Family::Clouds, material::clouds(e)),
        (Some(Family::Rain), Some(e)) => (Family::Rain, material::rain(e)),
        (Some(Family::Glowing), Some(e)) => (Family::Glowing, material::glowing(e)),
        (Some(Family::Lightning), Some(e)) => (Family::Lightning, material::lightning(e)),
        (Some(Family::CloudsOpaque), Some(e)) => (Family::CloudsOpaque, material::clouds_opaque(e)),
        (Some(Family::UnlitSpectrogram), Some(e)) => (Family::UnlitSpectrogram, material::unlit_spectrogram(e)),
        (Some(Family::Classic), Some(e)) => (Family::Classic, material::classic(e)),
        _ => {
            if queue >= 2500 || !DEBUG_UNPORTED {
                return None;
            }
            let mut color = entry
                .and_then(|e| e["color"].as_array())
                .map(|a| [0, 1, 2, 3].map(|i| a.get(i).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32))
                .unwrap_or(m.base_color);
            let linear = entry.and_then(|e| e["linearParams"].as_array()).is_some_and(|l| l.iter().any(|p| p.as_str() == Some("_Color")));
            if linear {
                for c in &mut color[..3] {
                    *c = srgb_to_linear(*c);
                }
            }
            let tex = m.main_texture.or_else(|| m.textures.get("_MainTex").copied());
            let params = DebugParams { color, flags: [tex.is_some() as u32 as f32, 0.0, 0.0, 0.0] };
            let mut state = RenderState::OPAQUE;
            if m.double_sided {
                state.cull = None;
            }
            (Family::Debug, FamilyMaterial { defines: BTreeSet::new(), params: bytemuck::bytes_of(&params).to_vec(), slots: vec!["_MainTex"], state })
        }
    };
    Some((fm.0, fm.1, queue))
}

/// `texture-compression-bc` and `float32-filterable` (without them textures upload a fallback decode).
fn texel_features(device: &wgpu::Device) -> (bool, bool) {
    let f = device.features();
    (f.contains(wgpu::Features::TEXTURE_COMPRESSION_BC), f.contains(wgpu::Features::FLOAT32_FILTERABLE))
}

/// The texture uploads `bsr_pack::fallback_level` instead of its stored format.
fn texel_fallback(t: &bsr_pack::Texture, bc: bool, float32_filterable: bool) -> bool {
    (t.format.is_compressed() && !bc) || (matches!(t.format, TexelFormat::R32Float | TexelFormat::Rg32Float) && !float32_filterable)
}

/// The next texture and level [`EnvScene::upload_texels`] writes, in the texel section's order.
#[derive(Clone, Copy, Debug, Default)]
pub struct TexelUpload {
    texture: usize,
    level: usize,
}

/// ParametricBoxController's box (24 vertices, ±1, clockwise front faces from outside) and the 8-vertex 3-slice sprite
/// (x = side, y = row), in the env vertex layout.
fn generated_meshes() -> (Vec<u8>, Vec<u16>, Vec<u8>, Vec<u16>) {
    let vertex = |out: &mut Vec<u8>, p: [f32; 3], n: [f32; 3]| {
        for f in p.iter().chain(&n).chain(&[1.0f32, 0.0, 0.0, 1.0]) {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&[255; 4]);
        for f in [0.0f32; 6] {
            out.extend_from_slice(&f.to_le_bytes());
        }
    };
    let mut bv = Vec::new();
    let mut bi = Vec::new();
    // per face: outward normal n and axes (u, v) with u x v = -n, corners -u-v, -u+v, +u+v, +u-v
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ];
    for (k, (n, u, v)) in faces.iter().enumerate() {
        for (su, sv) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            let p = [0, 1, 2].map(|i| n[i] + su * u[i] + sv * v[i]);
            vertex(&mut bv, p, *n);
        }
        let b = (k * 4) as u16;
        bi.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    let mut sv = Vec::new();
    let mut si = Vec::new();
    for row in 0..4 {
        for side in [-1.0f32, 1.0] {
            vertex(&mut sv, [side, row as f32, 0.0], [0.0, 0.0, -1.0]);
        }
    }
    // Parametric3SliceSpriteController.CreateMesh: rows of two, (a, c, b), (b, c, d)
    for r in 0..3u16 {
        let (a, b, c, d) = (r * 2, r * 2 + 1, r * 2 + 2, r * 2 + 3);
        si.extend_from_slice(&[a, c, b, b, c, d]);
    }
    (bv, bi, sv, si)
}

impl EnvScene {
    /// Builds the scene from a parsed pack; the nodes' extras and the lighting data move out of `pack` (no copies).
    pub fn load(device: &wgpu::Device, queue: &wgpu::Queue, pack: &mut Pack, material_layout: &wgpu::BindGroupLayout, eye: Vec3) -> EnvScene {
        // geometry: the pack's, then the generated ParametricBox and 3-slice sprite meshes
        let (bv, bi, sv, si) = generated_meshes();
        let base = (pack.vertices.len() / VERTEX_STRIDE) as i32;
        let mut vertices = pack.vertices.to_vec();
        vertices.extend_from_slice(&bv);
        vertices.extend_from_slice(&sv);
        let mut indices = pack.indices.to_vec();
        while indices.len() % 2 != 0 {
            indices.push(0);
        }
        let box_first = (indices.len() / 2) as u32;
        indices.extend(bi.iter().flat_map(|i| i.to_le_bytes()));
        let sprite_first = (indices.len() / 2) as u32;
        indices.extend(si.iter().flat_map(|i| i.to_le_bytes()));
        // the particle systems' billboard quad and meshes
        let pgeo = crate::particles::geometry(&pack.env_data["lighting"]);
        let pbase = (vertices.len() / VERTEX_STRIDE) as i32;
        let pfirst = (indices.len() / 2) as u32;
        vertices.extend_from_slice(&pgeo.vertices);
        indices.extend(pgeo.indices.iter().flat_map(|i| i.to_le_bytes()));
        let shift = |m: (i32, u32, u32)| (m.0 + pbase, m.1 + pfirst, m.2);
        let particle_quad = shift(pgeo.quad);
        let particle_meshes: HashMap<String, (i32, u32, u32)> = pgeo.meshes.iter().map(|(k, &m)| (k.clone(), shift(m))).collect();
        // Chroma geometry's primitives (GameObject.CreatePrimitive's meshes)
        let prims = crate::chroma::primitives();
        let cbase = (vertices.len() / VERTEX_STRIDE) as i32;
        let cfirst = (indices.len() / 2) as u32;
        vertices.extend_from_slice(&prims.vertices);
        indices.extend(prims.indices.iter().flat_map(|i| i.to_le_bytes()));
        let chroma_meshes = prims.ranges.map(|(v, i, n)| (cbase + v as i32, cfirst + i, n));
        while indices.len() % 4 != 0 {
            indices.push(0);
        }
        let vertex_buffer = crate::shared_assets::buffer(device, "env vertices", &vertices, wgpu::BufferUsages::VERTEX);
        let index_buffer = crate::shared_assets::buffer(device, "env indices", &indices, wgpu::BufferUsages::INDEX);
        let mut stats = EnvStats { nodes: pack.nodes.len(), ..Default::default() };

        // textures: the game's stored levels (or the fallback decode), written by `upload_texels` as they arrive
        let (bc, float32_filterable) = texel_features(device);
        let mut textures = Vec::with_capacity(pack.textures.len() + 1);
        let mut views = Vec::with_capacity(pack.textures.len());
        for t in &pack.textures {
            let l0 = &t.levels[0];
            let fallback = texel_fallback(t, bc, float32_filterable);
            let format = if fallback { t.format.fallback() } else { t.format };
            if fallback {
                stats.fallback_textures += 1;
            }
            stats.texture_bytes += t.levels.iter().map(|l| l.size as usize).sum::<usize>();
            let make = || device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&t.file),
                size: wgpu::Extent3d { width: l0.width, height: l0.height, depth_or_array_layers: t.faces.max(1) },
                mip_level_count: t.levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: texture_format(format),
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let tex = match crate::shared_assets::revision(device) {
                Some(revision) => crate::shared_assets::texture(device, revision, &t.file, t.levels.iter().map(|l| l.size as usize).sum(), make),
                None => make(),
            };
            views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(if t.faces == 6 { wgpu::TextureViewDimension::Cube } else { wgpu::TextureViewDimension::D2 }),
                ..Default::default()
            }));
            textures.push(tex);
        }
        stats.textures = pack.textures.len();
        let probe_views = [0, 1].map(|k| pack.env_data["probeTextures"].get(k).and_then(|v| v.as_u64()).map(|i| views[i as usize].clone()));
        let lightmap_views = [0, 1].map(|k| pack.env_data["lightmapTextures"].get(k).and_then(|v| v.as_u64()).map(|i| views[i as usize].clone()));
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let white_view = white.create_view(&Default::default());
        textures.push(white);
        let tex_by_file: HashMap<String, u32> = pack.textures.iter().enumerate().filter(|(_, t)| t.faces <= 1).map(|(i, t)| (t.file.clone(), i as u32)).collect();

        let mut nodes: Vec<NodeInfo> = pack
            .nodes
            .iter()
            .map(|n| NodeInfo {
                parent: n.parent,
                children: n.children.clone(),
                name: n.name.clone(),
                rest: Mat4::from_scale_rotation_translation(Vec3::from(n.scale), Quat::from_array(n.rotation), Vec3::from(n.translation)),
                mesh: n.mesh,
                hidden: hidden_by_tags(&n.extras),
                hidden_fixed: hidden_by_fixed_tags(&n.extras),
                prefab_root: n.extras["prefabRoot"].as_bool() == Some(true),
                inactive: n.extras["inactive"].as_bool() == Some(true),
                layer: n.extras["layer"].as_u64().unwrap_or(0) as u32,
                tube_baked: false,
                in_tube: false,
                mirror: !n.extras["mirror"].is_null() && n.extras["mirror"] != Value::Bool(false),
                light_id: n.extras["lightId"].as_i64().is_some_and(|i| i >= 0),
                disable_when_mirror: n.extras["disableWhenMirror"].as_bool() == Some(true),
                part: crate::env_parts::NO_PART,
            })
            .collect();
        let classified = crate::env_parts::classify(&pack.nodes, &pack.env_data["lighting"]);
        for (n, &part) in nodes.iter_mut().zip(&classified.node_part) {
            n.part = part;
        }
        // tube records per node (the node's own record and its lights2 tubes with their own tubeRef)
        let mut tube_defs = Vec::new();
        let mut tube_defs_of: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, n) in pack.nodes.iter().enumerate() {
            let ex = &n.extras;
            let class = ex["class"].as_str().unwrap_or("");
            let mut recs: Vec<&Value> = Vec::new();
            if class == "TubeBloomPrePassLightWithId" || class == "TubeBloomPrePassLight" {
                recs.push(ex);
            }
            for m in ex["lights2"].as_array().into_iter().flatten() {
                if m["class"].as_str() == Some("TubeBloomPrePassLightWithId") && !recs.iter().any(|r| r["tubeRef"] == m["tubeRef"]) {
                    recs.push(m);
                }
            }
            for r in recs {
                tube_defs_of.entry(i as u32).or_default().push(tube_defs.len() as u32);
                tube_defs.push(TubeDef::parse(r));
            }
        }
        // the tubes' pre-existing controller meshes are undriven duplicates of the generated parts: hidden, unless a
        // light of their own drives them (a side laser's hit-point quad under its tube)
        for &t in tube_defs_of.keys() {
            let mut sub = vec![t];
            while let Some(c) = sub.pop() {
                nodes[c as usize].in_tube = true;
                sub.extend(nodes[c as usize].children.iter().copied());
            }
            let mut stack: Vec<(u32, bool)> = nodes[t as usize].children.iter().map(|&c| (c, false)).collect();
            while let Some((c, driven)) = stack.pop() {
                let driven = driven || nodes[c as usize].light_id;
                if nodes[c as usize].mesh.is_some() && !driven {
                    nodes[c as usize].tube_baked = true;
                }
                stack.extend(nodes[c as usize].children.iter().map(|&k| (k, driven)));
            }
        }

        let mut env = EnvScene {
            nodes,
            extras: pack.nodes.iter_mut().map(|n| std::mem::take(&mut n.extras)).collect(),
            materials: Vec::new(),
            material_by_name: HashMap::new(),
            prims: pack
                .meshes
                .iter()
                .map(|m| {
                    m.primitives
                        .iter()
                        .filter_map(|p| {
                            let mi = p.material?;
                            Some((mi, p.first_index, p.index_count, p.base_vertex as i32, (Vec3::from(p.bounds_min) + Vec3::from(p.bounds_max)) * 0.5))
                        })
                        .collect()
                })
                .collect(),
            instances: Vec::new(),
            draw_data: Vec::new(),
            base_props: Vec::new(),
            binding: RigBinding::default(),
            eye,
            name: pack.meta.env.clone(),
            vertex_buffer,
            index_buffer,
            draw_buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("env draw data"), size: 256, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            tube_static_buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("tube static"), size: 256, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            tube_dyn_buffer: device.create_buffer(&wgpu::BufferDescriptor { label: Some("tube dyn"), size: 256, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            scene: SceneUniforms::zeroed(),
            probe_views,
            lightmap_views,
            pipelines: Vec::new(),
            pipeline_index: HashMap::new(),
            material_groups: Vec::new(),
            main: Vec::new(),
            mirror: Vec::new(),
            prepass_before: Vec::new(),
            prepass_after: Vec::new(),
            lines: Vec::new(),
            tube_defs,
            tube_defs_of,
            tubes: Vec::new(),
            tube_dyn: Vec::new(),
            beat_effect_slots: (0, 0),
            beat_effects_lit: 0,
            beat_line_slots: (0, 0),
            beat_lines_lit: 0,
            floor_tiles: None,
            dirty: DirtySet::default(),
            tube_dirty: DirtySet::default(),
            full_upload: true,
            slot_pos: Vec::new(),
            slot_hidden: Vec::new(),
            unit_prev: Vec::new(),
            unit_lin: Vec::new(),
            slot_unit_off: Vec::new(),
            slot_unit_list: Vec::new(),
            slot_flag: Vec::new(),
            recompute: Vec::new(),
            ranges: Vec::new(),
            mirror_slots: Vec::new(),
            mirror_quality: crate::graphics::MirrorQuality::High,
            post_process: true,
            main_effect_materials: true,
            part_hidden: vec![false; classified.parts.len()],
            parts: classified.parts,
            hidden_keys: Vec::new(),
            dir_used: [false; 5],
            box_mesh: (base, box_first),
            sprite_mesh: (base + 24, sprite_first),
            sprite_groups: HashMap::new(),
            tex_by_file,
            views,
            texture_records: pack.textures.clone(),
            samplers: HashMap::new(),
            default_sampler: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
            white_view,
            material_layout: material_layout.clone(),
            mirror_rig: MirrorRig { plane_node: None },
            lighting: pack.env_data["lighting"].take(),
            _textures: textures,
            stats,
            particles: None,
            particle_quad,
            particle_meshes,
            soft_depth: Vec::new(),
            chroma_meshes,
            chroma_sources: pack.env_data.get_mut("chromaMaterials").map_or(Value::Null, Value::take),
            geo: GeoScene::default(),
            tube_statics: Vec::new(),
            tube_fake: Vec::new(),
            unit_tube: Vec::new(),
            color_array_of: HashMap::new(),
            target_points: Vec::new(),
            fx_prev: Vec::new(),
            tube_end_width: Vec::new(),
            spec_rows: Vec::new(),
            spectrum: [0.0; 64],
            tex_switch_draws: Vec::new(),
            fires: Vec::new(),
            inst_twins: Vec::new(),
            lookup: None,
            sdf_nodes: Vec::new(),
            sdf_radius: [0.0; SDF_POINTS],
            collision: None,
            tube_coll: Vec::new(),
            tube_hit: Vec::new(),
            collisions_enabled: true,
            unit_override: Vec::new(),
            bundles_dirty: false,
            video: None,
            legacy: LegacyRig::default(),
            cull_dynamic: Vec::new(),
            pipelines_added: false,
        };
        // each ColorArrayLightWithIds' _ColorsArray (all zero at registration) in the scene's store, back to back
        let mut next = 0u32;
        for (i, ex) in env.extras.iter().enumerate() {
            let ca = &ex["colorArray"];
            let Some(count) = ca["count"].as_u64().filter(|&c| c > 0) else { continue };
            if next as usize + count as usize > COLOR_ARRAY_CAPACITY {
                log::warn!("colorArray of node {i}: {count} entries past the store's {COLOR_ARRAY_CAPACITY}");
                continue;
            }
            env.color_array_of.insert(i as u32, (next, count as u32, ca["offset"].as_f64().unwrap_or(0.0) as f32));
            next += count as u32;
        }
        // TextureProcessor3D's rows x cols x depth volume after the arrays (x fastest, then y, then z)
        if let Some(tp) = env.extras.iter().map(|ex| &ex["tp3d"]).find(|t| t.is_object()) {
            let dim = |k: &str| tp[k].as_u64().unwrap_or(0) as u32;
            let (rows, cols, depth) = (dim("rows"), dim("cols"), dim("depth"));
            if (next + rows * cols * depth) as usize <= COLOR_ARRAY_CAPACITY {
                env.lookup = Some((next, rows, cols, depth));
            } else {
                log::warn!("tp3d volume {rows}x{cols}x{depth} past the store's {COLOR_ARRAY_CAPACITY} entries");
            }
        }

        for (mi, m) in pack.materials.iter().enumerate() {
            env.material_by_name.entry(m.name.clone()).or_insert(mi as u32);
            let res = resolve_material(m).map(|(family, fm, q)| {
                // _MainTex: the material's map first: a SpriteRenderer's sprite (its property block replaces the
                // material's _MainTex), else the material's own texture
                let textures: Vec<Option<u32>> = fm.slots.iter().map(|s| if *s == "_MainTex" { m.main_texture.or_else(|| m.textures.get(*s).copied()) } else { m.textures.get(*s).copied() }).collect();
                let group = env.make_group(device, &m.name, &fm.params, &textures);
                MaterialRes { fm, family, queue: q, group, entry: m.entry.clone().unwrap_or(Value::Null), textures }
            });
            env.materials.push(res);
        }
        // the reflection plane: the first scene node tagged mirrorPlane
        env.mirror_rig.plane_node = (0..env.nodes.len() as u32).find(|&i| env.extras[i as usize]["mirrorPlane"].as_bool() == Some(true) || env.extras[i as usize]["mirrorPlane"].is_object());

        // the pipelines a light show's tubes can add, registered now so a later bind_light_show compiles nothing
        for mi in 0..env.materials.len() {
            let Some(res) = &env.materials[mi] else { continue };
            if matches!(res.family, Family::Neon | Family::Sprite3) {
                let (fam, defines, state) = (res.family, res.fm.defines.clone(), res.fm.state);
                env.pipeline_id(fam, &defines, state, PassKind::Main);
                env.pipeline_id(fam, &defines, state, PassKind::Mirror);
            }
        }
        let none = BTreeSet::new();
        env.pipeline_id(Family::PrepassLine, &none, RenderState::additive(wgpu::BlendOperation::Add), PassKind::Prepass);
        env.pipeline_id(Family::PrepassLine, &none, RenderState::additive(wgpu::BlendOperation::Max), PassKind::Prepass);
        env.build(device, &[], None);
        let world0: Vec<Mat4> = (0..env.nodes.len()).map(|n| env.world_of(0, n as u32).unwrap_or(Mat4::IDENTITY)).collect();
        let visible0: Vec<bool> = (0..env.nodes.len()).map(|n| env.instances[0].pos.get(&(n as u32)).is_some_and(|&p| env.instances[0].visible[p as usize])).collect();
        env.stats.hidden_nodes = visible0.iter().filter(|v| !**v).count();
        let mut stats = env.stats;
        env.scene = dir_light_rig(&env.lighting, &env.extras, &world0, &visible0, &mut stats);
        env.stats = stats;
        env
    }

    /// Writes the texture levels not written yet that `texels` (the texel section from offset `base`) holds, in the
    /// section's order. Returns the section offset of the first level still to write, None once all are written.
    pub fn upload_texels(&self, device: &wgpu::Device, queue: &wgpu::Queue, upload: &mut TexelUpload, texels: &[u8], base: u64) -> Option<u64> {
        let (bc, float32_filterable) = texel_features(device);
        while let Some(t) = self.texture_records.get(upload.texture) {
            let fallback = texel_fallback(t, bc, float32_filterable);
            let tex = &self._textures[upload.texture];
            while let Some(level) = t.levels.get(upload.level) {
                if level.offset < base || level.offset + level.size > base + texels.len() as u64 {
                    return Some(level.offset);
                }
                if !crate::shared_assets::upload(device, tex, upload.level as u32) { upload.level += 1; continue; }
                let start = (level.offset - base) as usize;
                let bytes = &texels[start..start + level.size as usize];
                let decoded;
                let (data, layout) = if fallback {
                    let (f, d) = bsr_pack::fallback_level(t.format, bytes, level.width, level.height).expect("fallback decode");
                    decoded = d;
                    (&decoded[..], LevelLayout::new(f, level.width, level.height))
                } else {
                    (bytes, t.level_layout(level))
                };
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: tex, mip_level: upload.level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    data,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(layout.bytes_per_row), rows_per_image: Some(layout.rows_per_image) },
                    // block formats: a level below 4x4 is copied as one whole block; cubes: the six faces at once
                    wgpu::Extent3d { width: layout.extent_width, height: layout.extent_height, depth_or_array_layers: t.faces.max(1) },
                );
                upload.level += 1;
            }
            upload.texture += 1;
            upload.level = 0;
        }
        None
    }

    fn make_group(&mut self, device: &wgpu::Device, label: &str, params: &[u8], textures: &[Option<u32>]) -> u32 {
        self.make_group_ubo(device, label, params, textures, false).0
    }

    /// A material bind group and its parameter buffer (`writable`: rewritten at runtime, MaterialColorAnimator).
    fn make_group_ubo(&mut self, device: &wgpu::Device, label: &str, params: &[u8], textures: &[Option<u32>], writable: bool) -> (u32, wgpu::Buffer) {
        let usage = if writable { wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST } else { wgpu::BufferUsages::UNIFORM };
        let ubo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("material params"), contents: &param_block(params), usage });
        let mut slot_views: Vec<(wgpu::TextureView, wgpu::Sampler)> = Vec::new();
        for s in 0..TEXTURE_SLOTS as usize {
            slot_views.push(match textures.get(s).copied().flatten() {
                Some(i) if self.texture_records[i as usize].faces <= 1 => (self.views[i as usize].clone(), sampler_for(device, &self.texture_records[i as usize], &mut self.samplers)),
                _ => (self.white_view.clone(), self.default_sampler.clone()),
            });
        }
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() }];
        for (s, (view, sampler)) in slot_views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry { binding: 1 + 2 * s as u32, resource: wgpu::BindingResource::TextureView(view) });
            entries.push(wgpu::BindGroupEntry { binding: 2 + 2 * s as u32, resource: wgpu::BindingResource::Sampler(sampler) });
        }
        self.material_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout: &self.material_layout, entries: &entries }));
        ((self.material_groups.len() - 1) as u32, ubo)
    }

    /// The particle systems and their draws: every drawn system with a CustomParticles material, a material group each
    /// (the material's block + the renderer's ParticleParams). `harness`: a pcref render (fixed per-run seeds), else
    /// `session_seed` stands in for the per-run randoms. Call after `load`, before the first `bind_rig` / `build`.
    pub fn setup_particles(&mut self, device: &wgpu::Device, harness: bool, session_seed: u32) {
        use crate::particles::{EnvParticles, ParticleParams, SysDraw};
        let views: Vec<bsr_particles::NodeView> = self.nodes.iter().zip(&self.extras).map(|(n, e)| bsr_particles::NodeView { name: &n.name, parent: n.parent, extras: e }).collect();
        let mut scene = bsr_particles::ParticleScene::new(&views, harness, session_seed);
        drop(views);
        let mut draws = Vec::new();
        for si in 0..scene.systems.len() {
            let s = &scene.systems[si];
            let r = s.render.clone();
            if !r.enabled || r.mode == 5 || r.prepass_only {
                continue;
            }
            let Some(mi) = r.material.as_ref().and_then(|m| self.material_by_name.get(m)).copied() else { continue };
            let Some(res) = &self.materials[mi as usize] else { continue };
            if res.family != Family::CustomParticles {
                // SimpleLit mesh particles are not ported
                log::warn!("particles: {} ({}): material {:?} is not Custom/CustomParticles", s.path, r.mode, r.material);
                continue;
            }
            let geo = if r.mode == 4 {
                match r.mesh.as_ref().and_then(|k| self.particle_meshes.get(k)) {
                    Some(&m) => m,
                    None => continue,
                }
            } else {
                self.particle_quad
            };
            let kw = material::keywords(&res.entry);
            // SOFT_PARTICLES' depth fade needs the global DEPTH_TEXTURE_ENABLED (on with the PC preset's smoke)
            let soft = kw.contains("SOFT_PARTICLES");
            let mut defines = res.fm.defines.clone();
            defines.insert("CP_PARTICLE".to_string());
            if soft {
                defines.insert("CP_SOFT".to_string());
            }
            let pp = ParticleParams {
                a: [r.mode as f32, r.align as f32, r.min_size, r.max_size],
                b: [-r.pivot[0], -r.pivot[1], r.length_scale, r.velocity_scale],
                c: [r.tiles[0] as f32, r.tiles[1] as f32, draws.len() as f32, 0.0],
                d: [material::param(&res.entry, "_SoftFactor", 1.0), s.stride as f32, 0.0, 0.0],
            };
            let mut params = res.fm.params.clone();
            params.extend_from_slice(bytemuck::bytes_of(&pp));
            let (state, queue, textures) = (res.fm.state, res.queue, res.textures.clone());
            let group = self.make_group(device, &format!("{} particles", s.name), &params, &textures);
            // Unity sorts transparents by sorting layer and order before the render queue: m_SortingOrder > 0 (the smoke)
            // draws after every order-0 transparent, the wall cores' grab and the glows included
            let queue = if r.sorting_order > 0 { queue + 100_000 * r.sorting_order.min(10) as i32 } else { queue };
            // the High preset's layers register the reflection's pipeline; the build takes the current preset's
            let reflected = MirrorQuality::High.reflects(r.layer);
            draws.push(SysDraw { system: si, node: s.node, base_vertex: geo.0, first_index: geo.1, index_count: geo.2, group, defines, state, queue, soft, reflected, layer: r.layer, slot: 0, material: mi, params: pp });
        }
        for d in &draws {
            scene.set_drawn(d.system, true);
        }
        for d in &draws {
            self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Main);
            if d.reflected {
                self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Mirror);
            }
        }
        if crate::gpu::INDIRECT_DRAWS.load(std::sync::atomic::Ordering::Relaxed) {
            self.particles = Some(EnvParticles::new(device, scene, draws));
        } else {
            log::warn!("particles: the device takes no GPU-written draw arguments (INDIRECT_EXECUTION): the particle systems are left out");
        }
        self.build(device, &[], None);
    }

    /// The beatmap-event particle effects (ParticleSystem{ContinuousEvent,EmitEvent,Event}Effect); `slot(name)`: the
    /// resolved color scheme's slot.
    pub fn set_particle_events(&mut self, events: &bsr_particles::BasicEvents, slot: &dyn Fn(&str) -> Option<[f32; 4]>) {
        let EnvScene { nodes, extras, particles, lighting, .. } = self;
        let Some(p) = particles else { return };
        let views: Vec<bsr_particles::NodeView> = nodes.iter().zip(extras.iter()).map(|(n, e)| bsr_particles::NodeView { name: &n.name, parent: n.parent, extras: e }).collect();
        p.effects = Some(bsr_particles::ParticleEffects::new(&mut p.scene, &views, events, lighting, slot));
    }

    /// Simulates and uploads the particles at `song_time` from the current node poses.
    pub fn update_particles(&mut self, queue: &wgpu::Queue, song_time: f64) {
        let EnvScene { instances, particles, slot_hidden, .. } = self;
        let Some(p) = particles else { return };
        let Some(inst) = instances.first() else { return };
        let pose = |node: u32| -> bsr_particles::NodePose {
            match inst.pos.get(&node) {
                Some(&k) => {
                    let k = k as usize;
                    let (scale, _, _) = inst.local[k].to_scale_rotation_translation();
                    let hidden = inst.slot[k].is_some_and(|s| slot_hidden.get(s as usize).copied().unwrap_or(false));
                    bsr_particles::NodePose { world: inst.world[k], local_scale: scale, visible: inst.visible[k] && inst.renderer_on[k] && !hidden }
                }
                None => bsr_particles::NodePose { world: Mat4::IDENTITY, local_scale: Vec3::ONE, visible: false },
            }
        };
        p.update(queue, song_time, &pose);
    }

    /// The global MAIN_EFFECT_ENABLED keyword: off, the families whose programs differ resolve their material from
    /// material::main_effect_off's entry; read by the next build.
    pub fn set_main_effect(&mut self, device: &wgpu::Device, on: bool) {
        if self.main_effect_materials == on {
            return;
        }
        self.main_effect_materials = on;
        for mi in 0..self.materials.len() {
            let Some(res) = self.materials[mi].take() else { continue };
            let entry = if on { res.entry.clone() } else { material::main_effect_off(&res.entry) };
            let has = |slot: &str| res.fm.slots.iter().zip(&res.textures).any(|(s, t)| *s == slot && t.is_some());
            let fm = match res.family {
                Family::SimpleLit => Some(material::simple_lit(&entry, has)),
                Family::CustomParticles => Some(material::custom_particles(&entry, has, has("_MainTex"))),
                Family::Sprite3 => Some(material::sprite3(&entry)),
                Family::Neon => Some(material::neon(&entry)),
                _ => None,
            };
            let mut res = res;
            if let Some(fm) = fm.filter(|fm| fm.slots == res.fm.slots) {
                res.group = self.make_group(device, "material (main effect)", &fm.params, &res.textures);
                res.fm = fm;
            }
            self.materials[mi] = Some(res);
        }
        // the particle systems' groups and defines, as setup_particles makes them
        let Some(mut particles) = self.particles.take() else { return };
        for d in &mut particles.draws {
            let Some(res) = self.materials.get(d.material as usize).and_then(Option::as_ref) else { continue };
            let mut defines = res.fm.defines.clone();
            defines.insert("CP_PARTICLE".to_string());
            if d.soft {
                defines.insert("CP_SOFT".to_string());
            }
            let mut params = res.fm.params.clone();
            params.extend_from_slice(bytemuck::bytes_of(&d.params));
            let (state, textures) = (res.fm.state, res.textures.clone());
            d.group = self.make_group(device, "particles (main effect)", &params, &textures);
            d.defines = defines;
            d.state = state;
            self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Main);
            if d.reflected {
                self.pipeline_id(Family::CustomParticles, &d.defines, d.state, PassKind::Mirror);
            }
        }
        self.particles = Some(particles);
    }

    fn pipeline_id(&mut self, family: Family, defines: &BTreeSet<String>, state: RenderState, pass: PassKind) -> u32 {
        let mut state = state;
        if pass == PassKind::Prepass {
            // the pre-pass buffers have no depth: draw order alone decides
            state.depth_write = false;
            state.depth_compare = wgpu::CompareFunction::Always;
            state.stencil = None;
        }
        let key = PipelineKey { family, defines: defines.clone(), state, pass };
        if let Some(&i) = self.pipeline_index.get(&key) {
            return i;
        }
        let i = self.pipelines.len() as u32;
        self.pipelines.push(key.clone());
        self.pipeline_index.insert(key, i);
        i
    }

    /// (Re)builds the instances (the scene + `clones`: (template root, parent node, parent instance)), their draw slots,
    /// the draw lists, the tubes of `rig` and the draw-data / tube buffers.
    fn build(&mut self, device: &wgpu::Device, clones: &[(u32, Option<u32>, u32)], rig: Option<&bsr_game::LightRig>) {
        let n = self.nodes.len();
        let mut instances = Vec::with_capacity(1 + clones.len());
        let roots: Vec<u32> = (0..n as u32).filter(|&i| self.nodes[i as usize].parent.is_none()).collect();
        instances.push(self.instance(&roots, None));
        for (k, &(template, parent, parent_inst)) in clones.iter().enumerate() {
            // parents always come before children: a clone's parent is a scene node or a node of an earlier clone
            debug_assert!((parent_inst as usize) <= k, "clone {} parented to a later instance {parent_inst}", k + 1);
            let mut inst = self.instance(&[template], parent);
            inst.parent_inst = parent_inst;
            instances.push(inst);
        }
        // FireEffect.Start: the flipbook and bloom renderers are off until the effect's first light color event
        let fire_start = fire_start_values(&self.extras);
        for inst in instances.iter_mut() {
            for (p, &node) in inst.order.iter().enumerate() {
                if fire_roles(&self.extras[node as usize]).any(|(_, role)| role == "flipbook" || role == "bloom") {
                    inst.renderer_on[p] = false;
                }
            }
        }
        let mut draw_data = Vec::new();
        let mut base_props = Vec::new();
        let mut inst_twins = Vec::new();
        let mut video_slots = Vec::new();
        // the positions under a light-show transform target: their culled renderers follow their transform's mirroring
        // per frame (update_mirrored_culling)
        let mut driven: Vec<Vec<bool>> = instances.iter().map(|i| vec![false; i.order.len()]).collect();
        for t in rig.map_or(&[][..], |r| &r.transforms[..]) {
            if let Some(&p) = instances.get(t.instance as usize).and_then(|i| i.pos.get(&t.node)) {
                let end = instances[t.instance as usize].end[p as usize];
                driven[t.instance as usize][p as usize..end as usize].fill(true);
            }
        }
        let mut cull_dynamic = Vec::new();
        let (mut main, mut mirror, mut pre_b, mut pre_a) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut st = self.stats;
        st.simple_lit_draws = 0;
        st.particle_draws = 0;
        st.debug_draws = 0;
        st.skipped_unported = 0;
        for (k, inst) in instances.iter_mut().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let Some(mesh) = self.nodes[node as usize].mesh else { continue };
                let slot = draw_data.len() as u32;
                inst.slot[p] = Some(slot);
                let mut dd = DrawData::zeroed();
                let ex = &self.extras[node as usize];
                // RectangleFakeGlow.Refresh: _SizeParams = (_size.x/2, _size.y/2, 1, _edgeSize/2); its _color via the block
                let fg = &ex["fakeGlow"];
                if fg.is_object() {
                    let s = |i: usize| fg["_size"].get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                    dd.params = [s(0) * 0.5, s(1) * 0.5, 1.0, fg["_edgeSize"].as_f64().unwrap_or(0.1) as f32 * 0.5];
                    if let Some(c) = fg["_color"].as_array() {
                        let c4 = [0, 1, 2, 3].map(|i| c.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32);
                        dd.color = linear4(c4);
                        dd.extra[1] = PROP_COLOR;
                    }
                } else if let Some(st) = ex["lightmapST"].as_array().filter(|a| a.len() == 4) {
                    // the renderer's unity_LightmapST (m_LightmapTilingOffset): the LIGHTMAP variants' uv1 transform
                    dd.params = [0, 1, 2, 3].map(|i| st[i].as_f64().unwrap_or(0.0) as f32);
                } else {
                    // MaterialPropertyValuesSetter's _MeshPackingId (-1 without one); a ColorArrayLightWithIds renderer's
                    // array in the scene's store and its _ColorsArrayOffset
                    let (base, count, offset) = self.color_array_of.get(&node).copied().unwrap_or((0, 0, 0.0));
                    dd.params = [ex["matProps"]["_MeshPackingId"].as_f64().map_or(-1.0, |v| v as f32), base as f32, offset, count as f32];
                    // _SPECTROGRAM_FULL renderers: _UV3Scale / _UV3Offset in params.yz, the block's or the material's
                    if count == 0 {
                        let mat = self.prims[mesh as usize].iter().find_map(|pr| self.materials[pr.0 as usize].as_ref().filter(|r| r.fm.defines.contains("CP_SPECTROGRAM_FULL")).map(|r| &r.entry));
                        if let Some(e) = mat {
                            let mp = &ex["matProps"];
                            dd.params[1] = mp["_UV3Scale"].as_f64().map_or(material::param(e, "_UV3Scale", 1.0), |v| v as f32);
                            dd.params[2] = mp["_UV3Offset"].as_f64().map_or(material::param(e, "_UV3Offset", 0.0), |v| v as f32);
                        }
                    }
                }
                // FireEffect.Start: the fixture block's _PrivatePointLightColor or (_useEmissionColor) _EmissionTexColor; a
                // light sharing that block writes after, at its first ColorWasSet
                for (id, role) in fire_roles(ex) {
                    let code = match role {
                        "pointLight" => PROP_PPL_COLOR,
                        "emissionColor" => PROP_EMISSION_TEX_COLOR,
                        _ => continue,
                    };
                    let Some(c) = fire_start.get(&id) else { continue };
                    if dd.extra[1] == 0.0 || dd.extra[1] == code {
                        dd.color = linear4(*c);
                        dd.extra[1] = code;
                    } else {
                        dd.color2 = linear4(*c);
                        dd.extra[2] = code;
                    }
                }
                // SongTimeSyncedVideoPlayer.LateUpdate: the block's _Color = _color every frame (white until the first
                // ColorWasSet; `apply` drives its alpha)
                let is_video = ex["video"].is_object();
                if is_video {
                    dd.color = [1.0; 4];
                    dd.extra[1] = PROP_COLOR;
                    video_slots.push(slot);
                }
                base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                draw_data.push(dd);
                let info = &self.nodes[node as usize];
                if info.tube_baked {
                    continue;
                }
                let bg = &ex["bgNonLight"];
                let exec = bg["exec"].as_i64();
                let keep = bg["keep"].as_bool().unwrap_or(true);
                let in_main = exec.is_none() || keep;
                let reflected = self.mirror_quality.reflects(info.layer) && !info.mirror;
                let layer = info.layer.min(31) as u8;
                let rank =(bg["reg"].as_i64().unwrap_or(-1), bg["regIdx"].as_i64().unwrap_or(0));
                let twin_material = bg["mat"].as_str().and_then(|name| self.material_by_name.get(name).copied());
                // an instanced group's member: its pre-pass draw reads a filtered copy of the slot (InstTwin)
                let pre_slot = match bg["inst"]["props"].as_array().filter(|_| matches!(exec, Some(1) | Some(2))) {
                    Some(props) => {
                        let twin = draw_data.len() as u32;
                        draw_data.push(draw_data[slot as usize]);
                        base_props.push(base_props[slot as usize]);
                        let (mut colors, mut float_bits) = (Vec::new(), 0u32);
                        for p in props {
                            let name = p[1].as_str().unwrap_or("");
                            match p[0].as_i64() {
                                Some(2) => colors.push(prop_code(name)),
                                Some(0) => float_bits |= float_bit(name),
                                // a supported Vector (GetVector into SetVectorArray): the block's _DisplacementAxisMultiplier
                                Some(1) if name == "_DisplacementAxisMultiplier" => float_bits |= FX_DISPLACEMENT_AXES,
                                _ => {}
                            }
                        }
                        inst_twins.push(InstTwin { main: slot, twin, colors, float_bits });
                        twin
                    }
                    None => slot,
                };
                let prims = self.prims[mesh as usize].clone();
                // a mirrored transform (an odd number of negative scales up the hierarchy, at rest): Unity reverses the
                // winding, so the culled side swaps
                let mirrored = !material::engine_ab(material::AB_MIRRORED_WINDING) && {
                    let mut m = false;
                    let mut q = p as u32;
                    while q != u32::MAX {
                        m ^= inst.local[q as usize].determinant() < 0.0;
                        q = inst.parent_pos[q as usize];
                    }
                    // up the parent chain: in a parent clone its nodes up to its root, then that clone's own parent
                    let (mut h, mut hk) = (inst.parent, inst.parent_inst as usize);
                    while let Some(c) = h {
                        m ^= self.nodes[c as usize].rest.determinant() < 0.0;
                        match clones.get(hk.wrapping_sub(1)).filter(|cl| cl.0 == c) {
                            Some(&(_, up, up_inst)) => (h, hk) = (up, up_inst as usize),
                            None => h = self.nodes[c as usize].parent,
                        }
                    }
                    m
                };
                // a Mirror's renderer: Mirror.UpdateMaterials sets _mirrorMaterial while the mirror renders,
                // _noMirrorMaterial otherwise
                let mirror_key = if self.mirror_quality.renders() { "mat" } else { "noMat" };
                let mirror_material = ex["mirror"][mirror_key].as_str().and_then(|name| self.material_by_name.get(name).copied());
                for (mi, first_index, index_count, base_vertex, center) in prims {
                    let mi = mirror_material.unwrap_or(mi);
                    let Some(res) = &self.materials[mi as usize] else {
                        st.skipped_unported += 1;
                        continue;
                    };
                    let (family, mut defines, state, queue, mut group) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue, res.group);
                    if state.cull.is_some() && driven[k][p] && !material::engine_ab(material::AB_MIRRORED_WINDING) && cull_dynamic.last().is_none_or(|c: &CullDyn| c.slots[0] != slot) {
                        cull_dynamic.push(CullDyn { inst: k as u32, pos: p as u32, mirrored, slots: [slot, pre_slot] });
                    }
                    let state = if mirrored { state.winding_flipped() } else { state };
                    // the video screen's runtime _MainTex (set_video_cover), kept across rebuilds
                    if is_video {
                        if let Some(&(_, cover)) = self.video.as_ref().and_then(|v| v.groups.iter().find(|g| g.0 == group)) {
                            group = cover;
                        }
                    }
                    if matches!(family, Family::Neon | Family::Sprite3) {
                        // an OpaqueNeonLight mesh outside any tube draws from its slot; the tubes' parts are bind_tubes'
                        if family == Family::Neon && defines.contains("NEON_OPAQUE") && !self.nodes[node as usize].in_tube {
                            defines.insert("NEON_MESH".to_string());
                        } else {
                            st.skipped_unported += 1;
                            continue;
                        }
                    }
                    match family {
                        Family::SimpleLit => st.simple_lit_draws += 1,
                        Family::CustomParticles => st.particle_draws += 1,
                        Family::Debug => st.debug_draws += 1,
                        _ => {}
                    }
                    let draw = |pipeline: u32, material: u32| Draw { pipeline, material, queue, first_index, index_count, base_vertex, instance: slot, count: 1, center, rank, indirect: None, layer };
                    if in_main {
                        main.push(draw(self.pipeline_id(family, &defines, state, PassKind::Main), group));
                        if reflected {
                            mirror.push(draw(self.pipeline_id(family, &defines, state, PassKind::Mirror), group));
                        }
                    }
                    if matches!(exec, Some(1) | Some(2)) {
                        // the custom material (bgNonLight.mat), else the renderer's own
                        let twin = twin_material.and_then(|i| self.materials[i as usize].as_ref());
                        let (tf, td, ts, tg) = match twin {
                            Some(t) => (t.family, t.fm.defines.clone(), if mirrored { t.fm.state.winding_flipped() } else { t.fm.state }, t.group),
                            None => (family, defines.clone(), state, group),
                        };
                        if !matches!(tf, Family::Neon | Family::Sprite3 | Family::Debug) {
                            let d = Draw { instance: pre_slot, ..draw(self.pipeline_id(tf, &td, ts, PassKind::Prepass), tg) };
                            if exec == Some(1) {
                                pre_b.push(d);
                            } else {
                                pre_a.push(d);
                            }
                        }
                    }
                }
            }
        }
        // the particle systems: a draw-data slot per system node (its drawn flag and the block colors a light on the
        // system writes), one indirect draw each
        let mut particle_draws: Vec<(u32, u32)> = Vec::new();
        if let Some(p) = &mut self.particles {
            let inst = &mut instances[0];
            for (di, d) in p.draws.iter_mut().enumerate() {
                let Some(&pos) = inst.pos.get(&d.node) else { continue };
                let slot = match inst.slot[pos as usize] {
                    Some(s) => s,
                    None => {
                        let s = draw_data.len() as u32;
                        inst.slot[pos as usize] = Some(s);
                        let mut dd = DrawData::zeroed();
                        dd.params[0] = -1.0;
                        base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                        draw_data.push(dd);
                        s
                    }
                };
                d.slot = slot;
                particle_draws.push((di as u32, slot));
            }
        }
        for &(di, slot) in &particle_draws {
            let (group, defines, state, queue, geo, reflected, layer) = {
                let d = &self.particles.as_ref().unwrap().draws[di as usize];
                (d.group, d.defines.clone(), d.state, d.queue, (d.base_vertex, d.first_index, d.index_count), d.reflected && self.mirror_quality.reflects(d.layer), d.layer.min(31) as u8)
            };
            let draw = |pipeline: u32| Draw { pipeline, material: group, queue, first_index: geo.1, index_count: geo.2, base_vertex: geo.0, instance: slot, count: 1, center: Vec3::ZERO, rank: (0, 0), indirect: Some(di), layer };
            main.push(draw(self.pipeline_id(Family::CustomParticles, &defines, state, PassKind::Main)));
            if reflected {
                mirror.push(draw(self.pipeline_id(Family::CustomParticles, &defines, state, PassKind::Mirror)));
            }
            st.particle_draws += 1;
        }
        // Chroma geometry (the Neon groups' draws come with their tube slots in bind_tubes)
        self.geo = GeoScene::default();
        // the "Chroma objects" part while the bound show has geometry (always the last part: no node has it)
        if self.parts.last().is_some_and(|p| p.key == "chroma") {
            self.parts.pop();
        }
        if let Some(rig) = rig {
            self.build_geometry(device, rig, &mut draw_data, &mut base_props, &mut main, &mut mirror);
        }
        let drawn = self.geo.objects.iter().filter(|o| o.group != u32::MAX).count() as u32;
        if drawn > 0 {
            self.parts.push(crate::env_parts::EnvPart { key: "chroma".into(), name: "Chroma objects".into(), group: "objects", count: drawn });
        }
        let keys = std::mem::take(&mut self.hidden_keys);
        self.set_hidden_parts(&keys);
        // the floor-light tiles: a block of draw-data slots, one instanced draw
        self.floor_tiles = self.build_floor_tiles(&mut draw_data, &mut base_props, &mut main, &mut mirror);
        if draw_data.is_empty() {
            draw_data.push(DrawData::zeroed());
            base_props.push(([0.0; 4], [0.0; 4], 0.0, 0.0));
        }
        // the clones' parent positions and each instance's child clones
        for k in 1..instances.len() {
            let pk = instances[k].parent_inst as usize;
            let at = instances[k].parent.and_then(|par| instances[pk].pos.get(&par).copied());
            instances[k].parent_at = at.map(|p| (pk as u32, p));
            if at.is_some() {
                instances[pk].child_instances.push(k as u32);
            }
        }
        self.instances = instances;
        self.cull_dynamic = cull_dynamic;
        self.draw_data = draw_data;
        self.base_props = base_props;
        self.inst_twins = inst_twins;
        // the video screen's slots (the cover's groups survive a rebuild)
        if !video_slots.is_empty() {
            let tag = self.extras.iter().map(|e| &e["video"]).find(|v| v.is_object());
            let num = |k: &str| tag.and_then(|t| t[k].as_i64()).unwrap_or(-1) as i32;
            let (light_id, event_type) = (num("lightId"), num("eventType"));
            let groups = self.video.take().map_or_else(Vec::new, |v| v.groups);
            self.video = Some(VideoScreen { light_id, event_type, slots: video_slots, groups, alpha: f32::NAN });
        }
        self.slot_hidden = vec![false; self.draw_data.len()];
        self.slot_pos.clear();
        self.dirty = DirtySet::new(self.draw_data.len());
        self.full_upload = true;

        // the tubes of the light show
        self.tubes.clear();
        self.tube_fake.clear();
        self.unit_tube.clear();
        let mut statics: Vec<TubeStatic> = Vec::new();
        if let Some(rig) = rig {
            self.bind_tubes(device, rig, &mut main, &mut mirror, &mut statics);
        }
        st.tubes = self.tubes.len();
        st.geometry_objects = self.geo.objects.iter().filter(|o| o.group != u32::MAX).count();
        st.geometry_draws = self.geo.draws;
        self.tube_statics = statics.clone();
        self.tube_fake.resize(statics.len(), 1.0);
        if statics.is_empty() {
            statics.push(TubeStatic::zeroed());
        }
        self.tube_dyn = vec![TubeDyn::zeroed(); statics.len()];
        self.tube_static_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("tube static"), contents: bytemuck::cast_slice(&statics), usage: wgpu::BufferUsages::STORAGE });
        self.tube_dyn_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tube dyn"),
            size: (self.tube_dyn.len() * std::mem::size_of::<TubeDyn>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.draw_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("env draw data"),
            size: (self.draw_data.len() * std::mem::size_of::<DrawData>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // MaterialPropertyBlockPositionUpdater renderers and their targets
        let sources: HashMap<i64, u32> = self.extras.iter().enumerate().filter_map(|(i, e)| Some((e["tpSource"].as_i64()?, i as u32))).collect();
        self.target_points.clear();
        let scene0 = &self.instances[0];
        for (p, &node) in scene0.order.iter().enumerate() {
            let tp = &self.extras[node as usize]["targetPoint"];
            let Some(id) = tp["id"].as_i64().or(tp.as_i64()) else { continue };
            let (Some(slot), Some(src)) = (scene0.slot[p], sources.get(&id).and_then(|s| scene0.pos.get(s))) else { continue };
            self.target_points.push((slot, p as u32, *src));
        }
        self.update_worlds();
        self.update_target_points();
        self.bind_grid_elements();
        self.sync_inst_twins();
        // world-space centers for the back-to-front order of the rest pose
        let slot_world: HashMap<u32, Mat4> = self.instances.iter().flat_map(|i| i.slot.iter().zip(&i.world).filter_map(|(s, w)| s.map(|s| (s, *w)))).collect();
        for d in main.iter_mut().chain(mirror.iter_mut()).chain(pre_b.iter_mut()).chain(pre_a.iter_mut()) {
            if d.base_vertex < self.box_mesh.0 || d.indirect.is_some() {
                // a particle system sorts at its transform (the particles' bounds move little)
                if let Some(w) = slot_world.get(&d.instance) {
                    d.center = w.transform_point3(d.center);
                }
            }
        }
        let infos: Vec<bool> = self.pipelines.iter().map(|k| k.state.blended()).collect();
        let eye = self.eye;
        let sort = |list: &mut Vec<Draw>| {
            // inside a queue: the unblended draws by state, then the blended ones back to front
            let transparent = |d: &Draw| d.queue >= 2500 || infos[d.pipeline as usize];
            list.sort_by(|a, b| {
                a.queue.cmp(&b.queue).then_with(|| {
                    let (ta, tb) = (transparent(a), transparent(b));
                    ta.cmp(&tb).then_with(|| {
                        if ta {
                            b.center.distance_squared(eye).total_cmp(&a.center.distance_squared(eye))
                        } else {
                            (a.pipeline, a.material).cmp(&(b.pipeline, b.material))
                        }
                    })
                })
            })
        };
        sort(&mut main);
        sort(&mut mirror);
        // _CameraDepthTexture's casters: the opaque queues (<= 2500) through each shader's ShadowCaster pass, which only
        // SimpleLit, Spectrogram and Mirror (via its VertexLit fallback) have (CloudsLitTransparent's is not ported)
        let casters: Vec<Draw> = main.iter().filter(|d| d.queue <= 2500 && matches!(self.pipelines[d.pipeline as usize].family, Family::SimpleLit | Family::Spectrogram | Family::Mirror)).copied().collect();
        let mut soft_depth = Vec::with_capacity(casters.len());
        for d in casters {
            let key = self.pipelines[d.pipeline as usize].clone();
            let mut s = key.state;
            s.blend = None;
            s.depth_write = true;
            s.depth_compare = wgpu::CompareFunction::GreaterEqual;
            s.stencil = None;
            s.color_write = false;
            soft_depth.push(Draw { pipeline: self.pipeline_id(key.family, &key.defines, s, PassKind::SoftDepth), ..d });
        }
        self.soft_depth = soft_depth;
        // BloomPrePassNonLightPass lists: OnEnable order (descending registering PathID), group instances in order
        pre_b.sort_by(|a, b| b.rank.0.cmp(&a.rank.0).then(a.rank.1.cmp(&b.rank.1)));
        pre_a.sort_by(|a, b| b.rank.0.cmp(&a.rank.0).then(a.rank.1.cmp(&b.rank.1)));
        st.tube_parts = self.stats.tube_parts;
        st.draws = main.len();
        st.mirror_draws = mirror.len();
        st.prepass_draws = pre_b.len() + pre_a.len();
        st.pipelines = self.pipelines.len();
        self.mirror_slots = main.iter().filter(|d| self.pipelines[d.pipeline as usize].family == Family::Mirror).map(|d| d.instance).collect();
        self.tube_dirty = DirtySet::new(self.tube_dyn.len());
        self.main = main;
        self.mirror = mirror;
        self.prepass_before = pre_b;
        self.prepass_after = pre_a;
        self.stats = st;
    }

    /// The rig's tubes: their parts' draws, their order in the tube buffers (= the pre-pass line order) and their static
    /// blocks.
    fn bind_tubes(&mut self, device: &wgpu::Device, rig: &bsr_game::LightRig, main: &mut Vec<Draw>, mirror: &mut Vec<Draw>, statics: &mut Vec<TubeStatic>) {
        use bsr_game::lights::UnitKind;
        let mut found: Vec<TubeInst> = Vec::new();
        for (u, unit) in rig.units.iter().enumerate() {
            if !matches!(unit.kind, UnitKind::Tube | UnitKind::StaticTube) {
                continue;
            }
            let Some(inst) = self.instances.get(unit.target.instance as usize) else { continue };
            let Some(&pos) = inst.pos.get(&unit.target.node) else { continue };
            let Some(defs) = self.tube_defs_of.get(&unit.target.node) else { continue };
            let def = defs.iter().copied().find(|&d| self.tube_defs[d as usize].reg == unit.reg).unwrap_or(defs[0]);
            found.push(TubeInst { def, unit: u as u32, instance: unit.target.instance, pos, box_pos: None, sprite_pos: None });
        }
        // the Add lines' order: registered scene tubes by descending tubeRef, the menu slots, then the ring clones in
        // descending ring id, ring by ring, hierarchy order inside a clone
        let registered = |s: &EnvScene, t: &TubeInst| -> bool {
            let def = &s.tube_defs[t.def as usize];
            if !def.enabled {
                return false;
            }
            let inst = &s.instances[t.instance as usize];
            // activeInHierarchy at load from the serialized state (the clone root's prefab-source tag excluded)
            let mut nd = Some(inst.order[t.pos as usize]);
            while let Some(i) = nd {
                let info = &s.nodes[i as usize];
                if info.inactive {
                    return false;
                }
                if t.instance != 0 && inst.order[0] == i {
                    break;
                }
                nd = info.parent;
            }
            true
        };
        let mut scene: Vec<(u32, i64)> = Vec::new();
        let mut rings: Vec<u32> = Vec::new();
        let mut managers: Vec<&bsr_game::lights::RingManagerInfo> = rig.ring_managers.iter().collect();
        managers.sort_by(|a, b| b.id.cmp(&a.id));
        for (i, t) in found.iter().enumerate() {
            if t.instance == 0 && !self.tube_defs[t.def as usize].max_line && registered(self, t) {
                scene.push((i as u32, self.tube_defs[t.def as usize].tube_ref));
            }
        }
        for m in &managers {
            for &ri in &m.instances {
                let mut in_clone: Vec<(u32, u32)> = found.iter().enumerate().filter(|(_, t)| t.instance == ri && !self.tube_defs[t.def as usize].max_line && registered(self, t)).map(|(i, t)| (i as u32, t.pos)).collect();
                in_clone.sort_by_key(|x| x.1);
                rings.extend(in_clone.into_iter().map(|x| x.0));
            }
        }
        let mut order = tubes::prepass_add_order(&scene, &rings);
        for (i, t) in found.iter().enumerate() {
            if !self.tube_defs[t.def as usize].max_line && !order.contains(&(i as u32)) {
                order.push(i as u32);
            }
        }
        let add_count = order.len() as u32;
        for (i, t) in found.iter().enumerate() {
            if self.tube_defs[t.def as usize].max_line {
                order.push(i as u32);
            }
        }
        let mut slots: Vec<Option<TubeInst>> = found.into_iter().map(Some).collect();
        let mut tubes: Vec<TubeInst> = order.iter().map(|&i| slots[i as usize].take().unwrap()).collect();

        // the parts: poses, materials, draws
        let mut parts = 0;
        let mut part_pos: Vec<(Option<u32>, Option<u32>)> = Vec::with_capacity(tubes.len());
        for (ti, t) in tubes.iter().enumerate() {
            part_pos.push((None, None));
            let mut def = self.tube_defs[t.def as usize].clone();
            // TubeBloomPrePassLight.Refresh: the 3-slice sprite draws when !_mainEffectPostProcessEnabled ||
            // _forceUseBakedGlow
            if !self.post_process && def.sprite.is_none() {
                def.sprite = def.baked_sprite.clone();
            }
            let inst = &self.instances[t.instance as usize];
            let tube_node = inst.order[t.pos as usize];
            let tube_world = inst.world[t.pos as usize];
            let find = |s: &EnvScene, path: &Option<String>| -> Option<(u32, bool, Mat4)> {
                let path = path.as_ref()?;
                let mut n = tube_node;
                let mut inactive = false;
                let mut rel = Mat4::IDENTITY;
                for part in path.split('/') {
                    n = *s.nodes[n as usize].children.iter().find(|&&c| s.nodes[c as usize].name == part)?;
                    inactive |= s.nodes[n as usize].inactive;
                    rel *= s.nodes[n as usize].rest;
                }
                Some((n, inactive, rel))
            };
            let tube_layer = self.nodes[tube_node as usize].layer;
            let mut box_rotation = Quat::IDENTITY;
            let mut sprite_local = Mat4::IDENTITY;
            let mut bloom_mul = 1.0;
            if let Some(bx) = &def.box_part {
                let box_node = find(self, &bx.node);
                part_pos[ti].0 = box_node.and_then(|b| self.instances[t.instance as usize].pos.get(&b.0).copied());
                let shown = !box_node.is_some_and(|b| b.1);
                if let (true, Some(mi)) = (shown, self.material_by_name.get(&bx.material).copied()) {
                    if let Some(res) = &self.materials[mi as usize] {
                        if res.family == Family::Neon {
                            let (fam, defines, state, queue, group) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue, res.group);
                            if let Some((n, _, _)) = box_node {
                                box_rotation = Quat::from_mat4(&self.nodes[n as usize].rest).normalize();
                            }
                            // the controller node's own mesh, else the game's ParametricBox
                            let geom: Vec<(u32, u32, i32)> = match box_node.and_then(|b| self.nodes[b.0 as usize].mesh) {
                                Some(mesh) => self.prims[mesh as usize].iter().map(|p| (p.1, p.2, p.3)).collect(),
                                None => vec![(self.box_mesh.1, 36, self.box_mesh.0)],
                            };
                            let layer = box_node.map_or(tube_layer, |b| self.nodes[b.0 as usize].layer);
                            for (first_index, index_count, base_vertex) in geom {
                                let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count, base_vertex, instance: ti as u32, count: 1, center: tube_world.transform_point3(Vec3::ZERO), rank: (0, 0), indirect: None, layer: layer.min(31) as u8 };
                                main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                                if self.mirror_quality.reflects(layer) {
                                    mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
                                }
                                parts += 1;
                            }
                        }
                    }
                }
            }
            if let Some(sp) = &def.sprite {
                let glow_node = find(self, &sp.node);
                part_pos[ti].1 = glow_node.and_then(|g| self.instances[t.instance as usize].pos.get(&g.0).copied());
                let shown = !glow_node.is_some_and(|g| g.1);
                if let Some((_, _, rel)) = glow_node {
                    // the baked sprite is built in its controller node's space
                    sprite_local = rel;
                }
                if let (true, Some(mi)) = (shown, self.material_by_name.get(&sp.material).copied()) {
                    if let Some(res) = &self.materials[mi as usize] {
                        if res.family == Family::Sprite3 {
                            let (fam, defines, state, queue) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue);
                            let params = res.fm.params.clone();
                            bloom_mul = self.material_param(mi, "_BloomMultiplier", 1.0);
                            let glow = sp.glow_tex.as_ref().and_then(|f| self.tex_by_file.get(f).copied());
                            let group = match self.sprite_groups.get(&(mi, glow)) {
                                Some(&g) => g,
                                None => {
                                    let g = self.make_group_raw(device, &sp.material, &params, glow);
                                    self.sprite_groups.insert((mi, glow), g);
                                    g
                                }
                            };
                            let layer = glow_node.map_or(tube_layer, |g| self.nodes[g.0 as usize].layer);
                            let (sprite_base, sprite_first) = self.sprite_mesh;
                            let d = |pipeline| Draw {
                                pipeline,
                                material: group,
                                queue,
                                first_index: sprite_first,
                                index_count: 18,
                                base_vertex: sprite_base,
                                instance: ti as u32,
                                count: 1,
                                center: tube_world.transform_point3(Vec3::ZERO),
                                rank: (0, 0),
                                indirect: None,
                                layer: layer.min(31) as u8,
                            };
                            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                            if self.mirror_quality.reflects(layer) {
                                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
                            }
                            parts += 1;
                        }
                    }
                }
            }
            statics.push(def.gpu_static(box_rotation, sprite_local, bloom_mul));
            self.tube_fake.push(def.sprite.as_ref().map_or(1.0, |s| s.fake_bloom));
        }
        for (t, (b, s)) in tubes.iter_mut().zip(part_pos) {
            t.box_pos = b;
            t.sprite_pos = s;
        }
        self.stats.tube_parts = parts;
        self.unit_tube = vec![u32::MAX; rig.units.len()];
        for (ti, t) in tubes.iter().enumerate() {
            self.unit_tube[t.unit as usize] = ti as u32;
        }
        // Chroma geometry lights: GeometryFactory's fresh TubeBloomPrePassLight (the light type of Resources' first one:
        // Max); the Neon groups' bodies draw the primitive through these slots
        let n_scene = tubes.len() as u32;
        let geo_static = {
            let def = TubeDef::parse(&serde_json::json!({"tubeLength": 1.0, "tubeCenter": 0.5, "tubeWidth": 0.5, "lightType": "max", "boxBody": true}));
            def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0)
        };
        let mut next = n_scene;
        for gi in 0..self.geo.groups.len() {
            if !self.geo.groups[gi].by_tube {
                continue;
            }
            let count = self.geo.groups[gi].members.len() as u32;
            self.geo.groups[gi].slots = (next..next + count).collect();
            for (i, &m) in self.geo.groups[gi].members.clone().iter().enumerate() {
                self.geo.objects[m as usize].tube = next + i as u32;
            }
            let (shape, mi, members) = (self.geo.groups[gi].shape, self.geo.groups[gi].material, self.geo.groups[gi].members.clone());
            let Some(gm) = self.geo.materials[mi as usize].as_ref() else { continue };
            let (fam, defines, state, queue, group) = (gm.family, gm.defines.clone(), gm.state, gm.queue, gm.group);
            let (base_vertex, first_index, index_count) = self.chroma_meshes[shape];
            let center = members.iter().map(|&m| rig.geometry[m as usize].transform.translation).sum::<Vec3>() / count.max(1) as f32;
            let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count, base_vertex, instance: next, count, center, rank: (0, 0), indirect: None, layer: 14 };
            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
            // GeometryFactory: layer 14
            if self.mirror_quality.reflects(14) {
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
            self.geo.draws += 1;
            next += count;
        }
        // the water lights (BillieWater): their line only, the body is their WaterLit renderer
        for k in 0..self.geo.objects.len() {
            if self.geo.objects[k].water_light {
                self.geo.objects[k].tube = next;
                self.geo.water_tubes.push(next);
                next += 1;
            }
        }
        for _ in n_scene..next {
            statics.push(geo_static);
            self.tube_fake.push(1.0);
        }
        for o in &self.geo.objects {
            if o.unit != u32::MAX && o.tube != u32::MAX {
                self.unit_tube[o.unit as usize] = o.tube;
            }
        }
        // the note spawn flashes' Max lights: a block of slots after the scene's tubes, drawn with the Max lines (Max
        // does not depend on the set order)
        let n = next;
        let short = self.lighting["environmentSizeData"]["ceilingType"].as_i64() == Some(1);
        let fog_mul = if short { bsr_game::beat_effects::SHORT_BEAT_EFFECT } else { bsr_game::beat_effects::BEAT_EFFECT }.bloom_fog_intensity_multiplier;
        for _ in 0..BEAT_EFFECT_SLOTS {
            statics.push(beat_effect_static(fog_mul));
        }
        self.beat_effect_slots = (n, BEAT_EFFECT_SLOTS);
        self.beat_effects_lit = 0;
        // BeatLineManager's lines (90 / 360 levels): Add lights in a block after the spawn flashes', the body one
        // instanced draw
        let first_line = n + BEAT_EFFECT_SLOTS;
        self.beat_line_slots = (first_line, 0);
        self.beat_lines_lit = 0;
        let line_rec = &self.lighting["spawnRotation"]["beatLines"]["tube"];
        if line_rec.is_object() {
            let def = TubeDef::parse(line_rec);
            for _ in 0..BEAT_LINE_SLOTS {
                statics.push(def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0));
            }
            self.beat_line_slots = (first_line, BEAT_LINE_SLOTS);
            let body = def.box_part.as_ref().and_then(|bx| self.material_by_name.get(&bx.material).copied()).and_then(|mi| self.materials[mi as usize].as_ref());
            if let Some(res) = body.filter(|r| r.family == Family::Neon) {
                let (fam, defines, state, queue, group) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue, res.group);
                let (base_vertex, first_index) = self.box_mesh;
                // the BeatLine prefab's layer is not exported: NeonLight 13, reflected by both presets
                let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count: 36, base_vertex, instance: first_line, count: BEAT_LINE_SLOTS, center: Vec3::ZERO, rank: (0, 0), indirect: None, layer: 13 };
                main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
        }
        // the floor-light tiles' lights: a block after the BeatLines'
        let first_tile = first_line + self.beat_line_slots.1;
        let tile_def = self.floor_tiles.as_ref().and_then(|r| r.bloom_node).map(|b| TubeDef::parse(&self.extras[b as usize]));
        if let (Some(def), Some(rig)) = (&tile_def, &mut self.floor_tiles) {
            rig.tubes = (first_tile, FLOOR_TILE_SLOTS);
            for _ in 0..FLOOR_TILE_SLOTS {
                statics.push(def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0));
            }
        }
        if let (Some(def), Some((first, count))) = (&tile_def, self.floor_tiles.as_ref().map(|r| r.tubes)) {
            let body = def.box_part.as_ref().and_then(|bx| self.material_by_name.get(&bx.material).copied()).and_then(|mi| self.materials[mi as usize].as_ref());
            if let Some(res) = body.filter(|r| r.family == Family::Neon) {
                let (fam, defines, state, queue, group) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue, res.group);
                let (base_vertex, first_index) = self.box_mesh;
                let layer = self.floor_tiles.as_ref().and_then(|r| r.bloom_node).map_or(0, |b| self.nodes[b as usize].layer.min(31) as u8);
                let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count: 36, base_vertex, instance: first, count, center: Vec3::ZERO, rank: (0, 0), indirect: None, layer };
                main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
        }
        // the pre-pass line draws: Add (the scene's, then the BeatLines', registered at their spawn), then Max
        self.lines.clear();
        let none = BTreeSet::new();
        if add_count > 0 {
            let p = self.pipeline_id(Family::PrepassLine, &none, RenderState::additive(wgpu::BlendOperation::Add), PassKind::Prepass);
            self.lines.push((p, 0, add_count));
        }
        if self.beat_line_slots.1 > 0 {
            let p = self.pipeline_id(Family::PrepassLine, &none, RenderState::additive(wgpu::BlendOperation::Add), PassKind::Prepass);
            self.lines.push((p, self.beat_line_slots.0, self.beat_line_slots.1));
        }
        // the floor tiles' lights, by their prefab's light type
        if let (Some(def), Some((first, count))) = (&tile_def, self.floor_tiles.as_ref().map(|r| r.tubes).filter(|t| t.1 > 0)) {
            let op = if def.max_line { wgpu::BlendOperation::Max } else { wgpu::BlendOperation::Add };
            let p = self.pipeline_id(Family::PrepassLine, &none, RenderState::additive(op), PassKind::Prepass);
            self.lines.push((p, first, count));
        }
        let p = self.pipeline_id(Family::PrepassLine, &none, RenderState::additive(wgpu::BlendOperation::Max), PassKind::Prepass);
        self.lines.push((p, add_count, n - add_count + BEAT_EFFECT_SLOTS));
        self.tubes = tubes;
    }

    /// None where the game has no material or the pack lacks the source (the objects are then not drawn).
    fn geometry_material(&mut self, device: &wgpu::Device, gm: &bsr_game::lights::environment::GeometryMaterial) -> Option<GeoMat> {
        use crate::chroma::GeoKind;
        let (entry, kind) = match crate::chroma::material_entry(gm, &self.chroma_sources) {
            Ok(x) => x,
            Err(e) => {
                log::warn!("chroma geometry material {:?}: {e}", gm.name);
                return None;
            }
        };
        let tex_for = |slot: &str| entry["params"][format!("tex:{slot}")]["file"].as_str().and_then(|f| self.tex_by_file.get(f).copied());
        let (family, mut fm) = match kind {
            GeoKind::Lit => (Family::SimpleLit, material::simple_lit(&entry, |s| tex_for(s).is_some())),
            GeoKind::Glowing => (Family::Glowing, material::glowing(&entry)),
            GeoKind::Water => (Family::WaterLit, material::water_lit(&entry, |s| tex_for(s).is_some())),
            GeoKind::Neon => (Family::Neon, material::neon(&entry)),
        };
        if kind == GeoKind::Neon {
            fm.defines.insert("NEON_GEOMETRY".to_string());
        }
        let textures: Vec<Option<u32>> = fm.slots.iter().map(|s| tex_for(s)).collect();
        // MaterialColorAnimator rewrites Material.color (_Color, first in the SimpleLit / Glowing blocks)
        let writable = !gm.tracks.is_empty() && matches!(kind, GeoKind::Lit | GeoKind::Glowing);
        let base_color = material::param4(&entry, "_Color", [1.0; 4]);
        let queue = entry["renderQueue"].as_i64().unwrap_or(2000) as i32;
        let lightmap = fm.defines.contains("SL_LIGHTMAP") || fm.defines.contains("WL_LIGHTMAP");
        let label = format!("chroma {}", gm.name.as_deref().unwrap_or(&gm.shader));
        let (group, ubo) = self.make_group_ubo(device, &label, &fm.params, &textures, writable);
        Some(GeoMat { kind, family, defines: fm.defines, state: fm.state, queue, group, ubo: writable.then_some(ubo), base_color, current: base_color, lightmap })
    }

    /// Chroma geometry of the bound rig: its materials, the groups of identical objects, the draw-data groups' slots and
    /// instanced draws (the Neon groups get tube slots in `bind_tubes`).
    fn build_geometry(&mut self, device: &wgpu::Device, rig: &bsr_game::LightRig, draw_data: &mut Vec<DrawData>, base_props: &mut Vec<([f32; 4], [f32; 4], f32, f32)>, main: &mut Vec<Draw>, mirror: &mut Vec<Draw>) {
        use crate::chroma::{self, GeoKind};
        let n = rig.geometry.len();
        if n == 0 {
            return;
        }
        // the hidden "Chroma objects" part: every object inactive
        let hidden = self.hidden_keys.iter().any(|k| k == "chroma");
        let mut mats = Vec::with_capacity(rig.geometry_materials.len());
        for (mi, gm) in rig.geometry_materials.iter().enumerate() {
            mats.push(if rig.geometry.iter().any(|g| g.material_index == mi) { self.geometry_material(device, gm) } else { None });
        }
        self.geo.materials = mats;
        self.geo.objects = vec![GeoObj { group: u32::MAX, slot: u32::MAX, tube: u32::MAX, unit: u32::MAX, water_light: false }; n];
        let mut index: HashMap<(usize, usize), u32> = HashMap::new();
        for (k, g) in rig.geometry.iter().enumerate() {
            let Some(m) = self.geo.materials.get(g.material_index).and_then(Option::as_ref) else { continue };
            let shape = chroma::shape_index(&g.shape);
            let (by_tube, blended) = (m.kind == GeoKind::Neon, m.state.blended() || m.queue >= 2500);
            let water_light = m.kind == GeoKind::Water && chroma::is_light(&rig.geometry_materials, g);
            let groups = &mut self.geo.groups;
            let gi = *index.entry((shape, g.material_index)).or_insert_with(|| {
                groups.push(GeoGroup { members: Vec::new(), slots: Vec::new(), by_tube, blended, shape, material: g.material_index as u32 });
                groups.len() as u32 - 1
            });
            groups[gi as usize].members.push(k as u32);
            let o = &mut self.geo.objects[k];
            o.group = gi;
            o.unit = rig.geometry_units.get(k).copied().flatten().unwrap_or(u32::MAX);
            o.water_light = water_light;
        }
        for gi in 0..self.geo.groups.len() {
            if self.geo.groups[gi].by_tube {
                continue;
            }
            let members = self.geo.groups[gi].members.clone();
            let (shape, mi) = (self.geo.groups[gi].shape, self.geo.groups[gi].material as usize);
            let Some(m) = self.geo.materials[mi].as_ref() else { continue };
            let (fam, defines, state, queue, group, lightmap) = (m.family, m.defines.clone(), m.state, m.queue, m.group, m.lightmap);
            let first = draw_data.len() as u32;
            let mut center = Vec3::ZERO;
            for (i, &k) in members.iter().enumerate() {
                let g = &rig.geometry[k as usize];
                let t = g.transform;
                center += t.translation;
                let mut dd = DrawData::zeroed();
                let w = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
                dd.world = w.to_cols_array_2d();
                dd.normal = trs_normal(t.scale, t.rotation);
                // CreatePrimitive's renderer: lightmapScaleOffset (1, 1, 0, 0) for a LIGHTMAP material; no _MeshPackingId
                dd.params = if lightmap { [1.0, 1.0, 0.0, 0.0] } else { [-1.0, 0.0, 0.0, 0.0] };
                dd.extra[0] = if g.active && !hidden { 1.0 } else { 0.0 };
                if self.geo.objects[k as usize].water_light {
                    dd.extra[1] = PROP_COLOR;
                }
                base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                draw_data.push(dd);
                self.geo.objects[k as usize].slot = first + i as u32;
            }
            let count = members.len() as u32;
            self.geo.groups[gi].slots = (first..first + count).collect();
            let (base_vertex, first_index, index_count) = self.chroma_meshes[shape];
            let center = center / count.max(1) as f32;
            let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count, base_vertex, instance: first, count, center, rank: (0, 0), indirect: None, layer: 14 };
            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
            // GeometryFactory: layer 14
            if self.mirror_quality.reflects(14) {
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
            self.geo.draws += 1;
        }
        self.geo.last = vec![None; n];
        self.geo.draw_payload = vec![DrawData::zeroed(); n];
        self.geo.tube_payload = vec![TubeDyn::zeroed(); n];
        self.geo.changed = vec![false; n];
    }

    /// One frame of Chroma geometry: MaterialColorAnimator colors, the objects' poses (tracks), their lights' colors and
    /// multipliers; the fixed slots are written here, the blended groups' by `order_geometry`.
    fn apply_geometry(&mut self, queue: &wgpu::Queue, rig: &bsr_game::LightRig, f: &bsr_game::LightFrame) {
        if self.geo.objects.is_empty() {
            return;
        }
        // MaterialColorAnimator.Tick: Material.color of the shared material (every renderer using it)
        for (mi, m) in self.geo.materials.iter_mut().enumerate() {
            let Some(m) = m else { continue };
            let Some(ubo) = &m.ubo else { continue };
            let c = f.material_colors.get(mi).copied().flatten().map_or(m.base_color, crate::chroma::linear_color);
            if c != m.current {
                m.current = c;
                queue.write_buffer(ubo, 0, bytemuck::bytes_of(&c));
            }
        }
        let hidden = self.part_is_hidden("chroma");
        let geo = &mut self.geo;
        for k in 0..geo.objects.len() {
            let o = geo.objects[k];
            if o.group == u32::MAX {
                continue;
            }
            let g = &rig.geometry[k];
            let active = g.active && !hidden;
            let t = f.geometry.get(k).copied().unwrap_or(g.transform);
            // the light: TubeBloomPrePassLight.color (an unregistered light keeps (0, 0, 0, 0)) and its multipliers
            let color = if o.unit != u32::MAX { f.units.get(o.unit as usize).map_or([0.0; 4], |u| u.color) } else { [0.0; 4] };
            let (am, fm) = match f.tube_multipliers.binary_search_by_key(&o.unit, |x| x.0) {
                Ok(i) if o.unit != u32::MAX => (f.tube_multipliers[i].1.unwrap_or(f32::NAN), f.tube_multipliers[i].2.unwrap_or(f32::NAN)),
                _ => (f32::NAN, f32::NAN),
            };
            let ovr = [if am.is_nan() { 1.0 } else { am }, if am.is_nan() { 1.0 } else { am }, if fm.is_nan() { 1.0 } else { fm }, -1.0];
            let pose = [t.translation.x, t.translation.y, t.translation.z, t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w, t.scale.x, t.scale.y, t.scale.z];
            let key = (pose, active, color, ovr);
            if geo.last[k] == Some(key) {
                continue;
            }
            geo.last[k] = Some(key);
            let world = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
            if o.tube != u32::MAX {
                // the GameObject's TubeBloomPrePassLight: its line (registered while active) and the box block on the
                // primitive's renderer (a water light's body is its own renderer)
                let parts = if active { PART_LINE | if o.water_light { 0 } else { PART_BODY } } else { 0 };
                geo.tube_payload[k] = TubeDyn { world: world.to_cols_array_2d(), color, dyn_: [1.0, 1.0, 1.0, parts as f32], ovr, coll: [0.0; 4] };
            }
            if o.slot != u32::MAX || !geo.groups[o.group as usize].by_tube {
                let mut d = DrawData::zeroed();
                d.world = world.to_cols_array_2d();
                d.normal = trs_normal(t.scale, t.rotation);
                let lightmap = geo.materials[geo.groups[o.group as usize].material as usize].as_ref().is_some_and(|m| m.lightmap);
                d.params = if lightmap { [1.0, 1.0, 0.0, 0.0] } else { [-1.0, 0.0, 0.0, 0.0] };
                d.extra[0] = if active { 1.0 } else { 0.0 };
                if o.water_light {
                    // ParametricBoxController.Refresh: _Color = (color.rgb, max(color.a · alphaMultiplier, minAlpha 0))
                    let a = (color[3] * ovr[0]).max(0.0);
                    d.color = [gamma_to_linear(color[0]), gamma_to_linear(color[1]), gamma_to_linear(color[2]), a];
                    d.extra[1] = PROP_COLOR;
                }
                geo.draw_payload[k] = d;
            }
            geo.changed[k] = true;
        }
        // the fixed placements (member i -> slot i)
        for gr in &geo.groups {
            if gr.blended {
                continue;
            }
            for (i, &m) in gr.members.iter().enumerate() {
                if !geo.changed[m as usize] {
                    continue;
                }
                let Some(&slot) = gr.slots.get(i) else { continue };
                if gr.by_tube {
                    self.tube_dyn[slot as usize] = geo.tube_payload[m as usize];
                    self.tube_dirty.mark(slot);
                } else {
                    self.draw_data[slot as usize] = geo.draw_payload[m as usize];
                    self.dirty.mark(slot);
                }
            }
        }
        for (k, o) in geo.objects.iter().enumerate() {
            if o.water_light && geo.changed[k] && o.tube != u32::MAX {
                self.tube_dyn[o.tube as usize] = geo.tube_payload[k];
                self.tube_dirty.mark(o.tube);
            }
        }
        for c in geo.changed.iter_mut() {
            *c = false;
        }
    }

    /// The blended geometry groups back to front from `eye` (Unity's transparent sort), written into their slots; call
    /// after `apply` each frame.
    pub fn order_geometry(&mut self, queue: &wgpu::Queue, eye: Vec3) {
        let geo = &self.geo;
        let mut any = false;
        for gr in &geo.groups {
            if !gr.blended || gr.members.is_empty() {
                continue;
            }
            let mut order: Vec<(f32, u32)> = gr
                .members
                .iter()
                .map(|&m| {
                    let p = geo.last[m as usize].map_or(Vec3::ZERO, |l| Vec3::new(l.0[0], l.0[1], l.0[2]));
                    (p.distance_squared(eye), m)
                })
                .collect();
            order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            for (i, &(_, m)) in order.iter().enumerate() {
                let slot = gr.slots[i];
                if gr.by_tube {
                    let p = &geo.tube_payload[m as usize];
                    if bytemuck::bytes_of(&self.tube_dyn[slot as usize]) != bytemuck::bytes_of(p) {
                        self.tube_dyn[slot as usize] = *p;
                        self.tube_dirty.mark(slot);
                        any = true;
                    }
                } else {
                    let p = &geo.draw_payload[m as usize];
                    if bytemuck::bytes_of(&self.draw_data[slot as usize]) != bytemuck::bytes_of(p) {
                        self.draw_data[slot as usize] = *p;
                        self.dirty.mark(slot);
                        any = true;
                    }
                }
            }
        }
        if any {
            self.dirty.upload(queue, &self.draw_buffer, &self.draw_data);
            self.tube_dirty.upload(queue, &self.tube_dyn_buffer, &self.tube_dyn);
        }
    }

    /// The floor-light tiles (BeatmapFloorLightTilesGrid, the FloorLightTile prefab): FLOOR_TILE_SLOTS draw-data slots of
    /// the tile quad and one instanced draw; the bloom tubes' slots come in bind_tubes.
    fn build_floor_tiles(&mut self, draw_data: &mut Vec<DrawData>, base_props: &mut Vec<([f32; 4], [f32; 4], f32, f32)>, main: &mut Vec<Draw>, mirror: &mut Vec<Draw>) -> Option<FloorTileRig> {
        let grid_node = self.extras.iter().position(|e| e["floorLightTiles"].is_object())? as u32;
        let tag = &self.extras[grid_node as usize]["floorLightTiles"];
        let f = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        let params = bsr_game::floor_tiles::FloorTileParams {
            rows: tag["rows"].as_u64().unwrap_or(10) as u32,
            tile_width: f(&tag["tileWidth"], 1.0),
            tile_height: f(&tag["tileHeight"], 1.0),
            stay_on_tile: f(&tag["stayOnTileDuration"], 0.1),
        };
        let prefab_id = tag["tilePrefab"].as_i64()?;
        let prefab = self.extras.iter().position(|e| e["floorLightTile"].is_object() && e["goId"].as_i64() == Some(prefab_id))? as u32;
        let pt = self.extras[prefab as usize]["floorLightTile"].clone();
        if pt["colorProperty"].as_str() != Some("_Color") {
            log::warn!("floor tiles: color property {:?} not ported", pt["colorProperty"]);
            return None;
        }
        // a node of the prefab's subtree by GameObject id, with its matrix relative to the prefab root
        let find = |s: &EnvScene, id: i64| -> Option<(u32, Mat4)> {
            let mut stack = vec![(prefab, Mat4::IDENTITY)];
            while let Some((n, m)) = stack.pop() {
                if n != prefab && s.extras[n as usize]["goId"].as_i64() == Some(id) {
                    return Some((n, m));
                }
                for &c in &s.nodes[n as usize].children {
                    stack.push((c, m * s.nodes[c as usize].rest));
                }
            }
            None
        };
        let (color_node, color_local) = find(self, pt["colorNode"].as_i64()?)?;
        // the quad: the color node's own mesh, else the first mesh below it
        let mut quad = None;
        let mut stack = vec![(color_node, color_local)];
        while let Some((n, m)) = stack.pop() {
            if self.nodes[n as usize].mesh.is_some() {
                quad = Some((n, m));
                break;
            }
            for &c in self.nodes[n as usize].children.iter().rev() {
                stack.push((c, m * self.nodes[c as usize].rest));
            }
        }
        let (quad_node, quad_local) = quad?;
        let bloom = pt["bloomNode"].as_i64().and_then(|id| find(self, id)).filter(|b| self.extras[b.0 as usize]["class"].as_str() == Some("TubeBloomPrePassLight"));
        let bloom_local = bloom.map_or(Mat4::IDENTITY, |b| b.1);
        // the pool spawns the tiles under the scene root: the prefab root's own rotation and scale, the position set
        let (scale, rotation, _) = self.nodes[prefab as usize].rest.to_scale_rotation_translation();
        let root = Mat4::from_scale_rotation_translation(scale, rotation, Vec3::ZERO);
        let first_slot = draw_data.len() as u32;
        for _ in 0..FLOOR_TILE_SLOTS {
            let mut dd = DrawData::zeroed();
            dd.extra[1] = PROP_COLOR;
            base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
            draw_data.push(dd);
        }
        let reflected = self.mirror_quality.reflects(self.nodes[prefab as usize].layer);
        let layer = self.nodes[prefab as usize].layer.min(31) as u8;
        let prims = self.prims[self.nodes[quad_node as usize].mesh? as usize].clone();
        for (mi, first_index, index_count, base_vertex, _) in prims {
            let Some(res) = &self.materials[mi as usize] else { continue };
            let (family, defines, state, queue, group) = (res.family, res.fm.defines.clone(), res.fm.state, res.queue, res.group);
            let d = |pipeline| Draw { pipeline, material: group, queue, first_index, index_count, base_vertex, instance: first_slot, count: FLOOR_TILE_SLOTS, center: Vec3::ZERO, rank: (0, 0), indirect: None, layer };
            main.push(d(self.pipeline_id(family, &defines, state, PassKind::Main)));
            if reflected {
                mirror.push(d(self.pipeline_id(family, &defines, state, PassKind::Mirror)));
            }
        }
        Some(FloorTileRig { grid_node, params, quad: root * quad_local, bloom: root * bloom_local, first_slot, bloom_node: bloom.map(|b| b.0), tubes: (0, 0), lit: 0 })
    }

    /// The floor-light grid's data (the gameplay side schedules the streaks).
    pub fn floor_tile_params(&self) -> Option<bsr_game::floor_tiles::FloorTileParams> {
        self.floor_tiles.as_ref().map(|t| t.params)
    }

    /// This frame's lit tiles (line, row, gamma color) into their slots while the grid's GameObject is active; the slots
    /// past them go dark.
    pub fn write_floor_tiles(&mut self, queue: &wgpu::Queue, tiles: &[(u32, u32, [f32; 4])]) {
        let Some((grid_node, params, first_slot, tubes, quad_m, bloom_m, prev_lit)) = self.floor_tiles.as_ref().map(|r| (r.grid_node, r.params, r.first_slot, r.tubes, r.quad, r.bloom, r.lit)) else { return };
        let active = self.node_active(grid_node) && !self.part_is_hidden("floor-tiles");
        let lit = if active { (tiles.len() as u32).min(FLOOR_TILE_SLOTS) } else { 0 };
        let end = lit.max(prev_lit);
        if end == 0 {
            return;
        }
        // BeatmapFloorLightTilesGrid.Start: the grid's position less half the lanes' width
        let p = self.node_world(grid_node).map_or(Vec3::ZERO, |w| w.transform_point3(Vec3::ZERO));
        let anchor = p - Vec3::new(params.tile_width * (bsr_game::floor_tiles::NOTE_LINES as f32 * 0.5 - 0.5), 0.0, 0.0);
        for k in 0..end {
            let slot = (first_slot + k) as usize;
            let tile = tiles.get(k as usize).filter(|_| k < lit);
            let d = &mut self.draw_data[slot];
            let at = tile.map(|&(line, row, _)| Mat4::from_translation(anchor + Vec3::new(params.tile_width * line as f32, 0.0, params.tile_height * row as f32)));
            match (tile, at) {
                (Some(&(_, _, c)), Some(t)) => {
                    let w = t * quad_m;
                    d.world = w.to_cols_array_2d();
                    d.normal = w.inverse().transpose().to_cols_array_2d();
                    // MaterialPropertyBlockColorSetter.SetColor (no alpha multiply)
                    d.color = linear4(c);
                    d.extra[0] = 1.0;
                }
                _ => d.extra[0] = 0.0,
            }
            if k < tubes.1 {
                let ts = (tubes.0 + k) as usize;
                self.tube_dyn[ts] = match (tile, at) {
                    (Some(&(_, _, c)), Some(t)) => TubeDyn { world: (t * bloom_m).to_cols_array_2d(), color: c, dyn_: [1.0, 1.0, 1.0, (PART_LINE | PART_BODY) as f32], ovr: self.tube_statics[ts].default_ovr(), coll: [0.0; 4] },
                    _ => TubeDyn::zeroed(),
                };
            }
        }
        let size = std::mem::size_of::<DrawData>();
        queue.write_buffer(&self.draw_buffer, (first_slot as usize * size) as u64, bytemuck::cast_slice(&self.draw_data[first_slot as usize..(first_slot + end) as usize]));
        let n = end.min(tubes.1);
        if n > 0 {
            let size = std::mem::size_of::<TubeDyn>();
            queue.write_buffer(&self.tube_dyn_buffer, (tubes.0 as usize * size) as u64, bytemuck::cast_slice(&self.tube_dyn[tubes.0 as usize..(tubes.0 + n) as usize]));
        }
        if let Some(r) = &mut self.floor_tiles {
            r.lit = lit;
        }
    }

    /// BeatLineManager's active lines (world matrix, gamma color) into their tube slots; the slots past them go dark.
    pub fn write_beat_lines(&mut self, queue: &wgpu::Queue, lights: &[(Mat4, [f32; 4])]) {
        let (first, count) = self.beat_line_slots;
        let lights = if self.part_is_hidden("beat-lines") { &[][..] } else { lights };
        let lit = (lights.len() as u32).min(count);
        if lit < lights.len() as u32 {
            log::warn!("beat lines: {} live, {count} light slots", lights.len());
        }
        let end = lit.max(self.beat_lines_lit);
        if end == 0 {
            return;
        }
        for k in 0..end {
            let slot = (first + k) as usize;
            self.tube_dyn[slot] = match lights.get(k as usize) {
                Some((w, c)) if k < lit => TubeDyn { world: w.to_cols_array_2d(), color: *c, dyn_: [1.0, 1.0, 1.0, (PART_LINE | PART_BODY) as f32], ovr: self.tube_statics[slot].default_ovr(), coll: [0.0; 4] },
                _ => TubeDyn::zeroed(),
            };
        }
        let size = std::mem::size_of::<TubeDyn>();
        let range = &self.tube_dyn[first as usize..(first + end) as usize];
        queue.write_buffer(&self.tube_dyn_buffer, (first as usize * size) as u64, bytemuck::cast_slice(range));
        self.beat_lines_lit = lit;
    }

    /// The note spawn flashes' lights (effect root, gamma color) into their tube slots; the slots past them go dark.
    pub fn write_beat_effects(&mut self, queue: &wgpu::Queue, lights: &[(Mat4, [f32; 4])]) {
        let (first, count) = self.beat_effect_slots;
        let lit = (lights.len() as u32).min(count);
        if lit < lights.len() as u32 {
            log::warn!("beat effects: {} live, {count} light slots", lights.len());
        }
        let end = lit.max(self.beat_effects_lit);
        if end == 0 {
            return;
        }
        for k in 0..end {
            let ovr = self.tube_statics.get((first + k) as usize).map_or([1.0; 4], TubeStatic::default_ovr);
            self.tube_dyn[(first + k) as usize] = match lights.get(k as usize) {
                Some((w, c)) if k < lit => TubeDyn { world: w.to_cols_array_2d(), color: *c, dyn_: [1.0, 1.0, 1.0, PART_LINE as f32], ovr, coll: [0.0; 4] },
                _ => TubeDyn::zeroed(),
            };
        }
        let size = std::mem::size_of::<TubeDyn>();
        let range = &self.tube_dyn[first as usize..(first + end) as usize];
        queue.write_buffer(&self.tube_dyn_buffer, (first as usize * size) as u64, bytemuck::cast_slice(range));
        self.beat_effects_lit = lit;
    }

    fn material_param(&self, mi: u32, name: &str, default: f32) -> f32 {
        self.materials[mi as usize].as_ref().map_or(default, |r| material::param(&r.entry, name, default))
    }

    /// A bind group of `params` with one texture in slot 0 (the tube sprites' glow shapes).
    fn make_group_raw(&mut self, device: &wgpu::Device, label: &str, params: &[u8], tex: Option<u32>) -> u32 {
        let ubo = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("material params"), contents: &param_block(params), usage: wgpu::BufferUsages::UNIFORM });
        let (view, sampler) = match tex {
            Some(i) => {
                (self.views[i as usize].clone(), sampler_for(device, &self.texture_records[i as usize], &mut self.samplers))
            }
            None => (self.white_view.clone(), self.default_sampler.clone()),
        };
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() }];
        for s in 0..TEXTURE_SLOTS {
            let (v, smp) = if s == 0 { (&view, &sampler) } else { (&self.white_view, &self.default_sampler) };
            entries.push(wgpu::BindGroupEntry { binding: 1 + 2 * s, resource: wgpu::BindingResource::TextureView(v) });
            entries.push(wgpu::BindGroupEntry { binding: 2 + 2 * s, resource: wgpu::BindingResource::Sampler(smp) });
        }
        self.material_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout: &self.material_layout, entries: &entries }));
        (self.material_groups.len() - 1) as u32
    }

    fn instance(&self, roots: &[u32], parent: Option<u32>) -> Instance {
        let mut order = Vec::new();
        let mut stack: Vec<u32> = roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            order.push(i);
            stack.extend(self.nodes[i as usize].children.iter().rev().copied());
        }
        let pos: HashMap<u32, u32> = order.iter().enumerate().map(|(p, &nd)| (nd, p as u32)).collect();
        let len = order.len();
        let local = order.iter().map(|&nd| self.nodes[nd as usize].rest).collect();
        let parent_pos: Vec<u32> = order.iter().map(|&nd| self.nodes[nd as usize].parent.and_then(|par| pos.get(&par).copied()).unwrap_or(u32::MAX)).collect();
        // subtree sizes, children (later in preorder) first
        let mut size = vec![1u32; len];
        for p in (0..len).rev() {
            if parent_pos[p] != u32::MAX {
                size[parent_pos[p] as usize] += size[p];
            }
        }
        let end = (0..len).map(|p| p as u32 + size[p]).collect();
        Instance {
            order,
            pos,
            parent,
            local,
            world: vec![Mat4::IDENTITY; len],
            visible: vec![true; len],
            alive: vec![true; len],
            go_active: vec![true; len],
            go_toggled: vec![false; len],
            renderer_on: vec![true; len],
            slot: vec![None; len],
            parent_pos,
            end,
            parent_inst: 0,
            parent_at: None,
            child_instances: Vec::new(),
        }
    }

    fn world_of(&self, instance: usize, node: u32) -> Option<Mat4> {
        let inst = self.instances.get(instance)?;
        inst.pos.get(&node).map(|&p| inst.world[p as usize])
    }

    pub fn node_world(&self, node: u32) -> Option<Mat4> {
        self.world_of(0, node)
    }

    /// A scene node by its '/'-joined name path from a scene root (lighting.json `node` paths).
    pub fn find_path(&self, path: &str) -> Option<u32> {
        let parts: Vec<&str> = path.split('/').collect();
        let (first, rest) = parts.split_first()?;
        let mut n = (0..self.nodes.len() as u32).find(|&i| self.nodes[i as usize].parent.is_none() && !self.nodes[i as usize].prefab_root && self.nodes[i as usize].name == *first)?;
        for p in rest {
            n = *self.nodes[n as usize].children.iter().find(|&&c| self.nodes[c as usize].name == *p)?;
        }
        Some(n)
    }

    /// The used prefix of SceneUniforms.color_arrays.
    pub fn color_array_used(&self) -> usize {
        let arrays = self.color_array_of.values().map(|&(base, count, _)| (base + count) as usize).max().unwrap_or(0);
        arrays.max(self.lookup.map_or(0, |(base, r, c, d)| (base + r * c * d) as usize))
    }

    /// GridElementController.Initialize: each controller's renderers get _LookupGridElementIndex (the cell's entry in the
    /// scene store) and _LookupGridObjectSpacePivot (DrawData.params), at the rest pose.
    fn bind_grid_elements(&mut self) {
        let Some((base, rows, cols, _)) = self.lookup else { return };
        let anchors: HashMap<i64, u32> = self.extras.iter().enumerate().filter_map(|(i, e)| Some((e["gridAnchor"].as_i64()?, i as u32))).collect();
        let inst = &self.instances[0];
        for (p, &node) in inst.order.iter().enumerate() {
            let ge = &self.extras[node as usize]["gridElement"];
            if !ge.is_object() {
                continue;
            }
            let id = |k: usize| ge["id"].get(k).and_then(Value::as_f64).unwrap_or(0.0) as u32;
            let cell = base + id(0) + id(1) * rows + id(2) * rows * cols;
            let pivot = ge["anchor"].as_i64().and_then(|a| anchors.get(&a)).and_then(|a| inst.pos.get(a)).map_or(Vec3::ZERO, |&ap| {
                inst.world[p].inverse().transform_point3(inst.world[ap as usize].transform_point3(Vec3::ZERO))
            });
            for q in p as u32..inst.end[p] {
                if let Some(slot) = inst.slot[q as usize] {
                    self.draw_data[slot as usize].params = [cell as f32, pivot.x, pivot.y, pivot.z];
                    self.dirty.mark(slot);
                }
            }
        }
    }

    /// Diagnostics: hides the nodes whose name contains `filter` (and their subtrees) from the next build on; returns
    /// how many matched.
    pub fn debug_hide(&mut self, filter: &str) -> usize {
        let mut n = 0;
        for node in &mut self.nodes {
            if node.name.contains(filter) {
                node.hidden = true;
                node.hidden_fixed = true;
                n += 1;
            }
        }
        n
    }

    /// When a light-show-driven transform's mirroring changes, its culled draws move to the pipeline with the other side
    /// culled (Unity reverses a mirrored renderer's winding every frame). New keys are created by the renderer before it
    /// records the bundles again.
    fn update_mirrored_culling(&mut self) {
        let mut changes: Vec<([u32; 2], bool)> = Vec::new();
        for e in &mut self.cull_dynamic {
            let Some(inst) = self.instances.get(e.inst as usize) else { continue };
            let m = inst.world[e.pos as usize].determinant() < 0.0;
            if m != e.mirrored {
                e.mirrored = m;
                changes.push((e.slots, m));
            }
        }
        if changes.is_empty() {
            return;
        }
        let before = self.pipelines.len();
        for (slots, _) in changes {
            let mut edits: Vec<(usize, usize, PipelineKey)> = Vec::new();
            for (li, list) in [&self.main, &self.mirror, &self.prepass_before, &self.prepass_after, &self.soft_depth].into_iter().enumerate() {
                for (di, d) in list.iter().enumerate().filter(|(_, d)| slots.contains(&d.instance) && d.indirect.is_none()) {
                    let mut key = self.pipelines[d.pipeline as usize].clone();
                    if key.state.cull.is_some() {
                        key.state = key.state.winding_flipped();
                        edits.push((li, di, key));
                    }
                }
            }
            for (li, di, key) in edits {
                let id = self.pipeline_id(key.family, &key.defines, key.state, key.pass);
                let list = match li {
                    0 => &mut self.main,
                    1 => &mut self.mirror,
                    2 => &mut self.prepass_before,
                    3 => &mut self.prepass_after,
                    _ => &mut self.soft_depth,
                };
                list[di].pipeline = id;
            }
        }
        self.pipelines_added |= self.pipelines.len() > before;
        self.bundles_dirty = true;
    }

    /// Diagnostics: each FireEffect's state at `now` and the segments around it.
    pub fn fire_debug(&self, now: f32) -> Vec<String> {
        self.fires
            .iter()
            .enumerate()
            .map(|(i, fx)| {
                let st = fx.state(now);
                let near: Vec<(f32, f32)> = fx.segments.iter().copied().filter(|s| s.0 <= now + 2.0 && s.1 >= now - 2.0).collect();
                format!("fire {i} burst {} state {st:?} segments near {near:?} flip slots {} bloom slots {}", fx.burst, fx.flip_slots.len(), fx.bloom_slots.len())
            })
            .collect()
    }

    /// Diagnostics: moves the nodes named `name` to the local position `p` (before binding a light show); returns how
    /// many matched.
    pub fn debug_set_local_position(&mut self, name: &str, p: Vec3) -> usize {
        let mut n = 0;
        for node in &mut self.nodes {
            if node.name == name {
                node.rest.w_axis = p.extend(1.0);
                n += 1;
            }
        }
        n
    }

    /// The node extras by pack node.
    pub fn extras(&self) -> &[Value] {
        &self.extras
    }

    /// The hidden environment parts by key (unknown keys are kept for a later part list, e.g. "chroma" before a Chroma
    /// show binds). Applied by the next `refresh` / bind.
    pub fn set_hidden_parts(&mut self, keys: &[String]) {
        self.hidden_keys = keys.to_vec();
        self.part_hidden = self.parts.iter().map(|p| self.hidden_keys.contains(&p.key)).collect();
    }

    /// False when the environment has no such part.
    pub fn part_is_hidden(&self, key: &str) -> bool {
        self.parts.iter().zip(&self.part_hidden).any(|(p, &h)| h && p.key == key)
    }

    pub fn parts_json(&self) -> String {
        crate::env_parts::to_json(&self.parts)
    }

    pub fn node_active(&self, node: u32) -> bool {
        self.instances.first().and_then(|i| i.pos.get(&node).map(|&p| i.alive[p as usize])).unwrap_or(false)
    }

    /// MaterialPropertyBlockPositionUpdater.SetProperty: _TargetPoint = the target's position; the SimpleLightning bolt
    /// reads it in object space and seeds its phase with its own world x + z: both into DrawData.params.
    fn update_target_points(&mut self) {
        let EnvScene { instances, draw_data, dirty, target_points, .. } = self;
        let Some(inst) = instances.first() else { return };
        for &(slot, p, src) in target_points.iter() {
            let w = inst.world[p as usize];
            let target = w.inverse().transform_point3(inst.world[src as usize].transform_point3(Vec3::ZERO));
            let params = [target.x, target.y, target.z, w.w_axis.x + w.w_axis.z];
            let d = &mut draw_data[slot as usize];
            if d.params != params {
                d.params = params;
                dirty.mark(slot);
            }
        }
    }

    /// The instanced groups' member copies: the member's pose and drawn flag, its supported block Colors as GetColor
    /// returns them (gamma) and its supported floats; the rest falls back to the material. A supported float the block
    /// does not hold is 0, not the material's (GetFloat on the member's block into SetFloatArray).
    fn sync_inst_twins(&mut self) {
        for t in &self.inst_twins {
            let m = self.draw_data[t.main as usize];
            let mut d = m;
            let keep = |c: [f32; 4], code: f32| if code != 0.0 && t.colors.contains(&code) { ([linear_to_gamma(c[0]), linear_to_gamma(c[1]), linear_to_gamma(c[2]), c[3]], code) } else { ([0.0; 4], 0.0) };
            (d.color, d.extra[1]) = keep(m.color, m.extra[1]);
            (d.color2, d.extra[2]) = keep(m.color2, m.extra[2]);
            let missing = t.float_bits & !(m.extra[3] as u32);
            for &(_, component, bit) in &FX_PROPERTIES {
                if missing & bit != 0 {
                    if component < 4 {
                        d.fx[component] = 0.0;
                    } else {
                        d.fx2[component - 4] = 0.0;
                    }
                }
            }
            for &(_, component, bit) in &SPEC_PROPERTIES {
                if missing & bit != 0 {
                    d.fx2[component] = 0.0;
                }
            }
            if missing & FX_START_TIME != 0 {
                d.fx2[3] = 0.0;
            }
            // a supported Vector the block lacks: GetVector's zero
            if missing & FX_DISPLACEMENT_AXES != 0 {
                d.vec = [0.0; 4];
            }
            d.extra[3] = t.float_bits as f32;
            if bytemuck::bytes_of(&d) != bytemuck::bytes_of(&self.draw_data[t.twin as usize]) {
                self.draw_data[t.twin as usize] = d;
                self.dirty.mark(t.twin);
            }
        }
    }

    /// World matrices, visibility and draw data of every instance (parents before children).
    fn update_worlds(&mut self) {
        for k in 0..self.instances.len() {
            let len = self.instances[k].order.len();
            self.refresh_range(k, 0, len);
        }
    }

    /// Recomputes world matrices, visibility and the slots' draw data of positions [start, end) of instance `k`: a
    /// whole subtree in preorder (its root's parent is current), or a renderer's own position.
    fn refresh_range(&mut self, k: usize, start: usize, end: usize) {
        let EnvScene { instances, nodes, draw_data, slot_hidden, dirty, mirror_quality, part_hidden, .. } = self;
        Self::refresh_worlds(instances, nodes, k, start, end, mirror_quality.renders(), part_hidden, draw_data, slot_hidden, dirty);
    }

    /// [`EnvScene::refresh_range`] on the scene's parts.
    #[allow(clippy::too_many_arguments)]
    fn refresh_worlds(instances: &mut [Instance], nodes: &[NodeInfo], k: usize, start: usize, end: usize, mirror_renders: bool, part_hidden: &[bool], draw_data: &mut [DrawData], slot_hidden: &[bool], dirty: &mut DirtySet) {
        // a clone's parent is in an earlier instance
        let (before, after) = instances.split_at_mut(k);
        let inst = &mut after[0];
        for p in start..end {
            let node = &nodes[inst.order[p] as usize];
            let pp = inst.parent_pos[p];
            // a toggled GameObject's activeSelf is the toggle's; DisableWhenMirrorIsEnabled objects are inactive while
            // the mirror renders
            let mirror_hidden = node.disable_when_mirror && mirror_renders;
            let own_hidden = if inst.go_toggled[p] { node.hidden_fixed } else { node.hidden };
            let (pw, pv, hidden) = if pp != u32::MAX {
                (inst.world[pp as usize], inst.alive[pp as usize], own_hidden || mirror_hidden)
            } else if k > 0 {
                // a spawned copy's root, under its parent node (or the world): the template's prefab-source tag does
                // not hide a live copy
                let (pw, pv) = match inst.parent_at {
                    Some((pk, at)) => (before[pk as usize].world[at as usize], pk == 0 || before[pk as usize].alive[at as usize]),
                    None => (Mat4::IDENTITY, true),
                };
                (pw, pv, (own_hidden && !node.prefab_root) || mirror_hidden)
            } else {
                (Mat4::IDENTITY, true, own_hidden || mirror_hidden)
            };
            inst.world[p] = pw * inst.local[p];
            inst.alive[p] = pv && !hidden && inst.go_active[p];
            // a hidden part hides the node's own renderers; its children keep their own parts
            inst.visible[p] = inst.alive[p] && !part_hidden.get(node.part as usize).copied().unwrap_or(false);
            if let Some(slot) = inst.slot[p] {
                let w = inst.world[p];
                let d = &mut draw_data[slot as usize];
                d.world = w.to_cols_array_2d();
                d.normal = w.inverse().transpose().to_cols_array_2d();
                d.extra[0] = if inst.visible[p] && inst.renderer_on[p] && !slot_hidden[slot as usize] { 1.0 } else { 0.0 };
                dirty.mark(slot);
            }
        }
    }

    /// Binds a light show: spawns its ring clones, builds its tubes and maps its tables to scene positions. Rebuilds the
    /// draw buffers (the renderer must rebuild its frame bind groups).
    pub fn bind_rig(&mut self, device: &wgpu::Device, rig: &bsr_game::LightRig) {
        let clones: Vec<(u32, Option<u32>, u32)> = rig.instances.iter().map(|r| (r.template, r.parent, r.parent_instance)).collect();
        self.build(device, &clones, Some(rig));
        self.bind_legacy_animations(rig);
        let at = |r: &bsr_game::NodeRef| -> Option<(u32, u32)> {
            let inst = self.instances.get(r.instance as usize)?;
            inst.pos.get(&r.node).map(|&p| (r.instance, p))
        };
        let mut b = RigBinding::default();
        b.transforms = rig.transforms.iter().map(&at).collect();
        b.toggles = rig.toggles.iter().map(|t| at(&t.target).map(|(i, p)| (i, p, matches!(t.kind, bsr_game::lights::ToggleKind::GameObject)))).collect();
        b.dir_lights = rig.dir_lights.iter().map(|d| at(&d.target)).collect();
        use bsr_game::lights::UnitKind;
        for u in &rig.units {
            // the property the unit's color reaches
            let code = match (&u.kind, u.property.as_deref()) {
                (UnitKind::InstancedMaterial | UnitKind::Material | UnitKind::Mixed, Some(p)) => prop_code(p),
                (UnitKind::Sprite, _) => PROP_SPRITE_COLOR,
                (UnitKind::FakeGlow, _) => PROP_COLOR,
                _ => 0.0,
            };
            let mut slots = Vec::new();
            if code != 0.0 {
                if let Some((i, p)) = at(&u.target) {
                    let inst = &self.instances[i as usize];
                    // InstancedMaterialLightWithId / the mixed setters drive the node's subtree's renderers, the others
                    // their own
                    let subtree = matches!(u.kind, UnitKind::InstancedMaterial | UnitKind::Mixed);
                    let mut stack = vec![inst.order[p as usize]];
                    while let Some(nd) = stack.pop() {
                        if let Some(&pp) = inst.pos.get(&nd) {
                            if let Some(s) = inst.slot[pp as usize] {
                                slots.push(s);
                            }
                        }
                        if subtree {
                            stack.extend(self.nodes[nd as usize].children.iter().copied());
                        }
                    }
                }
            }
            b.units.push((slots, code));
        }
        // ParticleSystemLightWithId[s]: main.startColor of the node's particle systems
        b.particles = rig.units.iter().enumerate().filter(|(_, u)| u.kind == UnitKind::Particles && u.target.instance == 0).map(|(i, u)| (i as u32, u.target.node)).collect();
        // ColorArrayLightWithIds slots: the array of the component's node, or the first tagged node of its subtree
        for (i, u) in rig.units.iter().enumerate() {
            if u.kind != UnitKind::ColorArray || u.target.instance != 0 {
                continue;
            }
            let mut stack = vec![u.target.node];
            while let Some(nd) = stack.pop() {
                if let Some(&(base, count, _)) = self.color_array_of.get(&nd) {
                    if u.array_index < count {
                        b.color_arrays.push((i as u32, base + u.array_index));
                    }
                    break;
                }
                stack.extend(self.nodes[nd as usize].children.iter().rev().copied());
            }
        }
        // the spectrogram rows of every instance's nodes (a ring clone's copies too)
        self.spec_rows.clear();
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                let rows: Vec<&Value> = ex["specRow"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
                let flat = ex["specFlat"].is_object().then_some(&ex["specFlat"]);
                if rows.is_empty() && flat.is_none() {
                    continue;
                }
                let slots: Vec<u32> = (p as u32..inst.end[p]).filter_map(|q| inst.slot[q as usize]).collect();
                let mut push = |property: &str, band: i64, multiplier: f32, curve: Option<Vec<[f32; 4]>>| {
                    if let Some(&(_, component, bit)) = SPEC_PROPERTIES.iter().find(|s| s.0 == property) {
                        self.spec_rows.push(SpecRow { band: band.clamp(0, 63) as usize, component, bit, multiplier, curve, slots: slots.clone(), target: (k as u32, p as u32), property: property.to_string(), last: f32::NAN });
                    }
                };
                for r in rows {
                    // a null slope is the exporter's infinite (stepped) tangent; no curve: AnimationCurve.Linear(0, 0, 1, 1)
                    let curve = r["curve"]
                        .as_array()
                        .map(|a| a.iter().filter_map(|k| k.as_array().map(|k| [0, 1, 2, 3].map(|i| k.get(i).and_then(Value::as_f64).map_or(f32::INFINITY, |v| v as f32)))).collect())
                        .unwrap_or_else(|| vec![[0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]]);
                    push(r["property"].as_str().unwrap_or(""), r["band"].as_i64().unwrap_or(0), r["multiplier"].as_f64().unwrap_or(5.0) as f32, Some(curve));
                }
                if let Some(f) = flat {
                    push("_SpectrogramData", f["band"].as_i64().unwrap_or(0), 1.0, None);
                }
            }
        }
        // TextureIntSwitchEventEffect: the target subtree's draws and their materials here, a material group per
        // (material, value) once the bindings are done (the group picked per frame)
        let mut switch_picks: Vec<[Vec<(u32, u32, usize)>; 2]> = Vec::new();
        for sw in &rig.tex_switches {
            let mut lists: [Vec<(u32, u32, usize)>; 2] = [Vec::new(), Vec::new()];
            if let Some((k, p)) = at(&sw.target) {
                let inst = &self.instances[k as usize];
                let slots: Vec<u32> = (p..inst.end[p as usize]).filter_map(|q| inst.slot[q as usize]).collect();
                for (li, list) in [&self.main, &self.mirror].into_iter().enumerate() {
                    for (i, d) in list.iter().enumerate() {
                        if d.indirect.is_some() || !slots.contains(&d.instance) {
                            continue;
                        }
                        if let Some(mi) = self.materials.iter().position(|m| m.as_ref().is_some_and(|m| m.group == d.material)) {
                            lists[li].push((i as u32, d.material, mi));
                        }
                    }
                }
            }
            switch_picks.push(lists);
        }
        use bsr_game::lights::FxKind;
        // FloatFx targets: material floats on the target subtree's renderer blocks; widthEnd on the tube whose baked
        // sprite the controller is, else the tube of the target's parent
        for fx in &rig.fx {
            let bind = match (&fx.kind, fx.property.as_deref()) {
                (FxKind::MatFloat | FxKind::MatStep, Some(p)) => FX_PROPERTIES.iter().find(|f| f.0 == p).and_then(|&(_, component, bit)| {
                    let (i, p) = at(&fx.target)?;
                    let inst = &self.instances[i as usize];
                    let slots = (p..inst.end[p as usize]).filter_map(|q| inst.slot[q as usize]).collect();
                    Some(FxBind::Float { slots, component, bit })
                }),
                (FxKind::WidthEnd, _) => at(&fx.target).map(|(i, p)| {
                    let own: Vec<u32> = self.tubes.iter().enumerate().filter(|(_, t)| t.instance == i && t.sprite_pos == Some(p)).map(|(k, _)| k as u32).collect();
                    let parent = self.instances[i as usize].parent_pos[p as usize];
                    let tubes = if own.is_empty() && parent != u32::MAX {
                        self.tubes.iter().enumerate().filter(|(_, t)| t.instance == i && t.pos == parent).map(|(k, _)| k as u32).collect()
                    } else {
                        own
                    };
                    FxBind::WidthEnd { tubes }
                }),
                (FxKind::Displace, _) => at(&fx.target).map(|(i, p)| FxBind::Vector { slots: self.instances[i as usize].slot[p as usize].into_iter().collect(), bit: FX_DISPLACEMENT_AXES }),
                (FxKind::MatVec4, Some(prop)) if (prop == "_MainTex_ST" || prop == "_CustomPadding") && !material::engine_ab(material::AB_CP_VISOR) => {
                    at(&fx.target).map(|(i, p)| FxBind::MatVec4 { slots: self.instances[i as usize].slot[p as usize].into_iter().collect(), padding: prop == "_CustomPadding" })
                }
                (FxKind::SpecMul, Some(prop)) => at(&fx.target).map(|t| FxBind::SpecMul { rows: self.spec_rows.iter().enumerate().filter(|(_, r)| r.target == t && r.property == prop).map(|(i, _)| i as u32).collect() }),
                (FxKind::SdfRadius, _) => self.extras[fx.target.node as usize]["sdfPoint"].as_u64().filter(|&p| (p as usize) < SDF_POINTS).map(|p| FxBind::SdfRadius { point: p as u32 }),
                (FxKind::TextureProcessor(t), _) if t == "tpMatSwitch" => at(&fx.target).map(|(i, p)| {
                    // the tag's _materialArray; the draws of the target's subtree
                    let tag = self.extras[fx.target.node as usize]["fx"].as_array().into_iter().flatten().find(|t| t["type"] == "tpMatSwitch" && t["groupId"].as_i64() == Some(fx.group_id as i64) && t["elementId"].as_i64() == Some(fx.element_id as i64));
                    let groups: Vec<Option<u32>> = tag.and_then(|t| t["materials"].as_array()).into_iter().flatten().map(|n| n.as_str().and_then(|n| self.material_by_name.get(n)).and_then(|&mi| self.materials[mi as usize].as_ref()).map(|r| r.group)).collect();
                    let inst = &self.instances[i as usize];
                    let slots: Vec<u32> = (p..inst.end[p as usize]).filter_map(|q| inst.slot[q as usize]).collect();
                    let mut draws = Vec::new();
                    for (li, list) in [&self.main, &self.mirror, &self.soft_depth].into_iter().enumerate() {
                        for (k, d) in list.iter().enumerate() {
                            if d.indirect.is_none() && slots.contains(&d.instance) {
                                draws.push((li as u8, k as u32, groups.iter().map(|g| g.unwrap_or(d.material)).collect()));
                            }
                        }
                    }
                    FxBind::MatSwitch { draws }
                }),
                _ => None,
            };
            b.fx.push(bind);
        }
        self.fx_prev = vec![f32::NAN; rig.fx.len()];
        // SDFArrayManager's points; their radius starts at FloatFx's Start write
        self.sdf_nodes = self.instances[0].order.iter().enumerate().filter_map(|(p, &n)| Some((p as u32, self.extras[n as usize]["sdfPoint"].as_u64().filter(|&i| (i as usize) < SDF_POINTS)? as u32))).collect();
        self.sdf_radius = [0.0; SDF_POINTS];
        // MaterialPropertyBlockColorSetter._alphaProperty _EmissionGradientIntensity: read from the block's tint alpha
        for (u, unit) in rig.units.iter().enumerate() {
            if unit.alpha_property.as_deref() == Some("_EmissionGradientIntensity") {
                for &s in &b.units[u].0 {
                    let d = &mut self.draw_data[s as usize];
                    d.extra[3] = ((d.extra[3] as u32) | FX_ALPHA_GRADIENT_INTENSITY) as f32;
                }
            }
        }
        // the switches' material groups: one per (material, value), the value's texture in the switch's property
        self.tex_switch_draws.clear();
        for (sw, lists) in rig.tex_switches.iter().zip(switch_picks) {
            let mut out: [Vec<(u32, Vec<Option<u32>>, u32)>; 2] = [Vec::new(), Vec::new()];
            for (li, picks) in lists.into_iter().enumerate() {
                for (i, group, mi) in picks {
                    let Some(res) = self.materials[mi].as_ref() else { continue };
                    let Some(slot) = res.fm.slots.iter().position(|s| *s == sw.property) else { continue };
                    let (params, mut textures) = (res.fm.params.clone(), res.textures.clone());
                    let mut groups = Vec::new();
                    for file in &sw.textures {
                        let Some(&t) = self.tex_by_file.get(file) else {
                            groups.push(None);
                            continue;
                        };
                        textures[slot] = Some(t);
                        groups.push(Some(self.make_group(device, "texswitch", &params, &textures)));
                    }
                    out[li].push((i, groups, group));
                }
            }
            let [main, mirror] = out;
            self.tex_switch_draws.push((main, mirror, -1));
        }
        self.tube_end_width = vec![-1.0; self.tubes.len()];
        self.scene.color_arrays = [[0.0; 4]; COLOR_ARRAY_CAPACITY];
        if let Some(p) = &mut self.particles {
            p.unit_colors.clear();
        }
        // the units of every slot (CSR, in unit order: their property-block writes replay in that order), the units'
        // last applied state (none yet: the first frame recomputes all), and where each slot sits
        let n = self.draw_data.len();
        let mut count = vec![0u32; n + 1];
        for (slots, code) in &b.units {
            if *code != 0.0 {
                for &s in slots {
                    count[s as usize + 1] += 1;
                }
            }
        }
        for k in 0..n {
            count[k + 1] += count[k];
        }
        let mut fill = count.clone();
        self.slot_unit_list = vec![0; count[n] as usize];
        for (u, (slots, code)) in b.units.iter().enumerate() {
            if *code != 0.0 {
                for &s in slots {
                    self.slot_unit_list[fill[s as usize] as usize] = u as u32;
                    fill[s as usize] += 1;
                }
            }
        }
        self.slot_unit_off = count;
        self.unit_prev = vec![([f32::NAN; 4], true); b.units.len()];
        self.unit_lin = vec![[0.0; 4]; b.units.len()];
        self.slot_flag = vec![false; n];
        self.slot_pos = vec![(0, 0); self.draw_data.len()];
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, s) in inst.slot.iter().enumerate() {
                if let Some(s) = s {
                    self.slot_pos[*s as usize] = (k as u32, p as u32);
                }
            }
        }
        // a light-show SetActive overrides the serialized state: a serialized-inactive toggled node shows while its
        // toggle is on
        for &(k, p, game_object) in b.toggles.iter().flatten() {
            let inst = &mut self.instances[k as usize];
            if game_object && !inst.go_toggled[p as usize] {
                inst.go_toggled[p as usize] = true;
                let end = inst.end[p as usize] as usize;
                self.refresh_range(k as usize, p as usize, end);
            }
        }
        self.binding = b;
        self.bind_collisions(rig);
    }

    /// Below a prefab template root: an asset serialized next to the scene, never instantiated as such (no physics).
    fn under_prefab_root(&self, node: u32) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            if self.nodes[i as usize].prefab_root {
                return true;
            }
            n = self.nodes[i as usize].parent;
        }
        false
    }

    /// TubeBloomPrePassLightCollisionEffect / ReflectionEffect (their references resolved by link id inside the same
    /// instance) and the colliders they raycast.
    fn bind_collisions(&mut self, rig: &bsr_game::LightRig) {
        self.tube_coll = vec![[0.0; 4]; self.tubes.len()];
        self.tube_hit = vec![u32::MAX; self.tubes.len()];
        self.unit_override = vec![None; rig.units.len()];
        self.collision = None;
        if !self.extras.iter().any(|e| e["tubeCollision"].is_array() || e["tubeReflection"].is_array()) {
            return;
        }
        let mut links: HashMap<(&str, u32, i64), u32> = HashMap::new();
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                for key in ["collisionTube", "collisionHitPoint", "collisionHitPointT", "collisionHitLight", "collisionScaleT"] {
                    if let Some(id) = ex[key].as_i64() {
                        links.insert((key, k as u32, id), p as u32);
                    }
                }
            }
        }
        let mut tubes_at: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for (ti, t) in self.tubes.iter().enumerate() {
            tubes_at.entry((t.instance, t.pos)).or_default().push(ti as u32);
        }
        let mut c = CollisionRig::default();
        let meshes = &self.lighting["colliderMeshes"];
        for (k, inst) in self.instances.iter().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                // a prefab template's subtree in the scene is an asset; a spawned copy (k > 0) is live
                if !ex["collider"].is_array() || (k == 0 && self.under_prefab_root(node)) {
                    continue;
                }
                c.colliders.add_node(k as u32, p as u32, &ex["collider"], ex["colliderFx"]["value"].as_f64().map(|v| v as f32), meshes);
            }
        }
        for (i, fx) in rig.fx.iter().enumerate() {
            if matches!(&fx.kind, bsr_game::lights::FxKind::Other(k) if k == "colliderFx") {
                let cols: Vec<u32> = c.colliders.list.iter().enumerate().filter(|(_, col)| col.instance == fx.target.instance && self.instances[col.instance as usize].order[col.pos as usize] == fx.target.node).map(|(ci, _)| ci as u32).collect();
                c.gate_fx.push((i as u32, cols));
            }
        }
        let hit_point = |s: &EnvScene, k: u32, tag: &Value| -> Option<HitPoint> {
            if tag["showHitPoint"].as_bool() != Some(true) {
                return None;
            }
            let at = |key: &str, lk: &str| tag[lk].as_i64().and_then(|id| links.get(&(key, k, id)).copied()).map(|p| (k, p));
            let light = at("collisionHitLight", "hitLight").and_then(|(k, p)| {
                let node = s.instances[k as usize].order[p as usize];
                let u = rig.units.iter().position(|u| u.target.instance == k && u.target.node == node && u.class == "InstancedMaterialLightWithId")?;
                let reg = rig.units[u].reg;
                let ex = &s.extras[node as usize];
                let meta = if reg.is_none() || ex["reg"].as_i64() == reg { ex } else { ex["lights2"].as_array()?.iter().find(|m| m["reg"].as_i64() == reg)? };
                Some((u as u32, bsr_game::lights::InstancedLight::parse(meta)))
            });
            Some(HitPoint {
                go: at("collisionHitPoint", "hitPoint"),
                xform: at("collisionHitPointT", "hitPointT"),
                intensity: light.as_ref().map_or(1.0, |l| l.1.intensity()),
                light,
                // AnimationCurve.EaseInOut(0, 1, 1, 0) unless serialized
                curve: tubes::curve(&tag["curve"]).unwrap_or_else(|| vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]]),
                state: false,
                rot: None,
            })
        };
        let mask_of = |tag: &Value| tag["mask"].as_i64().map_or(u32::MAX, |m| m as u32);
        for (k, inst) in self.instances.iter().enumerate() {
            let k = k as u32;
            for (p, &node) in inst.order.iter().enumerate() {
                let ex = &self.extras[node as usize];
                for tag in ex["tubeCollision"].as_array().into_iter().flatten() {
                    let Some(tubes) = tag["tube"].as_i64().and_then(|id| links.get(&("collisionTube", k, id))).and_then(|&tp| tubes_at.get(&(k, tp))) else { continue };
                    let scale_node = tag["scaleT"].as_i64().and_then(|id| links.get(&("collisionScaleT", k, id))).map(|&sp| (k, sp));
                    c.effects.push(CollisionEffect { origin: (k, p as u32), tubes: tubes.clone(), mask: mask_of(tag), scale_node, hit: hit_point(self, k, tag) });
                }
                for tag in ex["tubeReflection"].as_array().into_iter().flatten() {
                    let mut segs = Vec::new();
                    for st in tag["segs"].as_array().into_iter().flatten() {
                        let Some(&tp) = st["tube"].as_i64().and_then(|id| links.get(&("collisionTube", k, id))) else { break };
                        let Some(tubes) = tubes_at.get(&(k, tp)) else { break };
                        let def = &self.tube_defs[self.tubes[tubes[0] as usize].def as usize];
                        segs.push(ReflectionSeg {
                            node: (k, tp),
                            tubes: tubes.clone(),
                            hit: hit_point(self, k, st),
                            active: !self.nodes[inst.order[tp as usize] as usize].inactive,
                            length: def.length,
                            start_alpha: def.alphas().0,
                        });
                    }
                    if segs.len() >= 2 {
                        c.reflections.push(ReflectionEffect { origin: (k, p as u32), mask: mask_of(tag), segs });
                    }
                }
            }
        }
        if !c.effects.is_empty() || !c.reflections.is_empty() {
            log::info!("tube collisions: {} effects, {} reflection chains, {} colliders", c.effects.len(), c.reflections.len(), c.colliders.list.len());
            self.collision = Some(c);
        }
    }

    /// The world matrix a position's local transform is relative to.
    fn parent_world(&self, k: u32, p: u32) -> Mat4 {
        let inst = &self.instances[k as usize];
        match inst.parent_pos[p as usize] {
            u32::MAX if k > 0 => inst.parent_at.map_or(Mat4::IDENTITY, |(pk, at)| self.instances[pk as usize].world[at as usize]),
            u32::MAX => Mat4::IDENTITY,
            pp => inst.world[pp as usize],
        }
    }

    /// Transform.SetPositionAndRotation (local scale kept); its subtree follows.
    fn set_world_pose(&mut self, (k, p): (u32, u32), position: Vec3, rotation: Quat) {
        let parent = self.parent_world(k, p);
        let (_, pr, _) = parent.to_scale_rotation_translation();
        let inst = &mut self.instances[k as usize];
        let (scale, _, _) = inst.local[p as usize].to_scale_rotation_translation();
        inst.local[p as usize] = Mat4::from_scale_rotation_translation(scale, (pr.inverse() * rotation).normalize(), parent.inverse().transform_point3(position));
        let end = inst.end[p as usize] as usize;
        self.refresh_range(k as usize, p as usize, end);
    }

    /// GameObject.SetActive from a collision effect.
    fn set_go_active(&mut self, (k, p): (u32, u32), on: bool) {
        let inst = &mut self.instances[k as usize];
        inst.go_toggled[p as usize] = true;
        inst.go_active[p as usize] = on;
        let end = inst.end[p as usize] as usize;
        self.refresh_range(k as usize, p as usize, end);
    }

    /// TubeBloomPrePassLight.enabledRenderers: !_disableRenderersOnZeroAlpha || _color.a > 0.01 (the effects' early-out).
    fn tube_renderers_enabled(&self, ti: u32, f: &bsr_game::LightFrame) -> bool {
        let t = &self.tubes[ti as usize];
        let def = &self.tube_defs[t.def as usize];
        !def.disable_on_zero_alpha || f.units.get(t.unit as usize).is_some_and(|u| u.color[3] > 0.01)
    }

    /// SetCollisionLength's hit point: SetActive on a hit-state change; on a hit the transform moves there turned by
    /// FromToRotation(forward, normal), the light's intensity = _hitPointDistanceToAlphaCurve(`fraction`).
    fn place_hit_point(&mut self, hp: &mut HitPoint, hit: Option<(Vec3, Vec3)>, fraction: f32) {
        if hp.state != hit.is_some() {
            hp.state = hit.is_some();
            if let Some(go) = hp.go {
                self.set_go_active(go, hp.state);
            }
        }
        let Some((point, normal)) = hit else { return };
        if let Some((k, p)) = hp.xform {
            let parent = self.parent_world(k, p);
            let (_, pr, _) = parent.to_scale_rotation_translation();
            let local = hp.rot.unwrap_or_else(|| self.instances[k as usize].local[p as usize].to_scale_rotation_translation().1);
            let current = pr * local;
            let forward = (current * Vec3::Z).normalize_or_zero();
            let turned = Quat::from_rotation_arc(forward, normal) * current;
            hp.rot = Some((pr.inverse() * turned).normalize());
            self.set_world_pose((k, p), point, turned);
        }
        if hp.light.is_some() {
            hp.intensity = tubes::eval_curve(&hp.curve, fraction);
        }
    }

    /// TubeBloomPrePassLightReflectionEffect.RaycastAndSetLightLength for one segment: the hit clips the light and
    /// places its hit point. Returns (the chain continues: the hit collider's ColliderEventEffect value > 0, the hit
    /// point, Vector3.Reflect(d, normal), distance, the light's collisionEndAlpha).
    fn cast_segment(&mut self, colliders: &crate::collision::Colliders, seg: &mut ReflectionSeg, mask: u32, o: Vec3, d: Vec3, bounce: bool, f: &bsr_game::LightFrame) -> (bool, Vec3, Vec3, f32, f32) {
        use crate::collision::{inverse_lerp, reflect};
        let hit = colliders.raycast(o, d, seg.length, mask);
        let coll = hit.map_or(f32::MAX, |h| h.distance);
        // a bounce's _length and _startAlpha are SetData's
        let flags = if hit.is_some() { tubes::COLL_USE } else { 0 } | if bounce { tubes::COLL_LENGTH | tubes::COLL_START_ALPHA } else { 0 };
        for &t in &seg.tubes {
            self.tube_coll[t as usize] = [seg.length, coll, flags as f32, seg.start_alpha];
            self.tube_hit[t as usize] = hit.map_or(u32::MAX, |h| h.collider);
        }
        if let Some(mut hp) = seg.hit.take() {
            self.place_hit_point(&mut hp, hit.map(|h| (o + d * h.distance, h.normal)), inverse_lerp(0.0, seg.length, coll));
            seg.hit = Some(hp);
        }
        // collisionEndAlpha = (useCollision ? lerp(_startAlpha, _endAlpha, InverseLerp(0, _length,
        // calculatedCollisionLength)) : _endAlpha) · _multiplyLengthByAlphaMultiplier
        let t = &self.tubes[seg.tubes[0] as usize];
        let def = &self.tube_defs[t.def as usize];
        let alpha = f.units.get(t.unit as usize).map_or(def.color[3], |u| u.color[3]);
        let (mul, _, _) = def.multipliers(alpha, 0.0);
        let end = def.alphas().1;
        let end_alpha = match hit {
            Some(_) => seg.start_alpha + (end - seg.start_alpha) * inverse_lerp(0.0, seg.length, coll.min(seg.length)),
            None => end,
        } * mul;
        match hit {
            Some(h) => (colliders.list[h.collider as usize].gate.is_some_and(|g| g > 0.0), o + d * h.distance, reflect(d, h.normal), h.distance, end_alpha),
            None => (false, Vec3::ZERO, d, 0.0, end_alpha),
        }
    }

    /// The collision effects' Update and the reflection effects' LateUpdate on this frame's poses: each lit effect's
    /// raycast clips its tubes and places its hit point; a reflection chain moves and toggles its bounces.
    fn apply_collisions(&mut self, f: &bsr_game::LightFrame) {
        use crate::collision::inverse_lerp;
        if !self.collisions_enabled {
            return;
        }
        let Some(mut c) = self.collision.take() else { return };
        {
            let instances = &self.instances;
            // hidden parts' colliders stay: hiding is draw-only
            c.colliders.update(|k, p| {
                let i = &instances[k as usize];
                (i.world[p as usize], i.alive[p as usize])
            });
        }
        // ColliderEventEffect.SetValue
        for (fx, cols) in &c.gate_fx {
            if let Some(v) = f.fx.get(*fx as usize) {
                for &ci in cols {
                    c.colliders.list[ci as usize].gate = Some(v[0]);
                }
            }
        }
        let mut effects = std::mem::take(&mut c.effects);
        for e in &mut effects {
            let (k, p) = e.origin;
            // no Update on an inactive GameObject; the enabledRenderers early-out keeps the last state
            if !self.instances[k as usize].visible[p as usize] || !self.tube_renderers_enabled(e.tubes[0], f) {
                continue;
            }
            let w = self.instances[k as usize].world[p as usize];
            let (o, up) = (w.w_axis.truncate(), w.y_axis.truncate().normalize_or_zero());
            let length = self.tube_defs[self.tubes[e.tubes[0] as usize].def as usize].length;
            // _useScale: maxDistance = length · localScale.y, collisionLength = distance · (1 / localScale.y)
            let (num, max) = match e.scale_node {
                Some((sk, sp)) => {
                    let s = self.instances[sk as usize].local[sp as usize].to_scale_rotation_translation().0.y;
                    (1.0 / s, length * s)
                }
                None => (1.0, length),
            };
            let hit = c.colliders.raycast(o, up, max, e.mask);
            let coll = hit.map_or(f32::MAX, |h| h.distance * num);
            for &t in &e.tubes {
                self.tube_coll[t as usize] = [length, coll, tubes::COLL_USE as f32, 0.0];
                self.tube_hit[t as usize] = hit.map_or(u32::MAX, |h| h.collider);
            }
            if let Some(mut hp) = e.hit.take() {
                self.place_hit_point(&mut hp, hit.map(|h| (o + up * h.distance, h.normal)), inverse_lerp(0.0, length, coll));
                e.hit = Some(hp);
            }
        }
        c.effects = effects;
        let mut reflections = std::mem::take(&mut c.reflections);
        for r in &mut reflections {
            let (k, p) = r.origin;
            if !self.instances[k as usize].visible[p as usize] || !self.tube_renderers_enabled(r.segs[0].tubes[0], f) {
                continue;
            }
            let w = self.instances[k as usize].world[p as usize];
            let (o, up) = (w.w_axis.truncate(), w.y_axis.truncate().normalize_or_zero());
            let mut remaining = r.segs[0].length;
            let (first, rest) = r.segs.split_first_mut().unwrap();
            let (mut flag, mut point, mut dir, mut dist, mut end_alpha) = self.cast_segment(&c.colliders, first, r.mask, o, up, false, f);
            for seg in rest {
                // SetActive(flag, main color): the bounce follows the chain (its color is the light show's: the bounces
                // carry the main light's id)
                if flag != seg.active {
                    seg.active = flag;
                    self.set_go_active(seg.node, flag);
                }
                if flag {
                    // SetData: _length = the remaining budget, _startAlpha = the previous segment's collisionEndAlpha,
                    // the transform at the hit with +Y along the reflection
                    remaining -= dist;
                    seg.length = remaining;
                    seg.start_alpha = end_alpha;
                    self.set_world_pose(seg.node, point, Quat::from_rotation_arc(Vec3::Y, dir.normalize_or_zero()));
                    (flag, point, dir, dist, end_alpha) = self.cast_segment(&c.colliders, seg, r.mask, point, dir, true, f);
                }
            }
        }
        c.reflections = reflections;
        // the hit-point lights at their current intensity, every frame
        let lights = c.effects.iter().filter_map(|e| e.hit.as_ref()).chain(c.reflections.iter().flat_map(|r| r.segs.iter().filter_map(|s| s.hit.as_ref())));
        for hp in lights {
            if let Some((u, light)) = &hp.light {
                let raw = f.unit_raw.get(*u as usize).copied().unwrap_or([0.0; 4]);
                if let Some(o) = self.unit_override.get_mut(*u as usize) {
                    *o = Some(light.color(raw, hp.intensity));
                }
            }
        }
        self.collision = Some(c);
    }

    /// Diagnostics: what every reflection chain resolved to.
    pub fn reflection_debug(&self) -> Vec<String> {
        let Some(c) = &self.collision else { return Vec::new() };
        let name = |kp: (u32, u32)| -> String {
            let n = self.instances[kp.0 as usize].order[kp.1 as usize];
            let p = self.nodes[n as usize].parent.map_or("", |p| self.nodes[p as usize].name.as_str());
            format!("{p}/{}#{n}", self.nodes[n as usize].name)
        };
        c.reflections
            .iter()
            .map(|r| {
                let segs: Vec<String> = r
                    .segs
                    .iter()
                    .map(|s| format!("[{} active {} len {:.2} go {:?} xform {:?}]", name(s.node), s.active, s.length, s.hit.as_ref().and_then(|h| h.go).map(name), s.hit.as_ref().and_then(|h| h.xform).map(name)))
                    .collect();
                format!("refl {}: {}", name(r.origin), segs.join(" "))
            })
            .collect()
    }

    /// Diagnostics: the tubes a collision effect drives: (node name, world origin, world +Y, TubeDyn::coll, the collider
    /// the last raycast hit).
    pub fn collision_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], String)> {
        let Some(c) = &self.collision else { return Vec::new() };
        let tubes = c.effects.iter().flat_map(|e| e.tubes.iter()).chain(c.reflections.iter().flat_map(|r| r.segs.iter().flat_map(|s| s.tubes.iter())));
        tubes
            .map(|&ti| {
                let t = &self.tubes[ti as usize];
                let inst = &self.instances[t.instance as usize];
                let node = inst.order[t.pos as usize];
                let name = format!("{}#{node}", self.nodes[node as usize].name);
                let hit = c.colliders.list.get(self.tube_hit[ti as usize] as usize).map_or(String::new(), |col| {
                    let node = self.instances[col.instance as usize].order[col.pos as usize];
                    let parent = self.nodes[node as usize].parent.map_or("", |p| self.nodes[p as usize].name.as_str());
                    format!("{parent}/{}", self.nodes[node as usize].name)
                });
                let w = inst.world[t.pos as usize];
                let td = &self.tube_dyn[ti as usize];
                let hit = format!("{hit} | a {:.3} parts {} visible {}", td.color[3], td.dyn_[3], inst.visible[t.pos as usize]);
                (name, w.w_axis.truncate(), w.y_axis.truncate().normalize_or_zero(), self.tube_coll[ti as usize], hit)
            })
            .collect()
    }

    /// Applies one light-show frame: transforms, toggles, the directional-light slots, the bake weights, the
    /// property-block colors and the tubes. Only the subtrees under a changed transform or toggle and the changed units'
    /// slots are recomputed, and only changed runs uploaded.
    pub fn apply(&mut self, queue: &wgpu::Queue, rig: &bsr_game::LightRig, f: &bsr_game::LightFrame) {
        // changed transforms and toggles queue their subtree (a renderer toggle only its own position)
        let mut ranges = std::mem::take(&mut self.ranges);
        ranges.clear();
        // FireEffect.SetRenderersEnabled: on while the effect runs
        let fire_state: Vec<(i32, f32, f32, bool)> = self.fires.iter().map(|fx| fx.state(f.song_time)).collect();
        for (fx, st) in self.fires.iter().zip(&fire_state) {
            if fx.last.is_some_and(|l| l.3 == st.3) {
                continue;
            }
            for &(k, p) in &fx.toggled {
                let inst = &mut self.instances[k as usize];
                if inst.renderer_on[p as usize] != st.3 {
                    inst.renderer_on[p as usize] = st.3;
                    ranges.push((k, p, p + 1));
                }
            }
        }
        for (i, t) in f.transforms.iter().enumerate() {
            if let Some(Some((k, p))) = self.binding.transforms.get(i) {
                let m = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
                let inst = &mut self.instances[*k as usize];
                if inst.local[*p as usize] != m {
                    inst.local[*p as usize] = m;
                    ranges.push((*k, *p, inst.end[*p as usize]));
                }
            }
        }
        for (i, &on) in f.active.iter().enumerate() {
            if let Some(Some((k, p, game_object))) = self.binding.toggles.get(i) {
                let inst = &mut self.instances[*k as usize];
                let state = if *game_object { &mut inst.go_active[*p as usize] } else { &mut inst.renderer_on[*p as usize] };
                if *state != on {
                    *state = on;
                    ranges.push((*k, *p, if *game_object { inst.end[*p as usize] } else { *p + 1 }));
                }
            }
        }
        // the legacy Animations sample after Update: their properties overwrite this frame's transforms
        self.apply_legacy_animations(f.song_time, &mut ranges);
        // subtrees nest or are disjoint: by instance and start, a range starting inside the previous one is covered;
        // a clone follows its manager node when a range of its parent instance covers it
        ranges.sort_unstable();
        let mut done: Vec<(u32, u32, u32)> = Vec::new();
        let mut i = 0;
        while i < ranges.len() {
            let (k, s, e) = ranges[i];
            i += 1;
            if done.last().is_some_and(|&(dk, _, de)| dk == k && s < de) {
                continue;
            }
            self.refresh_range(k as usize, s as usize, e as usize);
            done.push((k, s, e));
            if i == ranges.len() || ranges[i].0 != k {
                // instance k is done: queue the clones under a refreshed node of it, whole (later instances, so they
                // sort after this point)
                let from = done.iter().rposition(|d| d.0 != k).map_or(0, |x| x + 1);
                let pushed = ranges.len();
                for j in 0..self.instances[k as usize].child_instances.len() {
                    let c = self.instances[k as usize].child_instances[j];
                    let inst = &self.instances[c as usize];
                    if inst.parent_at.is_some_and(|(_, sp)| done[from..].iter().any(|&(_, ds, de)| sp >= ds && sp < de)) {
                        ranges.push((c, 0, inst.order.len() as u32));
                    }
                }
                if ranges.len() > pushed {
                    ranges[i..].sort_unstable();
                }
            }
        }
        self.ranges = ranges;
        if !self.target_points.is_empty() {
            self.update_target_points();
        }
        self.apply_collisions(f);
        // a slot's property block recomputes (from its base state, its units in order) when one of its units changed
        let mut recompute = std::mem::take(&mut self.recompute);
        recompute.clear();
        for (u, (slots, code)) in self.binding.units.iter().enumerate() {
            let Some(&uf) = f.units.get(u) else { continue };
            // a hit-point light: its color at the intensity the collision pass drives
            let uf = match self.unit_override.get(u).copied().flatten() {
                Some((color, visible)) => bsr_game::lights::UnitFrame { color, visible },
                None => uf,
            };
            if *code == 0.0 || (self.unit_prev[u].0 == uf.color && self.unit_prev[u].1 == uf.visible) {
                continue;
            }
            self.unit_prev[u] = (uf.color, uf.visible);
            self.unit_lin[u] = if *code == PROP_SPRITE_COLOR {
                // SpriteRenderer.color: an 8-bit vertex color, built in the active (linear) color space
                let c01 = |x: f32| x.clamp(0.0, 1.0);
                [srgb_to_linear(c01(uf.color[0])), srgb_to_linear(c01(uf.color[1])), srgb_to_linear(c01(uf.color[2])), c01(uf.color[3])]
            } else {
                linear4(uf.color)
            };
            for &s in slots {
                if !std::mem::replace(&mut self.slot_flag[s as usize], true) {
                    recompute.push(s);
                }
            }
        }
        // FireEffect's property blocks: the flipbook's _StartTime and alpha, the bloom quad's alpha ·
        // _bloomIntensityMultiplier, the fixture's _pointLightColor · bloom alpha (all four channels). A first evaluation
        // with the fire out keeps what SetInitialValues wrote (a light sharing the block writes after it).
        for (fx, &(seg, flip, bloom, active)) in self.fires.iter_mut().zip(&fire_state) {
            let last = fx.last.replace((seg, flip, bloom, active));
            if last.map(|l| l.0) != Some(seg) && seg >= 0 {
                let start = fx.segments[seg as usize].0;
                for &s in &fx.flip_slots {
                    let d = &mut self.draw_data[s as usize];
                    d.fx2[3] = start;
                    d.extra[3] = ((d.extra[3] as u32) | FX_START_TIME) as f32;
                    self.dirty.mark(s);
                }
            }
            let set = |slots: &[u32], code: f32, c: [f32; 4], base: &mut Vec<([f32; 4], [f32; 4], f32, f32)>, flags: &mut Vec<bool>, list: &mut Vec<u32>| {
                for &s in slots {
                    let b = &mut base[s as usize];
                    if b.2 == 0.0 || b.2 == code {
                        b.0 = c;
                        b.2 = code;
                    } else {
                        b.1 = c;
                        b.3 = code;
                    }
                    if !std::mem::replace(&mut flags[s as usize], true) {
                        list.push(s);
                    }
                }
            };
            if last.map(|l| l.1) != Some(flip) {
                set(&fx.flip_slots, PROP_COLOR, [1.0, 1.0, 1.0, flip], &mut self.base_props, &mut self.slot_flag, &mut recompute);
            }
            if last.map(|l| l.2) != Some(bloom) && !(last.is_none() && bloom == 0.0) {
                set(&fx.bloom_slots, PROP_COLOR, [1.0, 1.0, 1.0, bloom * fx.bloom_mul], &mut self.base_props, &mut self.slot_flag, &mut recompute);
                let code = if fx.use_emission { PROP_EMISSION_TEX_COLOR } else { PROP_PPL_COLOR };
                set(&fx.fixture_slots, code, linear4(fx.point_light.map(|c| c * bloom)), &mut self.base_props, &mut self.slot_flag, &mut recompute);
            }
        }
        // SongTimeSyncedVideoPlayer.ColorWasSet keeps only the alpha of its id's color (white until the id has a value)
        if let Some(v) = self.video.as_mut() {
            let a = usize::try_from(v.light_id).ok().filter(|&i| f.id_set.get(i) == Some(&true)).map_or(1.0, |i| f.id_colors[i][3]);
            if a.to_bits() != v.alpha.to_bits() {
                v.alpha = a;
                for &s in &v.slots {
                    let b = &mut self.base_props[s as usize];
                    b.0 = [1.0, 1.0, 1.0, a];
                    b.2 = PROP_COLOR;
                    if !std::mem::replace(&mut self.slot_flag[s as usize], true) {
                        recompute.push(s);
                    }
                }
            }
        }
        for &s in &recompute {
            self.slot_flag[s as usize] = false;
            let b = self.base_props[s as usize];
            let mut n = (b.0, b.1, b.2, b.3, false);
            let (lo, hi) = (self.slot_unit_off[s as usize] as usize, self.slot_unit_off[s as usize + 1] as usize);
            for &u in &self.slot_unit_list[lo..hi] {
                let code = self.binding.units[u as usize].1;
                let c = self.unit_lin[u as usize];
                if n.2 == 0.0 || n.2 == code {
                    n.0 = c;
                    n.2 = code;
                } else {
                    n.1 = c;
                    n.3 = code;
                }
                if !self.unit_prev[u as usize].1 {
                    n.4 = true;
                }
            }
            let (k, p) = self.slot_pos[s as usize];
            let inst = &self.instances[k as usize];
            let drawn = if inst.visible[p as usize] && inst.renderer_on[p as usize] && !n.4 { 1.0 } else { 0.0 };
            self.slot_hidden[s as usize] = n.4;
            let d = &mut self.draw_data[s as usize];
            if d.color != n.0 || d.color2 != n.1 || d.extra[1] != n.2 || d.extra[2] != n.3 || d.extra[0] != drawn {
                d.color = n.0;
                d.color2 = n.1;
                d.extra[1] = n.2;
                d.extra[2] = n.3;
                d.extra[0] = drawn;
                self.dirty.mark(s);
            }
        }
        self.recompute = recompute;
        // LightManager slots: position and -forward from the light's node now, color and radius from the show
        let lights_hidden = self.part_is_hidden("lighting");
        for (k, slot) in f.dir_lights.iter().enumerate() {
            self.dir_used[k] = slot.light >= 0;
            let placed = (slot.light >= 0 && !lights_hidden)
                .then(|| self.binding.dir_lights.get(slot.light as usize).copied().flatten())
                .flatten()
                .map(|(inst, p)| self.instances[inst as usize].world[p as usize]);
            match placed {
                Some(w) => {
                    let fwd = w.transform_vector3(Vec3::Z).normalize();
                    let pos = w.transform_point3(Vec3::ZERO);
                    self.scene.dir_direction[k] = [-fwd.x, -fwd.y, -fwd.z, 0.0];
                    self.scene.dir_color[k] = [slot.color[0], slot.color[1], slot.color[2], 1.0];
                    self.scene.dir_pos_radius[k] = [pos.x, pos.y, pos.z, slot.radius];
                }
                None => {
                    self.scene.dir_color[k] = [0.0; 4];
                    self.scene.dir_pos_radius[k][3] = 100.0;
                }
            }
        }
        // ParticleSystemLightWithId[s].ColorWasSet: main.startColor AND every live particle's startColor = the unit's
        // color
        if let Some(p) = &mut self.particles {
            for &(u, node) in &self.binding.particles {
                if let Some(uf) = f.units.get(u as usize) {
                    if p.unit_colors.get(&(u as usize)) != Some(&uf.color) {
                        p.unit_colors.insert(u as usize, uf.color);
                        p.scene.set_start_color(node, uf.color);
                    }
                }
            }
        }
        // ColorArrayLightWithIds: the slot = color.linear, SetVectorArray at ProcessNewColorData
        for &(u, e) in &self.binding.color_arrays {
            if let Some(uf) = f.units.get(u as usize) {
                self.scene.color_arrays[e as usize] = uf.color;
            }
        }
        self.scene.probe_bake = f.probe_bake_ids;
        self.scene.lightmap_bake = f.lightmap_bake_ids;
        // TextureProcessor3D.LateUpdate's volume (WriteTextures) into the store
        if let Some((base, r, c, d)) = self.lookup {
            let n = ((r * c * d) as usize).min(f.motion_lookup.len());
            self.scene.color_arrays[base as usize..base as usize + n].copy_from_slice(&f.motion_lookup[..n]);
        }
        // the FloatFx targets' values where they changed
        for (i, bind) in self.binding.fx.iter().enumerate() {
            // VertexDisplacementFloatFxGroupEffectTarget.SetValue: SetVector(_DisplacementAxisMultiplier, (v.xyz, 1))
            if let (Some(FxBind::Vector { slots, bit }), Some(v)) = (bind, f.fx.get(i)) {
                let v4 = [v[0], v[1], v[2], 1.0];
                for &s in slots {
                    let d = &mut self.draw_data[s as usize];
                    if d.vec != v4 || (d.extra[3] as u32) & bit == 0 {
                        d.vec = v4;
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                continue;
            }
            if let (Some(FxBind::MatVec4 { slots, padding }), Some(v)) = (bind, f.fx.get(i)) {
                let (bit, v) = (if *padding { FX_CUSTOM_PADDING } else { FX_MAIN_ST }, *v);
                for &s in slots {
                    let d = &mut self.draw_data[s as usize];
                    let cur = if *padding { [d.fx2[0], d.fx2[1], 0.0, 0.0] } else { d.vec };
                    let want = if *padding { [v[0], v[1], 0.0, 0.0] } else { v };
                    if cur != want || (d.extra[3] as u32) & bit == 0 {
                        if *padding {
                            d.fx2[0] = v[0];
                            d.fx2[1] = v[1];
                        } else {
                            d.vec = v;
                        }
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                continue;
            }
            let (Some(bind), Some(v)) = (bind, f.fx.get(i).map(|v| v[0])) else { continue };
            if self.fx_prev[i].to_bits() == v.to_bits() {
                continue;
            }
            self.fx_prev[i] = v;
            match bind {
                FxBind::Float { slots, component, bit } => {
                    for &s in slots {
                        let d = &mut self.draw_data[s as usize];
                        if *component < 4 {
                            d.fx[*component] = v;
                        } else {
                            d.fx2[*component - 4] = v;
                        }
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                FxBind::WidthEnd { tubes } => {
                    for &t in tubes {
                        self.tube_end_width[t as usize] = v;
                    }
                }
                FxBind::SpecMul { rows } => {
                    for &r in rows {
                        self.spec_rows[r as usize].multiplier = v;
                    }
                }
                FxBind::SdfRadius { point } => self.sdf_radius[*point as usize] = v,
                FxBind::MatSwitch { draws } => {
                    // _materialIndex = RoundToInt(|v|), clamped to the array at LateUpdate
                    let index = bsr_game::motion_presets::round_to_int(v.abs()).max(0) as usize;
                    for (li, k, groups) in draws {
                        let Some(&g) = groups.get(index.min(groups.len().saturating_sub(1))) else { continue };
                        let list = match li {
                            0 => &mut self.main,
                            1 => &mut self.mirror,
                            _ => &mut self.soft_depth,
                        };
                        if list[*k as usize].material != g {
                            list[*k as usize].material = g;
                            self.bundles_dirty = true;
                        }
                    }
                }
                // applied above
                FxBind::Vector { .. } | FxBind::MatVec4 { .. } => {}
            }
        }
        // SDFArrayManager.Update: each point's world position and sqrtRadius (after this frame's FloatFx values)
        for &(p, slot) in &self.sdf_nodes {
            let w = self.instances[0].world[p as usize].w_axis;
            self.scene.sdf_points[slot as usize] = [w.x, w.y, w.z, self.sdf_radius[slot as usize]];
        }
        // TextureIntSwitchEventEffect.SetTextureByIndex (-1: the material's texture)
        for (k, (main, mirror, cur)) in self.tex_switch_draws.iter_mut().enumerate() {
            let idx = f.tex_index.get(k).copied().unwrap_or(-1);
            if idx == *cur {
                continue;
            }
            *cur = idx;
            for (list, draws) in [(&mut self.main, &*main), (&mut self.mirror, &*mirror)] {
                for (i, groups, own) in draws {
                    let g = usize::try_from(idx).ok().and_then(|x| groups.get(x).copied().flatten()).unwrap_or(*own);
                    if list[*i as usize].material != g {
                        list[*i as usize].material = g;
                        self.bundles_dirty = true;
                    }
                }
            }
        }
        // the spectrogram rows (Update): multiplier · curve(ProcessedSamples[band]), or the raw sample
        for r in &mut self.spec_rows {
            let x = self.spectrum[r.band];
            let v = match &r.curve {
                Some(c) => r.multiplier * eval_unity_curve(c, x),
                None => x,
            };
            if r.last.to_bits() == v.to_bits() {
                continue;
            }
            r.last = v;
            for &s in &r.slots {
                let d = &mut self.draw_data[s as usize];
                d.fx2[r.component] = v;
                d.extra[3] = ((d.extra[3] as u32) | r.bit) as f32;
                self.dirty.mark(s);
            }
        }
        // the tubes: color, world matrix, drawn parts
        for (ti, t) in self.tubes.iter().enumerate() {
            let inst = &self.instances[t.instance as usize];
            let w = inst.world[t.pos as usize];
            let def = &self.tube_defs[t.def as usize];
            let color = f.units.get(t.unit as usize).map_or(def.color, |u| u.color);
            let mut parts = 0;
            // the component draws while its GameObject is active; _disableRenderersOnZeroAlpha: box, sprite and line
            // off while a <= 0.01
            if inst.visible[t.pos as usize] && def.enabled && !(def.disable_on_zero_alpha && color[3] <= 0.01) {
                parts = PART_LINE;
                // the box / sprite renderers draw while their own GameObjects are active
                if t.box_pos.is_none_or(|p| inst.visible[p as usize]) {
                    parts |= PART_BODY;
                }
                if t.sprite_pos.is_none_or(|p| inst.visible[p as usize]) {
                    parts |= PART_SPRITE;
                }
            }
            let (l, lf, wm) = def.multipliers(color[3], w.w_axis.z);
            // Chroma's TubeBloomLightCustomizer / AnimateComponent multipliers of this tube's unit
            let mut ovr = match f.tube_multipliers.binary_search_by_key(&t.unit, |x| x.0) {
                Ok(i) => self.tube_statics[ti].ovr_with(self.tube_fake[ti], f.tube_multipliers[i].1.unwrap_or(f32::NAN), f.tube_multipliers[i].2.unwrap_or(f32::NAN)),
                Err(_) => self.tube_statics[ti].default_ovr(),
            };
            ovr[3] = self.tube_end_width.get(ti).copied().unwrap_or(-1.0);
            let td = TubeDyn { world: w.to_cols_array_2d(), color, dyn_: [l, lf, wm, parts as f32], ovr, coll: self.tube_coll.get(ti).copied().unwrap_or([0.0; 4]) };
            if bytemuck::bytes_of(&self.tube_dyn[ti]) != bytemuck::bytes_of(&td) {
                self.tube_dyn[ti] = td;
                self.tube_dirty.mark(ti as u32);
            }
        }
        self.apply_geometry(queue, rig, f);
        self.sync_inst_twins();
        self.update_mirrored_culling();
        if std::mem::take(&mut self.full_upload) {
            queue.write_buffer(&self.draw_buffer, 0, bytemuck::cast_slice(&self.draw_data));
            queue.write_buffer(&self.tube_dyn_buffer, 0, bytemuck::cast_slice(&self.tube_dyn));
            self.dirty.clear();
            self.tube_dirty.clear();
        } else {
            self.dirty.upload(queue, &self.draw_buffer, &self.draw_data);
            self.tube_dirty.upload(queue, &self.tube_dyn_buffer, &self.tube_dyn);
        }
    }

    /// The FireEffects' element color streams ((light id, events)) and the song's end: the segments each effect starts
    /// (HandleColorChangeBeatmapEvent: brightness > 0 starts a continuous effect that runs to the next event, 0 stops
    /// it; a burst is a one-shot of _fadeOutDuration that ignores events while it runs). Call after binding a show.
    pub fn set_fire_events(&mut self, events: &[(i32, Vec<bsr_game::lights::FireColorEvent>)], song_end: f32) {
        self.fires.clear();
        let groups = self.lighting["groups"].clone();
        let start_of = |g: i64| groups.as_array().into_iter().flatten().find(|x| x["groupId"].as_i64() == Some(g)).and_then(|x| x["startLightId"].as_i64());
        let num = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        for ex in &self.extras {
            let fe = &ex["fireEffect"];
            let Some(id) = fe["id"].as_i64() else { continue };
            let stream = match start_of(fe["groupId"].as_i64().unwrap_or(-1)) {
                Some(s) => (s + fe["elementId"].as_i64().unwrap_or(0)) as i32,
                None => fe["lightId"].as_i64().unwrap_or(-1) as i32,
            };
            let burst = fe["type"].as_str() == Some("burst");
            let fade_out = num(&fe["fadeOutDuration"], 1.0);
            let evs: &[bsr_game::lights::FireColorEvent] = events.iter().find(|e| e.0 == stream).map_or(&[], |e| &e.1);
            let mut segments = Vec::new();
            if burst {
                let mut last_end = f32::NEG_INFINITY;
                for e in evs {
                    if e.brightness > 0.0 && e.time >= last_end {
                        segments.push((e.time, e.time + fade_out));
                        last_end = e.time + fade_out;
                    }
                }
            } else {
                let mut enabled = false;
                for (i, e) in evs.iter().enumerate() {
                    if e.brightness <= 0.0 {
                        enabled = false;
                    } else if !enabled {
                        enabled = true;
                        segments.push((e.time, evs.get(i + 1).map_or(song_end, |n| n.time)));
                    }
                }
            }
            let yellow = [1.0, 0.921_568_6, 0.015_686_275, 1.0];
            let mut fx = FireFx {
                burst,
                fade_in: num(&fe["fadeInDuration"], 1.0),
                fade_out,
                sustain: num(&fe["sustainDuration"], 1.0),
                flip_sustain: crate::tubes::curve(&fe["flipbookSustainCurve"]),
                bloom_sustain: crate::tubes::curve(&fe["bloomSustainCurve"]),
                flip_fade_out: crate::tubes::curve(&fe["flipbookFadeOutCurve"]),
                bloom_fade_out: crate::tubes::curve(&fe["bloomFadeOutCurve"]),
                bloom_mul: num(&fe["bloomIntensityMultiplier"], 1.0),
                use_emission: fe["useEmissionColor"].as_bool() == Some(true),
                point_light: [0, 1, 2, 3].map(|i| fe["pointLightColor"].get(i).and_then(Value::as_f64).map_or(yellow[i], |v| v as f32)),
                segments,
                toggled: Vec::new(),
                flip_slots: Vec::new(),
                bloom_slots: Vec::new(),
                fixture_slots: Vec::new(),
                last: None,
            };
            // the role renderers: the tagged nodes' subtrees (scene instance)
            let inst = &self.instances[0];
            for (n2, ex2) in self.extras.iter().enumerate() {
                for (rid, role) in fire_roles(ex2) {
                    if rid != id {
                        continue;
                    }
                    let Some(&p) = inst.pos.get(&(n2 as u32)) else { continue };
                    let slots: Vec<u32> = (p..inst.end[p as usize]).filter_map(|q| inst.slot[q as usize]).collect();
                    match role {
                        "flipbook" => {
                            fx.toggled.push((0, p));
                            fx.flip_slots.extend(slots);
                        }
                        "bloom" => {
                            fx.toggled.push((0, p));
                            fx.bloom_slots.extend(slots);
                        }
                        "pointLight" if !fx.use_emission => fx.fixture_slots.extend(slots),
                        "emissionColor" if fx.use_emission => fx.fixture_slots.extend(slots),
                        _ => {}
                    }
                }
            }
            self.fires.push(fx);
        }
    }

    /// BasicSpectrogramData.ProcessedSamples for the spectrogram rows (applied with the next light frame).
    pub fn set_spectrum(&mut self, bands: &[f32]) {
        self.spectrum = [0.0; 64];
        for (s, &b) in self.spectrum.iter_mut().zip(bands) {
            *s = b;
        }
    }

    /// Every instance's playAutomatically legacy Animations, their clip's curves bound like Transform.Find from the
    /// Animation's node.
    fn bind_legacy_animations(&mut self, rig: &bsr_game::LightRig) {
        use crate::legacy_anim::{wrap_of, Clip};
        let mut clips: Vec<Clip> = Vec::new();
        let mut clip_of: HashMap<String, Option<u32>> = HashMap::new();
        let mut anims = Vec::new();
        let off = material::engine_ab(material::AB_LEGACY_ANIM);
        for (k, inst) in self.instances.iter().enumerate().filter(|_| !off) {
            // a Chroma duplicate: a clone subtree without a ring manager
            let duplicate = k > 0 && rig.instances.get(k - 1).is_some_and(|r| r.manager == u32::MAX);
            for &node in &inst.order {
                let tag = &self.extras[node as usize]["legacyAnimation"];
                if tag["playAutomatically"].as_bool() != Some(true) {
                    continue;
                }
                let Some(name) = tag["clip"].as_str() else { continue };
                let ci = *clip_of.entry(name.to_string()).or_insert_with(|| {
                    Clip::parse(&self.lighting["animationClips"][name]).map(|c| {
                        clips.push(c);
                        clips.len() as u32 - 1
                    })
                });
                let Some(ci) = ci else { continue };
                let clip = &clips[ci as usize];
                let mut targets: Vec<(u32, Vec<u32>, (Vec3, Quat, Vec3), Option<Mat4>)> = Vec::new();
                for (cv, c) in clip.curves.iter().enumerate() {
                    let mut cur = Some(node);
                    for part in c.path.split('/').filter(|s| !s.is_empty()) {
                        cur = cur.and_then(|n| self.nodes[n as usize].children.iter().copied().find(|&ch| self.nodes[ch as usize].name == part));
                    }
                    let Some(&tp) = cur.and_then(|n| inst.pos.get(&n)) else { continue };
                    match targets.iter_mut().find(|t| t.0 == tp) {
                        Some(t) => t.1.push(cv as u32),
                        None => targets.push((tp, vec![cv as u32], (Vec3::ONE, Quat::IDENTITY, Vec3::ZERO), None)),
                    }
                }
                if targets.is_empty() {
                    continue;
                }
                anims.push(BoundAnim {
                    inst: k as u32,
                    clip: ci,
                    wrap: wrap_of(tag["wrapMode"].as_u64().unwrap_or(0) as u32, clip.wrap),
                    random_start: tag["randomStart"].as_bool() == Some(true),
                    go_id: self.extras[node as usize]["goId"].as_i64().unwrap_or(node as i64),
                    duplicate,
                    targets,
                });
            }
        }
        self.legacy.clips = clips;
        self.legacy.anims = anims;
    }

    /// The legacy Animations' poses at `song_time` (after this frame's light-show transforms): each bound transform's
    /// animated properties over its local TRS; changed ones queue their subtree.
    fn apply_legacy_animations(&mut self, song_time: f32, ranges: &mut Vec<(u32, u32, u32)>) {
        let rig = &mut self.legacy;
        for a in rig.anims.iter_mut() {
            let clip = &rig.clips[a.clip as usize];
            let t = crate::legacy_anim::wrap_time(rig.clock.state_time(song_time, clip.length, a.random_start, a.go_id, a.duplicate), clip.length, a.wrap);
            let inst = &mut self.instances[a.inst as usize];
            for tg in a.targets.iter_mut() {
                let cur = inst.local[tg.0 as usize];
                if tg.3 != Some(cur) {
                    let (s, r, p) = cur.to_scale_rotation_translation();
                    tg.2 = (s, r, p);
                }
                let curves: Vec<&crate::legacy_anim::Curve> = tg.1.iter().map(|&i| &clip.curves[i as usize]).collect();
                let m = crate::legacy_anim::pose(&curves, t, tg.2);
                tg.3 = Some(m);
                if m != cur {
                    inst.local[tg.0 as usize] = m;
                    ranges.push((a.inst, tg.0, inst.end[tg.0 as usize]));
                }
            }
        }
    }

    /// VideoProjectionEffect._videoEventType: the map's first basic event of that type picks a clip.
    pub fn video_event_type(&self) -> Option<i32> {
        self.video.as_ref().map(|v| v.event_type)
    }

    /// GameplayVideoProjectionBehavior without a `_videoEventType` event: SetSpriteAndStopVideo puts the cover's texture
    /// into the screen block's _MainTex (_MainTex_ST stays the material's). `rgba`: RGBA8 as stored, rows top first;
    /// MediaAsyncLoader's texture: sRGB, full mip chain, bilinear, repeat. None: the material's own state again. Video
    /// clips are not drawn.
    pub fn set_video_cover(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: Option<(&[u8], u32, u32)>) {
        let Some(v) = self.video.as_mut() else { return };
        let old = std::mem::take(&mut v.groups);
        let slots = v.slots.clone();
        // the draws back on their own groups
        for (own, cover) in &old {
            for list in [&mut self.main, &mut self.mirror, &mut self.prepass_before, &mut self.prepass_after, &mut self.soft_depth] {
                for d in list.iter_mut().filter(|d| d.material == *cover && slots.contains(&d.instance)) {
                    d.material = *own;
                }
            }
        }
        self.bundles_dirty = true;
        let Some((rgba, w, h)) = image.filter(|i| i.1 > 0 && i.2 > 0 && i.0.len() >= (i.1 * i.2 * 4) as usize) else { return };
        let levels = runtime_mip_chain(rgba, w, h);
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("video cover"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip, (data, lw, lh)) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: mip as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(lw * 4), rows_per_image: Some(*lh) },
                wgpu::Extent3d { width: *lw, height: *lh, depth_or_array_layers: 1 },
            );
        }
        let ti = self.views.len() as u32;
        self.views.push(tex.create_view(&Default::default()));
        self._textures.push(tex);
        self.texture_records.push(Texture {
            file: "video cover".into(),
            format: bsr_pack::TexelFormat::Rgba8UnormSrgb,
            levels: levels.iter().map(|(d, lw, lh)| bsr_pack::TextureLevel { offset: 0, size: d.len() as u64, width: *lw, height: *lh }).collect(),
            game_data: false,
            srgb: true,
            filter: 1,
            aniso: 1,
            mip_bias: 0.0,
            wrap_u: 0,
            wrap_v: 0,
            source_format: None,
            faces: 1,
        });
        // one cover group per material group the screen's draws use (CustomParticles: the _UseMainTex alpha multiplier
        // and texture flag the empty slot had turned off)
        let mut own_groups: Vec<u32> = Vec::new();
        for list in [&self.main, &self.mirror, &self.prepass_before, &self.prepass_after, &self.soft_depth] {
            for d in list.iter().filter(|d| slots.contains(&d.instance)) {
                if !own_groups.contains(&d.material) {
                    own_groups.push(d.material);
                }
            }
        }
        let mut groups = Vec::new();
        for own in own_groups {
            let Some(res) = self.materials.iter().flatten().find(|r| r.group == own) else { continue };
            let mut params = res.fm.params.clone();
            if res.family == Family::CustomParticles && params.len() >= std::mem::size_of::<material::CustomParticlesParams>() {
                let n = std::mem::size_of::<material::CustomParticlesParams>();
                let mut p: material::CustomParticlesParams = bytemuck::pod_read_unaligned(&params[..n]);
                p.a[1] = material::param(&res.entry, "_AlphaMultiplier", 1.0);
                p.a[3] = if material::param(&res.entry, "_UseMainTex", 1.0) > 0.5 { 1.0 } else { 0.0 };
                params[..n].copy_from_slice(bytemuck::bytes_of(&p));
            }
            let slot = res.fm.slots.iter().position(|s| *s == "_MainTex").unwrap_or(0);
            let mut textures = res.textures.clone();
            if textures.len() <= slot {
                textures.resize(slot + 1, None);
            }
            textures[slot] = Some(ti);
            let cover = self.make_group(device, "video cover", &params, &textures);
            groups.push((own, cover));
        }
        for (own, cover) in &groups {
            for list in [&mut self.main, &mut self.mirror, &mut self.prepass_before, &mut self.prepass_after, &mut self.soft_depth] {
                for d in list.iter_mut().filter(|d| d.material == *own && slots.contains(&d.instance)) {
                    d.material = *cover;
                }
            }
        }
        if let Some(v) = self.video.as_mut() {
            v.groups = groups;
        }
    }

    /// Diagnostics per tube slot: node name, world position, the world axes' lengths, color, drawn parts, multipliers.
    pub fn tube_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], u32, [f32; 4])> {
        let mut out = Vec::new();
        for (ti, td) in self.tube_dyn.iter().enumerate() {
            let name = match self.tubes.get(ti) {
                Some(t) => self.nodes[self.instances[t.instance as usize].order[t.pos as usize] as usize].name.clone(),
                None => format!("#{ti}"),
            };
            let w = Mat4::from_cols_array_2d(&td.world);
            let axes = Vec3::new(w.x_axis.truncate().length(), w.y_axis.truncate().length(), w.z_axis.truncate().length());
            out.push((name, w.transform_point3(Vec3::ZERO), axes, td.color, td.dyn_[3] as u32, td.ovr));
        }
        out
    }

    /// Uploads the rest-pose draw data (no light show bound).
    pub fn upload(&mut self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.draw_buffer, 0, bytemuck::cast_slice(&self.draw_data));
        self.dirty.clear();
    }

    /// The _reflectionPlaneTransform now: (point − up·0.001, up); None without mirrors.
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

    pub fn mirrors_drawn(&self) -> bool {
        self.mirror_slots.iter().any(|&s| self.draw_data[s as usize].extra[0] > 0.5)
    }

    /// `list` into a render pass with the stencil references (`frame`, `variants`: as `encode_into`).
    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, list: &'a [Draw], pipelines: &'a [wgpu::RenderPipeline], frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        self.encode_masked(pass, list, pipelines, frame, variants, u32::MAX);
    }

    /// [`Self::encode`] of the draws whose Unity layer is in the culling mask (`u32::MAX`: every draw).
    pub fn encode_masked<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, list: &'a [Draw], pipelines: &'a [wgpu::RenderPipeline], frame: &'a [wgpu::BindGroup], variants: &[u8], mask: u32) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        let mut current_pipeline = u32::MAX;
        let mut current_material = u32::MAX;
        let mut current_stencil = None;
        let mut current_frame = u8::MAX;
        for d in list {
            if mask != u32::MAX && (mask >> d.layer) & 1 == 0 {
                continue;
            }
            if d.pipeline != current_pipeline {
                let v = variants[d.pipeline as usize];
                if v != current_frame {
                    pass.set_bind_group(0, &frame[v as usize], &[]);
                    current_frame = v;
                }
                pass.set_pipeline(&pipelines[d.pipeline as usize]);
                current_pipeline = d.pipeline;
                if let Some(st) = self.pipelines[d.pipeline as usize].state.stencil {
                    if current_stencil != Some(st.reference) {
                        pass.set_stencil_reference(st.reference);
                        current_stencil = Some(st.reference);
                    }
                }
            }
            if d.material != current_material {
                pass.set_bind_group(1, &self.material_groups[d.material as usize], &[]);
                current_material = d.material;
            }
            match (d.indirect, &self.particles) {
                (Some(i), Some(p)) => pass.draw_indexed_indirect(&p.buffer, p.args_offset(i as usize)),
                _ => pass.draw_indexed(d.first_index..d.first_index + d.index_count, d.base_vertex, d.instance..d.instance + d.count),
            }
        }
    }

    /// The Unity layers (bits) of the main list's draws.
    pub fn layers(&self) -> u32 {
        self.main.iter().fold(0, |m, d| m | 1 << d.layer)
    }

    /// `list` split into runs of one stencil reference (render bundles cannot set it; a draw without a stencil test
    /// joins any run): (reference, range).
    pub fn stencil_runs(&self, list: &[Draw]) -> Vec<(u32, std::ops::Range<usize>)> {
        let mut runs: Vec<(Option<u32>, std::ops::Range<usize>)> = Vec::new();
        for (i, d) in list.iter().enumerate() {
            let r = self.pipelines[d.pipeline as usize].state.stencil.map(|s| s.reference);
            match runs.last_mut() {
                Some((cur, range)) if r.is_none() || *cur == r || cur.is_none() => {
                    if cur.is_none() {
                        *cur = r;
                    }
                    range.end = i + 1;
                }
                _ => runs.push((r, i..i + 1)),
            }
        }
        runs.into_iter().map(|(r, range)| (r.unwrap_or(0), range)).collect()
    }

    /// Records `list` into a render pass or bundle (the caller sets the run's stencil reference). `frame`: the pass's
    /// frame group in each FRAME_VARIANTS layout, `variants`: each pipeline's layout index.
    pub fn encode_into<'a, E: wgpu::util::RenderEncoder<'a>>(&'a self, enc: &mut E, list: &'a [Draw], pipelines: &'a [wgpu::RenderPipeline], frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        if list.is_empty() {
            return;
        }
        enc.set_vertex_buffer(0, Some(self.vertex_buffer.slice(..)));
        enc.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        let mut current_pipeline = u32::MAX;
        let mut current_material = u32::MAX;
        let mut current_frame = u8::MAX;
        for d in list {
            if d.pipeline != current_pipeline {
                let v = variants[d.pipeline as usize];
                if v != current_frame {
                    enc.set_bind_group(0, Some(&frame[v as usize]), &[]);
                    current_frame = v;
                }
                enc.set_pipeline(&pipelines[d.pipeline as usize]);
                current_pipeline = d.pipeline;
            }
            if d.material != current_material {
                enc.set_bind_group(1, Some(&self.material_groups[d.material as usize]), &[]);
                current_material = d.material;
            }
            match (d.indirect, &self.particles) {
                // a particle system's live particles, the count written per frame
                (Some(i), Some(p)) => enc.draw_indexed_indirect(&p.buffer, p.args_offset(i as usize)),
                _ => enc.draw_indexed(d.first_index..d.first_index + d.index_count, d.base_vertex, d.instance..d.instance + d.count),
            }
        }
    }

    /// The pre-pass light lines (`frame`, `variants`: as `encode_into`).
    pub fn encode_lines_into<'a, E: wgpu::util::RenderEncoder<'a>>(&'a self, enc: &mut E, pipelines: &'a [wgpu::RenderPipeline], frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        let mut current_frame = u8::MAX;
        for &(p, first, count) in &self.lines {
            let v = variants[p as usize];
            if v != current_frame {
                enc.set_bind_group(0, Some(&frame[v as usize]), &[]);
                current_frame = v;
            }
            enc.set_pipeline(&pipelines[p as usize]);
            enc.draw(0..6, first..first + count);
        }
    }

    pub fn lines_pipelines(&self) -> impl Iterator<Item = u32> + '_ {
        self.lines.iter().map(|l| l.0)
    }

    /// One throwaway draw with each pipeline of `which` (see Renderer::warm_up). `frame_only_group`: group 1 for the
    /// families without a material; `frame`, `variants`: as `encode_into`.
    pub fn warm_up<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipelines: &'a [wgpu::RenderPipeline], which: &[usize], frame_only_group: &'a wgpu::BindGroup, frame: &'a [wgpu::BindGroup], variants: &[u8]) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        for &i in which {
            pass.set_bind_group(0, &frame[variants[i] as usize], &[]);
            // a material group of the pipeline's family and variant (its parameter block size)
            let key = &self.pipelines[i];
            let group = if key.family.vertex_buffer() {
                let drawn = self.main.iter().chain(&self.mirror).chain(&self.prepass_before).chain(&self.prepass_after).find(|d| d.pipeline as usize == i).map(|d| d.material);
                match drawn.or_else(|| self.materials.iter().flatten().find(|m| m.family == key.family && m.fm.defines == key.defines).map(|m| m.group)) {
                    Some(g) => &self.material_groups[g as usize],
                    None => continue,
                }
            } else {
                frame_only_group
            };
            pass.set_bind_group(1, group, &[]);
            pass.set_pipeline(&pipelines[i]);
            if self.pipelines[i].family.vertex_buffer() {
                pass.draw_indexed(self.box_mesh.1..self.box_mesh.1 + 3, self.box_mesh.0, 0..1);
            } else {
                pass.draw(0..3, 0..1);
            }
        }
    }
}

/// LightManager.OnCameraPreRender over DirectionalLight.lights: the first five enabled lights whose GameObject is
/// active, in registration (hierarchy) order; slot = position, -forward, radius, (color * intensity).linear; unused
/// slots black with radius 100. Event-driven lights start from their exported color until the light show drives them.
fn dir_light_rig(lighting: &Value, extras: &[Value], world: &[Mat4], visible: &[bool], stats: &mut EnvStats) -> SceneUniforms {
    let mut s = SceneUniforms::zeroed();
    for k in 0..5 {
        s.dir_pos_radius[k][3] = 100.0;
    }
    let rp = &lighting["reflectionProbe"];
    if rp.is_object() {
        let v = |k: &str| [0, 1, 2].map(|i| rp[k].get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32);
        let (p, o, size) = (v("position"), v("offset"), v("size"));
        s.probe_pos = [p[0], p[1], p[2], 1.0];
        for i in 0..3 {
            s.probe_min[i] = p[i] + o[i] - size[i] / 2.0;
            s.probe_max[i] = p[i] + o[i] + size[i] / 2.0;
        }
    }
    let Some(defs) = lighting["directionalLights"].as_array() else { return s };
    let mut node_of = HashMap::new();
    for (i, ex) in extras.iter().enumerate() {
        if let Some(d) = ex["dirLight"].as_u64() {
            node_of.insert(d, i);
        }
    }
    let mut slot = 0;
    for (i, d) in defs.iter().enumerate() {
        if slot >= 5 {
            break;
        }
        let index = d["index"].as_u64().unwrap_or(i as u64);
        let Some(&node) = node_of.get(&index) else { continue };
        if d["enabled"].as_bool() == Some(false) || !visible[node] {
            continue;
        }
        let w = world[node];
        let forward = w.transform_vector3(Vec3::Z).normalize();
        let pos = w.transform_point3(Vec3::ZERO);
        let c = |k: usize| d["color"].get(k).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let it = d["intensity"].as_f64().unwrap_or(0.0) as f32;
        s.dir_direction[slot] = [-forward.x, -forward.y, -forward.z, 0.0];
        s.dir_color[slot] = [srgb_to_linear(c(0) * it), srgb_to_linear(c(1) * it), srgb_to_linear(c(2) * it), 1.0];
        s.dir_pos_radius[slot] = [pos.x, pos.y, pos.z, d["radius"].as_f64().unwrap_or(100.0) as f32];
        slot += 1;
    }
    stats.dir_lights = slot;
    s
}

pub const VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: VERTEX_STRIDE as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Unorm8x4, offset: 40, shader_location: 2 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 44, shader_location: 3 },
        // Unity uv2: a data channel (MESH_PACKING ids) or the lightmap uv
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 52, shader_location: 4 },
        // the tangent (xyz, w = handedness): WaterLit's normal map
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 5 },
        // Unity uv3: a data channel (CustomParticles SPECTROGRAM_COLOR band and threshold)
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 60, shader_location: 6 },
    ],
};

#[cfg(test)]
mod tests {
    use super::runtime_mip_chain;
    use super::{DirtySet, EnvScene, Instance, NodeInfo};
    use glam::{Mat4, Quat, Vec3, Vec4};
    use std::collections::HashMap;

    /// A ring of a Chroma copy of a ring manager: an instance parented to a node of another clone (the copy), whose
    /// non-uniform scale and the ring's own z turn shear the ring's world matrix (no TRS has it). Scene root at z 5,
    /// the copy T(10, 0, 0) S(2, 1, 1), the ring T(0, 0, 4) Rz(45 deg), its cube T(1, 0, 0): by hand, x -> (sqrt 2,
    /// sqrt 1/2, 0), y -> (-sqrt 2, sqrt 1/2, 0), the origin at (10 + sqrt 2, sqrt 1/2, 9). The ring hides with the copy.
    #[test]
    fn nested_instance_world_shears() {
        let node = |parent: Option<u32>, children: Vec<u32>| NodeInfo { parent, children, name: String::new(), rest: Mat4::IDENTITY, mesh: None, hidden: false, hidden_fixed: false, prefab_root: false, inactive: false, layer: 0, tube_baked: false, in_tube: false, mirror: false, light_id: false, disable_when_mirror: false, part: 0 };
        // Environment (0) > Manager (1); the ring prefab Ring (2) > Cube (3)
        let nodes = vec![node(None, vec![1]), node(Some(0), vec![]), node(None, vec![3]), node(Some(2), vec![])];
        let inst = |order: Vec<u32>, local: Vec<Mat4>, parent: Option<u32>, parent_inst: u32, parent_at: Option<(u32, u32)>, child_instances: Vec<u32>| {
            let n = order.len();
            let pos: HashMap<u32, u32> = order.iter().enumerate().map(|(p, &nd)| (nd, p as u32)).collect();
            let parent_pos = order.iter().map(|&nd| nodes[nd as usize].parent.and_then(|par| pos.get(&par).copied()).unwrap_or(u32::MAX)).collect();
            Instance { order, pos, parent, parent_inst, local, world: vec![Mat4::IDENTITY; n], visible: vec![true; n], alive: vec![true; n], go_active: vec![true; n], go_toggled: vec![false; n], renderer_on: vec![true; n], slot: vec![None; n], parent_pos, end: vec![n as u32; n], parent_at, child_instances }
        };
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let mut instances = vec![
            inst(vec![0, 1], vec![Mat4::from_translation(Vec3::new(0.0, 0.0, 5.0)), Mat4::IDENTITY], None, 0, None, vec![1]),
            // the copy of Manager under Environment, moved and scaled by its TransformData
            inst(vec![1], vec![Mat4::from_scale_rotation_translation(Vec3::new(2.0, 1.0, 1.0), Quat::IDENTITY, Vec3::new(10.0, 0.0, 0.0))], Some(0), 0, Some((0, 0)), vec![2]),
            // its ring, under the copy's Manager node
            inst(vec![2, 3], vec![Mat4::from_rotation_translation(Quat::from_rotation_z(45f32.to_radians()), Vec3::new(0.0, 0.0, 4.0)), Mat4::from_translation(Vec3::X)], Some(1), 1, Some((1, 0)), vec![]),
        ];
        let mut dirty = DirtySet::default();
        let refresh = |instances: &mut Vec<Instance>, dirty: &mut DirtySet| {
            for k in 0..3 {
                let len = instances[k].order.len();
                EnvScene::refresh_worlds(instances, &nodes, k, 0, len, false, &[], &mut [], &[], dirty);
            }
        };
        refresh(&mut instances, &mut dirty);
        let want = Mat4::from_cols(Vec4::new(2f32.sqrt(), h, 0.0, 0.0), Vec4::new(-(2f32.sqrt()), h, 0.0, 0.0), Vec4::Z, Vec4::new(10.0 + 2f32.sqrt(), h, 9.0, 1.0));
        let cube = instances[2].world[1];
        assert!(cube.abs_diff_eq(want, 1e-5), "{cube:?}");
        assert!(cube.x_axis.truncate().dot(cube.y_axis.truncate()).abs() > 1.0, "sheared");
        assert!(instances[2].visible.iter().all(|&v| v));
        // the copy turned off: its rings with it
        instances[1].go_active[0] = false;
        refresh(&mut instances, &mut dirty);
        assert!(!instances[1].visible[0] && instances[2].visible.iter().all(|&v| !v));
    }

    #[test]
    fn runtime_mips() {
        // an even size: each texel the 2x2 mean of the encoded bytes rounded down twice; the rows in Unity order (the
        // image's bottom row first); a 1-texel axis copies
        let img: Vec<u8> = [10u8, 20, 30, 40].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let lv = runtime_mip_chain(&img, 2, 2);
        assert_eq!(lv.len(), 2);
        assert_eq!(&lv[0].0[0..4], &[30, 30, 30, 255]);
        assert_eq!((lv[1].1, lv[1].2), (1, 1));
        // h0 = (30 + 40) / 2 = 35, h1 = (10 + 20) / 2 = 15, out = (35 + 15) / 2 = 25
        assert_eq!(lv[1].0[0], 25);
        let wide: Vec<u8> = (0..8u8).flat_map(|v| [v * 10, 0, 0, 255]).collect();
        let lv = runtime_mip_chain(&wide, 8, 1);
        assert_eq!(lv.iter().map(|l| (l.1, l.2)).collect::<Vec<_>>(), vec![(8, 1), (4, 1), (2, 1), (1, 1)]);
    }
}
