//! Beatmap objects and sabers: notes, bombs, chains, arcs, walls, sabers, cut debris, saber trails, the note spawn
//! flashes' sprites and the note-cut shockwave. Every kind draws instanced ranges of one storage buffer of
//! [`Instance`]s written once per frame (a note's one instance serves its cube, arrow and glow draws); arcs read a
//! second buffer of vertex-path points, rewritten only when the set of live arcs changes. Draws follow the game's
//! render queues ([`Kind`]) so the renderer can interleave them with the environment's.

pub mod asset;
pub mod colors;
pub mod noise;
pub mod shockwave;

use asset::{Dimension, ObjectAssets, TextureRecord, VERTEX_STRIDE};
use bsr_game::beat_effects::{BeatEffectPrefab, BeatEffectState, BeatEffects, FrameClock, BEAT_EFFECT, BOMB_COLOR_EFFECT, SHORT_BEAT_EFFECT, SPRITE_HEIGHT, SPRITE_LOCAL_Y, SPRITE_WIDTH};
use bsr_game::beat_lines::{BeatLineParams, BeatLineState, BeatLines};
use bsr_game::debris::{DebrisState, NoteDebrisSpawner};
use bsr_game::floor_tiles::{FloorTileParams, FloorTiles, TileState};
use bsr_game::lights::scheme::gamma_to_linear;
use bsr_game::saber_trail::{FrameTrailParams, SaberTrails, TrailParams, TrailVertex};
use bsr_vivify::pack::{SaberTrailKind, TrailColor};
use bsr_game::{ArcMesh, ArcPath, FrameState, GameplayType};
use crate::vivify::CustomKind;
use bytemuck::{Pod, Zeroable};
use colors::ObjectColors;
use glam::{Mat4, Quat, Vec3, Vec4};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use wgpu::util::DeviceExt;

/// Unity localToWorld + nine parameter vectors (their meaning per shader family: see the WGSL headers).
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
/// NoodleExtensions' SliderMeshHeightUncapper: maps requiring Noodle set the global _TrackLaneYPosition to this (no lane
/// clamp on any arc), whatever the environment's TrackLaneType.
const NOODLE_TRACK_LANE_Y: f32 = -1_000_000.0;

/// The note staging groups: [normal arrow][normal dot][head arrow][head dot][links][bombs], then the highlight
/// outlines' copies [cubes][chain heads][links][bombs] (OUTLINE_GROUP + outline.wgsl's mesh code).
const NOTE_GROUPS: usize = 10;
const OUTLINE_GROUP: usize = 6;

// Instance flag bits (common.wgsl).
const FLAG_CUBE: u32 = 1;
const FLAG_DECALS: u32 = 2;
const FLAG_LINK: u32 = 4;

/// BombNoteHD _SimpleColor (a Color property: the shader reads it linear).
const BOMB_SIMPLE_COLOR: f32 = 0.250_980_4;
/// StretchableObstacle prefab values (_addColorMultiplier overrides the C# default 0.1); the fake glow's edge is
/// ParametricBoxFakeGlowController's _edgeSize · 1.5 · 0.5 · 5.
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
    [gamma_to_linear(c[0]), gamma_to_linear(c[1]), gamma_to_linear(c[2]), c[3]]
}

/// CutoutEffect.Start's Random.onUnitSphere · 10. The pcref harness's fixed random p answers both draws (every renderer
/// the same point); else a stable hash of the object and renderer stands in (any value is a valid session).
fn cutout_offset(seed: u32, fixed: Option<f32>) -> [f32; 4] {
    let h = |x: u32| {
        let mut v = x.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
        v ^= v >> 16;
        v = v.wrapping_mul(0x7FEB_352D);
        v ^= v >> 15;
        v = v.wrapping_mul(0x846C_A68B);
        v ^= v >> 16;
        (v >> 8) as f32 / (1u32 << 24) as f32
    };
    let (u, v) = match fixed {
        Some(p) => (p, p),
        None => (h(seed), h(seed ^ 0x5bd1_e995)),
    };
    let z = 2.0 * u - 1.0;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let phi = std::f32::consts::TAU * v;
    [r * phi.cos() * 10.0, r * phi.sin() * 10.0, z * 10.0, 0.0]
}

/// GameplayNotesManager.IsLastLink: a chain's last link (timeToNextColorNote 1 there, 0.4 on the others).
fn is_last_link(level: &bsr_game::Level, note: u32) -> bool {
    level.notes[note as usize].chain.is_some_and(|c| level.chains.get(c as usize).is_some_and(|c| c.links.last() == Some(&note)))
}

/// The parts of a note an extension module stands in for (VanillaNotesManager, per VanillaNotePart): (the cube, the
/// arrow or dot). A chain link's body and dot are one part; a bomb is whole.
fn ext_hidden_parts(hide: &bsr_ext::HideVanilla, level: &bsr_game::Level, n: &bsr_game::NoteState) -> (bool, bool) {
    use bsr_ext::vanilla_note as v;
    let bits = match n.color {
        bsr_format::beatmap::ColorType::A => hide.notes[0],
        bsr_format::beatmap::ColorType::B => hide.notes[1],
        bsr_format::beatmap::ColorType::None => 0,
    };
    let dot = n.cut_direction == 8;
    let has = |part: u16| bits & part != 0;
    match n.gameplay {
        GameplayType::Bomb => (hide.bomb, hide.bomb),
        GameplayType::Normal => (has(v::NOTE_BODY), has(if dot { v::NOTE_DOT } else { v::NOTE_ARROW })),
        GameplayType::BurstSliderHead => (has(v::CHAIN_HEAD_BODY), has(if dot { v::CHAIN_HEAD_DOT } else { v::CHAIN_HEAD_ARROW })),
        GameplayType::BurstSliderElement => {
            let whole = has(if is_last_link(level, n.note) { v::CHAIN_TAIL } else { v::CHAIN_LINK });
            (whole, whole)
        }
    }
}

/// The cube's and the arrow's (or dot's) _CutoutTexOffset (xyz) and _Cutout (w) as a note's draw holds them.
fn note_cutouts(n: &bsr_game::NoteState, fixed_random: Option<f32>) -> ([f32; 4], [f32; 4]) {
    // Noodle dissolve is the cube's _Cutout (1 - dissolve)
    let mut cube = cutout_offset(n.note.wrapping_mul(4), fixed_random);
    cube[3] = 1.0 - n.dissolve;
    // SetArrowTransparency (DA / GN ramp, Noodle dissolveArrow): the arrow's _Cutout = 1 - transparency, the glows'
    // alpha = transparency
    let mut arrow = cutout_offset(n.note.wrapping_mul(4) + 1, fixed_random);
    arrow[3] = 1.0 - n.arrow_alpha;
    (cube, arrow)
}

/// A note as an extension module gets it (GameplayNotesManager's RiddenNote) at `world` in `rgba` (linear), with the
/// note's index as `id` and no dissolve.
fn ext_note_base(level: &bsr_game::Level, note: u32, gameplay: GameplayType, color: bsr_format::beatmap::ColorType, cut_direction: i32, world: Mat4, rgba: [f32; 4]) -> bsr_ext::NoteInstance {
    use bsr_ext::{note_flag, note_kind};
    let def = &level.notes[note as usize];
    let kind = match gameplay {
        GameplayType::Normal => note_kind::NOTE,
        GameplayType::BurstSliderHead => note_kind::CHAIN_HEAD,
        GameplayType::BurstSliderElement => note_kind::CHAIN_LINK,
        GameplayType::Bomb => note_kind::BOMB,
    };
    let mut flags = 0;
    if cut_direction == 8 && gameplay != GameplayType::Bomb {
        flags |= note_flag::DOT;
    }
    if gameplay == GameplayType::BurstSliderElement && is_last_link(level, note) {
        flags |= note_flag::LAST_LINK;
    }
    let column = |v: Vec4| [v.x, v.y, v.z];
    let w = [column(world.x_axis), column(world.y_axis), column(world.z_axis), column(world.w_axis)];
    // RiddenNote.CutAngle: Repeat(270 + RotationAngle(cutDirection) + cutDirectionAngleOffset, 360)
    let cut_angle = (270.0 + bsr_game::timerow::cut_direction_angle(cut_direction) + def.angle_offset).rem_euclid(360.0);
    bsr_ext::NoteInstance {
        id: note,
        kind,
        color: u8::from(color == bsr_format::beatmap::ColorType::B),
        flags,
        lane: def.line_index,
        row: def.line_layer,
        hit_time: def.time,
        cut_angle,
        world: [w[0][0], w[0][1], w[0][2], w[1][0], w[1][1], w[1][2], w[2][0], w[2][1], w[2][2], w[3][0], w[3][1], w[3][2]],
        rgba,
        body_cutout: 0.0,
        body_noise: [0.0; 3],
        arrow_cutout: 0.0,
        arrow_noise: [0.0; 3],
    }
}

/// A live note as an extension module gets it: `bomb_color` the bombs' _SimpleColor without Chroma, `scale` the viewer's
/// note scale (as drawn, so its halves start where it was), `fixed_random` the draw's.
fn ext_note(level: &bsr_game::Level, n: &bsr_game::NoteState, colors: &ObjectColors, bomb_color: [f32; 3], scale: Option<Mat4>, fixed_random: Option<f32>) -> bsr_ext::NoteInstance {
    use bsr_ext::note_flag;
    let c = if n.gameplay == GameplayType::Bomb {
        n.chroma_color.map_or(bomb_color, |c| [c.x, c.y, c.z])
    } else {
        let c = n.chroma_color.map_or_else(|| colors.for_type(n.color as i32), |c| c.to_array());
        [c[0], c[1], c[2]]
    };
    let world = scale.map_or(n.world, |k| n.world * k);
    let mut out = ext_note_base(level, n.note, n.gameplay, n.color, n.cut_direction, world, linear([c[0], c[1], c[2], 1.0]));
    if n.fake {
        out.flags |= note_flag::FAKE;
    }
    if !n.visible {
        out.flags |= note_flag::HIDDEN;
    }
    let (cube, arrow) = note_cutouts(n, fixed_random);
    (out.body_cutout, out.body_noise) = (cube[3], [cube[0], cube[1], cube[2]]);
    // RiddenNote.ArrowCutoutBlock: none on a chain link (its dot is the body's part) or a bomb
    if !matches!(n.gameplay, GameplayType::BurstSliderElement | GameplayType::Bomb) {
        (out.arrow_cutout, out.arrow_noise) = (arrow[3], [arrow[0], arrow[1], arrow[2]]);
    }
    out
}

/// A cut half's _Color (linear): ColorForType, or Chroma's note color at the cut.
fn debris_color(s: &DebrisState, colors: &ObjectColors) -> [f32; 4] {
    linear(s.chroma_color.map_or_else(|| colors.for_type(s.color as i32), |c| c.to_array()))
}

/// A cut half's mesh frame as drawn: under the viewer's note `scale` the halves start as the scaled note (the mesh's
/// -centroid offset is unscaled).
fn debris_world(s: &DebrisState, scale: Option<Mat4>) -> Mat4 {
    scale.map_or(s.world, |k| s.world * k)
}

/// A cut half as an extension module gets it: its note's instance with the half's own id (the note's index · 2 + the
/// half: one cut per note, the same over the flight and after a seek), its mesh frame and color as drawn, and its
/// block as both cutouts.
fn ext_debris(level: &bsr_game::Level, s: &DebrisState, world: Mat4, rgba: [f32; 4]) -> bsr_ext::DebrisInstance {
    let cut_direction = bsr_game::notes::drawn_cut_direction(level, &level.notes[s.note as usize]);
    let mut note = ext_note_base(level, s.note, s.gameplay, s.color, cut_direction, world, rgba);
    note.id = s.note * 2 + u32::from(s.half);
    let noise = s.cutout_offset.to_array();
    (note.body_cutout, note.body_noise, note.arrow_cutout, note.arrow_noise) = (s.cutout, noise, s.cutout, noise);
    bsr_ext::DebrisInstance { note, cut_plane: s.cut_plane.to_array() }
}

/// The cut halves an extension module gets: none while the viewer hides the debris (`shown` false: reducedDebris) or
/// the half's kind ([`hidden`] bits).
fn ext_debris_rows(level: &bsr_game::Level, states: &[DebrisState], colors: &ObjectColors, scale: Option<Mat4>, hidden_kinds: u32, shown: bool) -> Vec<bsr_ext::DebrisInstance> {
    if !shown {
        return Vec::new();
    }
    states.iter().filter(|s| hidden_kinds & hidden::note_bit(s.gameplay) == 0).map(|s| ext_debris(level, s, debris_world(s, scale), debris_color(s, colors))).collect()
}

/// Whether an extension module stands in for a cut half: VanillaNotePart.DebrisBody, the body of its note's kind.
fn ext_hides_debris(hide: &bsr_ext::HideVanilla, s: &DebrisState) -> bool {
    use bsr_ext::vanilla_debris as v;
    let bits = match s.color {
        bsr_format::beatmap::ColorType::A => hide.debris[0],
        bsr_format::beatmap::ColorType::B => hide.debris[1],
        bsr_format::beatmap::ColorType::None => 0,
    };
    let part = match s.gameplay {
        GameplayType::Normal => v::NOTE,
        GameplayType::BurstSliderHead => v::CHAIN_HEAD,
        GameplayType::BurstSliderElement => v::CHAIN_LINK,
        GameplayType::Bomb => 0,
    };
    bits & part != 0
}

/// A highlight paint's instance slot (common.wgsl `paint_at`): p[0..8] its stops (C# gamma rgb), p[8].x their count.
fn paint_instance(paint: &crate::viewer::HighlightPaint) -> Instance {
    let mut slot = Instance::zeroed();
    let n = (paint.count as usize).min(crate::viewer::MAX_STOPS);
    for (k, s) in paint.stops.iter().take(n).enumerate() {
        slot.p[k] = [s[0], s[1], s[2], 1.0];
    }
    slot.p[8] = [n as f32, 0.0, 0.0, 0.0];
    slot
}

/// Appends the staged groups to `instances`, returning each group's range.
fn append_groups<const N: usize>(instances: &mut Vec<Instance>, groups: &[Vec<Instance>; N]) -> [Range<u32>; N] {
    let mut ranges: [Range<u32>; N] = std::array::from_fn(|_| 0..0);
    for (r, g) in ranges.iter_mut().zip(groups) {
        let start = instances.len() as u32;
        instances.extend_from_slice(g);
        *r = start..instances.len() as u32;
    }
    ranges
}

/// The pipelines, in render-queue order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// GlowSaberInstancedHD.
    SaberEdges,
    SaberBlade,
    SaberHandle,
    /// ObstacleFrameHD.
    WallFrame,
    /// ObstacleCore/DepthWrite (Custom/CutoutShadowCaster): only its ShadowCaster pass draws (the soft-depth pass).
    WallDepth,
    /// NoteDebrisHD.
    Debris,
    /// NoteArrowHD.
    Arrow,
    /// NoteHD / BurstSlider(Head)NoteHD.
    NoteCube,
    /// BombNoteHD.
    Bomb,
    /// The viewer's highlight outline (not the game's): the marked notes' meshes grown, back faces only.
    NoteOutline,
    CircleGlow,
    /// BeatEffect.mat.
    BeatEffectSprite,
    /// ObstacleCoreHD: the grab-pass shader with a grab texture, else Mul + Add blend passes for its undisplaced term.
    WallCoreGrab,
    WallCoreMul,
    WallCoreAdd,
    /// Custom/ObstacleCoreLW: ObstacleMaterialSetter's core without screenDisplacementEffects.
    WallCoreLW,
    /// The note-cut ShockwaveEffect ring (ScreenDisplacementHD "Shockwave").
    Shockwave,
    ArrowGlow,
    /// SlashTrail.
    SaberTrail,
    /// SliderCrossedStrips.
    Arc,
    /// ObstacleFakeGlowTextured (only without post-processing).
    WallFakeGlow,
    /// The viewer's headset model (not the game's): opaque at 100 %, translucent without ZWrite below.
    HeadsetOpaque,
    HeadsetBlend,
    /// The main effect off: the ConditionalMaterialSwitchers' LW materials (NoteLW, BombNoteLW, NoteArrowLW,
    /// GlowSaberInstancedLW, SlashTrailLW) and SaberBlade without MAIN_EFFECT_ENABLED.
    NoteCubeLW,
    BombLW,
    ArrowLW,
    SaberEdgesLW,
    SaberBladeOff,
    SaberTrailLW,
    /// BasicSaberModel's FakeGlow0 / FakeGlow1: ConditionalActivation shows them only with the main effect off.
    SaberFakeGlow,
}

impl Kind {
    pub fn queue(self) -> i32 {
        match self {
            Kind::SaberEdges => 1998,
            Kind::SaberBlade | Kind::SaberBladeOff => 1999,
            Kind::SaberHandle | Kind::WallFrame | Kind::WallDepth | Kind::HeadsetOpaque => 2000,
            Kind::Debris => 2001,
            Kind::Arrow | Kind::ArrowLW => 2002,
            Kind::NoteCube | Kind::Bomb | Kind::NoteCubeLW | Kind::BombLW => 2004,
            Kind::NoteOutline => 2005,
            Kind::CircleGlow => 2600,
            Kind::HeadsetBlend => 3000,
            Kind::BeatEffectSprite => 3001,
            Kind::WallCoreGrab | Kind::WallCoreMul | Kind::WallCoreAdd => 3003,
            Kind::Shockwave => 3004,
            Kind::ArrowGlow | Kind::SaberTrail => 3005,
            Kind::Arc => 3007,
            Kind::SaberEdgesLW => 3013,
            Kind::WallCoreLW => 3500,
            Kind::WallFakeGlow => 3501,
            Kind::SaberFakeGlow => 3510,
            Kind::SaberTrailLW => 3600,
        }
    }
}

const ALL_KINDS: [Kind; 30] = [
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallFrame,
    Kind::WallDepth,
    Kind::Debris,
    Kind::Arrow,
    Kind::NoteCube,
    Kind::Bomb,
    Kind::NoteOutline,
    Kind::CircleGlow,
    Kind::BeatEffectSprite,
    Kind::WallCoreGrab,
    Kind::WallCoreMul,
    Kind::WallCoreAdd,
    Kind::WallCoreLW,
    Kind::Shockwave,
    Kind::ArrowGlow,
    Kind::SaberTrail,
    Kind::Arc,
    Kind::WallFakeGlow,
    Kind::HeadsetOpaque,
    Kind::HeadsetBlend,
    Kind::NoteCubeLW,
    Kind::BombLW,
    Kind::ArrowLW,
    Kind::SaberEdgesLW,
    Kind::SaberBladeOff,
    Kind::SaberTrailLW,
    Kind::SaberFakeGlow,
];

/// Whether MirrorRendererSO's reflection can draw `kind`. ObstacleCore (layer 27) and the ShockwaveEffect (17) are
/// not reflected, the fake glow is off with post-processing, the DepthWrite box draws no color.
fn mirrored(kind: Kind) -> bool {
    !matches!(kind, Kind::WallCoreGrab | Kind::WallCoreMul | Kind::WallCoreAdd | Kind::WallCoreLW | Kind::WallFakeGlow | Kind::Shockwave | Kind::WallDepth)
}

