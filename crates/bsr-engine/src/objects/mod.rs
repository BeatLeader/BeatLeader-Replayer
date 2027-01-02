//! Every kind draws instanced ranges of one storage buffer of [`Instance`]s written once per frame
//! (a note's instance serves its cube, arrow and glow draws); arcs read a second buffer of
//! vertex-path points. Draws follow the game's render queues ([`Kind`]).

mod arcs;
mod editor;
mod effects;
mod encode;
mod ext_input;
mod game_materials;
mod kinds;
mod level;
mod pipelines;
mod resources;
mod sabers;
#[cfg(test)]
mod tests;
mod track_mirror;
mod update;
mod walls;

use editor::EditorPipelines;
pub use editor::{EditorGhost, EditorObjects};
use ext_input::{
    cutout_offset, debris_color, debris_world, ext_debris_rows, ext_hidden_parts, ext_hides_debris,
    ext_note, note_cutouts, vivify_arrow_cutout, CutoutOffsets,
};
pub use kinds::Kind;
use kinds::{
    custom_kind, drawn_in, effect_layer, flipped, grabs, kind_layer, mirrored, track_mirror,
    unity_layer, ALL_KINDS, CUSTOM_KINDS, SOFT_CASTERS,
};
pub use level::{LevelParts, LevelPartsSetup};
use pipelines::{pipeline_desc, shader_module, PipelineSource, SLASH_TRAIL_LW_STENCIL_REF};
use resources::{texture_bindings, HEADSET_BINDING, TEXTURE_NAMES};
use sabers::{FULL_TRAIL, FULL_TRAIL_SIZE, TRAIL_BUFFER_VERTICES, TRAIL_VERTICES};

pub mod asset;
pub mod colors;
pub mod cut_sparks;
pub mod noise;
pub mod shockwave;
pub mod timeline;

use crate::vivify::CustomParts;
use asset::{Dimension, ObjectAssets, TextureRecord, VERTEX_STRIDE};
use bsr_game::lights::scheme::gamma_to_linear;
use bsr_game::objects::beat_effects::{
    BeatEffectPrefab, BeatEffectState, BeatEffects, FrameClock, BEAT_EFFECT, BOMB_COLOR_EFFECT,
    SHORT_BEAT_EFFECT, SPRITE_HEIGHT, SPRITE_LOCAL_Y, SPRITE_WIDTH,
};
use bsr_game::objects::beat_lines::{BeatLineParams, BeatLineState, BeatLines};
use bsr_game::objects::debris::{DebrisState, NoteDebrisSpawner};
use bsr_game::objects::floor_tiles::{FloorTileParams, FloorTiles, TileState};
use bsr_game::objects::saber_trail::{SaberTrails, TrailParams, TrailVertex};
use bsr_game::{ArcMesh, ArcPath, FrameState, GameplayType};
use bsr_vivify::pack::TrailColor;
use bytemuck::{Pod, Zeroable};
use colors::{ObjectColors, SchemeColors};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use wgpu::util::DeviceExt;

/// Unity localToWorld + nine parameter vectors (their meaning per shader family: see the WGSL
/// headers).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Instance {
    pub model: [[f32; 4]; 4],
    pub p: [[f32; 4]; 9],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ArcPointGpu {
    a: [f32; 4],
    n: [f32; 4],
    b: [f32; 4],
}

// `ObjectRenderer::ab` bits: same-build A/B diagnostics restoring the behaviour before a change.
/// The arcs' _Random from bsr-game's stand-in even under the harness's fixed random.
pub const AB_ARC_RANDOM: u32 = 1;
/// The saber blade left out of the soft-depth casters.
pub const AB_BLADE_CASTER: u32 = 2;
/// NoodleExtensions' SliderMeshHeightUncapper not applied.
pub const AB_NOODLE_UNCAPPER: u32 = 4;
/// NoodleExtensions' SliderMeshHeightUncapper: maps requiring Noodle set the global
/// _TrackLaneYPosition to this, whatever the environment's TrackLaneType.
const NOODLE_TRACK_LANE_Y: f32 = -1_000_000.0;

/// [normal arrow][normal dot][head arrow][head dot][links][bombs], then the highlight outlines'
/// copies [cubes][chain heads][links][bombs] (OUTLINE_GROUP + outline.wgsl's mesh code).
const NOTE_GROUPS: usize = 10;
const OUTLINE_GROUP: usize = 6;