/// The Unity layer of a reflected kind's renderers: Note 8, NoteDebris 9, Obstacle 11, Saber 12, NeonLight 13.
fn kind_layer(kind: Kind) -> u32 {
    match kind {
        Kind::Debris => 9,
        Kind::WallFrame => 11,
        Kind::SaberEdges | Kind::SaberBlade | Kind::SaberHandle | Kind::SaberTrail | Kind::SaberEdgesLW | Kind::SaberBladeOff | Kind::SaberTrailLW | Kind::SaberFakeGlow => 12,
        Kind::BeatEffectSprite => 13,
        _ => 8,
    }
}

/// The Unity layer of every kind's renderers, for a Vivify camera's culling mask; None for the viewer's own kinds.
fn unity_layer(kind: Kind) -> Option<u32> {
    match kind {
        Kind::HeadsetOpaque | Kind::HeadsetBlend | Kind::NoteOutline => None,
        Kind::WallCoreGrab | Kind::WallCoreMul | Kind::WallCoreAdd | Kind::WallCoreLW | Kind::WallDepth => Some(27),
        Kind::WallFakeGlow => Some(0),
        Kind::Shockwave => Some(17),
        k => Some(kind_layer(k)),
    }
}

/// The kinds drawn with ScreenDisplacementHD's _GrabTexture1 (group 2), grabbed once per frame before the first of them.
fn grabs(kind: Kind) -> bool {
    matches!(kind, Kind::WallCoreGrab | Kind::Shockwave)
}

/// The kinds with a ShadowCaster pass in the opaque queues: the soft-depth pass's _CameraDepthTexture casters.
/// Custom/SaberBlade has none of its own, but its Fallback chain ends in Legacy VertexLit's (the plain mesh); walls cast
/// only their DepthWrite box.
const SOFT_CASTERS: [Kind; 13] = [
    Kind::NoteCube,
    Kind::Bomb,
    Kind::Debris,
    Kind::Arrow,
    Kind::SaberEdges,
    Kind::SaberBlade,
    Kind::SaberHandle,
    Kind::WallDepth,
    // Custom/NoteLW and GlowingInstancedLW have the HD ShadowCaster pass too
    Kind::NoteCubeLW,
    Kind::BombLW,
    Kind::ArrowLW,
    Kind::SaberEdgesLW,
    Kind::SaberBladeOff,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MeshId {
    NoteCube,
    ChainHead,
    ChainLink,
    Bomb,
    Arrow,
    Quad,
    SaberBlade,
    SaberEdges,
    SaberHandle,
    WallFrame,
    WallCore,
    WallFakeGlow,
}

const MESH_NAMES: [(MeshId, &str); 12] = [
    (MeshId::NoteCube, "note_cube"),
    (MeshId::ChainHead, "chain_head"),
    (MeshId::ChainLink, "chain_link"),
    (MeshId::Bomb, "bomb"),
    (MeshId::Arrow, "arrow"),
    (MeshId::Quad, "quad"),
    (MeshId::SaberBlade, "saber_blade"),
    (MeshId::SaberEdges, "saber_edges"),
    (MeshId::SaberHandle, "saber_handle"),
    (MeshId::WallFrame, "wall_frame"),
    (MeshId::WallCore, "wall_core"),
    (MeshId::WallFakeGlow, "wall_fake_glow"),
];

/// The textures by asset name, bound at [`texture_bindings`] (20-22 are the trails').
const TEXTURE_NAMES: [&str; 11] = ["notes_reflection", "cutout_noise", "arrow_glow", "circle_glow", "mist_noise", "displacement_noise", "fake_glow", "saber_noise", "gradient_stripe", "distortion_wave", "saber_glow"];

/// headset.wgsl `headset_vertices`.
const HEADSET_BINDING: u32 = 40;

/// The frame group bindings the objects' programs read (uniforms, fog buffer and sampler, scene depth). The whole frame
/// group would exceed WebGPU's default per-stage limits of 16 sampled textures and 8 storage buffers.
pub const FRAME_OBJECTS: u32 = (1 << 0) | (1 << 6) | (1 << 7) | (1 << 17);

/// The (texture, sampler) bindings of TEXTURE_NAMES[k].
fn texture_bindings(k: usize) -> (u32, u32) {
    match k {
        0..8 => (2 + k as u32, 10 + k as u32),
        8 => (18, 19),
        _ => (23 + 2 * (k as u32 - 9), 24 + 2 * (k as u32 - 9)),
    }
}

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
    /// [`ObjectRenderer::game_meshes`]
    game_meshes: Vec<(&'static str, Vec<u8>, Vec<u8>)>,
}

/// The game meshes a custom model's part can keep ([`bsr_vivify::pack::MeshRef::Game`]).
const GAME_MESHES: [&str; 2] = ["wall_core", "wall_frame"];

/// A mesh in the Vivify vertex layout (46 floats: position, normal, tangent, white color, uv0, uv1-7 (0, 0, 0, 1)) with
/// u32 indices.
fn vivify_mesh(vertices: &[u8], indices: &[u8], m: &asset::MeshRecord) -> (Vec<u8>, Vec<u8>) {
    let mut out: Vec<f32> = Vec::with_capacity(m.vertex_count as usize * 46);
    for k in 0..m.vertex_count as usize {
        let at = (m.base_vertex as usize + k) * asset::VERTEX_STRIDE;
        let v: asset::Vertex = bytemuck::pod_read_unaligned(&vertices[at..at + asset::VERTEX_STRIDE]);
        out.extend_from_slice(&v.position);
        out.extend_from_slice(&v.normal);
        out.extend_from_slice(&v.tangent);
        out.extend_from_slice(&[1.0; 4]);
        out.extend_from_slice(&[v.uv[0], v.uv[1], 0.0, 1.0]);
        for _ in 1..8 {
            out.extend_from_slice(&[0.0, 0.0, 0.0, 1.0]);
        }
    }
    let idx: Vec<u32> = (0..m.index_count as usize).map(|k| (m.first_index as usize + k) * 2).map(|at| u16::from_le_bytes([indices[at], indices[at + 1]]) as u32).collect();
    (bytemuck::cast_slice(&out).to_vec(), bytemuck::cast_slice(&idx).to_vec())
}

/// The viewer's object switches ([`ObjectRenderer::hidden_objects`]): draw-only, the replay plays on underneath. A
/// hidden kind takes all its visuals in every view: meshes, outlines, Vivify skins, debris, spawn flashes (sprite and
/// light), shockwave rings, wall distortion, saber trails.
pub mod hidden {
    pub const NOTES: u32 = 1;
    pub const BOMBS: u32 = 2;
    /// Chain heads and links.
    pub const CHAINS: u32 = 4;
    pub const ARCS: u32 = 8;
    /// Every wall but the decorative ones.
    pub const WALLS: u32 = 16;
    pub const SABERS: u32 = 32;
    pub const HEADSET: u32 = 64;
    /// bsr_game::level::decorative_wall: fake, Noodle-uninteractable, wholly outside the grid.
    pub const DECOR_WALLS: u32 = 128;
    /// Every wall that can interact with the player, including walls outside the four lanes.
    pub const INTERACTABLE_WALLS: u32 = 256;
    pub const ALL: u32 = 511;

    use bsr_game::timerow::GameplayType;

    pub fn note_bit(gameplay: GameplayType) -> u32 {
        match gameplay {
            GameplayType::Normal => NOTES,
            GameplayType::Bomb => BOMBS,
            GameplayType::BurstSliderHead | GameplayType::BurstSliderElement => CHAINS,
        }
    }
}

/// An arc's vertex path, built once per live arc from its spawn-time path.
struct ArcEntry {
    points: Vec<ArcPointGpu>,
    length: f32,
}

/// The notes whose spawn flashes one [`ObjectRenderer::prepare_level_step`] places.
const FLASH_CHUNK: usize = 64;

/// The floor streaks and the grid they were scheduled on.
type FloorTilesPart = (FloorTiles, Option<FloorTileParams>);

/// The parts of [`LevelParts`] built so far by [`ObjectRenderer::prepare_level_step`].
#[derive(Default)]
pub struct LevelPartsSetup {
    trails: Option<SaberTrails>,
    flashes: Option<bsr_game::beat_effects::BeatEffectsSetup>,
    beat_effects: Option<BeatEffects>,
    beat_lines: Option<BeatLines>,
    floor_tiles: Option<FloorTilesPart>,
    clock_frames: Option<usize>,
}

/// What [`ObjectRenderer::set_level`] builds for a level (CPU only), so a staged level switch can build it while
/// another level is drawn ([`ObjectRenderer::prepare_level_step`], then [`ObjectRenderer::install_level`]).
pub struct LevelParts {
    trails: Option<SaberTrails>,
    noodle_features: bool,
    arc_paths: Vec<ArcPath>,
    beat_effects: BeatEffects,
    fx_chroma: Vec<bool>,
    beat_lines: BeatLines,
    floor_tiles: FloorTiles,
    floor_tile_params: Option<FloorTileParams>,
    effect_frames_complete: bool,
    /// The effect clock's frame count they were built on (None: the replay's own frames).
    clock_frames: Option<usize>,
}

pub struct ObjectRenderer {
    layout: wgpu::BindGroupLayout,
    grab_layout: wgpu::BindGroupLayout,
    grab_sampler: wgpu::Sampler,
    /// None: the grab core draws its blend stand-in.
    grab_group: Option<wgpu::BindGroup>,
    pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    /// The culled kinds' reflection pipelines (front faces flipped).
    mirror_pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    soft_pipelines: HashMap<Kind, wgpu::RenderPipeline>,
    /// The classic environment's object style: per kind it changes, its pipeline (None: not drawn).
    classic: Option<HashMap<Kind, Option<wgpu::RenderPipeline>>>,
    pipeline_source: PipelineSource,
    // diagnostics (`hide_group`)
    hidden: Vec<Kind>,
    hide_beat_lines: bool,
    only_walls: Option<(u32, u32)>,
    /// The `AB_*` bits.
    pub ab: u32,
    shockwaves: Option<shockwave::Shockwaves>,
    ring: Option<shockwave::Ring>,
    /// A pcref run: the song times its harness froze at, and the capture's crossing frame of the frame being drawn.
    pub capture_freezes: Vec<f32>,
    pub shot_freeze: Option<f32>,
    gpu: Option<Gpu>,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    point_buffer: wgpu::Buffer,
    point_capacity: usize,
    group: Option<wgpu::BindGroup>,
    instances: Vec<Instance>,
    /// The notes staged per NOTE_GROUPS group.
    scratch: [Vec<Instance>; NOTE_GROUPS],
    draws: Vec<DrawCmd>,
    /// Draws of the side views only: the viewer's headset while an extension module's headset replaces it in the scene.
    side_draws: Vec<DrawCmd>,
    /// Per Vivify CreateCamera camera: the notes its whitelist culling draws (staged as `scratch`), and their draws.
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
    /// The level requires Noodle Extensions (SliderMeshHeightUncapper runs).
    noodle_features: bool,
    /// MainEffectContainer.PostProcessEnabled.
    pub post_process_enabled: bool,
    /// The viewer's headset: world matrix and opacity; None: not drawn.
    pub headset: Option<(Mat4, f32)>,
    headset_buffer: wgpu::Buffer,
    headset_vertices: u32,
    /// QualitySettings.screenDisplacementEffects: ObstacleCoreHD, else ObstacleCoreLW.
    pub screen_displacement: bool,
    /// The mirror reflection's Unity layers.
    pub mirror_layers: u32,
    /// False: the trails hidden, as the pcref captures do.
    pub show_trails: bool,
    /// The viewer draws its own trail style instead (`show_trails` false then); a Vivify map that sets the saber trails
    /// draws them anyway.
    pub trail_styled: bool,
    pub viewer: crate::viewer::ObjectViewer,
    /// [`hidden`] bits.
    pub hidden_objects: u32,
    /// EnvironmentSpawnRotation's angle in degrees: the NoteHD family turns its reflection lookup by _SpawnRotation.
    pub spawn_rotation: f32,
    /// A pcref capture's harness freeze: (frames rendered at the paused song time, their real deltaTime); the debris
    /// fly on through them.
    pub debris_freeze: Option<(u32, f32)>,
    /// The pcref harness's fixed random: every renderer's CutoutEffect gets the same _CutoutTexOffset.
    pub fixed_random: Option<f32>,
    /// Vivify's AssignObjectPrefab: the notes, debris and sabers its prefabs replace are left out here and listed in
    /// `vivify_objects` for the Vivify renderer.
    pub vivify: Option<std::sync::Arc<crate::vivify::ObjectSkins>>,
    pub vivify_objects: Vec<crate::vivify::SkinnedObject>,
    /// The viewer's custom models per [`crate::vivify::CustomKind`]: their skins and this frame's objects for their
    /// renderers. A map's Vivify wins over them.
    pub custom: [Option<std::sync::Arc<crate::vivify::ObjectSkins>>; 3],
    pub custom_objects: [Vec<crate::vivify::SkinnedObject>; 3],
    pub custom_saber_trails: Vec<crate::vivify::SkinnedTrail>,
    /// The parts an extension module draws instead: sabers and trails per hand, note parts per color, bombs, the
    /// headset.
    pub ext_hide: bsr_ext::HideVanilla,
    /// An extension module is on: each update leaves its frame input (poses, colors) in `ext_frame`.
    pub ext_on: bool,
    pub ext_frame: Option<bsr_ext::FrameInput>,
    /// The last light frame's light layer colors (bsr_game::lights::light_layers), for `ext_frame`.
    pub ext_light_layers: [[f32; 4]; 4],
    /// The replay's note events for the module, by delivery (crate::ext::note_events).
    pub ext_events: Vec<crate::ext::ExtEvent>,
    /// Vivify's FollowedSaberTrails of this frame.
    pub vivify_trails: Vec<crate::vivify::SkinnedTrail>,
    /// This frame's wall instances and, per wall, its jump time (walls of one spawn frame share it).
    wall_range: Range<u32>,
    wall_spawn: Vec<f32>,
    /// Scratch of batch_wall_cores: (wall, core centre, sort distance).
    core_order: Vec<(u32, Vec3, f32)>,
    pub stats: ObjectStats,
    /// The note spawn flashes (BeatEffectSpawner).
    beat_effects: Option<BeatEffects>,
    /// The frames the effects run on (None: the replay's recorded frames).
    effect_clock: Option<FrameClock>,
    effect_states: Vec<BeatEffectState>,
    /// The live effects' TubeBloomPrePassLights: (world matrix, the C# color with the light alpha).
    effect_lights: Vec<(Mat4, [f32; 4])>,
    /// BloomFogEnvironmentParams.noteSpawnIntensity.
    note_spawn_intensity: f32,
    /// ShortBeatEffect: a LowCeiling environment.
    short_beat_effect: bool,
    /// Chroma, per note: ChromaNoteData.SpawnEffect. Empty without Chroma.
    fx_chroma: Vec<bool>,
    /// BeatLineManager's lane lines (90 / 360 levels); `beat_line_color` is the BeatLine light id's last color.
    beat_lines: Option<BeatLines>,
    beat_line_params: Option<BeatLineParams>,
    beat_line_states: Vec<BeatLineState>,
    beat_line_lights: Vec<(Mat4, [f32; 4])>,
    beat_line_color: [f32; 4],
    /// gaga's floor-light streaks; the lit tiles are (line, row, ColorForType · k with alpha k).
    floor_tile_params: Option<FloorTileParams>,
    floor_tiles: Option<FloorTiles>,
    floor_tile_states: Vec<TileState>,
    floor_tile_lights: Vec<(u32, u32, [f32; 4])>,
    /// The replay had all its frames when the lines and streaks were last built.
    effect_frames_complete: bool,
    debris: Option<NoteDebrisSpawner>,
    /// The BSOR note events the debris read (kept for streamed frames).
    cut_infos: Vec<bsr_format::bsor::NoteEvent>,
    debris_states: Vec<DebrisState>,
    trails: Option<SaberTrails>,
    trail_rows: Vec<TrailVertex>,
    trail_staging: Vec<[f32; 8]>,
    trail_buffer: wgpu::Buffer,
    _trail_texture: wgpu::Texture,
    trail_view: wgpu::TextureView,
    trail_sampler: wgpu::Sampler,
}

/// FullTrail (SlashTrail _MainTex): 128² RGB24 sRGB, one level, texels in Unity's storage order.
const FULL_TRAIL: &[u8] = include_bytes!("full_trail.rgb");
const FULL_TRAIL_SIZE: u32 = 128;
/// The vertices of a trail drawn with the game's program (trail.wgsl TRAIL_VERTICES): the rows of the longest,
/// SaberFactory's fallback trail, × 3.
const TRAIL_VERTICES: usize = 70 * 3;
/// The trails a frame draws with the game's program at most.
const TRAIL_SLOTS: usize = 8;
/// The game-program trails' vertices, two vec4s each.
const TRAIL_BUFFER_VERTICES: usize = TRAIL_SLOTS * TRAIL_VERTICES;

/// Appends a trail's rows to the game-program trails' staging (padded to its slot); false when the slots are full.
fn stage_trail(staging: &mut Vec<[f32; 8]>, rows: &[TrailVertex]) -> bool {
    if staging.len() + TRAIL_VERTICES > TRAIL_BUFFER_VERTICES {
        return false;
    }
    for k in 0..TRAIL_VERTICES {
        let v = rows.get(k).copied().unwrap_or_default();
        staging.push([v.position.x, v.position.y, v.position.z, v.uv.y, v.color.x, v.color.y, v.color.z, v.color.w]);
    }
    true
}

fn texture_entry(binding: u32, dim: wgpu::TextureViewDimension) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: dim, multisampled: false },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

const MESH_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: VERTEX_STRIDE as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 0, shader_location: 0 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x3, offset: 12, shader_location: 1 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: 24, shader_location: 2 },
        wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 40, shader_location: 3 },
    ],
};

fn blend(src: wgpu::BlendFactor, dst: wgpu::BlendFactor, src_a: wgpu::BlendFactor, dst_a: wgpu::BlendFactor) -> Option<wgpu::BlendState> {
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add },
        alpha: wgpu::BlendComponent { src_factor: src_a, dst_factor: dst_a, operation: wgpu::BlendOperation::Add },
    })
}

/// Shader family source, its defines, blend, ZWrite, cull, and whether it reads the mesh vertex buffer.
fn pipeline_desc(kind: Kind) -> (&'static str, &'static [&'static str], Option<wgpu::BlendState>, bool, Option<wgpu::Face>, bool) {
    use wgpu::BlendFactor as B;
    const NOTE: &str = include_str!("../shaders/objects/note.wgsl");
    const ARROW: &str = include_str!("../shaders/objects/arrow.wgsl");
    const GLOW: &str = include_str!("../shaders/objects/glow.wgsl");
    const OBSTACLE: &str = include_str!("../shaders/objects/obstacle.wgsl");
    const ARC: &str = include_str!("../shaders/objects/arc.wgsl");
    const SABER: &str = include_str!("../shaders/objects/saber.wgsl");
    const BEAT_EFFECT: &str = include_str!("../shaders/objects/beat_effect.wgsl");
    const TRAIL: &str = include_str!("../shaders/objects/trail.wgsl");
    const SHOCKWAVE: &str = include_str!("../shaders/objects/shockwave.wgsl");
    const HEADSET: &str = include_str!("../shaders/objects/headset.wgsl");
    const SABER_GLOW: &str = include_str!("../shaders/objects/saber_glow.wgsl");
    const OUTLINE: &str = include_str!("../shaders/objects/outline.wgsl");
    let back = Some(wgpu::Face::Back);
    // Blend One Zero, Zero Zero (Handle.mat, NoteArrowHD, the LW notes and arrows) is destination-independent: drawn
    // without the blend unit, the fragment program writing alpha 0 (repeatable on D3D12 MSAA)
    match kind {
        Kind::SaberEdges => (SABER, &["SABER_EDGES"], None, true, back, true),
        Kind::SaberBlade => (SABER, &["SABER_BLADE"], None, true, back, true),
        Kind::SaberHandle => (SABER, &["SABER_HANDLE"], None, true, back, true),
        Kind::WallFrame => (OBSTACLE, &["WALL_FRAME"], None, true, back, true),
        // Custom/CutoutShadowCaster's ShadowCaster pass: Cull Off, ZWrite On
        Kind::WallDepth => (OBSTACLE, &["WALL_CORE", "WALL_DEPTH"], None, true, None, true),
        Kind::Arrow => (ARROW, &[], None, true, back, true),
        Kind::NoteCube => (NOTE, &[], None, true, back, true),
        Kind::Bomb => (NOTE, &["NOTE_BOMB"], None, true, back, true),
        Kind::Debris => (NOTE, &["NOTE_DEBRIS"], None, true, None, true),
        // an inverted hull
        Kind::NoteOutline => (OUTLINE, &[], None, true, Some(wgpu::Face::Front), true),
        Kind::SaberTrail => (TRAIL, &[], blend(B::One, B::One, B::Zero, B::One), false, None, false),
        Kind::CircleGlow => (GLOW, &["CIRCLE_GLOW"], blend(B::One, B::OneMinusSrcAlpha, B::Zero, B::One), false, None, true),
        Kind::BeatEffectSprite => (BEAT_EFFECT, &[], blend(B::One, B::One, B::Zero, B::One), false, None, true),
        Kind::WallCoreGrab => (OBSTACLE, &["WALL_CORE", "WALL_CORE_GRAB"], None, true, None, true),
        // without a grab texture: dst · _TintColor (alpha dst.a · _TintColor.a · 0.75), then + _AddColor with ZWrite
        Kind::WallCoreMul => (OBSTACLE, &["WALL_CORE", "WALL_CORE_MUL"], blend(B::Zero, B::Src, B::Zero, B::SrcAlpha), false, back, true),
        Kind::WallCoreAdd => (OBSTACLE, &["WALL_CORE", "WALL_CORE_ADD"], blend(B::One, B::One, B::Zero, B::One), true, back, true),
        // alpha Zero Zero: the LW core clears the bloom mask behind it
        Kind::WallCoreLW => (OBSTACLE, &["WALL_CORE", "WALL_CORE_LW"], blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::Zero), false, back, true),
        Kind::Shockwave => (SHOCKWAVE, &[], None, false, back, false),
        Kind::ArrowGlow => (GLOW, &["ARROW_GLOW"], blend(B::One, B::One, B::Zero, B::One), false, None, true),
        Kind::Arc => (ARC, &[], blend(B::One, B::One, B::Zero, B::One), false, None, false),
        Kind::WallFakeGlow => (OBSTACLE, &["WALL_FAKE_GLOW"], blend(B::One, B::One, B::Zero, B::One), false, None, true),
        // three.js NormalBlending, the bloom mask scaled by 1 - opacity; ZWrite only when opaque
        Kind::HeadsetOpaque => (HEADSET, &[], blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::OneMinusSrcAlpha), true, None, false),
        Kind::HeadsetBlend => (HEADSET, &[], blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::OneMinusSrcAlpha), false, None, false),
        Kind::NoteCubeLW => (NOTE, &["NOTE_LW"], None, true, back, true),
        Kind::BombLW => (NOTE, &["NOTE_BOMB", "NOTE_LW"], None, true, back, true),
        Kind::ArrowLW => (ARROW, &["ARROW_LW"], None, true, back, true),
        Kind::SaberEdgesLW => (SABER, &["SABER_EDGES", "SABER_EDGES_LW"], None, true, back, true),
        Kind::SaberBladeOff => (SABER, &["SABER_BLADE", "SABER_BLADE_NO_MAIN_EFFECT"], None, true, back, true),
        // plus trail_lw_stencil
        Kind::SaberTrailLW => (TRAIL, &[], blend(B::One, B::One, B::Zero, B::One), false, None, false),
        Kind::SaberFakeGlow => (SABER_GLOW, &[], blend(B::One, B::One, B::Zero, B::One), true, back, false),
    }
}

/// SlashTrailLW's stencil (Greater, Replace, ref 200): each pixel takes the trails once per frame.
const SLASH_TRAIL_LW_STENCIL_REF: u32 = 200;
fn trail_lw_stencil() -> wgpu::StencilState {
    let face = wgpu::StencilFaceState { compare: wgpu::CompareFunction::Greater, fail_op: wgpu::StencilOperation::Keep, depth_fail_op: wgpu::StencilOperation::Keep, pass_op: wgpu::StencilOperation::Replace };
    wgpu::StencilState { front: face, back: face, read_mask: 0xff, write_mask: 0xff }
}

/// A classic pipeline's shader, defines, blend, ZWrite and cull (all read the mesh vertex buffer).
type ClassicDesc = (&'static str, &'static [&'static str], Option<wgpu::BlendState>, bool, Option<wgpu::Face>);

/// The classic environment's object style (the JS player's notes and walls): Some(None) for a kind it doesn't draw,
/// None for a kind that stays the game's. The walls' edge lines replace the frame and glow.
fn classic_desc(kind: Kind) -> Option<Option<ClassicDesc>> {
    use wgpu::BlendFactor as B;
    const NOTE: &str = include_str!("../shaders/objects/classic_note.wgsl");
    const WALL: &str = include_str!("../shaders/objects/classic_wall.wgsl");
    Some(match kind {
        Kind::NoteCube | Kind::NoteCubeLW => Some((NOTE, &[], None, true, Some(wgpu::Face::Back))),
        Kind::Debris => Some((NOTE, &["NOTE_DEBRIS"], None, true, None)),
        // NormalBlending, the frame alpha (bloom mask) kept, no depth write, double-sided
        Kind::WallCoreGrab | Kind::WallCoreAdd | Kind::WallCoreLW => Some((WALL, &[], blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::One), false, None)),
        Kind::WallFrame | Kind::WallCoreMul | Kind::WallFakeGlow | Kind::ArrowGlow => None,
        _ => return None,
    })
}

fn sampler_for(device: &wgpu::Device, t: &TextureRecord) -> wgpu::Sampler {
    let wrap = |w: u32| match w {
        0 => wgpu::AddressMode::Repeat,
        1 => wgpu::AddressMode::ClampToEdge,
        _ => wgpu::AddressMode::MirrorRepeat,
    };
    let mipped = t.levels.len() > 1;
    let (mag, min, mip) = match t.filter {
        0 => (wgpu::FilterMode::Nearest, wgpu::FilterMode::Nearest, wgpu::MipmapFilterMode::Nearest),
        // Unity Bilinear: the nearest mip
        1 => (wgpu::FilterMode::Linear, wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Nearest),
        _ => (wgpu::FilterMode::Linear, wgpu::FilterMode::Linear, wgpu::MipmapFilterMode::Linear),
    };
    let aniso = if t.filter == 2 && mipped && t.aniso > 1 { t.aniso.min(16) as u16 } else { 1 };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(&t.name),
        address_mode_u: wrap(t.wrap_u),
        address_mode_v: wrap(t.wrap_v),
        address_mode_w: wrap(t.wrap_w),
        mag_filter: mag,
        min_filter: min,
        mipmap_filter: mip,
        anisotropy_clamp: aniso,
        ..Default::default()
    })
}

fn texture_format(name: &str) -> Result<wgpu::TextureFormat, String> {
    Ok(match name {
        "rgba8unorm" => wgpu::TextureFormat::Rgba8Unorm,
        "rgba8unorm-srgb" => wgpu::TextureFormat::Rgba8UnormSrgb,
        "r8unorm" => wgpu::TextureFormat::R8Unorm,
        f => return Err(format!("objects asset: texture format {f}")),
    })
}

/// common.wgsl + a family's source under its defines.
fn shader_code(src: &str, defines: &[&str]) -> Result<String, crate::preprocess::PreprocessError> {
    let set: BTreeSet<String> = defines.iter().map(|d| d.to_string()).collect();
    crate::preprocess::preprocess(&format!("{}\n{src}", include_str!("../shaders/objects/common.wgsl")), &set)
}

fn shader_module(device: &wgpu::Device, kind: Kind, src: &str, defines: &[&str], classic: bool) -> wgpu::ShaderModule {
    let style = if classic { " classic" } else { "" };
    let code = shader_code(src, defines).unwrap_or_else(|e| panic!("objects{style} shader {kind:?}: {e}"));
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(&format!("objects{style} {kind:?}")), source: wgpu::ShaderSource::Wgsl(code.into()) })
}

struct PipelineSource {
    modules: HashMap<(usize, Vec<&'static str>), wgpu::ShaderModule>,
    pipeline_layout: wgpu::PipelineLayout,
    grab_pipeline_layout: wgpu::PipelineLayout,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    soft_depth_format: wgpu::TextureFormat,
}

type KindPipelines = HashMap<Kind, wgpu::RenderPipeline>;

impl PipelineSource {
    /// One pipeline of `kind`: the camera's (Cw fronts), the reflection's (GL.invertCulling: Ccw fronts) or the
    /// soft-depth pass's (depth only, single-sampled).
    fn make(&self, device: &wgpu::Device, kind: Kind, front_face: wgpu::FrontFace, soft: bool) -> wgpu::RenderPipeline {
        let (src, defines, blend, depth_write, cull, mesh) = pipeline_desc(kind);
        let module = &self.modules[&(src.as_ptr() as usize, defines.to_vec())];
        let buffers: &[Option<wgpu::VertexBufferLayout>] = if mesh { &[Some(MESH_LAYOUT)] } else { &[] };
        let targets = [Some(wgpu::ColorTargetState { format: self.color_format, blend, write_mask: wgpu::ColorWrites::ALL })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            // async priming finds a descriptor again by its label, hence the sample count in it
            label: Some(&format!("objects {kind:?}{} x{}", if soft { " soft depth" } else if front_face == wgpu::FrontFace::Ccw { " mirror" } else { "" }, if soft { 1 } else { self.samples })),
            layout: Some(if grabs(kind) { &self.grab_pipeline_layout } else { &self.pipeline_layout }),
            vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers },
            primitive: wgpu::PrimitiveState { front_face, cull_mode: cull, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: if soft { self.soft_depth_format } else { self.depth_format },
                depth_write_enabled: Some(depth_write || soft),
                // ZTest LEqual on a reversed-Z target
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: if kind == Kind::SaberTrailLW && !soft && self.depth_format.has_stencil_aspect() { trail_lw_stencil() } else { wgpu::StencilState::default() },
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: if soft { 1 } else { self.samples }, ..Default::default() },
            // soft depth: an empty fs_none (Safari rejects a missing fragment stage in render bundles), the wall
            // DepthWrite box's fs_depth for its cutout discard
            fragment: Some(if !soft {
                wgpu::FragmentState { module, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &targets }
            } else {
                wgpu::FragmentState { module, entry_point: Some(if kind == Kind::WallDepth { "fs_depth" } else { "fs_none" }), compilation_options: Default::default(), targets: &[] }
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// The classic style's pipelines, the camera's only (its environment has no mirror); kinds sharing a description
    /// share the pipeline.
    fn classic_pipelines(&mut self, device: &wgpu::Device) -> HashMap<Kind, Option<wgpu::RenderPipeline>> {
        let mut made: HashMap<(usize, Vec<&'static str>), wgpu::RenderPipeline> = HashMap::new();
        let mut out = HashMap::new();
        for kind in ALL_KINDS {
            let Some(desc) = classic_desc(kind) else { continue };
            let Some((src, defines, blend, depth_write, cull)) = desc else {
                out.insert(kind, None);
                continue;
            };
            let key = (src.as_ptr() as usize, defines.to_vec());
            if !made.contains_key(&key) {
                let module = self.modules.entry(key.clone()).or_insert_with(|| shader_module(device, kind, src, defines, true));
                let targets = [Some(wgpu::ColorTargetState { format: self.color_format, blend, write_mask: wgpu::ColorWrites::ALL })];
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(&format!("objects classic {kind:?} x{}", self.samples)),
                    layout: Some(&self.pipeline_layout),
                    vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[Some(MESH_LAYOUT)] },
                    primitive: wgpu::PrimitiveState { front_face: wgpu::FrontFace::Cw, cull_mode: cull, ..Default::default() },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: self.depth_format,
                        depth_write_enabled: Some(depth_write),
                        depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState { count: self.samples, ..Default::default() },
                    fragment: Some(wgpu::FragmentState { module, entry_point: Some("fs_main"), compilation_options: Default::default(), targets: &targets }),
                    multiview_mask: None,
                    cache: None,
                });
                made.insert(key.clone(), pipeline);
            }
            out.insert(kind, Some(made[&key].clone()));
        }
        out
    }

    /// Every kind's camera pipeline, the reflection's of the culled kinds and the soft-depth casters'.
    fn pipelines(&self, device: &wgpu::Device) -> (KindPipelines, KindPipelines, KindPipelines) {
        let mut pipelines = HashMap::new();
        let mut mirror_pipelines = HashMap::new();
        let mut soft_pipelines = HashMap::new();
        let mut jobs = Vec::new();
        for kind in ALL_KINDS {
            jobs.push((kind, 0u8));
            // the cull-less kinds draw the reflection with their own pipeline
            if mirrored(kind) && pipeline_desc(kind).4.is_some() {
                jobs.push((kind, 1));
            }
            if SOFT_CASTERS.contains(&kind) {
                jobs.push((kind, 2));
            }
        }
        let made = crate::post::par_map(&jobs, |&(kind, which)| self.make(device, kind, if which == 1 { wgpu::FrontFace::Ccw } else { wgpu::FrontFace::Cw }, which == 2));
        for ((kind, which), p) in jobs.into_iter().zip(made) {
            match which {
                0 => pipelines.insert(kind, p),
                1 => mirror_pipelines.insert(kind, p),
                _ => soft_pipelines.insert(kind, p),
            };
        }
        (pipelines, mirror_pipelines, soft_pipelines)
    }
}

impl ObjectRenderer {
    /// The async pipeline compiles hand their pipelines over this way.
    pub fn recreate_pipelines(&mut self, device: &wgpu::Device) {
        let (pipelines, mirror_pipelines, soft_pipelines) = self.pipeline_source.pipelines(device);
        self.pipelines = pipelines;
        self.mirror_pipelines = mirror_pipelines;
        self.soft_pipelines = soft_pipelines;
    }

    pub fn set_samples(&mut self, device: &wgpu::Device, samples: u32) {
        if self.pipeline_source.samples == samples {
            return;
        }
        self.pipeline_source.samples = samples;
        self.recreate_pipelines(device);
        if self.classic.is_some() {
            self.classic = Some(self.pipeline_source.classic_pipelines(device));
        }
    }

    /// The classic environment's object style (`classic_desc`) in place of the game's.
    pub fn set_classic(&mut self, device: &wgpu::Device, on: bool) {
        self.classic = if on { Some(self.pipeline_source.classic_pipelines(device)) } else { None };
    }

    /// Makes the classic pipelines only for async priming to capture their descriptors.
    pub fn prime_classic(&mut self, device: &wgpu::Device) {
        let _ = self.pipeline_source.classic_pipelines(device);
    }

    pub fn classic(&self) -> bool {
        self.classic.is_some()
    }

    /// The objects' bind group layout entries (group 1) and the grab group's (group 2).
    pub fn layout_entries() -> (Vec<wgpu::BindGroupLayoutEntry>, Vec<wgpu::BindGroupLayoutEntry>) {
        let mut entries = vec![storage_entry(0), storage_entry(1)];
        for (k, _) in TEXTURE_NAMES.iter().enumerate() {
            let dim = match k {
                0 => wgpu::TextureViewDimension::Cube,
                1 => wgpu::TextureViewDimension::D3,
                _ => wgpu::TextureViewDimension::D2,
            };
            let (tb, sb) = texture_bindings(k);
            entries.push(texture_entry(tb, dim));
            entries.push(sampler_entry(sb));
        }
        // the saber trails' vertices and FullTrail
        entries.push(storage_entry(20));
        entries.push(texture_entry(21, wgpu::TextureViewDimension::D2));
        entries.push(sampler_entry(22));
        entries.push(storage_entry(HEADSET_BINDING));
        // _GrabTexture1
        let grab = vec![texture_entry(0, wgpu::TextureViewDimension::D2), sampler_entry(1)];
        (entries, grab)
    }