// Instance flag bits (common.wgsl).
const FLAG_CUBE: u32 = 1;
const FLAG_DECALS: u32 = 2;
const FLAG_LINK: u32 = 4;
const WALL_FRAMED: u32 = 1;
const WALL_SELECTED: u32 = 2;

fn flags_of(v: f32) -> u32 {
    (v + 0.5) as u32
}

/// BombNoteHD _SimpleColor (a Color property: the shader reads it linear).
const BOMB_SIMPLE_COLOR: f32 = 0.250_980_4;
/// StretchableObstacle prefab values (_addColorMultiplier overrides the C# default 0.1); the fake
/// glow's edge is ParametricBoxFakeGlowController's _edgeSize · 1.5 · 0.5 · 5.
const CORE_LERP_TO_WHITE: f32 = 0.75;
const ADD_COLOR_MUL: f32 = 0.2;
const FAKE_GLOW_OFFSET: f32 = 0.01;
const FAKE_GLOW_EDGE: f32 = 0.05 * 1.5 * 0.5 * 5.0;
/// ObstacleController.Init passes `_width * 0.98f` to SetAllProperties; the frame keeps it.
const INIT_WIDTH_MUL: f32 = 0.98;
/// SetSaberGlowColor on SaberHandle: the _Color tint's rgb (alpha 0).
const HANDLE_TINT: f32 = 0.501_960_8;
/// BasicSaber's children: localRotation R_x(-90) as serialized.
#[allow(clippy::approx_constant)]
const SABER_CHILD_ROTATION: Quat = Quat::from_xyzw(-0.707_106_8, 0.0, 0.0, 0.707_106_8);
/// BasicSaberModel's FakeGlow0 / FakeGlow1 localRotation (the sprite's y along the saber's z).
const SABER_FAKE_GLOW_ROTATION: Quat = Quat::from_xyzw(0.5, 0.5, 0.5, 0.5);
/// SetSaberFakeGlowColor _tintColor's alpha.
const SABER_FAKE_GLOW_TINT_ALPHA: f32 = 0.501_960_8;

/// MaterialPropertyBlock.SetColor: rgb linearized, alpha raw.
fn linear(c: [f32; 4]) -> [f32; 4] {
    [
        gamma_to_linear(c[0]),
        gamma_to_linear(c[1]),
        gamma_to_linear(c[2]),
        c[3],
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MeshId {
    NoteCube,
    ChainHead,
    ChainLink,
    Bomb,
    BombDebris,
    Arrow,
    Quad,
    SaberBlade,
    SaberEdges,
    SaberHandle,
    WallFrame,
    WallCore,
    WallFakeGlow,
    Custom(u32),
}

/// The whole frame group would exceed WebGPU's default per-stage limits of 16 sampled textures and
/// 8 storage buffers.
pub const FRAME_OBJECTS: u32 = (1 << 0) | (1 << 6) | (1 << 7) | (1 << 17);

#[derive(Clone, Copy, Debug)]
struct MeshRange {
    base_vertex: i32,
    first_index: u32,
    index_count: u32,
}

#[derive(Clone, Debug)]
struct DrawCmd {
    kind: Kind,
    /// None: `vertices` generated in the vertex stage.
    mesh: Option<MeshId>,
    vertices: u32,
    instances: Range<u32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ObjectStats {
    pub notes: usize,
    pub bombs: usize,
    pub chain_links: usize,
    pub obstacles: usize,
    pub arcs: usize,
    pub debris: usize,
    pub draws: usize,
    pub instances: usize,
    pub upload_bytes: usize,
    pub arc_point_uploads: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AssetStats {
    pub meshes: usize,
    pub textures: usize,
    pub texture_bytes: usize,
    pub vertex_bytes: usize,
}

struct Gpu {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    meshes: HashMap<MeshId, MeshRange>,
    _textures: Vec<wgpu::Texture>,
    views: Vec<wgpu::TextureView>,
    samplers: Vec<wgpu::Sampler>,
    game_meshes: Vec<(&'static str, Vec<u8>, Vec<u8>)>,
}

/// Draw-only, the replay plays on underneath: a hidden kind takes all its visuals in every view.
pub mod hidden {
    pub const NOTES: u32 = 1;
    pub const BOMBS: u32 = 2;
    pub const CHAINS: u32 = 4;
    pub const ARCS: u32 = 8;
    pub const WALLS: u32 = 16;
    pub const SABERS: u32 = 32;
    pub const HEADSET: u32 = 64;
    /// bsr_game::level::decorative_wall: fake, Noodle-uninteractable, wholly outside the grid.
    pub const DECOR_WALLS: u32 = 128;
    /// Including walls outside the four lanes.
    pub const INTERACTABLE_WALLS: u32 = 256;
    pub const ALL: u32 = 511;

    use bsr_game::level::time_rows::GameplayType;

    pub fn note_bit(gameplay: GameplayType) -> u32 {
        match gameplay {
            GameplayType::Normal => NOTES,
            GameplayType::Bomb => BOMBS,
            GameplayType::BurstSliderHead | GameplayType::BurstSliderElement => CHAINS,
        }
    }
}

struct ArcEntry {
    points: Vec<ArcPointGpu>,
    length: f32,
}

pub struct ObjectRenderer {
    layout: wgpu::BindGroupLayout,
    grab_layout: wgpu::BindGroupLayout,
    grab_sampler: wgpu::Sampler,
    /// None: the grab core draws its blend stand-in.
    grab_group: Option<wgpu::BindGroup>,
    pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    /// Front faces flipped.
    mirror_pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    soft_pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    /// Per kind it changes, its pipeline (None: not drawn).
    classic: Option<HashMap<Kind, Option<wgpu::RenderPipeline>>>,
    pub editor: EditorObjects,
    editor_pipelines: Option<EditorPipelines>,
    ghost_draws: Vec<DrawCmd>,
    ghost_wall: Option<u32>,
    passed_scratch: [Vec<Instance>; OUTLINE_GROUP],
    passed_draws: Vec<DrawCmd>,
    pipeline_source: PipelineSource,
    hidden: Vec<Kind>,
    hide_beat_lines: bool,
    only_walls: Option<(u32, u32)>,
    pub ab: u32,
    shockwaves: Option<shockwave::Shockwaves>,
    ring: Option<shockwave::Ring>,
    /// pcref: the song times its harness froze at.
    pub capture_freezes: Vec<f32>,
    /// pcref: the run's FixedUpdates, which the halves' Rigidbodies step on.
    pub capture_fixed_steps: Option<bsr_game::lights::FixedSteps>,
    /// pcref: the run's DebrisPS seed, from its dumps.
    pub capture_debris_seed: Option<u32>,
    pub shot_freeze: Option<f32>,
    gpu: Option<Gpu>,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    point_buffer: wgpu::Buffer,
    point_capacity: usize,
    group: Option<wgpu::BindGroup>,
    instances: Vec<Instance>,
    scratch: [Vec<Instance>; NOTE_GROUPS],
    draws: Vec<DrawCmd>,
    /// Per Vivify CreateCamera camera: the notes its whitelist culling draws.
    layer_scratch: Vec<[Vec<Instance>; OUTLINE_GROUP]>,
    layer_draws: Vec<Vec<DrawCmd>>,
    colors: ObjectColors,
    arc_paths: Vec<ArcPath>,
    arc_cache: HashMap<u32, ArcEntry>,
    live_arcs: Vec<u32>,
    arc_offsets: Vec<(u32, u32)>,
    arc_mesh: ArcMesh,
    arc_scratch: Vec<ArcPointGpu>,
    /// Global _TrackLaneYPosition: -100 for a TrackLaneType.None environment, else 0.
    pub track_lane_y: f32,
    /// the light show's scheme, for .saber2 colorers
    pub light_scheme: Option<bsr_game::lights::LightColorScheme>,
    pub color_boost: bool,
    /// this frame's, Chroma's recolors included
    saber_colors: [[f32; 4]; 2],
    /// SliderMeshHeightUncapper runs.
    noodle_features: bool,
    /// MainEffectContainer.PostProcessEnabled.
    pub post_process_enabled: bool,
    /// World matrix and opacity.
    pub headset: Option<(Mat4, f32)>,
    headset_buffer: wgpu::Buffer,
    headset_vertices: u32,
    /// QualitySettings.screenDisplacementEffects: ObstacleCoreHD, else ObstacleCoreLW.
    pub screen_displacement: bool,
    pub mirror_layers: u32,
    /// The main camera's culling mask (CameraUtils' for the eye): where a base game effect the
    /// module moved to another layer draws.
    pub(crate) camera_layers: u32,
    pub viewer: crate::viewer::ObjectViewer,
    pub hidden_objects: u32,
    /// The next update is the timeline preview's: the level's objects without the cuts' effects, the
    /// spawn flashes and the sabers, whose states stay at the time being played.
    pub preview: bool,
    /// EnvironmentSpawnRotation's angle in degrees: the NoteHD family turns its reflection lookup
    /// by _SpawnRotation.
    pub spawn_rotation: f32,
    /// A pcref harness freeze: (frames rendered at the paused song time, their real deltaTime); the
    /// debris fly on through them.
    pub debris_freeze: Option<(u32, f32)>,
    /// The environment the debris halves collide with.
    debris_environment: String,
    /// Every renderer's CutoutEffect gets the same _CutoutTexOffset.
    pub fixed_random: Option<f32>,
    /// Vivify's AssignObjectPrefab: the objects its prefabs replace are left out here.
    pub vivify: Option<std::sync::Arc<crate::vivify::ObjectSkins>>,
    pub vivify_objects: Vec<crate::vivify::SkinnedObject>,
    /// A map's Vivify wins over them.
    pub custom: crate::vivify::CustomSources,
    pub custom_objects: [Vec<crate::vivify::SkinnedObject>; crate::vivify::MAX_CUSTOM_SOURCES],
    pub custom_saber_trails: [Vec<crate::vivify::SkinnedTrail>; crate::vivify::MAX_CUSTOM_SOURCES],
    pub ext_hide: bsr_ext::HideVanilla,
    pub ext_on: bool,
    pub ext_frame: Option<bsr_ext::FrameInput>,
    /// The level's replay time_scale, for the module's game seconds.
    pub(crate) ext_time_scale: f32,
    /// bsr_game::lights::light_layers
    pub ext_light_layers: [[f32; 4]; 4],
    /// By delivery (crate::ext::note_events).
    pub ext_events: Vec<crate::ext::ExtEvent>,
    /// Vivify's FollowedSaberTrails
    pub vivify_trails: Vec<crate::vivify::SkinnedTrail>,
    /// Per wall: its jump time (walls of one spawn frame share it).
    wall_range: Range<u32>,
    wall_spawn: Vec<f32>,
    /// (wall, core centre, sort distance)
    core_order: Vec<(u32, Vec3, f32)>,
    pub stats: ObjectStats,
    /// BeatEffectSpawner
    beat_effects: Option<BeatEffects>,
    /// None: the replay's recorded frames.
    effect_clock: Option<FrameClock>,
    effect_states: Vec<BeatEffectState>,
    /// (world matrix, the C# color with the light alpha)
    effect_lights: Vec<(Mat4, [f32; 4])>,
    /// BloomFogEnvironmentParams.noteSpawnIntensity
    note_spawn_intensity: f32,
    /// ShortBeatEffect: a LowCeiling environment.
    short_beat_effect: bool,
    /// ChromaNoteData.SpawnEffect per note; empty without Chroma.
    fx_chroma: Vec<bool>,
    /// BeatLineManager's lane lines (90 / 360 levels).
    beat_lines: Option<BeatLines>,
    beat_line_params: Option<BeatLineParams>,
    beat_line_states: Vec<BeatLineState>,
    beat_line_lights: Vec<(Mat4, [f32; 4])>,
    beat_line_color: [f32; 4],
    /// (line, row, ColorForType · k with alpha k)
    floor_tile_params: Option<FloorTileParams>,
    floor_tiles: Option<FloorTiles>,
    floor_tile_states: Vec<TileState>,
    floor_tile_lights: Vec<(u32, u32, [f32; 4])>,
    effect_frames_complete: bool,
    debris: Option<NoteDebrisSpawner>,
    cut_infos: Vec<bsr_format::bsor::NoteEvent>,
    debris_states: Vec<DebrisState>,
    cut_sparks: Option<cut_sparks::CutSparks>,
    spark_states: [Vec<cut_sparks::Spark>; 3],
    debris_pieces: Vec<cut_sparks::DebrisPiece>,
    trails: Option<SaberTrails>,
    /// Per hand the saber trails' switch this frame, for the models' TrailRenderers.
    line_trails_shown: [bool; 2],
    line_trail_time: f32,
    trail_rows: Vec<TrailVertex>,
    trail_staging: Vec<[f32; 8]>,
    trail_buffer: wgpu::Buffer,
    _trail_texture: wgpu::Texture,
    trail_view: wgpu::TextureView,
    trail_sampler: wgpu::Sampler,
    custom_meshes: Vec<game_materials::CustomMesh>,
    custom_base: (usize, usize),
    custom_pipelines: bool,
    game_draws: Vec<crate::vivify::GameMaterialDraw>,
    track_mirror_layouts: track_mirror::TrackMirrorLayouts,
    track_mirror: Option<track_mirror::TrackMirrorGroups>,
    track_mirror_live: bool,
}

impl ObjectRenderer {
    /// ScreenDisplacementHD's GrabPass runs before this queue.
    pub const GRAB_QUEUE: i32 = 3003;

    /// Diagnostics: from the next `update`. False for an unknown name.
    pub fn hide_group(&mut self, name: &str) -> bool {
        let kinds: &[Kind] = match name {
            "cubes" => &[Kind::NoteCube, Kind::NoteCubeLW],
            "arrows" => &[Kind::Arrow, Kind::ArrowLW],
            "glows" => &[Kind::CircleGlow, Kind::ArrowGlow],
            "bombs" => &[Kind::Bomb, Kind::BombLW],
            "outlines" => &[Kind::NoteOutline],
            "walls" => &[
                Kind::WallFrame,
                Kind::WallDepth,
                Kind::WallCoreGrab,
                Kind::WallCoreMul,
                Kind::WallCoreAdd,
                Kind::WallCoreLW,
                Kind::WallFakeGlow,
            ],
            "wallframes" => &[Kind::WallFrame],
            "wallcores" => &[
                Kind::WallCoreGrab,
                Kind::WallCoreMul,
                Kind::WallCoreAdd,
                Kind::WallCoreLW,
            ],
            "arcs" => &[Kind::Arc],
            "sabers" => &[
                Kind::SaberEdges,
                Kind::SaberBlade,
                Kind::SaberHandle,
                Kind::SaberEdgesLW,
                Kind::SaberBladeOff,
                Kind::SaberFakeGlow,
            ],
            "debris" => &[Kind::Debris],
            "beateffect" => &[Kind::BeatEffectSprite],
            "trails" => &[Kind::SaberTrail, Kind::SaberTrailLW],
            "shockwave" => &[Kind::Shockwave],
            "sparkles" => &[Kind::NoteSparkles, Kind::BombSparkles],
            "bombdebris" => &[Kind::BombDebrisPS],
            "beatlines" => {
                self.hide_beat_lines = true;
                return true;
            }
            // walls:<first>-<last>: only those obstacle indices drawn
            _ if name.starts_with("walls:") => {
                let mut it = name[6..].split('-').filter_map(|x| x.parse::<u32>().ok());
                let (Some(a), b) = (it.next(), it.next()) else {
                    return false;
                };
                self.only_walls = Some((a, b.unwrap_or(a)));
                return true;
            }
            _ => return false,
        };
        self.hidden.extend_from_slice(kinds);
        true
    }

    pub fn unhide_all(&mut self) {
        self.hidden.clear();
        self.hide_beat_lines = false;
        self.only_walls = None;
    }

    /// Gamma space.
    pub fn set_colors(&mut self, colors: ObjectColors) {
        self.colors = colors;
    }

    pub(crate) fn scheme_colors(&self) -> SchemeColors {
        SchemeColors {
            sabers: self.saber_colors,
            obstacle: self.colors.obstacle,
            lights: self.light_scheme,
            boost: self.color_boost,
        }
    }

    /// The recorded saber frames while a hand's saber trails show.
    pub(crate) fn saber_history(&self) -> Option<crate::vivify::SaberHistory<'_>> {
        self.trails
            .as_ref()
            .filter(|_| self.line_trails_shown.contains(&true))
            .map(|trails| crate::vivify::SaberHistory {
                trails,
                song_time: self.line_trail_time,
                hands: self.line_trails_shown,
            })
    }

    pub fn drawn_saber_length(&self, hand: usize, song_time: f32) -> f32 {
        sabers::drawn_saber_length(
            self.vivify.as_deref(),
            &self.custom,
            &self.ext_hide,
            self.viewer.saber_length,
            hand,
            song_time,
        )
    }

    fn ext_hides_saber(&self, hand: usize, song_time: f32) -> bool {
        sabers::ext_hides_saber(&self.custom, &self.ext_hide, hand, song_time)
    }

    pub fn styled_trail(&self, hand: usize) -> Option<crate::viewer::HandTrail> {
        Some(self.viewer.trails[hand])
            .filter(|style| style.styled() && self.custom.trails(hand).is_none())
    }

    pub fn debris(&self) -> Option<&NoteDebrisSpawner> {
        self.debris.as_ref()
    }
    pub fn debris_states(&self) -> &[DebrisState] {
        &self.debris_states
    }
}