    /// `soft_depth_format`: the soft-depth pass's _CameraDepthTexture; `frame_layout`: the frame group's FRAME_OBJECTS
    /// layout.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, color_format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat, samples: u32, soft_depth_format: wgpu::TextureFormat, frame_layout: &wgpu::BindGroupLayout) -> ObjectRenderer {
        let (entries, grab_entries) = ObjectRenderer::layout_entries();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("objects"), entries: &entries });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            ..Default::default()
        });
        let grab_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("objects grab"), entries: &grab_entries });
        let grab_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects grab"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&grab_layout)],
            ..Default::default()
        });
        let grab_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("grab"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut modules: HashMap<(usize, Vec<&'static str>), wgpu::ShaderModule> = HashMap::new();
        for kind in ALL_KINDS {
            let (src, defines, ..) = pipeline_desc(kind);
            modules.entry((src.as_ptr() as usize, defines.to_vec())).or_insert_with(|| shader_module(device, kind, src, defines, false));
        }
        let source = PipelineSource { modules, pipeline_layout, grab_pipeline_layout, color_format, depth_format, samples, soft_depth_format };
        let (pipelines, mirror_pipelines, soft_pipelines) = source.pipelines(device);
        let instance_capacity = 256;
        // a dozen long (300-segment) arcs without a regrow
        let point_capacity = 4096 * 4;
        let trail_texels: Vec<u8> = FULL_TRAIL.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
        let trail_texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("FullTrail"),
                size: wgpu::Extent3d { width: FULL_TRAIL_SIZE, height: FULL_TRAIL_SIZE, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &trail_texels,
        );
        let trail_view = trail_texture.create_view(&Default::default());
        let trail_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("FullTrail"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        ObjectRenderer {
            layout,
            grab_layout,
            grab_sampler,
            grab_group: None,
            pipelines,
            mirror_pipelines,
            soft_pipelines,
            classic: None,
            pipeline_source: source,
            hidden: Vec::new(),
            hide_beat_lines: false,
            only_walls: None,
            ab: 0,
            shockwaves: None,
            ring: None,
            capture_freezes: Vec::new(),
            shot_freeze: None,
            gpu: None,
            instance_buffer: Self::buffer(device, "object instances", instance_capacity * std::mem::size_of::<Instance>()),
            instance_capacity,
            point_buffer: Self::buffer(device, "arc points", point_capacity * std::mem::size_of::<ArcPointGpu>()),
            point_capacity,
            group: None,
            instances: Vec::new(),
            scratch: Default::default(),
            draws: Vec::new(),
            side_draws: Vec::new(),
            layer_scratch: Vec::new(),
            layer_draws: Vec::new(),
            colors: ObjectColors::default(),
            arc_paths: Vec::new(),
            arc_cache: HashMap::new(),
            live_arcs: Vec::new(),
            arc_offsets: Vec::new(),
            arc_mesh: ArcMesh::default(),
            arc_scratch: Vec::new(),
            track_lane_y: 0.0,
            noodle_features: false,
            post_process_enabled: true,
            headset: None,
            headset_buffer: Self::buffer(device, "headset", 32),
            headset_vertices: 0,
            screen_displacement: true,
            mirror_layers: crate::graphics::MirrorQuality::High.reflect_layers(),
            show_trails: true,
            trail_styled: false,
            viewer: crate::viewer::ObjectViewer::default(),
            hidden_objects: 0,
            spawn_rotation: 0.0,
            debris_freeze: None,
            fixed_random: None,
            vivify: None,
            vivify_objects: Vec::new(),
            custom: [None, None, None],
            custom_objects: Default::default(),
            custom_saber_trails: Vec::new(),
            ext_hide: Default::default(),
            ext_on: false,
            ext_frame: None,
            ext_light_layers: [[0.0; 4]; 4],
            ext_events: Vec::new(),
            vivify_trails: Vec::new(),
            wall_range: 0..0,
            wall_spawn: Vec::new(),
            core_order: Vec::new(),
            stats: ObjectStats::default(),
            beat_effects: None,
            effect_clock: None,
            effect_states: Vec::new(),
            effect_lights: Vec::new(),
            note_spawn_intensity: 1.0,
            short_beat_effect: false,
            fx_chroma: Vec::new(),
            beat_lines: None,
            beat_line_params: None,
            beat_line_states: Vec::new(),
            beat_line_lights: Vec::new(),
            beat_line_color: [0.0; 4],
            floor_tile_params: None,
            floor_tiles: None,
            floor_tile_states: Vec::new(),
            floor_tile_lights: Vec::new(),
            effect_frames_complete: false,
            debris: None,
            cut_infos: Vec::new(),
            debris_states: Vec::new(),
            trails: None,
            trail_rows: Vec::with_capacity(TRAIL_VERTICES),
            trail_staging: Vec::with_capacity(TRAIL_BUFFER_VERTICES),
            trail_buffer: Self::buffer(device, "saber trails", TRAIL_BUFFER_VERTICES * 32),
            _trail_texture: trail_texture,
            trail_view,
            trail_sampler,
        }
    }

    fn buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    /// Loads the objects asset file (`objects.bsobj`, already inflated).
    pub fn load_assets(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> Result<AssetStats, String> {
        let revision = crate::shared_assets::content_revision(device, bytes);
        let (assets, blob) = ObjectAssets::read(bytes).map_err(|e| e.to_string())?;
        let mut stats = AssetStats { meshes: assets.meshes.len(), textures: assets.textures.len(), ..Default::default() };
        let vr = assets.vertex_range;
        let ir = assets.index_range;
        let vertices = &blob[vr.0 as usize..(vr.0 + vr.1) as usize];
        // index data padded to 4 bytes for the buffer copy
        let mut indices = blob[ir.0 as usize..(ir.0 + ir.1) as usize].to_vec();
        indices.resize(indices.len().div_ceil(4) * 4, 0);
        stats.vertex_bytes = vertices.len();
        let vertex_buffer = crate::shared_assets::buffer(device, "object vertices", vertices, wgpu::BufferUsages::VERTEX);
        let index_buffer = crate::shared_assets::buffer(device, "object indices", &indices, wgpu::BufferUsages::INDEX);
        let mut meshes = HashMap::new();
        for (id, name) in MESH_NAMES {
            let m = assets.mesh(name).ok_or_else(|| format!("objects asset: no mesh {name}"))?;
            meshes.insert(id, MeshRange { base_vertex: m.base_vertex as i32, first_index: m.first_index, index_count: m.index_count });
        }
        let mut game_meshes = Vec::new();
        for name in GAME_MESHES {
            let m = assets.mesh(name).ok_or_else(|| format!("objects asset: no mesh {name}"))?;
            let (v, i) = vivify_mesh(vertices, &indices, m);
            game_meshes.push((name, v, i));
        }
        let mut textures = Vec::new();
        let mut views = Vec::new();
        let mut samplers = Vec::new();
        for name in TEXTURE_NAMES {
            let t = assets.texture(name).ok_or_else(|| format!("objects asset: no texture {name}"))?;
            let format = texture_format(&t.format)?;
            let l0 = &t.levels[0];
            let (dimension, layers) = match t.dimension {
                Dimension::D3 => (wgpu::TextureDimension::D3, l0.layers),
                Dimension::Cube => (wgpu::TextureDimension::D2, 6),
                Dimension::D2 => (wgpu::TextureDimension::D2, 1),
            };
            let tex = crate::shared_assets::texture(device, revision, name, t.levels.iter().map(|l| l.size as usize).sum(), || {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(name),
                    size: wgpu::Extent3d { width: l0.width, height: l0.height, depth_or_array_layers: layers },
                    mip_level_count: t.levels.len() as u32,
                    sample_count: 1,
                    dimension,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                for (mip, l) in t.levels.iter().enumerate() {
                    let data = &blob[l.offset as usize..(l.offset + l.size) as usize];
                    stats.texture_bytes += data.len();
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: mip as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                        data,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(l.width * t.bytes_per_texel()), rows_per_image: Some(l.height) },
                        wgpu::Extent3d { width: l.width, height: l.height, depth_or_array_layers: l.layers },
                    );
                }
                tex
            });
            let view_dim = match t.dimension {
                Dimension::D3 => wgpu::TextureViewDimension::D3,
                Dimension::Cube => wgpu::TextureViewDimension::Cube,
                Dimension::D2 => wgpu::TextureViewDimension::D2,
            };
            views.push(tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(view_dim), ..Default::default() }));
            samplers.push(sampler_for(device, t));
            textures.push(tex);
        }
        self.gpu = Some(Gpu { vertex_buffer, index_buffer, meshes, _textures: textures, views, samplers, game_meshes });
        self.rebuild_group(device);
        Ok(stats)
    }

    /// The game meshes a custom model's part can keep, in the Vivify layout: (name, vertex bytes, u32 index bytes).
    pub fn game_meshes(&self) -> &[(&'static str, Vec<u8>, Vec<u8>)] {
        self.gpu.as_ref().map_or(&[], |g| &g.game_meshes)
    }

    fn rebuild_group(&mut self, device: &wgpu::Device) {
        let Some(gpu) = &self.gpu else { return };
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: self.instance_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: self.point_buffer.as_entire_binding() },
        ];
        for (k, (v, s)) in gpu.views.iter().zip(&gpu.samplers).enumerate() {
            let (tb, sb) = texture_bindings(k);
            entries.push(wgpu::BindGroupEntry { binding: tb, resource: wgpu::BindingResource::TextureView(v) });
            entries.push(wgpu::BindGroupEntry { binding: sb, resource: wgpu::BindingResource::Sampler(s) });
        }
        entries.push(wgpu::BindGroupEntry { binding: 20, resource: self.trail_buffer.as_entire_binding() });
        entries.push(wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::TextureView(&self.trail_view) });
        entries.push(wgpu::BindGroupEntry { binding: 22, resource: wgpu::BindingResource::Sampler(&self.trail_sampler) });
        entries.push(wgpu::BindGroupEntry { binding: HEADSET_BINDING, resource: self.headset_buffer.as_entire_binding() });
        self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("objects"), layout: &self.layout, entries: &entries }));
    }

    /// The viewer's headset model: triangle vertices in Unity axes, each position xyz 1 and face normal xyz 0.
    pub fn set_headset_mesh(&mut self, device: &wgpu::Device, vertices: &[[f32; 8]]) {
        if vertices.is_empty() {
            self.headset_vertices = 0;
            return;
        }
        self.headset_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("headset"), contents: bytemuck::cast_slice(vertices), usage: wgpu::BufferUsages::STORAGE });
        self.headset_vertices = vertices.len() as u32;
        self.rebuild_group(device);
    }

    /// ScreenDisplacementHD's GrabPass runs before this queue: the renderer encodes `encode_queues(.., GRAB_QUEUE)`,
    /// copies the target into the [`ObjectRenderer::set_grab_texture`] texture and continues in a loading pass.
    pub const GRAB_QUEUE: i32 = 3003;

    fn grab_bind_group(&self, device: &wgpu::Device, view: &wgpu::TextureView, label: &str) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.grab_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.grab_sampler) }],
        })
    }

    /// The copy of the color target taken before GRAB_QUEUE, or None for the blend-unit stand-in (no displacement).
    /// Call again when the texture is recreated.
    pub fn set_grab_texture(&mut self, device: &wgpu::Device, view: Option<&wgpu::TextureView>) {
        self.grab_group = view.map(|v| self.grab_bind_group(device, v, "objects grab"));
    }

    /// Whether the asset file is loaded.
    pub fn ready(&self) -> bool {
        self.gpu.is_some() && self.group.is_some()
    }

    /// A stand-in grab bind group for the warm-up.
    pub fn grab_group_for(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        self.grab_bind_group(device, view, "objects grab warm-up")
    }

    /// Group 1 and the mesh buffers; None before the assets are loaded.
    fn bind_objects<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> Option<&'a Gpu> {
        let (Some(gpu), Some(group)) = (&self.gpu, &self.group) else { return None };
        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
        pass.set_index_buffer(gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        Some(gpu)
    }

    /// One throwaway draw per pipeline into a small main-pass-format target: the browser compiles a pipeline at its
    /// first draw, which would stall an object kind's first appearance mid-song.
    pub fn warm_up<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, grab: &'a wgpu::BindGroup) {
        let Some(gpu) = self.bind_objects(pass) else { return };
        let quad = gpu.meshes[&MeshId::Quad];
        // the camera's pipelines, then the reflection's
        for (kind, p) in ALL_KINDS.iter().map(|k| (*k, &self.pipelines[k])).chain(self.mirror_pipelines.iter().map(|(k, p)| (*k, p))) {
            pass.set_pipeline(p);
            if grabs(kind) {
                pass.set_bind_group(2, grab, &[]);
            }
            if pipeline_desc(kind).5 {
                pass.draw_indexed(quad.first_index..quad.first_index + 3, quad.base_vertex, 0..1);
            } else {
                pass.draw(0..3, 0..1);
            }
        }
        for p in self.classic.iter().flat_map(|c| c.values()).flatten() {
            pass.set_pipeline(p);
            pass.draw_indexed(quad.first_index..quad.first_index + 3, quad.base_vertex, 0..1);
        }
    }

    /// [`ObjectRenderer::warm_up`] of the soft-depth casters' pipelines, into a soft-depth pass.
    pub fn warm_up_soft<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(gpu) = self.bind_objects(pass) else { return };
        let quad = gpu.meshes[&MeshId::Quad];
        for p in self.soft_pipelines.values() {
            pass.set_pipeline(p);
            pass.draw_indexed(quad.first_index..quad.first_index + 3, quad.base_vertex, 0..1);
        }
    }

    /// Diagnostics: leaves a group of object draws out of every pass from the next `update`. False for an unknown name.
    pub fn hide_group(&mut self, name: &str) -> bool {
        let kinds: &[Kind] = match name {
            "cubes" => &[Kind::NoteCube, Kind::NoteCubeLW],
            "arrows" => &[Kind::Arrow, Kind::ArrowLW],
            "glows" => &[Kind::CircleGlow, Kind::ArrowGlow],
            "bombs" => &[Kind::Bomb, Kind::BombLW],
            "outlines" => &[Kind::NoteOutline],
            "walls" => &[Kind::WallFrame, Kind::WallDepth, Kind::WallCoreGrab, Kind::WallCoreMul, Kind::WallCoreAdd, Kind::WallCoreLW, Kind::WallFakeGlow],
            "wallframes" => &[Kind::WallFrame],
            "wallcores" => &[Kind::WallCoreGrab, Kind::WallCoreMul, Kind::WallCoreAdd, Kind::WallCoreLW],
            "arcs" => &[Kind::Arc],
            "sabers" => &[Kind::SaberEdges, Kind::SaberBlade, Kind::SaberHandle, Kind::SaberEdgesLW, Kind::SaberBladeOff, Kind::SaberFakeGlow],
            "debris" => &[Kind::Debris],
            "beateffect" => &[Kind::BeatEffectSprite],
            "trails" => &[Kind::SaberTrail, Kind::SaberTrailLW],
            "shockwave" => &[Kind::Shockwave],
            "beatlines" => {
                self.hide_beat_lines = true;
                return true;
            }
            // walls:<first>-<last>: only those obstacle indices drawn
            _ if name.starts_with("walls:") => {
                let mut it = name[6..].split('-').filter_map(|x| x.parse::<u32>().ok());
                let (Some(a), b) = (it.next(), it.next()) else { return false };
                self.only_walls = Some((a, b.unwrap_or(a)));
                return true;
            }
            _ => return false,
        };
        self.hidden.extend_from_slice(kinds);
        true
    }

    /// Diagnostics: every group `hide_group` left out drawn again from the next `update`.
    pub fn unhide_all(&mut self) {
        self.hidden.clear();
        self.hide_beat_lines = false;
        self.only_walls = None;
    }

    /// The scheme's saberA / saberB / obstacles colors, gamma space.
    pub fn set_colors(&mut self, colors: ObjectColors) {
        self.colors = colors;
    }

    pub fn set_level(&mut self, level: &bsr_game::Level) {
        let parts = self.level_parts(level, true);
        self.install_level(level, parts);
    }

    /// `set_level` for the same level with another jump: the saber trails stay (no jump input reaches them,
    /// tests/trails_jump.rs).
    pub fn set_level_for_jump(&mut self, level: &bsr_game::Level) {
        let parts = self.level_parts(level, self.trails.is_none());
        self.install_level(level, parts);
    }

    /// Builds the next part of what `set_level` builds into `setup` without changing what is drawn, returning its
    /// name; None once every part is in (then [`ObjectRenderer::finish_level_parts`] and
    /// [`ObjectRenderer::install_level`]).
    pub fn prepare_level_step(&self, level: &bsr_game::Level, setup: &mut LevelPartsSetup) -> Option<&'static str> {
        if setup.trails.is_none() {
            setup.clock_frames = self.effect_clock.as_ref().map(|c| c.times.len());
            setup.trails = Some(SaberTrails::new(level));
            return Some("objects.trails");
        }
        if setup.beat_effects.is_none() {
            let flashes = setup.flashes.get_or_insert_with(|| BeatEffects::setup(level, self.effect_clock.clone()));
            if flashes.step(level, FLASH_CHUNK) {
                let mut fx = setup.flashes.take().expect("flashes").finish(level);
                fx.prefab = self.beat_effect_prefab();
                setup.beat_effects = Some(fx);
            }
            return Some("objects.flashes");
        }
        if setup.beat_lines.is_none() {
            setup.beat_lines = Some(self.new_beat_lines(level));
            return Some("objects.lines");
        }
        if setup.floor_tiles.is_none() {
            setup.floor_tiles = Some(self.new_floor_tiles(level));
            return Some("objects.tiles");
        }
        None
    }

    /// The parts `setup` holds for `level`, any still missing built now.
    pub fn finish_level_parts(&self, level: &bsr_game::Level, setup: LevelPartsSetup) -> LevelParts {
        let begun = setup.trails.is_some();
        let trails = setup.trails.unwrap_or_else(|| SaberTrails::new(level));
        let mut parts = self.level_parts_with(level, Some(trails), setup.beat_effects, setup.beat_lines, setup.floor_tiles);
        if begun {
            parts.clock_frames = setup.clock_frames;
        }
        parts
    }

    /// EffectPoolsManualInstaller's prefab for the environment.
    fn beat_effect_prefab(&self) -> BeatEffectPrefab {
        if self.short_beat_effect {
            SHORT_BEAT_EFFECT
        } else {
            BEAT_EFFECT
        }
    }

    fn new_beat_effects(&self, level: &bsr_game::Level) -> BeatEffects {
        let mut fx = BeatEffects::new(level, self.effect_clock.clone());
        fx.prefab = self.beat_effect_prefab();
        fx
    }

    fn new_beat_lines(&self, level: &bsr_game::Level) -> BeatLines {
        let mut lines = BeatLines::new(level, self.effect_clock.as_ref().map(|c| c.times.as_slice()));
        lines.params = self.beat_line_params.clone();
        lines
    }

    fn new_floor_tiles(&self, level: &bsr_game::Level) -> FloorTilesPart {
        let mut tiles = FloorTiles::new(level, self.effect_clock.as_ref().map(|c| c.times.as_slice()));
        tiles.set_params(self.floor_tile_params);
        (tiles, self.floor_tile_params)
    }

    /// The per-level parts on the current effect clock and environment parameters (`trails`: new saber trails too).
    fn level_parts(&self, level: &bsr_game::Level, trails: bool) -> LevelParts {
        self.level_parts_with(level, trails.then(|| SaberTrails::new(level)), None, None, None)
    }

    /// `level_parts` with the given parts built already.
    fn level_parts_with(&self, level: &bsr_game::Level, trails: Option<SaberTrails>, fx: Option<BeatEffects>, lines: Option<BeatLines>, tiles: Option<FloorTilesPart>) -> LevelParts {
        let fx = fx.unwrap_or_else(|| self.new_beat_effects(level));
        let lines = lines.unwrap_or_else(|| self.new_beat_lines(level));
        let (tiles, floor_tile_params) = tiles.unwrap_or_else(|| self.new_floor_tiles(level));
        LevelParts {
            trails,
            noodle_features: level.mods.noodle,
            arc_paths: level.arcs.iter().map(|a| a.path.clone()).collect(),
            beat_effects: fx,
            fx_chroma: if level.mods.chroma && level.heck.is_some() {
                level.notes.iter().map(|n| n.overrides.chroma.as_ref().is_none_or(|c| c.spawn_effect)).collect()
            } else {
                Vec::new()
            },
            beat_lines: lines,
            floor_tiles: tiles,
            floor_tile_params,
            effect_frames_complete: level.replay.frames_complete(),
            clock_frames: self.effect_clock.as_ref().map(|c| c.times.len()),
        }
    }

    /// Makes `parts` the drawn level. Environment parameters set since apply as their setters would; parts built on
    /// another effect clock are built again.
    pub fn install_level(&mut self, level: &bsr_game::Level, mut parts: LevelParts) {
        if parts.clock_frames != self.effect_clock.as_ref().map(|c| c.times.len()) {
            parts = self.level_parts(level, parts.trails.is_some());
        }
        if let Some(t) = parts.trails {
            self.trails = Some(t);
        }
        self.noodle_features = parts.noodle_features;
        self.arc_paths = parts.arc_paths;
        self.arc_cache.clear();
        self.live_arcs.clear();
        let mut fx = parts.beat_effects;
        fx.prefab = self.beat_effect_prefab();
        self.beat_effects = Some(fx);
        self.fx_chroma = parts.fx_chroma;
        let mut lines = parts.beat_lines;
        lines.params = self.beat_line_params.clone();
        self.beat_lines = Some(lines);
        let mut tiles = parts.floor_tiles;
        if parts.floor_tile_params != self.floor_tile_params {
            tiles.set_params(self.floor_tile_params);
        }
        self.floor_tiles = Some(tiles);
        self.effect_frames_complete = parts.effect_frames_complete;
        // the previous level's cut effects are gone until `set_cut_infos`
        self.debris = None;
        self.shockwaves = None;
        self.cut_infos.clear();
        self.ext_events.clear();
    }

    /// The replay's recorded note events (each cut's NoteCutInfo) for the cut debris and shockwaves of the last
    /// `set_level`'s level, and the extension module's note events.
    pub fn set_cut_infos(&mut self, level: &bsr_game::Level, notes: &[bsr_format::bsor::NoteEvent]) {
        self.cut_infos = notes.to_vec();
        let clock = self.effect_clock.as_ref().map(|c| bsr_game::debris::RunClock { times: c.times.clone(), freezes: self.capture_freezes.clone(), dts: c.dts.clone() });
        self.debris = Some(NoteDebrisSpawner::lazy(level, &self.cut_infos, clock).with_fixed_random(self.fixed_random));
        self.build_shockwaves(level);
        self.set_ext_events(level, notes);
    }

    /// The extension module's note events alone (without the cut effects of `set_cut_infos`), delivered on the cut
    /// effects' frames.
    pub fn set_ext_events(&mut self, level: &bsr_game::Level, notes: &[bsr_format::bsor::NoteEvent]) {
        let timeline = Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
        self.ext_events = crate::ext::note_events(level, notes, &timeline);
    }

    /// The drawn sabers at the game's previous frames for an extension module (bsr_ext::FrameInput::history), newest
    /// first: the frame clock's frames (a pcref run's, else the replay's recorded ones) spaced back from `now` as they are
    /// from the first frame at or after it (a capture's frozen frames: ExtRenderer::frozen_frames). `player`: this
    /// frame's player track.
    fn ext_history(&self, level: &bsr_game::Level, now: f32, player: Mat4) -> Vec<[bsr_ext::Pose; 2]> {
        let world = |m: Mat4, p: &bsr_game::Pose| {
            let (_, rotation, position) = (m * Mat4::from_rotation_translation(p.rotation, p.position)).to_scale_rotation_translation();
            bsr_ext::Pose { position: position.to_array(), rotation: rotation.to_array() }
        };
        let mut out = Vec::with_capacity(bsr_ext::HISTORY_FRAMES);
        let times: &[f32] = self.effect_clock.as_ref().map_or(&level.replay.times, |c| &c.times);
        if times.is_empty() {
            return out;
        }
        let anchor = times.partition_point(|&t| t < now).min(times.len() - 1);
        // a direct sample of the player track where nothing else moves it (as the saber trails)
        let heck = level.heck.as_deref().filter(|h| !h.player[bsr_game::heck::PLAYER_ROOT].is_empty() && h.providers.is_empty());
        let no_providers = bsr_game::heck::ProviderFrame::default();
        for i in 1..=anchor {
            if out.len() >= bsr_ext::HISTORY_FRAMES {
                break;
            }
            let t = now - (times[anchor] - times[anchor - i]);
            let m = match heck {
                Some(h) => bsr_game::noodle::player_matrix(&bsr_game::noodle::AtTime { heck: h, t, providers: &no_providers }, bsr_game::heck::PLAYER_ROOT).unwrap_or(Mat4::IDENTITY),
                None => player,
            };
            let pose = |which| level.view.saber_pose(&level.replay, t, which).unwrap_or_default();
            out.push([world(m, &pose(bsr_game::Tracked::Left)), world(m, &pose(bsr_game::Tracked::Right))]);
        }
        out
    }

    /// The frames the cut effects run on: a pcref run's, else the replay's recorded frames.
    fn effect_timeline<'a>(clock: Option<&'a FrameClock>, freezes: &'a [f32], level: &'a bsr_game::Level) -> shockwave::Timeline<'a> {
        match clock {
            Some(c) => shockwave::Timeline { times: &c.times, dts: Some(&c.dts), freezes, run_clock: true },
            None => shockwave::Timeline { times: &level.replay.times, dts: None, freezes: &[], run_clock: false },
        }
    }

    fn build_shockwaves(&mut self, level: &bsr_game::Level) {
        let timeline = Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
        self.shockwaves = Some(shockwave::Shockwaves::new(&self.cut_infos, &timeline, level.replay.time_scale));
    }

    /// Whether this frame draws the note-cut ring (DEPTH_AWARE_DISTORTION): the renderer then runs the soft-depth pass
    /// for its _CameraDepthTexture.
    pub fn needs_depth_texture(&self) -> bool {
        self.ring.is_some() && !self.hidden.contains(&Kind::Shockwave)
    }

    /// Whether this frame's draws read the grab texture; the renderer grabs only then.
    pub fn reads_grab(&self) -> bool {
        self.draws.iter().any(|d| grabs(d.kind) && !d.instances.is_empty())
    }

    pub fn debris(&self) -> Option<&NoteDebrisSpawner> {
        self.debris.as_ref()
    }
    pub fn debris_states(&self) -> &[DebrisState] {
        &self.debris_states
    }

    /// A streamed replay's level got frames.
    pub fn frames_appended(&mut self, level: &bsr_game::Level) {
        if let Some(fx) = &mut self.beat_effects {
            fx.append_frames(level);
        }
        if let Some(d) = &mut self.debris {
            d.append_frames(level, &self.cut_infos);
        }
        if let Some(t) = &mut self.trails {
            t.append_frames(level);
        }
        if self.shockwaves.is_some() {
            self.build_shockwaves(level);
        }
        if !self.ext_events.is_empty() {
            let timeline = Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level);
            crate::ext::redeliver(&mut self.ext_events, &timeline);
        }
        // the lane lines' pools and the floor streaks run on the whole frame timeline: rebuilt once its last frame is in
        if level.replay.frames_complete() && !self.effect_frames_complete {
            self.effect_frames_complete = true;
            self.beat_lines = Some(self.new_beat_lines(level));
            self.floor_tiles = Some(self.new_floor_tiles(level).0);
        }
    }

    /// The frames the game ran at (a pcref run's), for the effects' elapsed time; None: the replay's recorded frames.
    /// Takes effect at the next `set_level`.
    pub fn set_frame_clock(&mut self, clock: Option<FrameClock>) {
        self.effect_clock = clock;
    }

    /// The environment's noteSpawnIntensity, ceiling type (LowCeiling: ShortBeatEffect) and BeatLine data, from its
    /// lighting.json.
    pub fn set_beat_effect_environment(&mut self, lighting: &serde_json::Value) {
        self.note_spawn_intensity = lighting["fog"]["noteSpawnIntensity"].as_f64().unwrap_or(1.0) as f32;
        self.short_beat_effect = lighting["environmentSizeData"]["ceilingType"].as_i64() == Some(1);
        let prefab = self.beat_effect_prefab();
        if let Some(fx) = &mut self.beat_effects {
            fx.prefab = prefab;
        }
        self.beat_line_params = BeatLineParams::from_lighting(lighting);
        if let Some(lines) = &mut self.beat_lines {
            lines.params = self.beat_line_params.clone();
        }
    }

    /// The environment's floor-light grid the streaks are scheduled on.
    pub fn set_floor_tiles(&mut self, params: Option<FloorTileParams>) {
        self.floor_tile_params = params;
        if let Some(t) = &mut self.floor_tiles {
            t.set_params(params);
        }
    }

    /// The lit floor tiles of the last `update`: (line, row, C# gamma color with alpha).
    pub fn floor_tile_lights(&self) -> &[(u32, u32, [f32; 4])] {
        &self.floor_tile_lights
    }

    /// EnvironmentSpawnRotation's angle and the BeatLine light id's color (BeatLine.ColorWasSet).
    pub fn light_frame(&mut self, frame: &bsr_game::LightFrame) {
        self.spawn_rotation = frame.spawn_rotation;
        if let Some(id) = self.beat_lines.as_ref().and_then(|l| l.light_id()) {
            self.beat_line_color = frame.id_colors.get(id).copied().unwrap_or([0.0; 4]);
        }
    }

    /// The BeatLines' TubeBloomPrePassLights of the last `update`: (Light child world matrix, the C# color with the
    /// highlight alpha).
    pub fn beat_line_lights(&self) -> &[(Mat4, [f32; 4])] {
        &self.beat_line_lights
    }

    /// The live spawn flashes' lights of the last `update`: (effect root world matrix, TubeBloomPrePassLight.color).
    pub fn beat_effect_lights(&self) -> &[(Mat4, [f32; 4])] {
        &self.effect_lights
    }

    /// The prefab's TubeBloomPrePassLight._bloomFogIntensityMultiplier.
    pub fn beat_effect_fog_multiplier(&self) -> f32 {
        self.beat_effect_prefab().bloom_fog_intensity_multiplier
    }

    /// Uploads this frame's object state. `level`: the last `set_level`'s.
    pub fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, level: &bsr_game::Level, frame: &FrameState) {
        self.draws.clear();
        self.side_draws.clear();
        self.instances.clear();
        self.vivify_objects.clear();
        self.custom_objects.iter_mut().for_each(Vec::clear);
        self.custom_saber_trails.clear();
        self.vivify_trails.clear();
        self.wall_spawn.clear();
        self.wall_range = 0..0;
        for s in &mut self.scratch {
            s.clear();
        }
        let cameras = self.vivify.as_ref().map_or(0, |s| s.cameras.len());
        self.layer_scratch.resize_with(cameras, Default::default);
        self.layer_draws.resize_with(cameras, Vec::new);
        for (l, d) in self.layer_scratch.iter_mut().zip(self.layer_draws.iter_mut()) {
            l.iter_mut().for_each(Vec::clear);
            d.clear();
        }
        let mut stats = ObjectStats::default();
        // instance 0: the globals (common.wgsl globals())
        let mut g = Instance::zeroed();
        let lane_y = if self.noodle_features && self.ab & AB_NOODLE_UNCAPPER == 0 { NOODLE_TRACK_LANE_Y } else { self.track_lane_y };
        g.p[0] = [frame.song_time, lane_y, 0.0, 0.0];
        // _BaseColorBoost (NoPostProcessMainEffectSO's without post-processing), _BaseColorBoostThreshold 0,
        // _SpawnRotation's yaw
        g.p[1] = [if self.post_process_enabled { 1.0 } else { crate::graphics::NO_POST_PROCESS_BASE_COLOR_BOOST }, 0.0, -self.spawn_rotation.to_radians(), 0.0];
        // the viewer's highlight look
        let style = self.viewer.highlight;
        g.p[2] = [style.gradient_speed, style.outline_width, if style.outline_glow { 1.0 } else { 0.0 }, 0.0];
        self.instances.push(g);

        // Notes far to near (the spawn order is near to far), staged by NOTE_GROUPS group
        let colors = self.colors;
        let scratch = &mut self.scratch;
        let layer_scratch = &mut self.layer_scratch;
        // the viewer's note scale: each note about its own origin
        let note_scale = self.viewer.note_scale;
        let scale = (note_scale != 1.0).then(|| Mat4::from_scale(Vec3::splat(note_scale)));
        // the highlight paints' instance slots per category and effect, made on first use (0: not yet)
        let mut paint_slots = [[0u32; 3]; 3];
        let hidden_kinds = self.hidden_objects;
        // CustomModels leaves GN and DA notes to the game (integrity); its colors are the scheme's sabers', not Chroma's
        let custom_notes = self.custom[CustomKind::Note as usize].as_ref().filter(|_| !level.modifiers.ghost_notes && !level.modifiers.disappearing_arrows);
        let show_arrows = custom_notes.and_then(|s| s.custom_notes.as_ref()).is_none_or(|c| c.show_arrows);
        let sides = [linear(colors.saber_a), linear(colors.saber_b)];
        for n in frame.notes.iter().rev() {
            if !n.visible || hidden_kinds & hidden::note_bit(n.gameplay) != 0 {
                continue;
            }
            let (ext_cube, ext_decals) = ext_hidden_parts(&self.ext_hide, level, n);
            if ext_cube && ext_decals {
                continue;
            }
            let model = scale.map_or(n.world, |s| n.world * s);
            // BombColorizer sets _SimpleColor to the Chroma color as given (HDR kept); the bomb variant takes alpha 1.
            // Chroma's NoteColorizer replaces ColorForType's rgb on every ColorNoteVisuals block, alpha kept (1).
            let c = if n.gameplay == GameplayType::Bomb {
                n.chroma_color.map_or(self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]), |c| [c.x, c.y, c.z])
            } else {
                let c = n.chroma_color.map_or_else(|| colors.for_type(n.color as i32), |c| c.to_array());
                [c[0], c[1], c[2]]
            };
            let color = linear([c[0], c[1], c[2], 1.0]);
            let mut flags = if n.hide_cube { 0 } else { FLAG_CUBE };
            // ColorNoteVisuals: arrow and circle renderers off at 3/4 of the jump
            if n.show_decals {
                flags |= FLAG_DECALS;
            }
            if n.gameplay == GameplayType::BurstSliderElement {
                flags |= FLAG_LINK;
            }
            if ext_cube {
                flags &= !FLAG_CUBE;
            }
            if ext_decals {
                flags &= !FLAG_DECALS;
            }
            let (cube_offset, arrow_offset) = note_cutouts(n, self.fixed_random);
            // Vivify AssignObjectPrefab may hide the note's own renderers; `layers`: the CreateCamera cameras whose
            // whitelist culling still draws it
            let mut main_shown = true;
            let mut layers = 0u32;
            let map_skins = self.vivify_objects.len();
            if let Some(skins) = &self.vivify {
                layers = skins.note_layers(level, n, frame.song_time);
                if skins.note(level, n, color, cube_offset, frame.song_time, &mut self.vivify_objects) {
                    if layers == 0 {
                        continue;
                    }
                    main_shown = false;
                }
            }
            if let Some(skins) = custom_notes.filter(|_| main_shown && !ext_cube && self.vivify_objects.len() == map_skins) {
                if skins.custom_note(level, n, model, sides, &mut self.custom_objects[CustomKind::Note as usize]) {
                    flags &= !FLAG_CUBE;
                    if !show_arrows {
                        flags &= !FLAG_DECALS;
                    }
                }
            }
            // the viewer's highlight: p[4] = the paint slots of its outline, arrow / dot and tint (0: none) and the
            // outline's mesh code
            let mut highlight = [0.0f32; 4];
            if let Some(cat) = crate::viewer::NoteHighlightStyle::category(n.highlight).filter(|_| main_shown) {
                for (e, paint) in style.paints[cat].iter().enumerate() {
                    if !paint.on() {
                        continue;
                    }
                    if paint_slots[cat][e] == 0 {
                        paint_slots[cat][e] = self.instances.len() as u32;
                        self.instances.push(paint_instance(paint));
                    }
                    highlight[e] = paint_slots[cat][e] as f32;
                }
            }
            let mesh_code = match n.gameplay {
                GameplayType::Normal => 0,
                GameplayType::BurstSliderHead => 1,
                GameplayType::BurstSliderElement => 2,
                GameplayType::Bomb => 3,
            };
            highlight[3] = mesh_code as f32;
            let inst = Instance {
                model: model.to_cols_array_2d(),
                p: [color, cube_offset, arrow_offset, [n.arrow_alpha, flags as f32, 0.0, 0.0], if n.highlight == bsr_game::view::NoteHighlight::None { [0.0; 4] } else { highlight }, [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]],
            };
            // ColorNoteVisuals: cutDirection Any shows the circle, else the arrow
            let dot = n.cut_direction == 8;
            let group = match n.gameplay {
                GameplayType::Normal => usize::from(dot),
                GameplayType::BurstSliderHead => 2 + usize::from(dot),
                GameplayType::BurstSliderElement => 4,
                GameplayType::Bomb => 5,
            };
            // the Vivify cameras draw the game's note, without the viewer's highlight
            for (k, l) in layer_scratch.iter_mut().enumerate() {
                if layers >> k & 1 == 1 {
                    let mut plain = inst;
                    plain.p[4] = [0.0; 4];
                    l[group].push(plain);
                }
            }
            if !main_shown {
                continue;
            }
            scratch[group].push(inst);
            // no cube outline while GN hides the cube
            if highlight[crate::viewer::HL_OUTLINE] > 0.0 && flags & FLAG_CUBE != 0 {
                scratch[OUTLINE_GROUP + mesh_code].push(inst);
            }
            match n.gameplay {
                GameplayType::Bomb => stats.bombs += 1,
                GameplayType::BurstSliderElement => stats.chain_links += 1,
                _ => stats.notes += 1,
            }
        }
        let ranges = append_groups(&mut self.instances, &self.scratch);
        let push = |draws: &mut Vec<DrawCmd>, kind: Kind, mesh: MeshId, r: Range<u32>| {
            if !r.is_empty() {
                draws.push(DrawCmd { kind, mesh: Some(mesh), vertices: 0, instances: r });
            }
        };
        let join = |a: &Range<u32>, b: &Range<u32>| a.start..b.end;
        // without the main effect the ConditionalMaterialSwitchers take the LW materials
        let hd = self.post_process_enabled;
        let (cube, bomb, arrow) = if hd { (Kind::NoteCube, Kind::Bomb, Kind::Arrow) } else { (Kind::NoteCubeLW, Kind::BombLW, Kind::ArrowLW) };
        let note_draws = |draws: &mut Vec<DrawCmd>, ranges: &[Range<u32>]| {
            push(draws, cube, MeshId::NoteCube, join(&ranges[0], &ranges[1]));
            push(draws, cube, MeshId::ChainHead, join(&ranges[2], &ranges[3]));
            push(draws, cube, MeshId::ChainLink, ranges[4].clone());
            push(draws, bomb, MeshId::Bomb, ranges[5].clone());
            push(draws, arrow, MeshId::Arrow, ranges[0].clone());
            push(draws, arrow, MeshId::Arrow, ranges[2].clone());
            push(draws, Kind::ArrowGlow, MeshId::Quad, ranges[0].clone());
            push(draws, Kind::ArrowGlow, MeshId::Quad, ranges[2].clone());
            push(draws, Kind::CircleGlow, MeshId::Quad, ranges[1].clone());
            push(draws, Kind::CircleGlow, MeshId::Quad, ranges[3].clone());
            push(draws, Kind::CircleGlow, MeshId::Quad, ranges[4].clone());
        };
        note_draws(&mut self.draws, &ranges);
        for (k, mesh) in [MeshId::NoteCube, MeshId::ChainHead, MeshId::ChainLink, MeshId::Bomb].into_iter().enumerate() {
            push(&mut self.draws, Kind::NoteOutline, mesh, ranges[OUTLINE_GROUP + k].clone());
        }
        // each Vivify camera's notes, after the frame's own instances
        for k in 0..self.layer_scratch.len() {
            let lr = append_groups(&mut self.instances, &self.layer_scratch[k]);
            note_draws(&mut self.layer_draws[k], &lr);
        }

        // Cut debris, one draw per pool prefab's mesh. _Color is ColorForType (Chroma's note color at the cut).
        if let Some(d) = &mut self.debris {
            let (frozen, dt) = self.debris_freeze.unwrap_or((0, 0.0));
            d.prepare(level, &self.cut_infos, frame.song_time);
            d.frame_frozen(frame.song_time, frozen, dt, &mut self.debris_states);
        } else {
            self.debris_states.clear();
        }
        let debris_rows = if self.ext_on { ext_debris_rows(level, &self.debris_states, &colors, scale, hidden_kinds, self.viewer.debris) } else { Vec::new() };
        for (mesh, gameplay) in [(MeshId::NoteCube, GameplayType::Normal), (MeshId::ChainHead, GameplayType::BurstSliderHead), (MeshId::ChainLink, GameplayType::BurstSliderElement)] {
            let start = self.instances.len() as u32;
            for s in self.debris_states.iter().filter(|s| s.gameplay == gameplay && hidden_kinds & hidden::note_bit(s.gameplay) == 0) {
                // as a note whose every part the module replaces: no Vivify prefab, custom model or vanilla half
                if ext_hides_debris(&self.ext_hide, s) {
                    continue;
                }
                let c = debris_color(s, &colors);
                let o = s.cutout_offset;
                let map_skins = self.vivify_objects.len();
                if let Some(skins) = &self.vivify {
                    if skins.debris(level, s, c, frame.song_time, &mut self.vivify_objects) {
                        continue;
                    }
                }
                let world = debris_world(s, scale);
                if let Some(skins) = custom_notes.filter(|_| self.vivify_objects.len() == map_skins) {
                    if skins.custom_debris(level, s, world, sides, frame.song_time, &mut self.custom_objects[CustomKind::Note as usize]) {
                        continue;
                    }
                }
                self.instances.push(Instance {
                    model: world.to_cols_array_2d(),
                    p: [c, [o.x, o.y, o.z, s.cutout], s.cut_plane.to_array(), [1.0, FLAG_CUBE as f32, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]],
                });
            }
            push(&mut self.draws, Kind::Debris, mesh, start..self.instances.len() as u32);
        }

        // The note spawn flashes: ColorForType (bombs: _bombColorEffect) · noteSpawnIntensity
        self.effect_lights.clear();
        if let Some(fx) = &self.beat_effects {
            fx.frame(frame.song_time, &mut self.effect_states);
        } else {
            self.effect_states.clear();
        }
        let start = self.instances.len() as u32;
        for e in &self.effect_states {
            // Chroma: ChromaNoteData.SpawnEffect gates the flash; NoteEffectsColorize hands it the note colorizer's
            // color, for a bomb the bomb colorizer's (the Chroma color, else BombNoteHD's _SimpleColor)
            let chroma = self.fx_chroma.get(e.note as usize).copied();
            if chroma == Some(false) {
                continue;
            }
            if hidden_kinds != 0 && level.notes.get(e.note as usize).is_some_and(|n| hidden_kinds & hidden::note_bit(n.gameplay) != 0) {
                continue;
            }
            let base = match (e.bomb, chroma, e.chroma_color) {
                (_, Some(_), Some(c)) => [c.x, c.y, c.z],
                (true, Some(_), None) => [BOMB_SIMPLE_COLOR; 3],
                (true, None, _) => [BOMB_COLOR_EFFECT; 3],
                (false, _, _) => {
                    let c = colors.for_type(e.color as i32);
                    [c[0], c[1], c[2]]
                }
            };
            let k = self.note_spawn_intensity;
            let c = [base[0] * k, base[1] * k, base[2] * k];
            let root = Mat4::from_rotation_translation(e.rotation, e.position);
            // the C# color: the pre-pass line shader linearizes it
            self.effect_lights.push((root, [c[0], c[1], c[2], e.light_alpha]));
            // SpriteRenderer.color is a vertex color: clamped, built in the linear color space
            let c01 = |x: f32| x.clamp(0.0, 1.0);
            let vc = [gamma_to_linear(c01(c[0])), gamma_to_linear(c01(c[1])), gamma_to_linear(c01(c[2])), c01(e.sprite_alpha)];
            // SpriteV x the FullRect sprite (pivot (0.5, 0)) on Unity's ±0.5 Quad
            let model = root
                * Mat4::from_translation(Vec3::new(0.0, SPRITE_LOCAL_Y, 0.0))
                * Mat4::from_scale(Vec3::new(e.sprite_scale[0], e.sprite_scale[1], 1.0))
                * Mat4::from_translation(Vec3::new(0.0, SPRITE_HEIGHT * 0.5, 0.0))
                * Mat4::from_scale(Vec3::new(SPRITE_WIDTH, SPRITE_HEIGHT, 1.0));
            self.instances.push(Instance { model: model.to_cols_array_2d(), p: [vc, [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]] });
        }
        push(&mut self.draws, Kind::BeatEffectSprite, MeshId::Quad, start..self.instances.len() as u32);

        // The note-cut shockwave: its HorizontalBillboard quad is generated in the vertex stage
        self.ring = self.shockwaves.as_ref().and_then(|s| s.ring(frame.song_time, &Self::effect_timeline(self.effect_clock.as_ref(), &self.capture_freezes, level), self.shot_freeze, self.fixed_random));
        // a hidden kind's ring (an unmatched cut: a bomb by its id, else a note)
        if let Some(r) = self.ring.filter(|_| hidden_kinds != 0) {
            let bit = match level.event_note(r.event as usize).and_then(|i| level.notes.get(i as usize)) {
                Some(n) => hidden::note_bit(n.gameplay),
                None if r.bomb => hidden::BOMBS,
                None => hidden::NOTES,
            };
            if hidden_kinds & bit != 0 {
                self.ring = None;
            }
        }
        if let Some(r) = self.ring {
            let start = self.instances.len() as u32;
            self.instances.push(Instance { model: Mat4::IDENTITY.to_cols_array_2d(), p: [[r.center.x, r.center.y, r.center.z, r.side], [r.rotation, r.alpha, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4]] });
            self.draws.push(DrawCmd { kind: Kind::Shockwave, mesh: None, vertices: 6, instances: start..start + 1 });
        }

        // gaga's floor-light streaks: FloorLightTile tweens ColorForType
        self.floor_tile_lights.clear();
        if let Some(tiles) = &self.floor_tiles {
            tiles.frame(frame.song_time, &mut self.floor_tile_states);
            for s in &self.floor_tile_states {
                let c = colors.for_type(s.color as i32);
                self.floor_tile_lights.push((s.line, s.row, [c[0] * s.k, c[1] * s.k, c[2] * s.k, c[3] * s.k]));
            }
        }

        // BeatLine.ManualUpdate: the light's color = _color.ColorWithAlpha(sum)
        self.beat_line_lights.clear();
        if let Some(lines) = &self.beat_lines {
            lines.frame(frame.song_time, &mut self.beat_line_states);
            let c = self.beat_line_color;
            self.beat_line_lights.extend(self.beat_line_states.iter().map(|s| (s.light, [c[0], c[1], c[2], s.alpha])));
        }

        // Walls (StretchableObstacle.SetAllProperties; colors linearized after the C# math). The scheme or Chroma color
        // (HDR and alpha kept) is the frame's _Color, _TintColor = Lerp(color, white, _obstacleCoreLerpToWhiteFactor),
        // _AddColor = color · _addColorMultiplier with alpha 0.
        let start = self.instances.len() as u32;
        let lerp = |a: f32, b: f32| a + (b - a) * CORE_LERP_TO_WHITE;
        let wall_colors = |oc: [f32; 4]| {
            (
                linear(oc),
                linear([lerp(oc[0], 1.0), lerp(oc[1], 1.0), lerp(oc[2], 1.0), lerp(oc[3], 1.0)]),
                linear([oc[0] * ADD_COLOR_MUL, oc[1] * ADD_COLOR_MUL, oc[2] * ADD_COLOR_MUL, 0.0]),
            )
        };
        let scheme_wall = wall_colors(colors.obstacle);
        let custom_walls = self.custom[CustomKind::Wall as usize].as_ref().filter(|s| s.custom_walls.is_some());
        let wall_bits = hidden_kinds & (hidden::WALLS | hidden::DECOR_WALLS | hidden::INTERACTABLE_WALLS);
        let wall_hidden = |o: &bsr_game::ObstacleState| {
            if wall_bits == 0 {
                return false;
            }
            let i = o.obstacle as usize;
            (wall_bits & hidden::INTERACTABLE_WALLS != 0 && !level.wall_is_non_interactable(i))
                || wall_bits & (if level.wall_is_decorative(i) { hidden::DECOR_WALLS } else { hidden::WALLS }) != 0
        };
        for o in frame.obstacles.iter().filter(|o| !wall_hidden(o)) {
            if self.only_walls.is_some_and(|(a, b)| o.obstacle < a || o.obstacle > b) {
                continue;
            }
            let frame_dims = [o.width * INIT_WIDTH_MUL, o.height, o.length];
            let drawable = frame_dims.iter().all(|&d| d != 0.0);
            let core_dims = [o.render_width, o.height, o.length];
            let (frame_color, tint, add) = o.chroma_color.map_or(scheme_wall, |c| wall_colors(c.to_array()));
            let core_offset = cutout_offset(o.obstacle.wrapping_mul(4).wrapping_add(1) ^ 0x4000_0000, self.fixed_random);
            let frame_offset = cutout_offset(o.obstacle.wrapping_mul(4) ^ 0x4000_0000, self.fixed_random);
            if let Some(skins) = custom_walls {
                let spawn = level.obstacles.get(o.obstacle as usize).map_or(frame.song_time, |d| d.spawn_time);
                let w = crate::vivify::WallValues {
                    world: o.world,
                    frame_dims,
                    core_dims,
                    color: frame_color,
                    tint,
                    add,
                    cutout: 1.0 - o.dissolve,
                    frame_offset,
                    core_offset,
                    uv_offset: spawn,
                    frame_active: self.post_process_enabled && drawable,
                };
                skins.custom_wall(level, &w, linear(colors.obstacle), spawn, &mut self.custom_objects[CustomKind::Wall as usize]);
            }
            self.instances.push(Instance {
                model: o.world.to_cols_array_2d(),
                p: [
                    frame_color,
                    // ObstacleDissolve's _Cutout (frame and core) = 1 - Noodle dissolve
                    [frame_dims[0], frame_dims[1], frame_dims[2], 1.0 - o.dissolve],
                    [core_dims[0], core_dims[1], core_dims[2], if drawable { 1.0 } else { 0.0 }],
                    tint,
                    add,
                    frame_offset,
                    core_offset,
                    [frame_dims[0] + FAKE_GLOW_OFFSET, frame_dims[1] + FAKE_GLOW_OFFSET, frame_dims[2] + FAKE_GLOW_OFFSET, FAKE_GLOW_EDGE],
                    // the HD core's _CutoutTexOffset and _Cutout: its own until batch_wall_cores groups it
                    [core_offset[0], core_offset[1], core_offset[2], 1.0 - o.dissolve],
                ],
            });
            self.wall_spawn.push(o.jump_elapsed);
        }
        let walls = start..self.instances.len() as u32;
        self.wall_range = walls.clone();
        stats.obstacles = walls.len();
        // a custom wall's InitWall: the DepthWrite renderer off, the parts it replaces or disables without their mesh
        let custom = custom_walls.and_then(|s| s.custom_walls.as_ref());
        let (frame_shown, core_shown, glow_shown) = custom.map_or((true, true, true), |c| (c.frame.is_none() && !c.disable_frame, c.core.is_none() && !c.disable_core, !c.disable_fake_glow));
        // ConditionalActivations on PostProcessEnabled: the frame only with it, the fake glow only without
        if self.post_process_enabled && frame_shown {
            push(&mut self.draws, Kind::WallFrame, MeshId::WallFrame, walls.clone());
        }
        // the DepthWrite box under the core: the soft-depth pass's wall caster
        if custom.is_none() {
            push(&mut self.draws, Kind::WallDepth, MeshId::WallCore, walls.clone());
        }
        if core_shown {
            push(&mut self.draws, if self.screen_displacement { Kind::WallCoreGrab } else { Kind::WallCoreLW }, MeshId::WallCore, walls.clone());
        }
        if !self.post_process_enabled && glow_shown {
            push(&mut self.draws, Kind::WallFakeGlow, MeshId::WallFakeGlow, walls);
        }

        // Arcs
        let arcs_changed = self.update_arc_points(frame);
        let start = self.instances.len() as u32;
        let mut max_points = 0u32;
        for (k, a) in frame.arcs.iter().enumerate() {
            // hidden arcs keep their meshes: the point buffer follows the live arcs
            if hidden_kinds & hidden::ARCS != 0 {
                break;
            }
            let Some(&(offset, count)) = self.arc_offsets.get(k) else { continue };
            let Some(entry) = self.arc_cache.get(&a.arc) else { continue };
            let path = &self.arc_paths[a.arc as usize];
            max_points = max_points.max(count);
            // the attraction point in the arc's local space (InverseTransformPoint), the rotation-only inverse where the
            // transform collapsed
            let world = a.world;
            let det = world.determinant();
            // the sabers hang under Noodle's player track
            let point = frame.player.map_or(a.attraction_point, |p| p.transform_point3(a.attraction_point));
            let saber = if det.is_finite() && det.abs() > 1e-12 { world.inverse().transform_point3(point) } else { a.rotation.inverse() * (point - a.position) };
            // SliderShaderHelper.SetColor: initColor · intensity (all four channels); Chroma's SliderColorizer sets
            // _initColor (its alpha reaches the strips' alpha)
            let c = a.chroma_color.map_or_else(|| colors.for_type(a.color as i32), |c| c.to_array());
            let k_i = a.intensity;
            let col = linear([c[0] * k_i, c[1] * k_i, c[2] * k_i, 1.0]);
            self.instances.push(Instance {
                model: world.to_cols_array_2d(),
                p: [
                    [saber.x, saber.y, saber.z, a.attraction],
                    [a.time_since_head_jump, a.njs, a.jump_distance, a.z_length],
                    [a.head_jump.x, a.head_jump.y, a.head_jump.z, a.tail_head_jump_offset_difference],
                    [a.tail_jump.x, a.tail_jump.y, a.tail_jump.z, entry.length],
                    // _Random: SpawnSlider's IRandom draw (the harness's fixed answer, else bsr-game's stand-in);
                    // _Cutout = 1 - Noodle dissolve
                    [path.head_fade_length, path.tail_fade_length, self.fixed_random.filter(|_| self.ab & AB_ARC_RANDOM == 0).unwrap_or(a.random), 1.0 - a.dissolve],
                    [col[0], col[1], col[2], c[3] * k_i],
                    [offset as f32, count as f32, 0.0, 0.0],
                    [0.0; 4],
                    [0.0; 4],
                ],
            });
        }
        let arc_range = start..self.instances.len() as u32;
        stats.arcs = arc_range.len();
        if !arc_range.is_empty() && max_points > 1 {
            self.draws.push(DrawCmd { kind: Kind::Arc, mesh: None, vertices: 12 * (max_points - 1), instances: arc_range });
        }

        // Sabers in room space under Noodle's player track; the scheme colors or Chroma's last cut recolor
        let start = self.instances.len() as u32;
        let player = frame.player.unwrap_or(Mat4::IDENTITY);
        let saber_color = |k: usize, scheme: [f32; 4]| frame.saber_colors[k].map_or(scheme, |c| c.to_array());
        let hands = [(frame.left_saber, saber_color(0, colors.saber_a)), (frame.right_saber, saber_color(1, colors.saber_b))];
        if self.ext_on {
            let world = |p: &bsr_game::Pose| {
                let (_, rotation, position) = (player * Mat4::from_rotation_translation(p.rotation, p.position)).to_scale_rotation_translation();
                bsr_ext::Pose { position: position.to_array(), rotation: rotation.to_array() }
            };
            let visible = hidden_kinds & hidden::SABERS == 0;
            // per color, the earliest note time of the notes spawned and not yet cut or despawned
            let mut closest = [f32::MAX; 2];
            for n in frame.notes.iter().filter(|n| n.gameplay != bsr_game::timerow::GameplayType::Bomb && !n.fake) {
                let k = match n.color {
                    bsr_format::beatmap::ColorType::A => 0,
                    bsr_format::beatmap::ColorType::B => 1,
                    bsr_format::beatmap::ColorType::None => continue,
                };
                let time = level.notes[n.note as usize].time;
                if time <= closest[k] {
                    closest[k] = time;
                }
            }
            let history = self.ext_history(level, frame.song_time, player);
            let bomb_color = self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]);
            let notes = frame.notes.iter().map(|n| ext_note(level, n, &colors, bomb_color, scale, self.fixed_random)).collect();
            self.ext_frame = Some(bsr_ext::FrameInput {
                song_time: frame.song_time,
                hands: std::array::from_fn(|k| bsr_ext::Hand { pose: world(&hands[k].0), color: hands[k].1, visible, closest_note_time: closest[k] }),
                head: world(&frame.head),
                history,
                light_layers: self.ext_light_layers,
                notes,
                debris: debris_rows,
                ..Default::default()
            });
        }
        for (hand, (pose, color)) in hands.into_iter().enumerate() {
            let custom_sabers = self.custom[CustomKind::Saber as usize].as_ref();
            if hidden_kinds & hidden::SABERS != 0 || (custom_sabers.is_none_or(|s| !s.owns_saber(hand, frame.song_time)) && self.ext_hide.sabers[hand]) {
                continue;
            }
            let saber = player * Mat4::from_rotation_translation(pose.rotation, pose.position);
            let map_owned = self.vivify.as_ref().is_some_and(|s| s.owns_saber(hand, frame.song_time));
            let other = linear(hands[1 - hand].1);
            if let Some(skins) = &self.vivify {
                if skins.saber(hand, saber, linear(color), other, frame.song_time, &mut self.vivify_objects) { continue; }
            }
            if let Some(skins) = custom_sabers.filter(|_| !map_owned) {
                let w = self.viewer.saber_width;
                if skins.saber(hand, saber * Mat4::from_scale(Vec3::new(w, w, 1.0)), linear(color), other, frame.song_time, &mut self.custom_objects[CustomKind::Saber as usize]) {
                    continue;
                }
            }
            let model = if self.viewer.saber_width != 1.0 {
                // the viewer's saber width: the saber's local x / y
                let w = self.viewer.saber_width;
                saber * Mat4::from_scale(Vec3::new(w, w, 1.0)) * Mat4::from_quat(SABER_CHILD_ROTATION)
            } else {
                saber * Mat4::from_quat(SABER_CHILD_ROTATION)
            };
            let full = linear(color);
            self.instances.push(Instance {
                model: model.to_cols_array_2d(),
                p: [
                    [full[0], full[1], full[2], color[3]],
                    linear([color[0] * HANDLE_TINT, color[1] * HANDLE_TINT, color[2] * HANDLE_TINT, 0.0]),
                    [full[0], full[1], full[2], color[3]],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                    [0.0; 4],
                ],
            });
        }
        let sabers = start..self.instances.len() as u32;
        push(&mut self.draws, if hd { Kind::SaberEdges } else { Kind::SaberEdgesLW }, MeshId::SaberEdges, sabers.clone());
        push(&mut self.draws, if hd { Kind::SaberBlade } else { Kind::SaberBladeOff }, MeshId::SaberBlade, sabers.clone());
        push(&mut self.draws, Kind::SaberHandle, MeshId::SaberHandle, sabers);
        // without the main effect: the fake glows at their prefab TRS; SetSaberFakeGlowColor's color = saber color ·
        // _tintColor; Parametric3SliceSprite's _SizeParams = (width · _widthMultiplier, length, center, width · 2 ·
        // _widthMultiplier)
        if !hd {
            let start = self.instances.len() as u32;
            for (hand, (pose, color)) in hands.into_iter().enumerate() {
                let custom_sabers = self.custom[CustomKind::Saber as usize].as_ref();
                if hidden_kinds & hidden::SABERS != 0 || (custom_sabers.is_none_or(|s| !s.owns_saber(hand, frame.song_time)) && self.ext_hide.sabers[hand]) || self.vivify.as_ref().filter(|s| s.owns_saber(hand, frame.song_time)).or(custom_sabers).is_some_and(|s| s.hides_saber(hand, frame.song_time)) {
                    continue;
                }
                let w = self.viewer.saber_width;
                let base = player * Mat4::from_rotation_translation(pose.rotation, pose.position) * Mat4::from_scale(Vec3::new(w, w, 1.0));
                let c = linear([color[0], color[1], color[2], color[3] * SABER_FAKE_GLOW_TINT_ALPHA]);
                for (z, width, length, center, width_multiplier) in [(1.0, 1.0, 1.0, 1.0, 0.1), (-0.17, 1.7, 0.0, 1.0, 0.05)] {
                    let model = base * Mat4::from_rotation_translation(SABER_FAKE_GLOW_ROTATION, Vec3::new(0.0, 0.0, z));
                    let mut p = [[0.0; 4]; 9];
                    p[0] = c;
                    p[1] = [width * width_multiplier, length, center, width * 2.0 * width_multiplier];
                    p[2] = [1.0, 1.0, 1.0, 1.0];
                    self.instances.push(Instance { model: model.to_cols_array_2d(), p });
                }
            }
            self.draws.push(DrawCmd { kind: Kind::SaberFakeGlow, mesh: None, vertices: 18, instances: start..self.instances.len() as u32 });
        }

        // Saber trails: SaberModelController.Init's (color · trailTintColor white).linear. SiraUtil's SetColor writes a
        // Chroma recolor as the gamma color with the old alpha; the intended linear color is kept here.
        let mut trail_bytes = 0;
        let custom_trails = self.custom[CustomKind::Saber as usize].as_ref().and_then(|s| s.custom_trails.as_ref());
        // a Vivify map that sets the saber trails, or a custom saber, wins over the viewer's trail styles (hidden trails
        // stay hidden)
        let vivify_trails = self.vivify.as_ref().is_some_and(|s| s.sets_trails()) || custom_trails.is_some();
        let (trail_duration, trail_cover) = if vivify_trails { (bsr_game::saber_trail::TRAIL_DURATION, 1.0) } else { (self.viewer.trail_duration, self.viewer.trail_cover) };
        if let Some(t) = self.trails.as_ref().filter(|_| (self.show_trails || (vivify_trails && self.trail_styled)) && hidden_kinds & hidden::SABERS == 0) {
            self.trail_staging.clear();
            let (now, player) = (frame.song_time, frame.player);
            let game_kind = if self.post_process_enabled { Kind::SaberTrail } else { Kind::SaberTrailLW };
            // the trails drawn with the game's program, in staging order: (kind, rows)
            let mut game_trails: Vec<(Kind, usize)> = Vec::new();
            for (hand, (pose, color)) in hands.into_iter().enumerate() {
                let mut c = linear(color);
                // the viewer's trail intensity (exact at the default 1)
                c[3] *= self.viewer.trail_alpha;
                let mut own = true;
                if let Some(skins) = self.vivify.as_ref().filter(|s| s.owns_trail(hand, now)) {
                    // Vivify's FollowedSaberTrails; the saber's own trail is off when the trail list has no null pool
                    let (list, hide) = skins.trails(hand, now);
                    own = !hide;
                    for (material, params) in list {
                        let mut rows = Vec::new();
                        if t.frame_params(hand, now, pose, player, Vec4::from_array(c), &params, &mut rows) {
                            self.vivify_trails.push(crate::vivify::SkinnedTrail { hand, slot: 0, material, granularity: params.granularity, rows, mpb: vec![("_Color", c)] });
                        }
                    }
                } else if let Some(list) = custom_trails {
                    own = false;
                    let w = self.viewer.saber_width;
                    let scale = Vec3::new(w, w, 1.0);
                    for (slot, trail) in list[hand].iter().enumerate() {
                        let (bottom, top) = (trail.bottom * scale, trail.top * scale);
                        let mut rows = Vec::new();
                        let mut mpb = Vec::new();
                        let drawn = match &trail.kind {
                            // SFTrail: the saber color as set (gamma) is the vertex color; the material's _Color stays
                            SaberTrailKind::Frames { length, granularity, white_step } => {
                                let raw = Vec4::new(color[0], color[1], color[2], color[3] * self.viewer.trail_alpha);
                                let p = FrameTrailParams { length: *length as usize, granularity: *granularity as usize, white_step: *white_step, bottom, top };
                                t.frame_counted(hand, now, pose, player, raw, &p, &mut rows)
                            }
                            // CustomSaberTrail: the trail color (gamma) is the vertex color and the material's color;
                            // ColorVisuals adds _OtherColor from the swapped saber colors
                            SaberTrailKind::Timed { duration, white_section, color: source, multiplier } => {
                                let pick = |swap: usize| {
                                    let base = match source {
                                        TrailColor::Saber(s) => hands[(s ^ swap) & 1].1,
                                        TrailColor::Fixed(f) => *f,
                                    };
                                    Vec4::from_array(base) * Vec4::from_array(*multiplier)
                                };
                                let own_color = pick(0);
                                mpb.push(("_Color", linear(own_color.to_array())));
                                if trail.other_color {
                                    mpb.push(("_OtherColor", linear(pick(1).to_array())));
                                }
                                let p = TrailParams {
                                    duration: *duration,
                                    sampling_frequency: bsr_game::saber_trail::SAMPLING_FREQUENCY,
                                    granularity: bsr_game::saber_trail::GRANULARITY,
                                    white_section: *white_section,
                                    bottom,
                                    top,
                                };
                                let drawn = t.frame_params(hand, now, pose, player, own_color * Vec4::new(1.0, 1.0, 1.0, self.viewer.trail_alpha), &p, &mut rows);
                                // CustomModels crops the trail's uv y at 0.98
                                for r in &mut rows {
                                    r.uv.y = r.uv.y.min(0.98);
                                }
                                drawn
                            }
                        };
                        if !drawn {
                            continue;
                        }
                        match trail.material {
                            Some(material) => {
                                let granularity = crate::vivify::custom_trail_rows(&trail.kind);
                                self.custom_saber_trails.push(crate::vivify::SkinnedTrail { hand, slot, material, granularity, rows, mpb });
                            }
                            None => {
                                // the game's trail material; CustomModels skips the trail's ConditionalMaterialSwitcher:
                                // the PC material
                                let kind = if matches!(trail.kind, SaberTrailKind::Timed { .. }) { Kind::SaberTrail } else { game_kind };
                                if stage_trail(&mut self.trail_staging, &rows) {
                                    game_trails.push((kind, rows.len() / 3));
                                }
                            }
                        }
                    }
                }
                // the viewer's trail length and width (the game's by default)
                if own && !self.ext_hide.trails[hand] && t.frame_styled(hand, now, pose, player, Vec4::from_array(c), trail_duration, trail_cover, &mut self.trail_rows) && stage_trail(&mut self.trail_staging, &self.trail_rows) {
                    game_trails.push((game_kind, self.trail_rows.len() / 3));
                }
            }
            if !game_trails.is_empty() {
                let bytes: &[u8] = bytemuck::cast_slice(&self.trail_staging);
                queue.write_buffer(&self.trail_buffer, 0, bytes);
                trail_bytes = bytes.len();
                for (k, (kind, rows)) in game_trails.into_iter().enumerate() {
                    let segments = rows.min(TRAIL_VERTICES / 3).saturating_sub(1) as u32;
                    self.draws.push(DrawCmd { kind, mesh: None, vertices: segments * 12, instances: k as u32..k as u32 + 1 });
                }
            }
        }

        // render-queue order (stable: keeps the per-kind order above)
        self.draws.sort_by_key(|d| d.kind);
        // the viewer's headset, light grey; an extension module's headset replaces it in the scene views, the side views
        // keep it
        if let Some((model, opacity)) = self.headset.filter(|_| hidden_kinds & hidden::HEADSET == 0 && self.headset_vertices > 0) {
            let grey = gamma_to_linear(0.85);
            let start = self.instances.len() as u32;
            let mut p = [[0.0; 4]; 9];
            p[0] = [grey, grey, grey, opacity.clamp(0.0, 1.0)];
            self.instances.push(Instance { model: model.to_cols_array_2d(), p });
            let kind = if opacity >= 1.0 { Kind::HeadsetOpaque } else { Kind::HeadsetBlend };
            let draw = DrawCmd { kind, mesh: None, vertices: self.headset_vertices, instances: start..start + 1 };
            if self.ext_hide.headset {
                self.side_draws.push(draw);
            } else {
                self.draws.push(draw);
            }
        }
        // the viewer's reducedDebris
        if !self.viewer.debris {
            self.draws.retain(|d| d.kind != Kind::Debris);
        }
        if !self.hidden.is_empty() {
            let hidden = &self.hidden;
            self.draws.retain(|d| !hidden.contains(&d.kind));
            self.side_draws.retain(|d| !hidden.contains(&d.kind));
            if hidden.contains(&Kind::BeatEffectSprite) {
                self.effect_lights.clear();
            }
        }
        if self.hide_beat_lines {
            self.beat_line_lights.clear();
            self.floor_tile_lights.clear();
        }

        let mut regroup = false;
        if self.instances.len() > self.instance_capacity {
            self.instance_capacity = self.instances.len().next_power_of_two();
            self.instance_buffer = Self::buffer(device, "object instances", self.instance_capacity * std::mem::size_of::<Instance>());
            regroup = true;
        }
        if arcs_changed && self.arc_scratch.len() > self.point_capacity {
            self.point_capacity = self.arc_scratch.len().next_power_of_two();
            self.point_buffer = Self::buffer(device, "arc points", self.point_capacity * std::mem::size_of::<ArcPointGpu>());
            regroup = true;
        }
        if regroup {
            self.rebuild_group(device);
        }
        let bytes: &[u8] = bytemuck::cast_slice(&self.instances);
        queue.write_buffer(&self.instance_buffer, 0, bytes);
        stats.upload_bytes = bytes.len() + trail_bytes;
        stats.debris = self.debris_states.len();
        if arcs_changed && !self.arc_scratch.is_empty() {
            let pb: &[u8] = bytemuck::cast_slice(&self.arc_scratch);
            queue.write_buffer(&self.point_buffer, 0, pb);
            stats.upload_bytes += pb.len();
            stats.arc_point_uploads = 1;
        }
        stats.instances = self.instances.len();
        stats.draws = self.draws.len();
        self.stats = stats;
    }

    /// Keeps `arc_scratch` = the live arcs' vertex paths in FrameState order; true when it changed.
    fn update_arc_points(&mut self, frame: &FrameState) -> bool {
        let same = self.live_arcs.len() == frame.arcs.len() && self.live_arcs.iter().zip(&frame.arcs).all(|(a, b)| *a == b.arc);
        if same {
            return false;
        }
        self.live_arcs.clear();
        self.live_arcs.extend(frame.arcs.iter().map(|a| a.arc));
        // SliderMeshController builds a mesh once at the spawn, from the spawn-time path
        for &arc in &self.live_arcs {
            if self.arc_cache.contains_key(&arc) {
                continue;
            }
            let Some(path) = self.arc_paths.get(arc as usize) else { continue };
            bsr_game::build_arc_mesh(path, &mut self.arc_mesh);
            let points = self
                .arc_mesh
                .points
                .iter()
                .map(|p| ArcPointGpu { a: [p.position.x, p.position.y, p.path_t, p.z_normalized], n: Vec4::from((p.normal, 0.0)).to_array(), b: Vec4::from((p.binormal, 0.0)).to_array() })
                .collect();
            self.arc_cache.insert(arc, ArcEntry { points, length: self.arc_mesh.length });
        }
        let live: std::collections::HashSet<u32> = self.live_arcs.iter().copied().collect();
        self.arc_cache.retain(|k, _| live.contains(k));
        self.arc_scratch.clear();
        self.arc_offsets.clear();
        for &arc in &self.live_arcs {
            match self.arc_cache.get(&arc) {
                Some(e) => {
                    self.arc_offsets.push((self.arc_scratch.len() as u32, e.points.len() as u32));
                    self.arc_scratch.extend_from_slice(&e.points);
                }
                None => self.arc_offsets.push((0, 0)),
            }
        }
        true
    }

    /// GPU-instanced wall cores: Custom/ScreenDisplacementHD's INSTANCING_ON fragment never sets up the instance id, so
    /// a batch reads its first instance's object origin (the cutout noise frame), _CutoutTexOffset and _Cutout. A batch
    /// is unculled cores at the same sort distance (e.g. mirrored walls with the camera on the mirror plane) with equal
    /// _Color and spawn time; in a tie the smaller x draws first. Writes each HD core's p[8] for this camera (instance
    /// 0's frame folded into the offset); call after `update`, before the main pass.
    pub fn batch_wall_cores(&mut self, queue: &wgpu::Queue, eye: Vec3, view_proj: Mat4) {
        const SORT_TIE: f32 = 1e-5;
        const SAME_SPAWN: f32 = 1e-4;
        let range = self.wall_range.clone();
        if range.len() < 2 || self.gpu.is_none() {
            return;
        }
        let mut order = std::mem::take(&mut self.core_order);
        order.clear();
        for k in range.clone() {
            let inst = &mut self.instances[k as usize];
            let own = inst.p[6];
            inst.p[8] = [own[0], own[1], own[2], inst.p[1][3]];
            if inst.p[2][3] < 0.5 {
                continue;
            }
            let model = Mat4::from_cols_array_2d(&inst.model);
            let dims = Vec3::new(inst.p[2][0], inst.p[2][1], inst.p[2][2]);
            let offset = Vec3::new(0.0, dims.y * 0.5, dims.z * 0.5);
            let half = (dims - Vec3::splat(0.01)) * 0.5;
            // the core's world box vs the frustum (reversed Z: 0 <= z <= w)
            let corners = (0..8).map(|c| {
                let s = Vec3::new(if c & 1 == 0 { -1.0 } else { 1.0 }, if c & 2 == 0 { -1.0 } else { 1.0 }, if c & 4 == 0 { -1.0 } else { 1.0 });
                view_proj * model * (offset + s * half).extend(1.0)
            });
            let mut out = [true; 6];
            for c in corners {
                let tests = [c.x + c.w >= 0.0, c.w - c.x >= 0.0, c.y + c.w >= 0.0, c.w - c.y >= 0.0, c.z >= 0.0, c.w - c.z >= 0.0];
                for (o, t) in out.iter_mut().zip(tests) {
                    *o &= !t;
                }
            }
            if out.iter().any(|&o| o) {
                continue;
            }
            let center = model.transform_point3(offset);
            order.push((k, center, center.distance(eye)));
        }
        sort_wall_cores(&mut order, SORT_TIE);
        let mut first: Option<(u32, Vec3, f32)> = None;
        for &(k, center, dist) in &order {
            let same = first.is_some_and(|(f, _, fd)| {
                let (a, b) = (&self.instances[f as usize], &self.instances[k as usize]);
                (fd - dist).abs() < SORT_TIE && (self.wall_spawn[(f - range.start) as usize] - self.wall_spawn[(k - range.start) as usize]).abs() < SAME_SPAWN && a.p[0] == b.p[0]
            });
            if !same {
                first = Some((k, center, dist));
                continue;
            }
            let (f, fc, _) = first.unwrap();
            let src = self.instances[f as usize].p[8];
            let d = center - fc;
            self.instances[k as usize].p[8] = [src[0] + d.x, src[1] + d.y, src[2] + d.z, src[3]];
        }
        self.core_order = order;
        let size = std::mem::size_of::<Instance>();
        let bytes: &[u8] = bytemuck::cast_slice(&self.instances[range.start as usize..range.end as usize]);
        queue.write_buffer(&self.instance_buffer, (range.start as usize * size) as u64, bytes);
    }

    /// Records the object draws into the main pass, in render-queue order.
    pub fn encode<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_queues(pass, i32::MIN..i32::MAX);
    }

    /// Records the draws whose render queue lies in `queues`.
    pub fn encode_queues<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>) {
        self.encode_list(pass, &self.draws, queues, self.grab_group.as_ref(), u32::MAX);
    }

    /// `encode_queues` for an extra view (the grab is the main view's): the wall cores draw their blend stand-in, the
    /// shockwave ring nothing.
    pub fn encode_queues_no_grab<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>) {
        self.encode_list(pass, &self.draws, queues.clone(), None, u32::MAX);
        self.encode_list(pass, &self.side_draws, queues, None, u32::MAX);
    }

    /// `encode_queues_no_grab` of the kinds on the Unity layers of a Vivify camera's culling `mask`.
    pub fn encode_queues_layers<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>, mask: u32) {
        self.encode_list(pass, &self.draws, queues, None, mask);
    }

    /// The Unity layers (bits) the object kinds can draw on.
    pub fn layers(&self) -> u32 {
        ALL_KINDS.iter().filter_map(|&k| unity_layer(k)).fold(0, |m, l| m | 1 << l)
    }

    /// The notes Vivify CreateCamera camera `k`'s whitelist culling draws.
    pub fn encode_layer<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, k: usize) {
        if let Some(draws) = self.layer_draws.get(k) {
            self.encode_list(pass, draws, i32::MIN..i32::MAX, None, u32::MAX);
        }
    }

    /// Their ShadowCaster depth (the camera's `_CameraDepthTexture`), into a soft-depth pass.
    pub fn encode_layer_depth<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, k: usize) {
        if let Some(draws) = self.layer_draws.get(k) {
            self.encode_soft_list(pass, draws);
        }
    }

    fn encode_list<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &'a [DrawCmd], queues: Range<i32>, grab_group: Option<&'a wgpu::BindGroup>, mask: u32) {
        let Some(gpu) = self.bind_objects(pass) else { return };
        let mut current = None;
        for d in draws {
            if !queues.contains(&d.kind.queue()) {
                continue;
            }
            if mask != u32::MAX && unity_layer(d.kind).is_none_or(|l| (mask >> l) & 1 == 0) {
                continue;
            }
            let kinds: &[Kind] = match (d.kind, grab_group) {
                (Kind::WallCoreGrab, None) => &[Kind::WallCoreMul, Kind::WallCoreAdd],
                (Kind::Shockwave, None) => &[],
                // the DepthWrite box's forward pass always discards
                (Kind::WallDepth, _) => &[],
                _ => std::slice::from_ref(&d.kind),
            };
            for &kind in kinds {
                // the classic style: its own pipeline for the kinds it changes, nothing for the ones it leaves out
                let classic = self.classic.as_ref().and_then(|c| c.get(&kind));
                let pipeline = match classic {
                    Some(Some(p)) => p,
                    Some(None) => continue,
                    None => &self.pipelines[&kind],
                };
                if current != Some(kind) {
                    pass.set_pipeline(pipeline);
                    current = Some(kind);
                    if let (true, None, Some(g)) = (grabs(kind), classic, grab_group) {
                        pass.set_bind_group(2, g, &[]);
                    }
                    if kind == Kind::SaberTrailLW {
                        pass.set_stencil_reference(SLASH_TRAIL_LW_STENCIL_REF);
                    }
                }
                Self::draw_cmd(pass, gpu, d);
            }
        }
    }

    /// Records the reflected draws whose render queue lies in `queues` into the mirror pass (frame group 0: the mirror
    /// frame).
    pub fn encode_mirror_queues<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, queues: Range<i32>) {
        let Some(gpu) = self.bind_objects(pass) else { return };
        let mut current = None;
        // the classic style's kinds are not reflected (its environment has no mirror)
        let layers = self.mirror_layers;
        for d in self.draws.iter().filter(|d| mirrored(d.kind) && (layers >> kind_layer(d.kind)) & 1 == 1 && queues.contains(&d.kind.queue()) && !self.classic.as_ref().is_some_and(|c| c.contains_key(&d.kind))) {
            if current != Some(d.kind) {
                pass.set_pipeline(self.mirror_pipelines.get(&d.kind).unwrap_or(&self.pipelines[&d.kind]));
                current = Some(d.kind);
                if d.kind == Kind::SaberTrailLW {
                    pass.set_stencil_reference(SLASH_TRAIL_LW_STENCIL_REF);
                }
            }
            Self::draw_cmd(pass, gpu, d);
        }
    }

    /// Records the soft-depth casters' depth into the soft-depth pass.
    pub fn encode_soft_depth<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        self.encode_soft_list(pass, &self.draws);
    }

    fn encode_soft_list<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, draws: &'a [DrawCmd]) {
        let Some(gpu) = self.bind_objects(pass) else { return };
        let mut current = None;
        for d in draws {
            let Some(p) = self.soft_pipelines.get(&d.kind) else { continue };
            if d.kind == Kind::SaberBlade && self.ab & AB_BLADE_CASTER != 0 {
                continue;
            }
            if current != Some(d.kind) {
                pass.set_pipeline(p);
                current = Some(d.kind);
            }
            Self::draw_cmd(pass, gpu, d);
        }
    }

    fn draw_cmd(pass: &mut wgpu::RenderPass<'_>, gpu: &Gpu, d: &DrawCmd) {
        match d.mesh {
            Some(mesh) => {
                let m = gpu.meshes[&mesh];
                pass.draw_indexed(m.first_index..m.first_index + m.index_count, m.base_vertex, d.instances.clone());
            }
            None => pass.draw(0..d.vertices, d.instances.clone()),
        }
    }
}

/// `batch_wall_cores`' order of (wall, world-bounds centre, distance to the camera): back to front, a tie (a run within
/// `tie` of the run's farthest core) by the smaller x, then the wall order. Two total sorts: a comparator calling cores
/// within `tie` equal is not transitive, and Rust's sort panics on it.
fn sort_wall_cores(order: &mut [(u32, Vec3, f32)], tie: f32) {
    order.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    let mut i = 0;
    while i < order.len() {
        let mut j = i + 1;
        while j < order.len() && (order[i].2 - order[j].2).abs() < tie {
            j += 1;
        }
        if j - i > 1 {
            order[i..j].sort_by(|a, b| a.1.x.total_cmp(&b.1.x).then(a.0.cmp(&b.0)));
        }
        i = j;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Back to front, a run of ties by x then the wall order, and no panic on chains of near ties, NaN or many equal
    /// distances.
    #[test]
    fn wall_core_order() {
        let tie = 1e-5;
        let mut order = vec![(0, Vec3::new(2.0, 0.0, 0.0), 5.0), (1, Vec3::new(-1.0, 0.0, 0.0), 9.0), (2, Vec3::new(1.0, 0.0, 0.0), 5.0 + 0.5e-5), (3, Vec3::new(-3.0, 0.0, 0.0), 5.0)];
        sort_wall_cores(&mut order, tie);
        assert_eq!(order.iter().map(|o| o.0).collect::<Vec<_>>(), vec![1, 3, 2, 0]);
        // chains: every core 0.6 tie from the next, 2000 of them, x scrambled, a NaN among them
        let mut chain: Vec<(u32, Vec3, f32)> = (0..2000u32).map(|k| (k, Vec3::new(((k * 7919) % 2000) as f32, 0.0, 0.0), 10.0 + k as f32 * 0.6e-5)).collect();
        chain[777].2 = f32::NAN;
        sort_wall_cores(&mut chain, tie);
        assert_eq!(chain.len(), 2000);
        let mut seen: Vec<u32> = chain.iter().map(|o| o.0).collect();
        seen.sort();
        assert_eq!(seen, (0..2000).collect::<Vec<_>>());
        // back to front between runs
        let finite: Vec<f32> = chain.iter().map(|o| o.2).filter(|d| d.is_finite()).collect();
        for w in finite.windows(2) {
            assert!(w[0] >= w[1] - tie, "{} then {}", w[0], w[1]);
        }
    }

    /// Every object kind's shader parses and validates (the device does it only when a pipeline is made).
    #[test]
    fn object_shaders_validate() {
        for kind in ALL_KINDS {
            let (src, defines, ..) = pipeline_desc(kind);
            let code = shader_code(src, defines).unwrap();
            let module = naga::front::wgsl::parse_str(&code).unwrap_or_else(|e| panic!("{kind:?}: {}", e.emit_to_string(&code)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| panic!("{kind:?}: {}", e.emit_to_string(&code)));
        }
    }

    /// Every object kind's program (and the classic style's) reads only the FRAME_OBJECTS frame bindings and the
    /// objects' / grab groups' own (naga's static use per entry point).
    #[test]
    fn object_shaders_read_only_their_frame_bindings() {
        let (objects, grab) = ObjectRenderer::layout_entries();
        let mut sources: Vec<(String, String)> = ALL_KINDS
            .iter()
            .map(|&kind| {
                let (src, defines, ..) = pipeline_desc(kind);
                (format!("{kind:?}"), shader_code(src, defines).unwrap())
            })
            .collect();
        for (name, own, defs) in [
            ("classic_note", include_str!("../shaders/objects/classic_note.wgsl"), &[][..]),
            ("classic_note debris", include_str!("../shaders/objects/classic_note.wgsl"), &["NOTE_DEBRIS"][..]),
            ("classic_wall", include_str!("../shaders/objects/classic_wall.wgsl"), &[][..]),
        ] {
            sources.push((name.to_string(), shader_code(own, defs).unwrap()));
        }
        let mut most_varyings = 0;
        for (name, code) in sources {
            for (stage, entry, locs, builtins) in crate::limits::inter_stage(&code) {
                assert!(locs + builtins <= wgpu::Limits::default().max_inter_stage_shader_variables, "{name} {entry} ({stage:?}): {locs} locations + {builtins} built-ins");
                most_varyings = most_varyings.max(locs + builtins);
            }
            for (_, entry, used) in crate::limits::used_bindings(&code) {
                for (group, binding) in used {
                    let ok = match group {
                        0 => FRAME_OBJECTS & (1 << binding) != 0,
                        1 => objects.iter().any(|e| e.binding == binding),
                        2 => grab.iter().any(|e| e.binding == binding),
                        _ => false,
                    };
                    assert!(ok, "{name} {entry} reads group {group} binding {binding}, not in its layout");
                }
            }
        }
        println!("objects: most inter-stage variables {most_varyings}");
    }

    /// A paint slot: its stops in p[0..], the count in p[8].x; past the stop limit the count is the limit.
    #[test]
    fn paint_slots() {
        let mut paint = crate::viewer::HighlightPaint { count: 2, ..Default::default() };
        paint.stops[0] = [1.0, 0.5, 0.0];
        paint.stops[1] = [0.0, 0.0, 1.0];
        let slot = paint_instance(&paint);
        assert_eq!(slot.p[0], [1.0, 0.5, 0.0, 1.0]);
        assert_eq!(slot.p[1], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(slot.p[2], [0.0; 4]);
        assert_eq!(slot.p[8][0], 2.0);
        paint.count = 12;
        assert_eq!(paint_instance(&paint).p[8][0], crate::viewer::MAX_STOPS as f32);
    }

    /// A v3 level at 120 BPM, every object at beat 8 (4 s): an A arrow note, a B dot note, an A chain (head and three
    /// links to beat 8.5) and a bomb; the preview's stand-in replay cuts every note perfectly.
    fn cut_level() -> (bsr_game::Level, Vec<bsr_format::bsor::NoteEvent>) {
        let beatmap = r#"{"version":"3.3.0",
            "colorNotes":[{"b":8,"x":1,"y":0,"c":0,"d":1},{"b":8,"x":2,"y":0,"c":1,"d":8},{"b":8,"x":3,"y":2,"c":0,"d":1}],
            "bombNotes":[{"b":8,"x":0,"y":0}],"obstacles":[],"sliders":[],
            "burstSliders":[{"b":8,"x":3,"y":2,"c":0,"d":1,"tb":8.5,"tx":3,"ty":0,"sc":4,"s":1}],
            "basicBeatmapEvents":[]}"#;
        let info = r#"{"_version":"2.0.0","_songName":"t","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
            "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
            "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
            "_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
            "_noteJumpStartBeatOffset":0}]}]}"#;
        let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry { name: name.into(), data: data.as_bytes().to_vec(), crc_ok: true };
        let files = bsr_format::package::MapFiles::from_entries(vec![entry("Info.dat", info), entry("Expert.dat", beatmap)]);
        let map = files.load("Standard", "Expert").unwrap().unwrap();
        let mut replay = bsr_game::preview::replay(&map, "Standard");
        let mut level = bsr_game::Level::new(&map, &replay, &bsr_game::Options { preview: true, ..Default::default() });
        replay.notes = bsr_game::preview::cut_events(&level, false);
        level.rematch(&replay);
        (level, replay.notes)
    }

    fn first(level: &bsr_game::Level, gameplay: GameplayType) -> u32 {
        level.notes.iter().position(|n| n.gameplay == gameplay).unwrap() as u32
    }

    /// A note's body and arrow cutouts and noises are its draw's blocks: _Cutout unclamped, no arrow block on a chain
    /// link or a bomb.
    #[test]
    fn ext_note_dissolve_is_the_draws() {
        let (level, _) = cut_level();
        let colors = ObjectColors::default();
        let state = |note: u32, dissolve: f32| {
            let def = &level.notes[note as usize];
            bsr_game::NoteState { note, gameplay: def.gameplay, color: def.color, cut_direction: def.cut_direction, visible: true, dissolve, arrow_alpha: 0.75, ..Default::default() }
        };
        for fixed in [None, Some(0.3)] {
            for gameplay in [GameplayType::Normal, GameplayType::BurstSliderHead, GameplayType::BurstSliderElement, GameplayType::Bomb] {
                let n = state(first(&level, gameplay), 0.25);
                let (cube, arrow) = note_cutouts(&n, fixed);
                assert_eq!(cube, { let mut c = cutout_offset(n.note * 4, fixed); c[3] = 0.75; c });
                let e = ext_note(&level, &n, &colors, [BOMB_SIMPLE_COLOR; 3], None, fixed);
                assert_eq!((e.body_cutout, e.body_noise), (0.75, [cube[0], cube[1], cube[2]]), "{gameplay:?}");
                if matches!(gameplay, GameplayType::BurstSliderElement | GameplayType::Bomb) {
                    assert_eq!((e.arrow_cutout, e.arrow_noise), (0.0, [0.0; 3]), "{gameplay:?}");
                } else {
                    assert_eq!(arrow, { let mut a = cutout_offset(n.note * 4 + 1, fixed); a[3] = 0.25; a });
                    assert_eq!((e.arrow_cutout, e.arrow_noise), (0.25, [arrow[0], arrow[1], arrow[2]]), "{gameplay:?}");
                }
            }
        }
        // Noodle's elastic easings overshoot: the module clamps
        let n = state(first(&level, GameplayType::Normal), 1.5);
        assert_eq!(ext_note(&level, &n, &colors, [BOMB_SIMPLE_COLOR; 3], None, None).body_cutout, -0.5);
        // the harness's fixed random: one point for every block
        let e = ext_note(&level, &n, &colors, [BOMB_SIMPLE_COLOR; 3], None, Some(0.3));
        assert_eq!(e.body_noise, e.arrow_noise);
        // the viewer's note scale: the frame as drawn, as its halves get it
        let k = Mat4::from_scale(Vec3::splat(1.5));
        let scaled = ext_note(&level, &n, &colors, [BOMB_SIMPLE_COLOR; 3], Some(k), None);
        assert_eq!(&scaled.world[..3], &(n.world * k).x_axis.to_array()[..3]);
    }

    /// The debris rows are the halves the viewer draws: ids note · 2 + half (stable over the flight and a seek), the
    /// note's kind, flags, lane and hit time, the drawn world and color, the half's block and cut plane; none while
    /// the debris or the half's kind is hidden.
    #[test]
    fn ext_debris_rows_are_the_drawn_halves() {
        use bsr_ext::{note_flag, note_kind};
        let (level, events) = cut_level();
        let spawner = NoteDebrisSpawner::new(&level, &events, None);
        let colors = ObjectColors::default();
        let mut states = Vec::new();
        spawner.frame(4.3, &mut states);
        let kinds = |s: &[DebrisState], g: GameplayType| s.iter().filter(|s| s.gameplay == g).count();
        // three notes and three links, two halves each
        assert_eq!((kinds(&states, GameplayType::Normal), kinds(&states, GameplayType::BurstSliderHead), kinds(&states, GameplayType::BurstSliderElement)), (4, 2, 6));
        let rows = ext_debris_rows(&level, &states, &colors, None, 0, true);
        assert_eq!(rows.len(), states.len());
        let mut ids: Vec<u32> = rows.iter().map(|r| r.note.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), rows.len());
        let last_link = level.chains[0].links.last().copied().unwrap();
        for (s, r) in states.iter().zip(&rows) {
            let def = &level.notes[s.note as usize];
            let n = &r.note;
            assert_eq!(n.id, s.note * 2 + u32::from(s.half));
            let kind = match s.gameplay {
                GameplayType::Normal => note_kind::NOTE,
                GameplayType::BurstSliderHead => note_kind::CHAIN_HEAD,
                _ => note_kind::CHAIN_LINK,
            };
            assert_eq!((n.kind, n.color), (kind, u8::from(def.color == bsr_format::beatmap::ColorType::B)));
            assert_eq!(n.flags & note_flag::DOT != 0, bsr_game::notes::drawn_cut_direction(&level, def) == 8);
            assert_eq!(n.flags & note_flag::LAST_LINK != 0, s.note == last_link);
            assert_eq!(n.flags & (note_flag::FAKE | note_flag::HIDDEN), 0);
            assert_eq!((n.lane, n.row, n.hit_time), (def.line_index, def.line_layer, def.time));
            let w = s.world;
            assert_eq!(&n.world[9..], &w.w_axis.to_array()[..3]);
            assert_eq!(&n.world[..3], &w.x_axis.to_array()[..3]);
            assert_eq!(n.rgba, linear(colors.for_type(s.color as i32)));
            assert_eq!((n.body_cutout, n.arrow_cutout), (s.cutout, s.cutout));
            assert_eq!((n.body_noise, n.arrow_noise), (s.cutout_offset.to_array(), s.cutout_offset.to_array()));
            assert_eq!(r.cut_plane, s.cut_plane.to_array());
        }
        assert!(rows.iter().any(|r| r.note.flags & note_flag::DOT != 0) && rows.iter().any(|r| r.note.flags & note_flag::LAST_LINK != 0));
        // the viewer's note scale: the mesh frame as drawn
        let k = Mat4::from_scale(Vec3::splat(1.5));
        let scaled = ext_debris_rows(&level, &states, &colors, Some(k), 0, true);
        let w = states[0].world * k;
        assert_eq!(&scaled[0].note.world[..3], &w.x_axis.to_array()[..3]);
        assert_eq!(scaled[0].cut_plane, rows[0].cut_plane);
        // the same ids a while later, and the same rows after a seek away and back
        let mut later = Vec::new();
        spawner.frame(4.35, &mut later);
        let later_ids: Vec<u32> = ext_debris_rows(&level, &later, &colors, None, 0, true).iter().map(|r| r.note.id).collect();
        assert_eq!(later_ids, rows.iter().map(|r| r.note.id).collect::<Vec<_>>());
        spawner.frame(5.9, &mut later);
        spawner.frame(4.3, &mut later);
        assert_eq!(ext_debris_rows(&level, &later, &colors, None, 0, true), rows);
        // reducedDebris, then the hidden kinds
        assert!(ext_debris_rows(&level, &states, &colors, None, 0, false).is_empty());
        let notes_hidden = ext_debris_rows(&level, &states, &colors, None, hidden::NOTES, true);
        assert_eq!(notes_hidden.len(), 8);
        assert!(notes_hidden.iter().all(|r| r.note.kind != note_kind::NOTE));
        let chains_hidden = ext_debris_rows(&level, &states, &colors, None, hidden::CHAINS, true);
        assert_eq!(chains_hidden.len(), 4);
        assert!(chains_hidden.iter().all(|r| r.note.kind == note_kind::NOTE));
    }

    /// HideVanilla.debris: per color, the kinds whose halves the module stands in for.
    #[test]
    fn ext_debris_hide_bits() {
        use bsr_ext::vanilla_debris as v;
        use bsr_format::beatmap::ColorType;
        let half = |gameplay, color| DebrisState { note: 0, half: 0, gameplay, color, chroma_color: None, world: Mat4::IDENTITY, cut_plane: Vec4::ZERO, cutout: 0.0, cutout_offset: Vec3::ZERO, cut_point: Vec3::ZERO, cut_normal: Vec3::ZERO };
        let hide = bsr_ext::HideVanilla { debris: [v::NOTE, v::CHAIN_HEAD | v::CHAIN_LINK], ..Default::default() };
        let hidden = |g, c| ext_hides_debris(&hide, &half(g, c));
        assert!(hidden(GameplayType::Normal, ColorType::A));
        assert!(!hidden(GameplayType::BurstSliderHead, ColorType::A) && !hidden(GameplayType::BurstSliderElement, ColorType::A));
        assert!(!hidden(GameplayType::Normal, ColorType::B));
        assert!(hidden(GameplayType::BurstSliderHead, ColorType::B) && hidden(GameplayType::BurstSliderElement, ColorType::B));
        assert!(!hidden(GameplayType::Normal, ColorType::None));
        // the note parts' bits leave the debris alone
        let notes = bsr_ext::HideVanilla { notes: [u16::MAX; 2], bomb: true, ..Default::default() };
        assert!(!ext_hides_debris(&notes, &half(GameplayType::Normal, ColorType::A)));
    }
}
