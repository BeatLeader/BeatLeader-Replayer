//! The light show: basic events (LightSwitchEventEffect, laser spins, rings and the other event effects), color boost,
//! v3 / v4 light color / rotation / translation / float fx event boxes, Chroma and its environment enhancement, driving
//! the environment pack's lights and nodes. [`LightShow::frame`] writes a reused [`LightFrame`], index-aligned with the
//! static [`LightRig`]. Colors are C# gamma space with alpha = brightness; an id nothing set is Color.clear.
//!
//! Seek-pure: every timeline is precomputed at setup, so any song time gives the frame continuous play gives (the
//! TrackLaneRings fixed-step simulation restores checkpoints on seeks).

mod apply;
mod chroma;
pub mod cinema;
mod classic;
mod clock;
mod effects;
mod env;
pub mod environment;
pub use env::EnvTables;
pub use apply::InstancedLight;
mod fire;
mod lasers;
mod motion;
mod rings;
pub mod rng;
pub mod scheme;
mod spawn_rotation;
mod v2;
mod v3;

use std::collections::{BTreeMap, HashMap, HashSet};

use bsr_format::beatmap::Beatmap;
use bsr_format::{BpmTimeline, LoadedMap};
use bsr_pack::Pack;
use glam::{Quat, Vec3};
use serde_json::Value;

use apply::{Applied, Params, RuntimeMix};
use clock::{BoostTimeline, Clock};
use env::{boolv, f32v, i32v, light_id_of, vec3_of, Env};
use scheme::{color_of, with_alpha, Color, ColorScheme, CLEAR};
use v2::{BasicEv, Switch};

pub use scheme::ColorScheme as LightColorScheme;

/// LightWithIdManager.kMaxLightId.
pub const MAX_LIGHT_ID: usize = 550;

fn valid_id(id: i32) -> bool {
    (0..=MAX_LIGHT_ID as i32).contains(&id)
}

/// A local transform in Unity space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Trs {
    pub const IDENTITY: Trs = Trs { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };

    /// `self` (a parent's world transform) composed with a child's local one.
    pub fn then(&self, child: &Trs) -> Trs {
        Trs {
            translation: self.translation + self.rotation * (self.scale * child.translation),
            rotation: self.rotation * child.rotation,
            scale: self.scale * child.scale,
        }
    }

    pub fn is_finite(&self) -> bool {
        self.translation.is_finite() && self.rotation.is_finite() && self.scale.is_finite()
    }
}

impl Default for Trs {
    fn default() -> Trs {
        Trs::IDENTITY
    }
}

/// A node of the environment pack: `instance` 0 = the scene's own node, k >= 1 = the node in the clone
/// `rig.instances[k - 1]` of a template subtree (`node` is the template's pack index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeRef {
    pub instance: u32,
    pub node: u32,
}

impl NodeRef {
    pub fn scene(node: u32) -> NodeRef {
        NodeRef { instance: 0, node }
    }
}

/// A spawned TrackLaneRing: a copy of the prefab subtree rooted at `template`.
#[derive(Clone, Debug, PartialEq)]
pub struct RingInstance {
    /// Index into [`LightRig::ring_managers`]; u32::MAX for a clone that is no ring (Chroma duplicate, chevron).
    pub manager: u32,
    pub index: u32,
    pub template: u32,
    /// The manager node with `_spawnAsChildren`, else None (a scene root).
    pub parent: Option<u32>,
    /// The instance `parent` belongs to (0 = the scene), always an earlier one: the rings of a Chroma duplicate of a
    /// ring manager hang under the copied manager node.
    pub parent_instance: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RingManagerInfo {
    /// The manager's scene node (for a Chroma duplicate: its source's).
    pub node: u32,
    pub id: i32,
    /// 1-based NodeRef instances in ring order.
    pub instances: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitKind {
    /// TubeBloomPrePassLightWithId: TubeBloomPrePassLight.color. Several ids sharing one tube: the most recently set wins.
    Tube,
    /// A TubeBloomPrePassLight without a LightWithId: always its serialized color.
    StaticTube,
    /// InstancedMaterialLightWithId: MaterialPropertyBlockColorSetter.SetColor(`property`) (+ `alpha_property`).
    InstancedMaterial,
    Material,
    /// SpriteLightWithId / SpriteArrayLightWithId: SpriteRenderer.color (8-bit vertex color).
    Sprite,
    FakeGlow,
    /// main.startColor of the node's particle system.
    Particles,
    /// ColorArrayLightWithIds: slot `array_index` of the subtree's `property` vector array, stored linear.
    ColorArray,
    /// MixedLightsColorSetterRuntimeLightWithIds / MaterialLightWithIds: several ids mixed into the subtree's `property`.
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LightUnit {
    /// -1 for a static tube; a Mixed unit's first entry's id.
    pub light_id: i32,
    /// Every id the unit takes colors from (a shared tube's ids, a Mixed unit's entries).
    pub light_ids: Vec<i32>,
    /// The component's node: its own renderer, or its subtree's for color arrays and Mixed units.
    pub target: NodeRef,
    pub kind: UnitKind,
    pub class: String,
    /// None for tubes / sprites.
    pub property: Option<String>,
    pub alpha_property: Option<String>,
    pub array_index: u32,
    /// The exporter's registration key (component PathID).
    pub reg: Option<i64>,
}

/// One place in LightWithIdManager._lights[id].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Unit(u32),
    /// Index into [`LightRig::entries`].
    Entry(u32),
    /// A slot Chroma's LightWithIdRegisterer.ForceUnregister nulled.
    Empty,
}

/// A LightWithIds component's entry (DirectionalLightWithIds, LightmapLightWithIds, MaterialLightWithIds, gradient tint,
/// ...): a light of its own in LightWithIdManager._lights[id] with its own ColorWasSet color, which the component mixes
/// in ProcessNewColorData. Chroma colors the entries one by one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightEntry {
    /// The component's registration key (lighting.json `registration[].reg`, the node's `lightRegs`).
    pub reg: i64,
    /// 0: the scene's component; k: its copy in instance k.
    pub instance: u32,
    /// Index among the component's registered entries.
    pub index: u32,
    /// Chroma's `type` may move it (LightWithIdCustomizer.SetType).
    pub id: i32,
    /// The component's GameObject, when the export links one.
    pub node: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    /// GameObject.SetActive (the subtree).
    GameObject,
    /// The node's own Renderer.enabled.
    Renderer,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toggle {
    pub target: NodeRef,
    pub kind: ToggleKind,
}

/// What a float fx target does with its value (`LightFrame::fx[i]`, a float in `[0]` unless noted).
#[derive(Clone, Debug, PartialEq)]
pub enum FxKind {
    /// AlphaFloatFxGroupEffectTarget: the subtree's material alpha.
    Alpha,
    /// VertexDisplacementFloatFxGroupEffectTarget: _DisplacementAxisMultiplier = (curveX(v) rx, curveY(v) ry, curveZ(v) rz).
    Displace,
    /// FloatMaterialPropertyEffectTarget: clamp(v * granularity, min, max).
    MatFloat,
    /// StepFloatMaterialPropertyEffectTarget: floor(v / stepFactor) * stepSize.
    MatStep,
    /// CombineGroupIdToVector4FloatFxGroupEffectTarget: the whole Vector4 (xyzw).
    MatVec4,
    /// Parametric3SliceSpriteWidthEndFloatFxEffectTarget: _EndWidth = clamp(v * multiplier, min, max).
    WidthEnd,
    /// SpectrogramMultiplierFloatFxEffectTarget: raw v.
    SpecMul,
    /// MoveInDirectionEffect (also in `transforms`).
    Move,
    /// FloatLocalScaleEffect (also in `transforms`).
    Scale,
    /// SwitchGameObjectEffectTarget (also in `active`).
    GoSwitch,
    /// SwitchGameObjectArrayEffectTarget (also in `active`).
    GoSwitchArray,
    /// FloatSDFPointScaleEffect: sqrtRadius = clamp(v, min, max).
    SdfRadius,
    /// FloatTextureProcessor3D*EffectTarget: lerp(min, max, (v + 1) / 2).
    TextureProcessor(String),
    Other(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct FxTarget {
    pub target: NodeRef,
    pub kind: FxKind,
    pub property: Option<String>,
    pub group_id: i32,
    pub element_id: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TexSwitch {
    pub target: NodeRef,
    pub property: String,
    /// The exporter's sidecar texture file names, per switch value.
    pub textures: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DirLight {
    /// lighting.json `directionalLights[].index`.
    pub index: i32,
    pub target: NodeRef,
    pub radius: f32,
}

/// One LightManager slot; position and -forward come from `rig.dir_lights[light].target`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirSlot {
    /// Index into rig.dir_lights; -1 = an empty slot (color 0, radius 100).
    pub light: i32,
    /// (color * intensity).linear.
    pub color: [f32; 3],
    pub radius: f32,
}

/// The static description of what [`LightFrame`] holds.
#[derive(Clone, Debug, Default)]
pub struct LightRig {
    pub instances: Vec<RingInstance>,
    pub ring_managers: Vec<RingManagerInfo>,
    pub units: Vec<LightUnit>,
    /// Per light id, its units in registration order: ring clones first (TrackLaneRingsManager.Start spawns them before
    /// the scene's lights register), then the scene's lights by lighting.json `registration`, then the rest.
    pub id_units: Vec<Vec<u32>>,
    /// Per light id, LightWithIdManager._lights[id] in registration order: Chroma's lightID index base (game-verified:
    /// billie's LightIDTable indices land on its tubes).
    pub id_slots: Vec<Vec<Slot>>,
    pub entries: Vec<LightEntry>,
    /// (unit, the unit holding its slot): one light component the exporter tagged on several renderer nodes registers
    /// once; the others receive the slot's color.
    pub shared: Vec<(u32, u32)>,
    pub transforms: Vec<NodeRef>,
    /// What the frame's transforms replace.
    pub transform_rest: Vec<Trs>,
    pub toggles: Vec<Toggle>,
    pub fx: Vec<FxTarget>,
    pub tex_switches: Vec<TexSwitch>,
    pub dir_lights: Vec<DirLight>,
    /// Chroma's GeometryFactory objects; their per-frame poses are `LightFrame::geometry`.
    pub geometry: Vec<environment::Geometry>,
    /// MaterialsManager's materials (`Geometry::material_index`); animated colors in `LightFrame::material_colors`.
    pub geometry_materials: Vec<environment::GeometryMaterial>,
    /// Per geometry object, the unit of its light preset's TubeBloomPrePassLightWithId.
    pub geometry_units: Vec<Option<u32>>,
    /// The light ids [`light_layers`] averages per layer; None: every light.
    pub light_layer_ids: Option<[Vec<i32>; 4]>,
}

/// ReeSabers' EnvironmentMapManager (its host's Baked reflections): the light ids each of the environment map's four
/// layers averages. A LightColorGroupEffectManager's groups (v3) go to the layers in turn, each group not ignored by the
/// manager adding its first, middle and last light; else the first LightSwitchEventEffect of event types 1 to 4; else
/// None, every light (GlobalAggregate).
fn light_layer_ids(groups: &[v3::GroupDef], switches: &[Value]) -> Option<[Vec<i32>; 4]> {
    let mut layers: [Vec<i32>; 4] = Default::default();
    if !groups.is_empty() {
        let mut n = 0;
        for g in groups.iter().filter(|g| !g.ignore_effect_manager && g.count > 0) {
            let layer = &mut layers[n % 4];
            n += 1;
            layer.push(g.start_light_id);
            if g.count > 2 {
                layer.push(g.start_light_id + g.count / 2);
            }
            if g.count > 1 {
                layer.push(g.start_light_id + g.count - 1);
            }
        }
        return Some(layers);
    }
    if switches.is_empty() {
        return None;
    }
    for (k, layer) in layers.iter_mut().enumerate() {
        if let Some(sw) = switches.iter().find(|s| i32v(&s["eventType"], -1) == k as i32 + 1) {
            layer.push(i32v(&sw["lightsId"], -1));
        }
    }
    Some(layers)
}

/// The four layer colors of [`light_layer_ids`] this frame: each layer's lights averaged, rgb premultiplied by alpha (a
/// 0); without layers, the average of every light with any color, in all four.
pub fn light_layers(rig: &LightRig, frame: &LightFrame) -> [[f32; 4]; 4] {
    let premultiplied = |id: i32| {
        let c = usize::try_from(id).ok().and_then(|i| frame.id_colors.get(i)).copied().unwrap_or([0.0; 4]);
        [c[0] * c[3], c[1] * c[3], c[2] * c[3], 0.0]
    };
    let average = |ids: &mut dyn Iterator<Item = [f32; 4]>| {
        let (mut sum, mut n) = ([0.0f32; 4], 0);
        for c in ids {
            for k in 0..4 {
                sum[k] += c[k];
            }
            n += 1;
        }
        if n == 0 {
            [0.0; 4]
        } else {
            sum.map(|s| s / n as f32)
        }
    };
    match &rig.light_layer_ids {
        Some(layers) => std::array::from_fn(|k| average(&mut layers[k].iter().map(|&id| premultiplied(id)))),
        None => [average(&mut (0..=MAX_LIGHT_ID as i32).map(premultiplied).filter(|c| c[0] * c[0] + c[1] * c[1] + c[2] * c[2] > 0.0)); 4],
    }
}

/// `NodeRef::instance` of a Chroma geometry object's light unit (`node` = its index in `LightRig::geometry`).
pub const GEOMETRY_INSTANCE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UnitFrame {
    pub color: [f32; 4],
    pub visible: bool,
}

/// The light show at one song time. Reused: the vectors keep the rig's sizes after the first frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightFrame {
    pub song_time: f32,
    pub boost: bool,
    /// LightWithIdManager._colors (0..=MAX_LIGHT_ID); `id_set` = HasValue.
    pub id_colors: Vec<[f32; 4]>,
    pub id_set: Vec<bool>,
    /// The song time each id's color was last set; -inf for the scene start.
    pub id_changed_at: Vec<f32>,
    /// The color each unit received (before its class's ColorWasSet math).
    pub unit_raw: Vec<[f32; 4]>,
    /// The color each LightWithIds entry last received, which its component mixes.
    pub entry_raw: Vec<[f32; 4]>,
    pub units: Vec<UnitFrame>,
    /// Local TRS replacing each driven node's (a ring clone's root: relative to the manager or the scene).
    pub transforms: Vec<Trs>,
    pub active: Vec<bool>,
    pub fx: Vec<[f32; 4]>,
    pub tex_index: Vec<i32>,
    /// LightManager's five slots.
    pub dir_lights: [DirSlot; 5],
    /// _LightProbeLightBakeIdA..F / _LightmapLightBakeIdA..F, already linear (Shader.SetGlobalColor stores them as given).
    pub probe_bake_ids: [[f32; 4]; 6],
    pub lightmap_bake_ids: [[f32; 4]; 6],
    /// BloomPrePassBackgroundColorsGradient.tintColor (gamma rgb); None = the gradient keeps its serialized tint.
    pub background_tint: Option<[f32; 3]>,
    /// Chroma geometry objects' world TRS (track-driven ones after [`LightShow::frame_tracks`]).
    pub geometry: Vec<Trs>,
    /// Cinema's screens (world TRS, active), the mod's own first, when Chroma's environment enhancement found the
    /// screen ([`environment::THEATER_INSTANCE`]); empty otherwise (the page places the screen).
    pub cinema_screens: Vec<(Trs, bool)>,
    /// Per `LightRig::geometry_materials`: MaterialColorAnimator's Material.color (gamma rgba); None = its own color.
    pub material_colors: Vec<Option<[f32; 4]>>,
    pub fog: environment::EnvFog,
    /// (tube unit, _colorAlphaMultiplier, bloomFogIntensityMultiplier) of the tubes Chroma changes, sorted by unit; None
    /// = the tube's own value.
    pub tube_multipliers: Vec<(u32, Option<f32>, Option<f32>)>,
    /// EnvironmentSpawnRotation's angle (degrees, game sign); the notes' global `_SpawnRotation` is
    /// Matrix4x4.Rotate(Euler(0, -spawn_rotation, 0)).
    pub spawn_rotation: f32,
    /// TextureProcessor3D's `_LookupTexture3D` (rgba = channels A-D per cell, x fastest, then y, then z).
    pub motion_lookup: Vec<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub struct LightOptions {
    /// The loaded environment is the map's own (the game's !usingOverrideEnvironment): gates the beatmap's color scheme.
    pub map_environment: bool,
    /// The frame song times the frame-quantized effects run on; None = the replay's recorded frames.
    pub frame_times: Option<Vec<f32>>,
    /// pcref `?fixedRandom=p`: every IRandom draw answers p, else the stand-in streams.
    pub fixed_random: Option<f32>,
    /// The song's real-time scale (song speed modifiers, practice speed): FixedUpdate runs on real time.
    pub time_scale: f32,
    /// A pcref run's own fixed steps for the TrackLaneRings simulation. None = the song-time grid (the steps' phase is
    /// per session).
    pub fixed_steps: Option<FixedSteps>,
    /// pcref: (frame song time, TimeHelper.Time) at the run's freeze dumps; FloatingTransformEffect's clock counts from
    /// the app start. Elsewhere the clock is song time / timeScale.
    pub time_helper: Vec<(f32, f64)>,
    /// pcref: the capture times the harness froze the song at. A frozen frame changes no track value, so Heck's
    /// TransformControllers stop writing while an enabled LightPairRotationEventEffect still writes every frame: at a
    /// capture's crossing frame a pair side under a track rotation keeps the effect's rotation.
    pub freezes: Vec<f32>,
    /// The viewer's color scheme override; None = the map's resolved scheme.
    pub scheme_override: Option<scheme::SchemeOverride>,
    /// The quality settings GraphicSettingsConditionalActivators read at Start (the PC preset by default).
    pub quality: GraphicsQuality,
    /// Cinema's environment modifications for a playing video.
    pub cinema: Option<cinema::CinemaEnv>,
    /// Chroma's player settings (Disable Chroma Events, Disable Environment Enhancements); the default is the mod's.
    pub chroma: crate::ChromaSettings,
}

impl Default for LightOptions {
    fn default() -> LightOptions {
        LightOptions {
            map_environment: true,
            frame_times: None,
            fixed_random: None,
            time_scale: 1.0,
            fixed_steps: None,
            time_helper: Vec::new(),
            freezes: Vec::new(),
            scheme_override: None,
            quality: GraphicsQuality::default(),
            cinema: None,
            chroma: crate::ChromaSettings::default(),
        }
    }
}

/// The quality flags an environment's activators read: QualitySettings `smokeGraphics` and `screenDisplacementEffects`
/// (GraphicSettingsConditionalActivator; depthTexture = either) and MainEffectContainer.PostProcessEnabled
/// (ConditionalActivation). SettingPresets.kStandalone has all three on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsQuality {
    pub smoke: bool,
    pub screen_displacement: bool,
    pub post_process: bool,
}

impl Default for GraphicsQuality {
    fn default() -> GraphicsQuality {
        GraphicsQuality { smoke: true, screen_displacement: true, post_process: true }
    }
}

/// One LightColorBeatmapEventData of a FireEffect element (extend events already carry the previous event's data:
/// LightColorBeatmapEventDataProcessor.CopyColorDataFrom).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireColorEvent {
    pub time: f32,
    /// EnvironmentColorType: 0 = Color0, 1 = Color1, 2 = White.
    pub color: u32,
    /// With the box's distribution applied.
    pub brightness: f32,
    /// The easing into this event (EaseType as `ConvertEaseType` maps it), -1 = none.
    pub ease: i32,
    pub strobe_frequency: i32,
    pub strobe_brightness: f32,
    pub strobe_fade: bool,
}

/// The FixedUpdates of a pcref game run. FixedUpdate runs on real time, so which song-time interval each step closes
/// (and so which ring events share a step and read the same stale GetFirstRingDestinationRotationAngle) is a property
/// of the run, not of the song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FixedSteps {
    /// The run's Time.fixedDeltaTime (0.0199999921 in the harness).
    pub dt: f32,
    /// Per FixedUpdate, the song time the beatmap callbacks had reached (the previous frame's: FixedUpdate runs before
    /// the frame's callbacks); -inf before the song. A frame at song time t has run the cuts < t.
    pub cuts: Vec<f32>,
    /// (frame song time, TimeHelper.InterpolationFactor) at the run's freeze dumps; the rings' LateUpdate blend there.
    /// Elsewhere 1.
    pub interp: Vec<(f32, f32)>,
}

impl FixedSteps {
    /// From a pcref gameclock.json (`fixedDeltaTime`, `cuts` with null = before the song). None without cuts.
    pub fn from_gameclock(v: &Value) -> Option<FixedSteps> {
        let cuts: Vec<f32> = v["cuts"].as_array()?.iter().map(|c| c.as_f64().map_or(f32::NEG_INFINITY, |x| x as f32)).collect();
        if cuts.is_empty() {
            return None;
        }
        Some(FixedSteps { dt: v["fixedDeltaTime"].as_f64().map_or(rings::FIXED_DT, |x| x as f32), cuts, interp: Vec::new() })
    }

    /// The InterpolationFactor dumped for the frame at `t` (within 1 ms).
    pub(crate) fn interp_at(&self, t: f32) -> Option<f32> {
        self.interp.iter().find(|(ft, _)| (ft - t).abs() < 1e-3).map(|x| x.1)
    }
}

struct UnitRt {
    params: Params,
    /// Tube: the shared tube's ids; Mixed: the entries' ids.
    ids: Vec<i32>,
    /// Mixed: each entry's registered LightWithIds entry; None = never registered, read through its id's color.
    entries: Vec<Option<u32>>,
}

enum Op {
    /// TrackLaneRing.LateUpdateRing (the whole TRS).
    Ring { system: usize, ring: usize },
    Laser { spin: usize, start: Quat },
    SmoothStep { effect: usize, index: f32, rest: Vec3 },
    Movement { effect: usize, rest: Vec3 },
    SinMove { effect: usize },
    /// FlyingGameHUDRotation.LateUpdate: world eulerAngles = (0, yaw, 0).
    Hud { k: usize, parent_inv: Quat },
    /// LightRotationGroupEffect.SetRotation: localRotation = AngleAxis(mirrored ? -r : r, axis).
    V3Rot { timeline: Option<usize>, axis: Vec3, mirror: bool, cursor: usize, first: bool },
    /// LightTranslationGroupEffect.SetTranslation: the axes not driven are 0.
    V3Trans { axes: Vec<TransAxis> },
    FxMove { fx: usize, dir: Vec3, scale: f32, rest: Vec3 },
    FxScale { fx: usize, min: f32, max: f32, base: Vec3 },
    /// TransformSpectrogram.Update: base (the rest with the axis zeroed) + dir · Lerp(min, max, ProcessedSamples[band]).
    Spectrum { band: usize, dir: Vec3, base: Vec3, min: f32, max: f32 },
    /// FloatingTransformEffect: rest + localRotation · (per axis sin((phase + TimeHelper.Time) · freq) · amp) · mult.
    Float { phase: [f32; 3], amp: [f32; 3], freq: [f32; 3], mult: Vec3, rest: Vec3 },
    /// The classic environment's twister ring: rest · AngleAxis(factor · twist, z).
    Twister { factor: f32 },
}

/// (axis, timeline, translation limits, distribution limits, mirrored, cursor).
type TransAxis = (usize, Option<usize>, [f32; 2], [f32; 2], bool, usize);

/// A DirectionalLightWithIds: its mix, entries (id, intensity, registered entry), _setIntensityOnly and _defaultColor.
type DirDriven = (RuntimeMix, Vec<(i32, f32, Option<u32>)>, bool, Color);

pub type UnitHook<'a> = &'a mut dyn FnMut(&LightRig, &mut LightFrame);

struct Driven {
    ops: Vec<Op>,
}

enum ToggleOp {
    Int { list: usize, default: i32, ignore_on_fail: bool, values: Vec<i32> },
    Boost { activate_on_boost: bool },
    Renderer { list: usize, activate_on: bool, initial_on: bool },
    FxGo { fx: usize, on0: bool },
    FxGoArray { fx: usize, idx: usize, thresholds: Vec<f32> },
    /// Set at the start (Chroma's DelayedStart, quality activators).
    Fixed { on: bool },
    /// A spawn-rotation chevron, active while its direction is.
    Chevron { dir: u32 },
}

impl ToggleOp {
    /// The fx switches from their float value: Mathf.Approximately(v, 0) shows the on0 side; an array activates the
    /// highest entry with threshold <= v. None for the other toggles.
    fn fx_active(&self, value: impl Fn(usize) -> f32) -> Option<bool> {
        match self {
            ToggleOp::FxGo { fx, on0 } => Some((value(*fx).abs() < 1e-6) == *on0),
            ToggleOp::FxGoArray { fx, idx, thresholds } => {
                let v = value(*fx);
                Some(thresholds.iter().rposition(|&th| v >= th) == Some(*idx))
            }
            _ => None,
        }
    }
}

struct FxRt {
    timeline: Option<usize>,
    cursor: usize,
    calc: FxCalc,
}

enum FxCalc {
    Raw,
    Displace { ranges: [f32; 3], curves: [Vec<[f32; 4]>; 3] },
    Clamp { mul: f32, min: f32, max: f32 },
    Step { factor: f32, size: f32 },
    Vec4 { component: usize, state: usize },
    Bounds { min: f32, max: f32 },
    /// lerp(min, max, (v + 1) / 2).
    Remap { min: f32, max: f32 },
}

struct DirRt {
    color: Color,
    intensity: f32,
    driven: Option<DirDriven>,
}

/// LightmapLightWithIds / LightmapLightsWithIds; `regs`: each entry's registered LightWithIds entry (None: the id's
/// color).
enum BakeRt {
    Single { bake_id: usize, mix_type: i32, intensity: f32, probe_intensity: f32, entries: Vec<(i32, f32, f32)>, regs: Vec<Option<u32>> },
    Normalized { max_total: f32, entries: Vec<(i32, usize, f32, f32)>, regs: Vec<Option<u32>> },
}

struct TintRt {
    node: Option<u32>,
    enabled: bool,
    reg: Option<i64>,
    ids: Vec<(i32, f32)>,
    /// Per entry of `ids`: its registered LightWithIds entry (None: the id's color).
    entries: Vec<Option<u32>>,
    mix: RuntimeMix,
    direct: bool,
    use_grayscale: bool,
    grayscale_factor: f32,
}

/// The light show of one played difficulty in one environment.
pub struct LightShow {
    /// BasicSpectrogramData.ProcessedSamples for the next frame; zeros at Awake.
    spectrum: [f32; 64],
    rig: LightRig,
    scheme: ColorScheme,
    clock: Clock,
    boost: BoostTimeline,
    switches: Vec<Switch>,
    /// Chroma maps: ChromaLightSwitchEventEffect in place of every LightSwitchEventEffect (`switches` is empty).
    chroma: Vec<chroma::ChromaSwitch>,
    /// Scratch: per unit, the (changed_at, callback order, written) of this frame's Chroma color.
    chroma_set: Vec<(f32, u32, bool)>,
    /// Per unit: inactive since DelayedStart, so unregistered: it keeps its registration color.
    chroma_frozen: Vec<bool>,
    /// The same per `LightRig::entries`.
    entry_frozen: Vec<bool>,
    env_tracks: environment::EnvTracks,
    env_components: environment::EnvComponents,
    geometry: Vec<environment::Geometry>,
    env_objects: Vec<environment::EnvObject>,
    env_errors: Vec<String>,
    cinema: Option<cinema::Applied>,
    /// `LightFrame::cinema_screens` before the tracks.
    cinema_screens: Vec<(Trs, bool)>,
    startup: Vec<(usize, Color)>,
    colors: Vec<v3::ColorTimeline>,
    color_cursors: Vec<usize>,
    rot_timelines: Vec<Vec<v3::RotEv>>,
    trans_timelines: Vec<Vec<v3::TransEv>>,
    fx_timelines: Vec<Vec<v3::FxEv>>,
    units: Vec<UnitRt>,
    driven: Vec<Driven>,
    rings: Vec<rings::RingSystem>,
    ring_out: Vec<Vec<Trs>>,
    /// Per ring system, each ring's interpolated (rotZ, posZ) of the last frame (TrackLaneRingOffset under a track).
    ring_raw: Vec<Vec<(f32, f32)>>,
    time_helper: Vec<(f32, f64)>,
    fire_events: Vec<(i32, Vec<FireColorEvent>)>,
    fires: Vec<fire::FireRt>,
    spins: Vec<lasers::Spin>,
    smooth: Vec<effects::SmoothStep>,
    moves: Vec<effects::Movement>,
    sins: Vec<effects::SinMove>,
    twister: Option<classic::Twister>,
    /// The inputs of the frame-timeline-dependent effects, rebuilt by [`LightShow::extend_frames`].
    clocked: Clocked,
    /// Event lists by type (legacy RGB values excluded), indexed by ToggleOp / tex switch.
    lists: Vec<Vec<BasicEv>>,
    smooth_lists: Vec<usize>,
    toggle_ops: Vec<ToggleOp>,
    fx_rt: Vec<FxRt>,
    vec4_states: Vec<[f32; 4]>,
    vec4_defaults: Vec<[f32; 4]>,
    tex_ops: Vec<(usize, i32, Vec<i32>)>,
    dir_rt: Vec<DirRt>,
    /// (from time, active dir lights in DirectionalLight.lights order) after each activity change.
    dir_order: Vec<(f32, Vec<u32>)>,
    bakes: Vec<BakeRt>,
    /// CopyPosition: (follower's transform target, follower node, source node), in scene order.
    copies: Vec<(usize, u32, u32)>,
    /// Per scene node, its transform target (u32::MAX: none), parent and rest pose.
    driven_of_node: Vec<u32>,
    parents: Vec<Option<u32>>,
    scene_rest: Vec<Trs>,
    tints: Vec<TintRt>,
    tint_active: Vec<(f32, Option<usize>)>,
    /// Scratch: per id, the callback order and processing sequence of this frame's set (shared-tube ties).
    id_ord: Vec<u32>,
    id_seq: Vec<u32>,
    smooth_scratch: Vec<Option<Vec3>>,
    bake_scratch: Vec<(Color, f32, f32)>,
    spawn_setup: SpawnSetup,
    /// 90 / 360 levels: EnvironmentSpawnRotation and the FlyingGameHUDRotations.
    lane: Option<spawn_rotation::LaneRotation>,
    chevrons: Option<ChevronRt>,
    time_scale: f32,
    motion: Option<motion::MotionPresetsRt>,
    /// pcref: each capture's crossing frame, and the (transform, laser spin) of every pair side under a track.
    freeze_frames: Vec<f32>,
    freeze_spins: Vec<(usize, usize)>,
}

/// The environment's lane-rotation components.
#[derive(Default)]
struct SpawnSetup {
    /// FlyingGameHUDRotation: (node, _smooth, the parent's world rotation at rest).
    huds: Vec<(u32, f32, Quat)>,
    /// EnvironmentSpawnRotation (aheadTime, smooth).
    env: Option<(f32, f32)>,
    chevron: Option<ChevronSetup>,
}

/// The SpawnRotationChevron prefab and its manager's fields.
struct ChevronSetup {
    template: u32,
    id: i32,
    rest: Trs,
    /// Its TubeBloomPrePassLights: (node, exporter reg).
    tubes: Vec<(u32, Option<i64>)>,
    params: spawn_rotation::ChevronParams,
}

/// The chevrons bound into the rig: one clone per direction.
struct ChevronRt {
    id: i32,
    objects: Vec<(f32, f32, i32)>,
    dirs: Vec<i32>,
    movement: crate::movement::MovementModel,
    params: spawn_rotation::ChevronParams,
    /// Per direction: its clone's tube units.
    units: Vec<Vec<u32>>,
    data: spawn_rotation::Chevrons,
}

enum SpinRecipe {
    Single { tag: lasers::LaserTag, events: Vec<BasicEv> },
    /// `z`: a ring clone's pair reading its z (ring system, ring, the effect's z below the ring root).
    Pair { tag: lasers::LaserTag, types: Vec<i32>, lists: Vec<(i32, Vec<BasicEv>)>, z: Option<(usize, usize, f32)> },
}

struct SinRecipe {
    tag: Value,
    evs: Vec<BasicEv>,
    sws: Vec<BasicEv>,
    rest: Vec3,
}

struct ChromaRecipe {
    sw: Value,
    pal: chroma::Palette,
    list: Vec<chroma::ChromaEv>,
    units: Vec<(Option<i64>, Option<i64>)>,
    table: Option<BTreeMap<i64, i64>>,
}

/// A [`LightShow::extend_frames`] under way in steps: the new clock and the effects built on it so far.
pub struct ExtendJob {
    clock: Clock,
    spins: Vec<lasers::Spin>,
    sins: Vec<effects::SinMove>,
    chroma: Vec<chroma::ChromaSwitch>,
    chevrons: Option<spawn_rotation::Chevrons>,
    done: bool,
}

#[derive(Default)]
struct Clocked {
    /// The frame times came from the options: appended replay frames do not replace them.
    fixed: bool,
    fixed_random: Option<f32>,
    chroma_data: Option<chroma::EventDataMap>,
    spins: Vec<SpinRecipe>,
    sins: Vec<SinRecipe>,
    chroma: Vec<ChromaRecipe>,
    ring_hist: HashMap<usize, (usize, Vec<f32>)>,
}

impl Clocked {
    fn spin(&self, k: usize, clock: &Clock, rings: &[rings::RingSystem]) -> lasers::Spin {
        let data = self.chroma_data.as_ref();
        match &self.spins[k] {
            SpinRecipe::Single { tag, events } => lasers::Spin::single(tag, events, clock, self.fixed_random, data),
            SpinRecipe::Pair { tag, types, lists, z } => {
                let events_of = |ty: i32| lists.iter().find(|l| l.0 == ty).map_or(Vec::new(), |l| l.1.clone());
                match z {
                    Some((sys, ring, dz)) => {
                        let hist = &self.ring_hist[sys];
                        let sys_ref = &rings[*sys];
                        let z_at = move |t: f32| sys_ref.pos_z_at(hist, *ring, clock.frame_before(t)) + dz;
                        lasers::Spin::pair(tag, types, &events_of, clock, self.fixed_random, Some(&z_at), data)
                    }
                    None => lasers::Spin::pair(tag, types, &events_of, clock, self.fixed_random, None, data),
                }
            }
        }
    }

    fn sin(&self, k: usize, clock: &Clock) -> effects::SinMove {
        let r = &self.sins[k];
        effects::SinMove::new(&r.tag, &r.evs, &r.sws, clock, self.fixed_random, r.rest)
    }

    fn chroma_switch(&self, k: usize, boost: &BoostTimeline, clock: &Clock) -> chroma::ChromaSwitch {
        let r = &self.chroma[k];
        chroma::ChromaSwitch::new(&r.sw, r.pal, r.list.clone(), boost, clock, &r.units, r.table.as_ref())
    }
}

/// The time-sorted basic events: (all of a type, the type without legacy packed-RGB values).
fn basic_lists(map: &Beatmap, timeline: &BpmTimeline) -> (HashMap<i32, Vec<BasicEv>>, HashMap<i32, Vec<BasicEv>>) {
    let mut idx: Vec<(f32, usize)> = map.basic_events.iter().enumerate().map(|(i, e)| (timeline.beat_to_time(e.beat), i)).collect();
    // Callback order: BeatmapData keeps events time-sorted with equal times in insertion (file) order.
    idx.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut all: HashMap<i32, Vec<BasicEv>> = HashMap::new();
    let mut plain: HashMap<i32, Vec<BasicEv>> = HashMap::new();
    for (ord, &(t, i)) in idx.iter().enumerate() {
        let e = &map.basic_events[i];
        let ev = BasicEv { t, value: e.value, fv: e.float_value, ord: ord as u32 };
        all.entry(e.event_type).or_default().push(ev);
        // Chroma's legacy packed-RGB values (>= 2e9) stay light-switch events (no value case matches, and they break
        // the next-same-type chain of fades), but no other effect sees them.
        if e.value < 2_000_000_000 {
            plain.entry(e.event_type).or_default().push(ev);
        }
    }
    (all, plain)
}

/// The map's values in a vector and each key's index in it.
fn indexed<K: std::hash::Hash + Eq, V>(map: HashMap<K, V>) -> (Vec<V>, HashMap<K, usize>) {
    let mut values = Vec::with_capacity(map.len());
    let mut index = HashMap::with_capacity(map.len());
    for (k, v) in map {
        index.insert(k, values.len());
        values.push(v);
    }
    (values, index)
}

/// Unity AnimationCurve evaluation (cubic Hermite between keyframes, clamped outside), rows [time, value, inSlope,
/// outSlope]; identity without a curve.
fn eval_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    if keys.is_empty() {
        return t;
    }
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 0;
    while i < keys.len() - 2 && t > keys[i + 1][0] {
        i += 1;
    }
    let (k0, k1) = (keys[i], keys[i + 1]);
    let dt = (k1[0] - k0[0]) as f64;
    let u = (t - k0[0]) as f64 / dt;
    let (m0, m1) = (k0[3] as f64 * dt, k1[2] as f64 * dt);
    let (u2, u3) = (u * u, u * u * u);
    ((2.0 * u3 - 3.0 * u2 + 1.0) * k0[1] as f64 + (u3 - 2.0 * u2 + u) * m0 + (-2.0 * u3 + 3.0 * u2) * k1[1] as f64 + (u3 - u2) * m1) as f32
}

fn curve_of(v: &Value) -> Vec<[f32; 4]> {
    v.as_array().map_or(Vec::new(), |a| {
        a.iter().filter_map(|k| {
            let k = k.as_array()?;
            Some([k.first()?.as_f64()? as f32, k.get(1)?.as_f64()? as f32, k.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32, k.get(3).and_then(Value::as_f64).unwrap_or(0.0) as f32])
        })
        .collect()
    })
}

struct Builder<'a, 'p> {
    env: &'a Env<'p>,
    rig: LightRig,
    driven: Vec<Driven>,
    driven_of: HashMap<NodeRef, usize>,
    toggle_of: HashMap<(NodeRef, bool), usize>,
    toggle_ops: Vec<ToggleOp>,
    /// Chroma environment enhancement's TransformData poses.
    rest_override: HashMap<NodeRef, Trs>,
}

impl<'a, 'p> Builder<'a, 'p> {
    fn rest_of(&self, r: NodeRef) -> Trs {
        self.rest_override.get(&r).copied().unwrap_or(self.env.nodes[r.node as usize].rest)
    }

    fn driven(&mut self, r: NodeRef, rest: Trs) -> usize {
        if let Some(&i) = self.driven_of.get(&r) {
            return i;
        }
        let i = self.rig.transforms.len();
        self.rig.transforms.push(r);
        self.rig.transform_rest.push(rest);
        self.driven.push(Driven { ops: Vec::new() });
        self.driven_of.insert(r, i);
        i
    }

    fn op(&mut self, r: NodeRef, op: Op) {
        let rest = self.rest_of(r);
        let i = self.driven(r, rest);
        self.driven[i].ops.push(op);
    }

    fn toggle(&mut self, r: NodeRef, kind: ToggleKind, op: ToggleOp) -> usize {
        let key = (r, kind == ToggleKind::Renderer);
        let i = self.rig.toggles.len();
        self.rig.toggles.push(Toggle { target: r, kind });
        self.toggle_ops.push(op);
        self.toggle_of.insert(key, i);
        i
    }
}

fn unit_params(env: &Env, node: u32, m: &Value) -> Option<(UnitKind, Params)> {
    let class = m["class"].as_str().unwrap_or("");
    let prop = m["colorProperty"].as_str().unwrap_or("_Color");
    Some(match class {
        "TubeBloomPrePassLightWithId" => {
            let own = color_of(&m["color"]).map_or(1.0, |c| c[3]);
            (UnitKind::Tube, Params::Tube { set_color_only: boolv(&m["setColorOnly"], false), own_alpha: own })
        }
        "InstancedMaterialLightWithId" => (UnitKind::InstancedMaterial, Params::instanced(m)),
        "SpriteLightWithId" | "SpriteArrayLightWithId" => {
            let a = authored_color(env, node, "_Color")[3];
            (UnitKind::Sprite, Params::sprite(m, a))
        }
        "RectangleFakeGlowLightWithId" => (
            UnitKind::FakeGlow,
            Params::FakeGlow { alpha_mul: f32v(&m["alphaMul"], 1.0), min_alpha: m["minAlpha"].as_f64().map(|x| x as f32) },
        ),
        "ParticleSystemLightWithId" | "ParticleSystemLightWithIds" => (
            UnitKind::Particles,
            Params::Particles {
                set_color_only: boolv(&m["setColorOnly"], false),
                start_alpha: 1.0,
                min_alpha: f32v(&m["minAlpha"], 0.0),
                intensity: f32v(&m["intensity"], 1.0),
            },
        ),
        "NoteCutFloorLightStreakTileEffectSpawnerLightWithId" => return None,
        // MaterialLightWithId and any other renderer light
        _ => (UnitKind::Material, Params::material(m, authored_color(env, node, prop))),
    })
}

/// One lighting.json `registration` entry, in LightWithIdManager registration order.
struct RegEntry {
    reg: i64,
    cls: String,
    ids: Vec<i32>,
}

/// lighting.json `registration` without the `...GroupEntry` components (plain MonoBehaviours whose class name says
/// `WithIds` but which never register).
fn registration_entries(lighting: &Value) -> Vec<RegEntry> {
    lighting["registration"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let cls = r["cls"].as_str().unwrap_or("").to_owned();
            if cls.ends_with("GroupEntry") {
                return None;
            }
            let ids = r["ids"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_i64()).map(|x| x as i32).collect());
            Some(RegEntry { reg: r["reg"].as_i64()?, cls, ids })
        })
        .collect()
}

/// (instance, component reg) -> per entry index of the component, its [`LightRig::entries`] record.
type EntryMap = HashMap<(u32, i64), Vec<Option<u32>>>;

/// The registered entries of the `n` entries of a LightWithIds consumer (Mixed unit, DirectionalLightWithIds,
/// LightmapLightWithIds, gradient tint), by entry index (both lists drop the -1 ids).
fn consumer_entries(map: &EntryMap, instance: u32, reg: Option<i64>, n: usize) -> Vec<Option<u32>> {
    let list = reg.and_then(|r| map.get(&(instance, r)));
    (0..n).map(|j| list.and_then(|l| l.get(j).copied().flatten())).collect()
}

/// [`LightRig::id_slots`] at the scene start: every registration entry per id (a unit where the rig has one for that
/// component and id, else a LightWithIds entry), then the ring clones' lights (game-verified: the scene's
/// registrations precede the clones TrackLaneRingsManager.Start spawns), then the scene units without a registration
/// entry. Returns the entries by component.
fn registered_slots(rig: &mut LightRig, registration: &[RegEntry], reg_node: &HashMap<i64, u32>, env: &Env) -> EntryMap {
    let mut slots: Vec<Vec<Slot>> = vec![Vec::new(); MAX_LIGHT_ID + 1];
    let mut entries: Vec<LightEntry> = Vec::new();
    let mut map: EntryMap = HashMap::new();
    let mut shared: Vec<(u32, u32)> = Vec::new();
    let mut placed = vec![Vec::<i32>::new(); rig.units.len()];
    let mut by_reg: HashMap<i64, Vec<u32>> = HashMap::new();
    for (u, unit) in rig.units.iter().enumerate() {
        if let Some(r) = unit.reg.filter(|_| unit.target.instance == 0) {
            by_reg.entry(r).or_default().push(u as u32);
        }
    }
    for r in registration {
        for (k, &id) in r.ids.iter().enumerate() {
            if !valid_id(id) {
                continue;
            }
            let unit = by_reg.get(&r.reg).and_then(|us| us.iter().copied().find(|&u| rig.units[u as usize].light_ids.contains(&id) && !placed[u as usize].contains(&id)));
            match unit {
                // Mixed units read their entries (LightWithIds)
                Some(u) if rig.units[u as usize].kind != UnitKind::Mixed => {
                    slots[id as usize].push(Slot::Unit(u));
                    placed[u as usize].push(id);
                    // the component's other renderer nodes: the same light
                    for &u2 in &by_reg[&r.reg] {
                        let o = &rig.units[u2 as usize];
                        if u2 != u && o.kind != UnitKind::Mixed && o.light_ids == [id] && rig.units[u as usize].light_ids.len() == 1 && !placed[u2 as usize].contains(&id) {
                            placed[u2 as usize].push(id);
                            shared.push((u2, u));
                        }
                    }
                }
                _ => {
                    let e = entries.len() as u32;
                    entries.push(LightEntry { reg: r.reg, instance: 0, index: k as u32, id, node: reg_node.get(&r.reg).copied() });
                    let list = map.entry((0, r.reg)).or_insert_with(|| vec![None; r.ids.len()]);
                    list[k] = Some(e);
                    slots[id as usize].push(Slot::Entry(e));
                }
            }
        }
    }
    // (instance, reg, id) -> the unit holding the slot
    let mut first: HashMap<(u32, i64, i32), u32> = HashMap::new();
    let mut rest = |ring: bool, slots: &mut Vec<Vec<Slot>>, placed: &mut Vec<Vec<i32>>, shared: &mut Vec<(u32, u32)>| {
        for (u, unit) in rig.units.iter().enumerate() {
            let is_ring = unit.target.instance != 0 && rig.instances[unit.target.instance as usize - 1].manager != u32::MAX;
            if unit.kind == UnitKind::Mixed || is_ring != ring || (!ring && unit.target.instance != 0) {
                continue;
            }
            // (a light a quality activator deactivated never registers)
            if !ring && env.activator_off_at(unit.target.node) {
                continue;
            }
            for &id in unit.light_ids.iter().filter(|&&i| valid_id(i)) {
                if placed[u].contains(&id) {
                    continue;
                }
                placed[u].push(id);
                if let Some(reg) = unit.reg.filter(|_| unit.light_ids.len() == 1) {
                    match first.get(&(unit.target.instance, reg, id)) {
                        Some(&p) => {
                            shared.push((u as u32, p));
                            continue;
                        }
                        None => {
                            first.insert((unit.target.instance, reg, id), u as u32);
                        }
                    }
                }
                slots[id as usize].push(Slot::Unit(u as u32));
            }
        }
    };
    rest(true, &mut slots, &mut placed, &mut shared);
    rest(false, &mut slots, &mut placed, &mut shared);
    rig.id_slots = slots;
    rig.entries = entries;
    rig.shared = shared;
    map
}

/// What Chroma's light registration left: LightIDTableManager's active table per light id (Chroma id -> index in the
/// id's lights; None: no entry for the id) and, per unit / LightWithIds entry, whether it (re)registered after the
/// switches' Start.
struct Registration {
    tables: Vec<Option<BTreeMap<i64, i64>>>,
    late: Vec<bool>,
    entry_late: Vec<bool>,
}

/// Chroma's light registration (LightWithIdRegisterer, LightIDTableManager.RegisterIndex) over the scene-start lists:
/// - DelayedStart, in entry order: LightWithIdCustomizer on every ILightWithId of an object's subtree (LightWithIds
///   entries first). A registered light is ForceUnregister'ed (slot nulled, key dropped), SetType (an event type without
///   a switch throws and the entry stops), SetLightID and registered again at the end of its id's lights; an
///   unregistered one (a copy, an inactive light) only takes the type and the requested key.
/// - Start, the frame after: the copies' lights (a copied LightWithIds registers its entries, with or without a unit)
///   and the geometry light presets with a `type`, active objects only, in creation order.
///
/// RegisterIndex: the requested key bumped past the keys present, else the highest key + 1 (0 when empty). Without the
/// environment's table, `_defaultTable`: ids 0..9 without keys.
#[allow(clippy::too_many_arguments)]
fn chroma_registration(env: &Env, lighting: &Value, id_table: Option<&Value>, p: Option<&environment::Plan>, rig: &mut LightRig, units: &mut Vec<UnitRt>, entry_map: &mut EntryMap) -> Registration {
    let mut tables: Vec<Option<BTreeMap<i64, i64>>> = vec![None; MAX_LIGHT_ID + 1];
    match id_table.and_then(Value::as_object) {
        Some(t) => {
            for (id, keys) in t {
                if let (Ok(id), Some(keys)) = (id.parse::<usize>(), keys.as_object()) {
                    if id <= MAX_LIGHT_ID {
                        tables[id] = Some(keys.iter().filter_map(|(k, v)| Some((k.parse().ok()?, v.as_i64()?))).collect());
                    }
                }
            }
        }
        None => tables.iter_mut().take(10).for_each(|t| *t = Some(BTreeMap::new())),
    }
    // Chroma's RingAwakeInstantiator spawns the ring clones uninjected; their lights register at their own Start, after
    // the switches' Start: Color.clear until an event selects them.
    let mut late: Vec<bool> = rig.units.iter().map(|u| u.target.instance != 0 && u.target.instance != GEOMETRY_INSTANCE && rig.instances[u.target.instance as usize - 1].manager != u32::MAX).collect();
    let mut entry_late = vec![false; rig.entries.len()];
    let Some(p) = p else { return Registration { tables, late, entry_late } };
    let register = |tables: &mut Vec<Option<BTreeMap<i64, i64>>>, id: i32, index: usize, requested: Option<i32>| {
        let Some(t) = tables[id as usize].as_mut() else { return };
        let key = match requested {
            Some(k) => {
                let mut k = k as i64;
                while t.contains_key(&k) {
                    k += 1;
                }
                k
            }
            None => t.keys().next_back().map_or(0, |m| m + 1),
        };
        t.insert(key, index as i64);
    };
    // ForceUnregister: the slot nulled, then UnregisterIndex drops the first key naming the index
    let unregister = |rig: &mut LightRig, tables: &mut Vec<Option<BTreeMap<i64, i64>>>, id: i32, pos: usize| {
        rig.id_slots[id as usize][pos] = Slot::Empty;
        if let Some(t) = tables[id as usize].as_mut() {
            if let Some(k) = t.iter().find(|e| *e.1 == pos as i64).map(|e| *e.0) {
                t.remove(&k);
            }
        }
    };
    let switch_id = |ty: i32| lighting["switches"].as_array().into_iter().flatten().find(|s| i32v(&s["eventType"], -1) == ty).map(|s| i32v(&s["lightsId"], -1));
    // !activeInHierarchy after DelayedStart: OnDisable left the slot
    let inactive = |r: NodeRef| {
        let mut n = Some(r);
        while let Some(x) = n {
            match p.active.get(&x) {
                Some(false) => return true,
                Some(true) => {}
                None if env.nodes[x.node as usize].inactive => return true,
                None => {}
            }
            n = env::parent_ref(env, x);
        }
        false
    };
    let set_id = |rig: &mut LightRig, units: &mut Vec<UnitRt>, u: usize, id: i32| {
        if rig.units[u].light_id == id {
            return;
        }
        for &old in &rig.units[u].light_ids {
            if valid_id(old) {
                rig.id_units[old as usize].retain(|&x| x != u as u32);
            }
        }
        rig.units[u].light_id = id;
        rig.units[u].light_ids = vec![id];
        units[u].ids = vec![id];
        if valid_id(id) {
            rig.id_units[id as usize].push(u as u32);
        }
    };
    // The LightWithIds components on a node, and their entry records in `instance` (a copy's are made from the scene
    // component's, unregistered until the copy's Start).
    let lightwithids_regs = |node: u32, map: &EntryMap| -> Vec<i64> { env.ex(node)["lightRegs"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|r| map.contains_key(&(0, *r))).collect() };
    let records = |rig: &mut LightRig, map: &mut EntryMap, entry_late: &mut Vec<bool>, instance: u32, node: u32, reg: i64| -> Vec<Option<u32>> {
        if let Some(l) = map.get(&(instance, reg)) {
            return l.clone();
        }
        let scene = map.get(&(0, reg)).cloned().unwrap_or_default();
        let list: Vec<Option<u32>> = scene
            .iter()
            .map(|s| {
                s.map(|e| {
                    let src = rig.entries[e as usize];
                    rig.entries.push(LightEntry { instance, node: Some(node), ..src });
                    entry_late.push(false);
                    rig.entries.len() as u32 - 1
                })
            })
            .collect();
        map.insert((instance, reg), list.clone());
        list
    };
    let entry_pos = |rig: &LightRig, e: u32| -> Option<usize> {
        let id = rig.entries[e as usize].id;
        if !valid_id(id) {
            return None;
        }
        rig.id_slots[id as usize].iter().position(|s| *s == Slot::Entry(e))
    };
    // DelayedStart
    let mut requested: Vec<Option<i32>> = vec![None; rig.units.len()];
    let mut entry_requested: HashMap<u32, i32> = HashMap::new();
    for c in &p.light_custom {
        let new_id = match c.light_type {
            Some(ty) => match switch_id(ty) {
                Some(id) => Some(id),
                None => continue,
            },
            None => None,
        };
        let sub_order = env.subtree(c.target.node);
        for &n in &sub_order {
            for reg in lightwithids_regs(n, entry_map) {
                for e in records(rig, entry_map, &mut entry_late, c.target.instance, n, reg).into_iter().flatten() {
                    let old = rig.entries[e as usize].id;
                    let id = new_id.unwrap_or(old);
                    let node = NodeRef { instance: c.target.instance, node: rig.entries[e as usize].node.unwrap_or(n) };
                    match entry_pos(rig, e) {
                        Some(pos) if !inactive(node) => {
                            unregister(rig, &mut tables, old, pos);
                            rig.entries[e as usize].id = id;
                            if valid_id(id) {
                                let index = rig.id_slots[id as usize].len();
                                rig.id_slots[id as usize].push(Slot::Entry(e));
                                register(&mut tables, id, index, c.light_id);
                            }
                            entry_late[e as usize] = true;
                        }
                        _ => {
                            rig.entries[e as usize].id = id;
                            if let Some(k) = c.light_id {
                                entry_requested.insert(e, k);
                            }
                        }
                    }
                }
            }
        }
        // the LightWithIdMonoBehaviours
        let sub: HashSet<u32> = sub_order.iter().copied().collect();
        for u in 0..rig.units.len() {
            let unit = &rig.units[u];
            if unit.target.instance != c.target.instance || !sub.contains(&unit.target.node) || unit.kind == UnitKind::Mixed {
                continue;
            }
            let old = unit.light_id;
            let id = new_id.unwrap_or(old);
            let pos = if valid_id(old) { rig.id_slots[old as usize].iter().position(|s| *s == Slot::Unit(u as u32)) } else { None };
            match pos {
                Some(pos) if !inactive(unit.target) => {
                    unregister(rig, &mut tables, old, pos);
                    set_id(rig, units, u, id);
                    if valid_id(id) {
                        let index = rig.id_slots[id as usize].len();
                        rig.id_slots[id as usize].push(Slot::Unit(u as u32));
                        register(&mut tables, id, index, c.light_id);
                    }
                    late[u] = true;
                }
                _ => {
                    set_id(rig, units, u, id);
                    if c.light_id.is_some() {
                        requested[u] = c.light_id;
                    }
                }
            }
        }
    }
    // Start: per copy in creation order, its GameObjects in hierarchy order: the units on the node, then its LightWithIds
    // components' entries (once per component)
    let mut node_units: HashMap<NodeRef, Vec<usize>> = HashMap::new();
    for (u, unit) in rig.units.iter().enumerate() {
        node_units.entry(unit.target).or_default().push(u);
    }
    let mut copy_first: HashMap<(u32, i64, i32), u32> = HashMap::new();
    for k in 0..rig.instances.len() {
        if rig.instances[k].manager != u32::MAX {
            continue;
        }
        let instance = k as u32 + 1;
        for n in env.subtree(rig.instances[k].template) {
            let r = NodeRef { instance, node: n };
            if inactive(r) {
                continue;
            }
            let mut regs: Vec<i64> = Vec::new();
            for &u in node_units.get(&r).map_or(&[][..], |v| v.as_slice()) {
                let unit = &rig.units[u];
                if unit.kind == UnitKind::Mixed {
                    // a copied LightWithIds with a unit: each entry registers on its id with the duplicate's request
                    if let Some(reg) = unit.reg.filter(|x| !regs.contains(x)) {
                        regs.push(reg);
                    }
                    continue;
                }
                if !valid_id(unit.light_id) {
                    continue;
                }
                let id = unit.light_id;
                // a component the exporter tagged on several renderer nodes registers once
                if let Some(reg) = unit.reg.filter(|_| unit.light_ids.len() == 1) {
                    if let Some(&p) = copy_first.get(&(instance, reg, id)) {
                        rig.shared.push((u as u32, p));
                        continue;
                    }
                    copy_first.insert((instance, reg, id), u as u32);
                }
                let index = rig.id_slots[id as usize].len();
                rig.id_slots[id as usize].push(Slot::Unit(u as u32));
                register(&mut tables, id, index, requested[u]);
                late[u] = true;
            }
            for reg in lightwithids_regs(n, entry_map) {
                if !regs.contains(&reg) {
                    regs.push(reg);
                }
            }
            for reg in regs {
                // a Mixed unit's component the scene never registered (inactive there)
                if !entry_map.contains_key(&(0, reg)) && !entry_map.contains_key(&(instance, reg)) {
                    let ids: Vec<i32> = node_units.get(&r).into_iter().flatten().map(|&u| &rig.units[u]).find(|u| u.kind == UnitKind::Mixed && u.reg == Some(reg)).map_or(Vec::new(), |u| u.light_ids.clone());
                    let list: Vec<Option<u32>> = ids
                        .iter()
                        .enumerate()
                        .map(|(j, &id)| {
                            rig.entries.push(LightEntry { reg, instance, index: j as u32, id, node: Some(n) });
                            entry_late.push(false);
                            Some(rig.entries.len() as u32 - 1)
                        })
                        .collect();
                    entry_map.insert((instance, reg), list);
                }
                for e in records(rig, entry_map, &mut entry_late, instance, n, reg).into_iter().flatten() {
                    let id = rig.entries[e as usize].id;
                    if !valid_id(id) || entry_pos(rig, e).is_some() {
                        continue;
                    }
                    let index = rig.id_slots[id as usize].len();
                    rig.id_slots[id as usize].push(Slot::Entry(e));
                    register(&mut tables, id, index, entry_requested.get(&e).copied());
                    entry_late[e as usize] = true;
                }
            }
        }
    }
    // Start: the geometry light presets (a TubeBloomPrePassLightWithId on the primitive's renderer)
    rig.geometry_units = vec![None; p.geometry.len()];
    for (k, g) in p.geometry.iter().enumerate() {
        if !environment::is_light_shader(&p.materials[g.material_index].shader) || !g.active {
            continue;
        }
        let Some(id) = g.light_type.and_then(switch_id).filter(|&id| valid_id(id)) else { continue };
        let u = rig.units.len() as u32;
        rig.units.push(LightUnit {
            light_id: id,
            light_ids: vec![id],
            target: NodeRef { instance: GEOMETRY_INSTANCE, node: k as u32 },
            kind: UnitKind::Tube,
            class: "TubeBloomPrePassLightWithId".into(),
            property: None,
            alpha_property: None,
            array_index: 0,
            reg: None,
        });
        units.push(UnitRt { params: Params::Tube { set_color_only: false, own_alpha: 0.0 }, ids: vec![id], entries: Vec::new() });
        late.push(true);
        rig.id_units[id as usize].push(u);
        let index = rig.id_slots[id as usize].len();
        rig.id_slots[id as usize].push(Slot::Unit(u));
        rig.geometry_units[k] = Some(u);
        register(&mut tables, id, index, g.light_id);
    }
    Registration { tables, late, entry_late }
}

/// The component customizations of a Chroma plan resolved to the rig. TubeBloomLightCustomizer and AnimateComponent
/// reach every component in the objects' subtrees (GetComponentsInChildren).
fn environment_components(env: &Env, rig: &LightRig, p: &environment::Plan) -> environment::EnvComponents {
    let is_tube = |u: &LightUnit| matches!(u.kind, UnitKind::Tube | UnitKind::StaticTube);
    let tubes_under = |r: NodeRef| -> Vec<u32> {
        if r.instance == GEOMETRY_INSTANCE {
            return rig.geometry_units.get(r.node as usize).copied().flatten().into_iter().collect();
        }
        let sub: HashSet<u32> = env.subtree(r.node).into_iter().collect();
        rig.units.iter().enumerate().filter(|(_, u)| is_tube(u) && u.target.instance == r.instance && sub.contains(&u.target.node)).map(|(i, _)| i as u32).collect()
    };
    let mut c = environment::EnvComponents { v2: p.v2, fog_static: p.fog, ..Default::default() };
    c.materials = p.materials.iter().map(|m| (m.tracks.clone(), m.glowing)).collect();
    for &(r, a, f) in &p.tube_components {
        for u in tubes_under(r) {
            c.tube_static.push((u, a, f));
        }
    }
    for (k, g) in p.geometry.iter().enumerate() {
        if let (Some(u), true) = (rig.geometry_units.get(k).copied().flatten(), g.tube_alpha_mul.is_some() || g.tube_fog_mul.is_some()) {
            c.tube_static.push((u, g.tube_alpha_mul, g.tube_fog_mul));
        }
    }
    // the objects of each track in first-use order
    let mut by_track: Vec<(String, Vec<NodeRef>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut add = |name: &str, r: NodeRef| match index.get(name) {
        Some(&i) => by_track[i].1.push(r),
        None => {
            index.insert(name.to_owned(), by_track.len());
            by_track.push((name.to_owned(), vec![r]));
        }
    };
    for (r, names) in &p.tracks {
        for n in names {
            add(n, *r);
        }
    }
    for (k, g) in p.geometry.iter().enumerate() {
        for n in &g.tracks {
            add(n, NodeRef { instance: GEOMETRY_INSTANCE, node: k as u32 });
        }
    }
    for (name, objs) in by_track {
        if objs.iter().any(|r| r.instance != GEOMETRY_INSTANCE && environment::has_fog_component(env, r.node)) {
            c.fog_tracks.push(name.clone());
        }
        let mut units: Vec<u32> = objs.iter().flat_map(|&r| tubes_under(r)).collect();
        units.sort_unstable();
        units.dedup();
        if !units.is_empty() {
            c.tube_tracks.push((name, units));
        }
    }
    c
}

/// LightColorizer.LightsPropagationGrouped's key of a light: 1000 + its ring's index under a TrackLaneRing, else
/// Mathf.RoundToInt(transform.position.z) at rest.
fn chroma_propagation_key(env: &Env, r: NodeRef) -> i64 {
    match env.instance_of(r) {
        Some(inst) if inst.manager != u32::MAX => 1000 + inst.index as i64,
        _ => env.world_rest(r.node).translation.z.round_ties_even() as i64,
    }
}

/// Material.GetColor(prop) of the node's material as authored, else white.
fn authored_color(env: &Env, node: u32, prop: &str) -> Color {
    let Some(entry) = env.node_material[node as usize] else { return [1.0; 4] };
    let v = &entry["params"][prop];
    let v = if v.is_null() && prop == "_Color" { &entry["color"] } else { v };
    v.as_array().filter(|a| a.len() >= 3).map_or([1.0; 4], |a| {
        let f = |i: usize, def: f64| a.get(i).and_then(Value::as_f64).unwrap_or(def) as f32;
        [f(0, 1.0), f(1, 1.0), f(2, 1.0), f(3, 1.0)]
    })
}

/// One spawned ring system: (manager id, its instances, the rings' offset, their Init poses, the lighting.json ring
/// definition, the manager GameObject's name, frozen: an inactive manager Chroma started).
type RingSpawn<'p> = (i32, Vec<u32>, Vec3, Vec<Trs>, &'p Value, String, bool);

/// TrackLaneRingsManager.Start of the active managers (with Chroma also the inactive ones); the ring clones join
/// `env.instances`.
fn spawn_rings<'p>(env: &mut Env<'p>, lighting: &'p Value, chroma_on: bool) -> (Vec<RingManagerInfo>, Vec<RingSpawn<'p>>) {
    let mut templates: HashMap<i64, u32> = HashMap::new();
    for i in 0..env.nodes.len() as u32 {
        match &env.ex(i)["ringTemplate"] {
            Value::Array(a) => a.iter().filter_map(Value::as_i64).for_each(|id| {
                templates.entry(id).or_insert(i);
            }),
            v => {
                if let Some(id) = v.as_i64() {
                    templates.entry(id).or_insert(i);
                }
            }
        }
    }
    let mut ring_managers = Vec::new();
    let mut ring_systems_args = Vec::new();
    for n in env.scene_preorder() {
        let ex = env.ex(n);
        let Some(id) = ex["ringManager"].as_i64() else { continue };
        let Some(&template) = templates.get(&id) else { continue };
        let spawn = &ex["ringSpawn"];
        let count = i32v(&spawn["ringCount"], 0).max(0);
        let step = f32v(&spawn["ringPositionStep"], 0.0);
        let as_child = boolv(&spawn["spawnAsChildren"], false);
        // Unity never starts an inactive manager, but Chroma's RingAwakeInstantiator does: its rings spawn as active
        // scene roots with their lights registered and keep Init's pose, as the manager never updates (a Chroma quirk,
        // ported). Rings spawned under an inactive manager stay inactive: left out.
        let frozen = !env.serialized_active(n);
        if frozen && !(chroma_on && !as_child) {
            continue;
        }
        let manager = ring_managers.len() as u32;
        let world = env.world_rest(n);
        let fwd = world.rotation * Vec3::Z;
        let troot = env.nodes[template as usize].rest;
        let mut instances = Vec::new();
        let mut rest = Vec::new();
        for i in 0..count {
            env.instances.push(RingInstance { manager, index: i as u32, template, parent: if as_child { Some(n) } else { None }, parent_instance: 0 });
            instances.push(env.instances.len() as u32);
            // Init((0, 0, i * step), zero), else Init(forward * (i * step), position)
            let pos = if as_child { Vec3::new(0.0, 0.0, (i as f64 * step as f64) as f32) } else { fwd * (i as f32 * step) + world.translation };
            rest.push(Trs { translation: pos, rotation: troot.rotation, scale: troot.scale });
        }
        let def = lighting["rings"].as_array().and_then(|a| a.iter().find(|d| d["id"].as_i64() == Some(id))).unwrap_or(&env::NULL);
        ring_managers.push(RingManagerInfo { node: n, id: id as i32, instances: instances.clone() });
        ring_systems_args.push((id as i32, instances, if as_child { Vec3::ZERO } else { world.translation }, rest, if frozen { &env::NULL } else { def }, env.nodes[n as usize].name.clone(), frozen));
    }
    (ring_managers, ring_systems_args)
}

/// What [`LightShowSetup`]'s first stages hand the body: Chroma's per-event data and DelayedStart's plan with the
/// duplicates it made after the ring clones.
struct SetupPre {
    chroma_on: bool,
    events: Option<(HashMap<i32, Vec<chroma::ChromaEv>>, chroma::EventDataMap)>,
    plan: Option<(environment::Plan, Vec<RingInstance>)>,
}

enum SetupStage {
    /// Chroma: every basic event's ChromaEventData.
    Events(chroma::ChromaEvents),
    /// Chroma: DelayedStart's environment entries (`dups`: the duplicates so far).
    Plan {
        events: Option<(HashMap<i32, Vec<chroma::ChromaEv>>, chroma::EventDataMap)>,
        plan: Option<environment::PlanBuilder>,
        dups: Vec<RingInstance>,
    },
    /// Everything else, one step.
    Body(Option<SetupPre>),
    /// The laser spins and sin moves on the frame clock, one per step.
    Clocked(Box<LightShow>),
    /// Chroma: the ChromaLightSwitchEventEffects, one per step.
    Switches(Box<LightShow>),
    Done(Box<LightShow>),
}

/// [`LightShow::from_tables`] in steps, for a caller that slices its work. Each [`LightShowSetup::step`] takes the
/// same map and tables.
pub struct LightShowSetup {
    frames: Vec<f32>,
    options: LightOptions,
    stage: SetupStage,
}

impl LightShowSetup {
    pub fn new(map: &LoadedMap, replay_frames: &[f32], options: &LightOptions) -> LightShowSetup {
        let chroma_on = crate::level::Mods::of(map, &options.chroma).chroma;
        let stage = if chroma_on {
            let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
            SetupStage::Events(chroma::ChromaEvents::new(&map.beatmap, &timeline))
        } else {
            SetupStage::Body(Some(SetupPre { chroma_on: false, events: None, plan: None }))
        };
        LightShowSetup { frames: replay_frames.to_vec(), options: options.clone(), stage }
    }

    /// Advances the setup while `more()` says so (at least one unit of work); true once the show is ready.
    pub fn step(&mut self, map: &LoadedMap, pack: &EnvTables<'_>, more: &mut dyn FnMut() -> bool) -> bool {
        loop {
            let stage = std::mem::replace(&mut self.stage, SetupStage::Body(None));
            self.stage = match stage {
                SetupStage::Events(mut ev) => {
                    let timeline = BpmTimeline::new(&map.beatmap, map.info.beats_per_minute);
                    if ev.step(&map.beatmap, &timeline, more) {
                        SetupStage::Plan { events: Some(ev.finish()), plan: None, dups: Vec::new() }
                    } else {
                        self.stage = SetupStage::Events(ev);
                        return false;
                    }
                }
                SetupStage::Plan { events, plan, dups } => {
                    let mut env = Env::with_quality(pack, &self.options.quality);
                    let lighting = env.lighting;
                    let ring_managers = spawn_rings(&mut env, lighting, true).0.len();
                    let rings = env.instances.len();
                    env.instances.extend(dups);
                    let mut plan = plan.unwrap_or_else(|| {
                        let beatmap = &map.beatmap;
                        let v2 = beatmap.version == bsr_format::beatmap::MapVersion::V2;
                        let scene = lighting["sceneName"].as_str().unwrap_or("");
                        let theater = self.options.cinema.as_ref().and_then(|c| c.screen);
                        if self.options.chroma.environment_disabled {
                            // Disable Environment Enhancements: no entries, legacy removal or materials; the
                            // GradientBackground still goes
                            return environment::PlanBuilder::new(&mut env, None, None, None, v2, scene, theater, ring_managers);
                        }
                        let entries = beatmap.custom_data.parse::<Value>(if v2 { "_environment" } else { "environment" });
                        let materials = beatmap.custom_data.parse::<Value>(if v2 { "_materials" } else { "materials" });
                        let info_cd: Value = map.difficulty.custom_data.as_deref().and_then(|r| serde_json::from_str(r.get()).ok()).unwrap_or(Value::Null);
                        environment::PlanBuilder::new(&mut env, entries, materials, info_cd.get("_environmentRemoval").cloned(), v2, scene, theater, ring_managers)
                    });
                    let done = plan.step(&mut env, more);
                    let dups = env.instances.split_off(rings);
                    if done {
                        SetupStage::Body(Some(SetupPre { chroma_on: true, events, plan: Some((plan.finish(), dups)) }))
                    } else {
                        self.stage = SetupStage::Plan { events, plan: Some(plan), dups };
                        return false;
                    }
                }
                SetupStage::Body(pre) => SetupStage::Clocked(Box::new(LightShow::setup_body(map, pack, &self.frames, &self.options, pre.expect("setup stage")))),
                SetupStage::Clocked(mut show) => {
                    if show.add_clocked() {
                        SetupStage::Clocked(show)
                    } else if show.clocked.chroma.is_empty() {
                        SetupStage::Done(show)
                    } else {
                        SetupStage::Switches(show)
                    }
                }
                SetupStage::Switches(mut show) => {
                    let k = show.chroma.len();
                    let s = show.clocked.chroma_switch(k, &show.boost, &show.clock);
                    show.chroma.push(s);
                    if show.chroma.len() == show.clocked.chroma.len() {
                        SetupStage::Done(show)
                    } else {
                        SetupStage::Switches(show)
                    }
                }
                done @ SetupStage::Done(_) => {
                    self.stage = done;
                    return true;
                }
            };
            if matches!(self.stage, SetupStage::Done(_)) {
                return true;
            }
            if !more() {
                return false;
            }
        }
    }

    /// How many replay frames the show is set up on.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// The stage the next step runs (diagnostics).
    pub fn stage(&self) -> &'static str {
        match &self.stage {
            SetupStage::Events(_) => "events",
            SetupStage::Plan { .. } => "plan",
            SetupStage::Body(_) => "body",
            SetupStage::Clocked(_) => "clocked",
            SetupStage::Switches(_) => "switches",
            SetupStage::Done(_) => "done",
        }
    }

    /// The show, once [`LightShowSetup::step`] returned true.
    pub fn finish(self) -> LightShow {
        match self.stage {
            SetupStage::Done(show) => *show,
            _ => panic!("LightShowSetup::finish before the setup is done"),
        }
    }
}

impl LightShow {
    /// The light show of `map` in the environment `pack`. `replay_frames` ([`crate::ReplayTrack::times`]) are the frame
    /// timeline unless `options.frame_times` gives another.
    pub fn new(map: &LoadedMap, pack: &Pack<'_>, replay_frames: &[f32], options: &LightOptions) -> LightShow {
        LightShow::from_tables(map, &EnvTables::of(pack), replay_frames, options)
    }

    /// [`LightShow::new`] on the tables of a pack already parsed elsewhere.
    pub fn from_tables(map: &LoadedMap, pack: &EnvTables<'_>, replay_frames: &[f32], options: &LightOptions) -> LightShow {
        let mut setup = LightShowSetup::new(map, replay_frames, options);
        while !setup.step(map, pack, &mut || true) {}
        setup.finish()
    }

    /// The setup after the Chroma events and environment plan; the spins, sin moves and Chroma switches are left as
    /// recipes in `show.clocked` for [`LightShowSetup`]'s later stages.
    fn setup_body(map: &LoadedMap, pack: &EnvTables<'_>, replay_frames: &[f32], options: &LightOptions, pre: SetupPre) -> LightShow {
        let mut env = Env::with_quality(pack, &options.quality);
        let lighting = env.lighting;
        let beatmap = &map.beatmap;
        let timeline = BpmTimeline::new(beatmap, map.info.beats_per_minute);
        let clock = Clock::new(options.frame_times.clone().unwrap_or_else(|| replay_frames.to_vec()));
        let env_scheme = ColorScheme::from_lighting(&lighting["colorScheme"]).unwrap_or(ColorScheme {
            color0: [1.0, 0.0, 0.0, 1.0],
            color1: [0.0, 0.5, 1.0, 1.0],
            color_w: [1.0; 4],
            color0_boost: CLEAR,
            color1_boost: CLEAR,
            color_w_boost: CLEAR,
            supports_boost: false,
        });
        let resolved = scheme::resolve(&env_scheme, &map.info, &map.difficulty, options.map_environment);
        // the viewer's override: type 0's switches read `back`, everything else `scheme`
        let over = options.scheme_override.filter(|o| !o.is_empty());
        let scheme = over.map_or(resolved, |o| o.lights(&resolved));
        let back_scheme = over.map_or(resolved, |o| o.back(&resolved));
        let boost = BoostTimeline::new(beatmap.color_boost_events.iter().map(|e| (timeline.beat_to_time(e.beat), e.boost)).collect());
        let (all_lists, plain_lists) = basic_lists(beatmap, &timeline);
        let chroma_on = pre.chroma_on;
        let chroma_pre = pre.events;
        let chroma_event_data = chroma_pre.as_ref().map(|p| p.1.clone());
        let mut clocked = Clocked {
            fixed: options.frame_times.is_some(),
            fixed_random: options.fixed_random,
            chroma_data: chroma_event_data.clone(),
            ..Clocked::default()
        };
        let empty: Vec<BasicEv> = Vec::new();
        let all_of = |ty: i32| all_lists.get(&ty).unwrap_or(&empty);
        let plain_of = |ty: i32| plain_lists.get(&ty).unwrap_or(&empty);

        let (ring_managers, ring_systems_args) = spawn_rings(&mut env, lighting, chroma_on);
        // Chroma's DelayedStart plan: its duplicates follow the ring clones
        let enh = pre.plan.map(|(plan, dups)| {
            env.instances.extend(dups);
            plan
        });
        let enh_rest: HashMap<NodeRef, Trs> = enh.as_ref().map_or(HashMap::new(), |p| p.rest.clone());
        let mut b = Builder {
            env: &env,
            rig: LightRig::default(),
            driven: Vec::new(),
            driven_of: HashMap::new(),
            toggle_of: HashMap::new(),
            toggle_ops: Vec::new(),
            rest_override: enh_rest,
        };
        b.rig.instances = env.instances.clone();
        b.rig.ring_managers = ring_managers;
        let fixed_steps = options.fixed_steps.clone().map(std::sync::Arc::new);
        let mut rings = Vec::new();
        let mut ring_out = Vec::new();
        // ring managers Chroma duplicated with their rings: a system each, set up as its source's, after the scene's
        let mut ring_systems_args = ring_systems_args;
        for c in enh.as_ref().map_or(&[][..], |p| &p.ring_copies[..]) {
            let (id, _, offset, rest, def, _, frozen) = ring_systems_args[c.source as usize].clone();
            let node = b.rig.ring_managers[c.source as usize].node;
            b.rig.ring_managers.push(RingManagerInfo { node, id, instances: c.instances.clone() });
            ring_systems_args.push((id, c.instances.clone(), offset, rest, def, c.name.clone(), frozen));
        }
        for (si, (id, instances, offset, mut rest, def, manager_name, frozen)) in ring_systems_args.into_iter().enumerate() {
            let rot = rings::RotParams::parse(&def["rotation"]);
            let step = rings::StepParams::parse(&def["positionStep"]);
            let ev = |p: Option<i32>| p.filter(|&t| t >= 0).map_or(Vec::new(), |t| all_of(t).iter().map(|e| e.t).collect());
            let rot_events = ev(rot.as_ref().map(|r| r.event_type));
            let step_events = ev(step.as_ref().map(|s| s.event_type));
            // Chroma's TrackLaneRingOffset: a TransformData on a ring clone's root sets its offsets and its scale
            // (LateUpdateRing leaves localScale alone)
            let ring_offsets = enh.as_ref().map(|p| {
                instances
                    .iter()
                    .enumerate()
                    .map(|(ri, &inst)| {
                        let r = NodeRef { instance: inst, node: env.instances[inst as usize - 1].template };
                        let (pos, rot) = p.ring_sets.get(&r).copied().unwrap_or((false, false));
                        let local = p.rest.get(&r).copied();
                        if let Some(l) = local {
                            rest[ri].scale = l.scale;
                        }
                        rings::RingOffset {
                            position: if pos { local.map_or(offset, |l| l.translation) } else { offset },
                            rotation: if rot { local.map_or(Quat::IDENTITY, |l| l.rotation) } else { Quat::IDENTITY },
                            zero_pos: pos,
                            zero_rot: rot,
                        }
                    })
                    .collect::<Vec<_>>()
            });
            for (ri, &inst) in instances.iter().enumerate() {
                let template = env.instances[inst as usize - 1].template;
                let r = NodeRef { instance: inst, node: template };
                let i = b.driven(r, rest[ri]);
                b.driven[i].ops.push(Op::Ring { system: si, ring: ri });
            }
            ring_out.push(vec![Trs::IDENTITY; instances.len()]);
            let mut sys = rings::RingSystem::new(id, offset, rest, rot.clone(), step.clone(), rot_events, step_events, options.time_scale, options.fixed_random, fixed_steps.clone(), ring_offsets);
            sys.frozen = frozen;
            if let Some(data) = &chroma_event_data {
                let ev = |p: Option<i32>| p.filter(|&t| t >= 0).map_or(Vec::new(), |t| all_of(t).iter().map(|e| data.get(&e.ord).cloned().unwrap_or_default()).collect());
                sys.set_chroma(manager_name, ev(rot.as_ref().map(|r| r.event_type)), ev(step.as_ref().map(|s| s.event_type)));
            }
            rings.push(sys);
        }

        // every node of the scene and of each clone
        let mut walk: Vec<NodeRef> = env.scene_preorder().into_iter().map(NodeRef::scene).collect();
        for (k, inst) in env.instances.iter().enumerate() {
            walk.extend(env.subtree(inst.template).into_iter().map(|n| NodeRef { instance: k as u32 + 1, node: n }));
        }

        // ---- light units
        let mut units: Vec<UnitRt> = Vec::new();
        for &r in &walk {
            let ex = env.ex(r.node);
            let id = light_id_of(&ex["lightId"]);
            let class = ex["class"].as_str().unwrap_or("");
            let mut push = |b: &mut Builder, unit: LightUnit, rt: UnitRt| {
                b.rig.units.push(unit);
                units.push(rt);
            };
            let mk = |id: i32, ids: Vec<i32>, kind: UnitKind, m: &Value| LightUnit {
                light_id: id,
                light_ids: ids,
                target: r,
                kind,
                class: m["class"].as_str().unwrap_or("").to_owned(),
                property: m["colorProperty"].as_str().or(m["property"].as_str()).map(str::to_owned),
                alpha_property: m["alphaProperty"].as_str().map(str::to_owned),
                array_index: 0,
                reg: m["reg"].as_i64(),
            };
            if let Some(id) = id {
                if class == "TubeBloomPrePassLightWithId" {
                    // Lights sharing one tube (`tubeRef`) are one beam under every id (the most recent ColorWasSet wins);
                    // a light with its own tube gets its own beam.
                    let mut by_tube: Vec<(Option<i64>, Vec<&Value>)> = Vec::new();
                    let more = ex["lights2"].as_array().into_iter().flatten().filter(|m| m["class"].as_str() == Some("TubeBloomPrePassLightWithId") && light_id_of(&m["lightId"]).is_some());
                    for m in std::iter::once(ex).chain(more) {
                        let key = m["tubeRef"].as_i64();
                        match by_tube.iter_mut().find(|g| g.0 == key) {
                            Some(g) => g.1.push(m),
                            None => by_tube.push((key, vec![m])),
                        }
                    }
                    for (_, group) in by_tube {
                        let ids: Vec<i32> = group.iter().filter_map(|m| light_id_of(&m["lightId"])).collect();
                        let (kind, params) = unit_params(&env, r.node, group[0]).unwrap();
                        push(&mut b, mk(ids[0], ids.clone(), kind, group[0]), UnitRt { params, ids, entries: Vec::new() });
                    }
                } else if let Some((kind, params)) = unit_params(&env, r.node, ex) {
                    push(&mut b, mk(id, vec![id], kind, ex), UnitRt { params, ids: vec![id], entries: Vec::new() });
                }
            } else if class == "TubeBloomPrePassLight" && boolv(&ex["static"], false) {
                let c = color_of(&ex["color"]).unwrap_or([1.0; 4]);
                push(&mut b, mk(-1, Vec::new(), UnitKind::StaticTube, ex), UnitRt { params: Params::StaticTube { color: c }, ids: Vec::new(), entries: Vec::new() });
            }
            // off-node components writing another property of this renderer
            for m in ex["lights2"].as_array().into_iter().flatten() {
                let Some(id2) = light_id_of(&m["lightId"]) else { continue };
                if m["class"].as_str() == Some("TubeBloomPrePassLightWithId") {
                    continue;
                }
                if let Some((kind, params)) = unit_params(&env, r.node, m) {
                    push(&mut b, mk(id2, vec![id2], kind, m), UnitRt { params, ids: vec![id2], entries: Vec::new() });
                }
            }
            if let Some(ca) = ex["colorArray"].as_object() {
                for e in ca.get("entries").and_then(Value::as_array).into_iter().flatten() {
                    let Some(id2) = light_id_of(&e["lightId"]) else { continue };
                    let mut u = mk(id2, vec![id2], UnitKind::ColorArray, &env::NULL);
                    u.class = "ColorArrayLightWithIds".into();
                    u.property = Some(ca.get("property").and_then(Value::as_str).unwrap_or("_ColorsArray").to_owned());
                    u.array_index = i32v(&e["index"], 0).max(0) as u32;
                    u.reg = ca.get("reg").and_then(Value::as_i64);
                    push(&mut b, u, UnitRt { params: Params::ColorArray, ids: vec![id2], entries: Vec::new() });
                }
            }
            for tag in ex["mixedLights"].as_array().into_iter().flatten() {
                let params = Params::mixed(tag);
                let ids: Vec<i32> = match &params {
                    Params::Mixed(m) => m.entries.iter().map(|e| e.0).collect(),
                    _ => unreachable!(),
                };
                if ids.is_empty() {
                    continue;
                }
                let mut u = mk(ids[0], ids.clone(), UnitKind::Mixed, tag);
                u.property = Some(tag["property"].as_str().unwrap_or("_Color").to_owned());
                push(&mut b, u, UnitRt { params, ids, entries: Vec::new() });
            }
        }
        let mut reg_list = registration_entries(lighting);
        // each registrant's GameObject
        let mut reg_node: HashMap<i64, u32> = HashMap::new();
        for n in env.scene_preorder() {
            for r in env.ex(n)["lightRegs"].as_array().into_iter().flatten().filter_map(Value::as_i64) {
                reg_node.entry(r).or_insert(n);
            }
        }
        // a light under an object a quality activator deactivates never registers
        reg_list.retain(|r| reg_node.get(&r.reg).is_none_or(|&n| !env.activator_off_at(n)));
        // A color array unit without a reg sits on a renderer below the component: the registrant is the nearest node up
        // whose ColorArrayLightWithIds lists the slot's id (it registers in its own Start place).
        {
            let ca: HashMap<i64, &RegEntry> = reg_list.iter().filter(|r| r.cls == "ColorArrayLightWithIds").map(|r| (r.reg, r)).collect();
            for unit in b.rig.units.iter_mut().filter(|u| u.kind == UnitKind::ColorArray && u.reg.is_none()) {
                let mut n = Some(unit.target.node);
                while let Some(x) = n {
                    let hit = env.ex(x)["lightRegs"].as_array().into_iter().flatten().filter_map(Value::as_i64).find(|r| ca.get(r).is_some_and(|e| e.ids.contains(&unit.light_id)));
                    if hit.is_some() {
                        unit.reg = hit;
                        break;
                    }
                    n = env.nodes[x as usize].parent;
                }
            }
        }
        let reg_rank: HashMap<i64, usize> = reg_list.iter().enumerate().map(|(i, r)| (r.reg, i)).collect();
        let mut id_units: Vec<Vec<u32>> = vec![Vec::new(); MAX_LIGHT_ID + 1];
        let mut order: Vec<u32> = (0..b.rig.units.len() as u32).collect();
        order.sort_by_key(|&u| {
            let unit = &b.rig.units[u as usize];
            let ring = unit.target.instance != 0;
            let rank = if ring { 0 } else { unit.reg.and_then(|r| reg_rank.get(&r).copied()).unwrap_or(usize::MAX) };
            (!ring, rank, u)
        });
        for u in order {
            for &id in &b.rig.units[u as usize].light_ids {
                if valid_id(id) && !id_units[id as usize].contains(&u) {
                    id_units[id as usize].push(u);
                }
            }
        }
        b.rig.id_units = id_units;
        let mut entry_map = registered_slots(&mut b.rig, &reg_list, &reg_node, &env);

        let registration = chroma_on.then(|| chroma_registration(&env, lighting, pack.light_id_table, enh.as_ref(), &mut b.rig, &mut units, &mut entry_map));
        for (u, unit) in b.rig.units.iter().enumerate() {
            if let Params::Mixed(m) = &units[u].params {
                units[u].entries = consumer_entries(&entry_map, unit.target.instance, unit.reg, m.entries.len());
            }
        }

        // ---- v2 light switches (Chroma: ChromaLightSwitchEventEffect)
        let chroma_lists = chroma_pre.map(|p| p.0);
        let mut switches = Vec::new();
        for sw in lighting["switches"].as_array().into_iter().flatten() {
            let ty = i32v(&sw["eventType"], -1);
            let sw_scheme = if ty == 0 { &back_scheme } else { &scheme };
            if let Some(lists) = &chroma_lists {
                let Some(pal) = chroma::Palette::new(&env, sw, sw_scheme) else { continue };
                let id = i32v(&sw["lightsId"], -1);
                let reg = registration.as_ref().expect("Chroma registration");
                let units: Vec<(Option<i64>, Option<i64>)> = if valid_id(id) {
                    b.rig.id_slots[id as usize]
                        .iter()
                        .map(|slot| match slot {
                            Slot::Unit(u) => {
                                let unit = &b.rig.units[*u as usize];
                                // a geometry light: Mathf.RoundToInt(transform.position.z) of its DelayedStart pose
                                let key = match &enh {
                                    Some(p) if unit.target.instance == GEOMETRY_INSTANCE => p.geometry[unit.target.node as usize].transform.translation.z.round_ties_even() as i64,
                                    _ => chroma_propagation_key(&env, unit.target),
                                };
                                // registered after the switch's Start: no PathID order
                                (if reg.late[*u as usize] { None } else { unit.reg }, Some(key))
                            }
                            // a LightWithIds entry has no transform, so no propagation key
                            Slot::Entry(e) => (if reg.entry_late[*e as usize] { None } else { Some(b.rig.entries[*e as usize].reg) }, None),
                            Slot::Empty => (None, None),
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let table = valid_id(id).then(|| reg.tables[id as usize].clone()).flatten();
                clocked.chroma.push(ChromaRecipe { sw: sw.clone(), pal, list: lists.get(&ty).cloned().unwrap_or_default(), units, table });
                continue;
            }
            let Some(pal) = Switch::palette(&env, sw, sw_scheme) else { continue };
            switches.push(Switch::new(sw, pal, all_of(ty).clone()));
        }
        let driven_ids: Vec<i32> = switches.iter().map(|s| s.lights_id).chain(clocked.chroma.iter().map(|r| r.sw["lightsId"].as_i64().unwrap_or(-1) as i32)).collect();
        // OneTimeLightColorEffect: only ids no switch drives (the switch's updates would override it)
        let startup: Vec<(usize, Color)> = lighting["startupLights"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let id = i32v(&s["lightsId"], -1);
                if !valid_id(id) || driven_ids.contains(&id) {
                    return None;
                }
                Some((id as usize, v2::startup_color(&env, s, &scheme)?))
            })
            .collect();

        // ---- v3 groups
        let defs: Vec<v3::GroupDef> = lighting["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| v3::GroupDef {
                group_id: i32v(&g["groupId"], 0),
                start_light_id: i32v(&g["startLightId"], 0),
                count: i32v(&g["count"], 0),
                white: color_of(&g["whiteColorOrAlpha"]),
                ignore_effect_manager: boolv(&g["ignoreEffectManager"], false),
            })
            .collect();
        b.rig.light_layer_ids = light_layer_ids(&defs, lighting["switches"].as_array().map_or(&[][..], |a| a.as_slice()));
        // FireEffect groups have no LightColorGroup: their element events reach only the fire, which sets its light id
        // itself
        let mut fire_ids: Vec<i32> = Vec::new();
        // (the element's stream id, the fireEffect tag)
        let mut fire_tags: Vec<(i32, Value)> = Vec::new();
        for &r in &walk {
            let fe = &env.ex(r.node)["fireEffect"];
            if fe.is_object() {
                let g = i32v(&fe["groupId"], -1);
                let stream = match defs.iter().find(|d| d.group_id == g) {
                    Some(d) => Some(d.start_light_id + i32v(&fe["elementId"], 0)),
                    None => light_id_of(&fe["lightId"]),
                };
                if let Some(s) = stream {
                    fire_ids.push(s);
                    fire_tags.push((s, fe.clone()));
                }
            }
        }
        let all_colors = v3::expand_color(beatmap, &timeline, &defs);
        let fire_events: Vec<(i32, Vec<FireColorEvent>)> = all_colors
            .iter()
            .filter(|c| fire_ids.contains(&c.light_id))
            .map(|c| {
                let evs = c
                    .events
                    .iter()
                    .map(|e| FireColorEvent { time: e.t, color: e.slot as u32, brightness: e.brightness, ease: e.ease, strobe_frequency: e.strobe_freq, strobe_brightness: e.strobe_bri, strobe_fade: e.strobe_fade })
                    .collect();
                (c.light_id, evs)
            })
            .collect();
        let fires: Vec<fire::FireRt> = fire_tags
            .iter()
            .filter_map(|(s, tag)| {
                let evs = fire_events.iter().find(|e| e.0 == *s).map_or(Vec::new(), |e| e.1.iter().map(|x| (x.time, x.brightness)).collect());
                fire::FireRt::new(tag, evs)
            })
            .collect();
        let colors: Vec<v3::ColorTimeline> = all_colors
            .into_iter()
            .filter(|c| valid_id(c.light_id) && !fire_ids.contains(&c.light_id))
            // a group driven by neither manager (ignoreEffectManager without a white color) has no effect
            .filter(|c| c.white.is_some() || defs.iter().any(|d| !d.ignore_effect_manager && (d.start_light_id..d.start_light_id + d.count).contains(&c.light_id)))
            .collect();
        let color_cursors = vec![0; colors.len()];
        let (rot_timelines, rot_index) = indexed(v3::expand_rotation(beatmap, &timeline, &defs));
        let (trans_timelines, trans_index) = indexed(v3::expand_translation(beatmap, &timeline, &defs));
        let (fx_timelines, fx_index) = indexed(v3::expand_fx(beatmap, &timeline, &defs));
        let axis_of = |s: &Value| match s.as_str() {
            Some("y") => 1,
            Some("z") => 2,
            _ => 0,
        };
        let mut limits: HashMap<(i32, i32), ([f32; 2], [f32; 2])> = HashMap::new();
        for g in lighting["translationGroups"].as_array().into_iter().flatten() {
            let pair = |v: &Value| [f32v(&v[0], 0.0), f32v(&v[1], 0.0)];
            limits.insert((i32v(&g["groupId"], 0), axis_of(&g["axis"])), (pair(&g["translationLimits"]), pair(&g["distributionLimits"])));
        }

        // ---- per-node event effects
        let mut lists: Vec<Vec<BasicEv>> = Vec::new();
        let mut list_of: HashMap<i32, usize> = HashMap::new();
        let mut list_idx = |ty: i32, lists: &mut Vec<Vec<BasicEv>>| -> usize {
            *list_of.entry(ty).or_insert_with(|| {
                lists.push(plain_of(ty).clone());
                lists.len() - 1
            })
        };
        let mut smooth: Vec<effects::SmoothStep> = Vec::new();
        let mut smooth_lists: Vec<usize> = Vec::new();
        let mut smooth_by_id: HashMap<i64, usize> = HashMap::new();
        let mut moves: Vec<effects::Movement> = Vec::new();
        let mut moves_by_id: HashMap<i64, usize> = HashMap::new();
        let mut fx_rt: Vec<FxRt> = Vec::new();
        let mut vec4_states: Vec<[f32; 4]> = Vec::new();
        let mut vec4_of: HashMap<(NodeRef, String), usize> = HashMap::new();
        let mut tex_ops: Vec<(usize, i32, Vec<i32>)> = Vec::new();
        // Motion Presets: the TextureProcessor3D and its preset / parameter drivers
        let mut tp3d: Option<crate::motion_presets::TextureProcessor3D> = None;
        let mut tp_preset: Option<motion::Driver> = None;
        let mut tp_params: Vec<motion::Driver> = Vec::new();
        // a LightPairRotationEventEffect listens to both sides' event types (they share rotId)
        let mut pair_types: HashMap<i32, Vec<i32>> = HashMap::new();
        for &r in &walk {
            for t in lasers::tags_of(&env, r.node) {
                if t.pair.is_some() {
                    let v = pair_types.entry(t.rot_id).or_default();
                    if !v.contains(&t.event_type) {
                        v.push(t.event_type);
                    }
                }
            }
        }
        // the end of the ring z histories pair lasers in ring clones read (_useZPositionForAngleOffset)
        let song_end = beatmap.basic_events.last().map_or(0.0, |e| timeline.beat_to_time(e.beat)) + 10.0;
        for &r in &walk {
            let ex = env.ex(r.node);
            if r.instance == 0 && tp3d.is_none() && ex["tp3d"].is_object() {
                tp3d = crate::motion_presets::TextureProcessor3D::from_tag(&ex["tp3d"]);
            }
            for tag in lasers::tags_of(&env, r.node) {
                let start = env.start_world_rotation(r);
                let recipe = if tag.pair.is_some() {
                    let types = pair_types.get(&tag.rot_id).cloned().unwrap_or_default();
                    let mut needed = types.clone();
                    if let Some(sw) = tag.pair.as_ref().map(|p| p.switch_event).filter(|&s| s >= 0) {
                        needed.push(sw);
                    }
                    let lists = needed.iter().map(|&ty| (ty, all_of(ty).clone())).collect();
                    let in_ring = env.instance_of(r).cloned();
                    let use_z = tag.pair.as_ref().is_some_and(|p| p.use_z_offset);
                    let z = match (in_ring, use_z) {
                        (Some(inst), true) if inst.parent.is_none() && inst.manager != u32::MAX => {
                            let sys = inst.manager as usize;
                            clocked.ring_hist.entry(sys).or_insert_with(|| rings[sys].pos_history(song_end));
                            let parent = env.nodes[r.node as usize].parent.unwrap_or(r.node);
                            Some((sys, inst.index as usize, env.position_below(parent, inst.template).z))
                        }
                        _ => None,
                    };
                    SpinRecipe::Pair { tag, types, lists, z }
                } else {
                    let events = all_of(tag.event_type).clone();
                    SpinRecipe::Single { tag, events }
                };
                clocked.spins.push(recipe);
                b.op(r, Op::Laser { spin: clocked.spins.len() - 1, start });
            }
            // the other effects live in the scene, never under a ring template
            if r.instance != 0 {
                continue;
            }
            let rest = env.nodes[r.node as usize].rest;
            // the classic environment's twister: ring k turns by 3 · 1.05^k times the twist
            if let Some(k) = ex["classicTwisterRing"].as_u64() {
                b.op(r, Op::Twister { factor: 3.0 * 1.05f32.powi(k as i32) });
            }
            // SmoothStepPosition(Group)EventEffect
            for tag in ex["smoothStep"].as_array().into_iter().flatten() {
                let eid = tag["effectId"].as_i64().unwrap_or(-1);
                let e = *smooth_by_id.entry(eid).or_insert_with(|| {
                    smooth.push(effects::SmoothStep::parse(tag));
                    let ty = smooth.last().unwrap().event_type;
                    smooth_lists.push(list_idx(ty, &mut lists));
                    smooth.len() - 1
                });
                let index = f32v(&tag["index"], 0.0);
                b.op(r, Op::SmoothStep { effect: e, index, rest: rest.translation });
            }
            // MovementBeatmapEventEffect
            for tag in ex["moveEvent"].as_array().into_iter().flatten() {
                let mid = tag["moveId"].as_i64().unwrap_or(-1);
                let ty = i32v(&tag["eventType"], -1);
                let e = *moves_by_id.entry(mid).or_insert_with(|| {
                    moves.push(effects::Movement::new(tag, plain_of(ty)));
                    moves.len() - 1
                });
                b.op(r, Op::Movement { effect: e, rest: rest.translation });
            }
            // LightPairSinMoveEventEffect
            if let Some(tag) = ex["sinMove"].as_array().and_then(|a| a.first()) {
                let ty = i32v(&tag["eventType"], -1);
                let sw = i32v(&tag["switchEvent"], -1);
                clocked.sins.push(SinRecipe { tag: tag.clone(), evs: plain_of(ty).clone(), sws: if sw >= 0 { plain_of(sw).clone() } else { Vec::new() }, rest: rest.translation });
                b.op(r, Op::SinMove { effect: clocked.sins.len() - 1 });
            }
            // TransformSpectrogram
            if ex["spec"].is_object() {
                let tag = &ex["spec"];
                let dir = match i32v(&tag["axis"], 1) {
                    0 => Vec3::X,
                    2 => Vec3::Z,
                    _ => Vec3::Y,
                };
                let base = rest.translation * (Vec3::ONE - dir);
                let band = i32v(&tag["band"], 0).clamp(0, 63) as usize;
                b.op(r, Op::Spectrum { band, dir, base, min: f32v(&tag["min"], 0.0), max: f32v(&tag["max"], 0.0) });
            }
            // FloatingTransformEffect.Start draws each axis' phase (NextDouble · 2π), amplitude and frequency. The z
            // amplitude's max is _xAmplitude.y (a game slip, `ampZMaxFromX`). Normal viewing: a per-effect stand-in
            // stream (the game's draws are per session).
            if ex["floating"].is_object() {
                let tag = &ex["floating"];
                let range = |v: &Value| [f32v(&v[0], 0.0), f32v(&v[1], 0.0)];
                let mut draws = match options.fixed_random {
                    Some(p) => rng::Draws::Fixed(p as f64),
                    None => rng::Draws::Stream(rng::Mulberry32::new(0x5bd1_e995u32.wrapping_mul(i32v(&tag["floatId"], 0) as u32 + 1))),
                };
                let mut get = |lo: f32, hi: f32| (lo as f64 + draws.sample() * (hi as f64 - lo as f64)) as f32;
                let phase = [0; 3].map(|_| get(0.0, std::f32::consts::TAU));
                let (a, f) = (&tag["amp"], &tag["freq"]);
                let (ax, ay, az) = (range(&a[0]), range(&a[1]), range(&a[2]));
                let z_max = if boolv(&tag["ampZMaxFromX"], false) { ax[1] } else { az[1] };
                let amp = [get(ax[0], ax[1]), get(ay[0], ay[1]), get(az[0], z_max)];
                let freq = [0, 1, 2].map(|k| {
                    let r = range(&f[k]);
                    get(r[0], r[1])
                });
                let mult = vec3_of(&tag["posMult"]).unwrap_or(Vec3::ONE);
                b.op(r, Op::Float { phase, amp, freq, mult, rest: rest.translation });
            }
            // v3 LightRotationGroupEffect
            if let Some(tags) = ex["rot"].as_array() {
                for (k, tag) in tags.iter().enumerate() {
                    let axis = axis_of(&tag["axis"]);
                    let key = (i32v(&tag["groupId"], 0), axis, i32v(&tag["elementId"], 0));
                    // only the environment's groups (every element is reset at Start)
                    if !defs.iter().any(|d| d.group_id == key.0) {
                        continue;
                    }
                    let axis_v = [Vec3::X, Vec3::Y, Vec3::Z][axis as usize];
                    b.op(r, Op::V3Rot { timeline: rot_index.get(&key).copied(), axis: axis_v, mirror: boolv(&tag["mirror"], false), cursor: 0, first: k == 0 });
                }
            }
            // v3 LightTranslationGroupEffect
            if let Some(tags) = ex["trans"].as_array() {
                let mut axes = Vec::new();
                for tag in tags {
                    let axis = axis_of(&tag["axis"]);
                    let gid = i32v(&tag["groupId"], 0);
                    let Some(&(tl, dl)) = limits.get(&(gid, axis)) else { continue };
                    let key = (gid, axis, i32v(&tag["elementId"], 0));
                    axes.push((axis as usize, trans_index.get(&key).copied(), tl, dl, boolv(&tag["mirror"], false), 0usize));
                }
                if !axes.is_empty() {
                    b.op(r, Op::V3Trans { axes });
                }
            }
            // FloatFx targets
            for tag in ex["fx"].as_array().into_iter().flatten() {
                let ty = tag["type"].as_str().unwrap_or("");
                let gid = i32v(&tag["groupId"], 0);
                let eid = i32v(&tag["elementId"], 0);
                let timeline = fx_index.get(&(gid, eid)).copied();
                let fxi = fx_rt.len();
                let (kind, calc) = match ty {
                    "alpha" => (FxKind::Alpha, FxCalc::Raw),
                    "displace" => {
                        let rg = &tag["ranges"];
                        let c = &tag["curves"];
                        (FxKind::Displace, FxCalc::Displace { ranges: [f32v(&rg[0], 0.0), f32v(&rg[1], 0.0), f32v(&rg[2], 0.0)], curves: [curve_of(&c["x"]), curve_of(&c["y"]), curve_of(&c["z"])] })
                    }
                    "matFloat" => (
                        FxKind::MatFloat,
                        FxCalc::Clamp { mul: f32v(&tag["granularity"], 1.0), min: f32v(&tag["min"], 0.0), max: f32v(&tag["max"], 1.0) },
                    ),
                    "matStep" => {
                        let f = f32v(&tag["stepFactor"], 1.0);
                        (FxKind::MatStep, FxCalc::Step { factor: if f == 0.0 { 1.0 } else { f }, size: f32v(&tag["stepSize"], 1.0) })
                    }
                    "matVec4" => {
                        let prop = tag["property"].as_str().unwrap_or("").to_owned();
                        let st = *vec4_of.entry((r, prop)).or_insert_with(|| {
                            let dflt = &tag["default"];
                            vec4_states.push([f32v(&dflt[0], 0.0), f32v(&dflt[1], 0.0), f32v(&dflt[2], 0.0), f32v(&dflt[3], 0.0)]);
                            vec4_states.len() - 1
                        });
                        (FxKind::MatVec4, FxCalc::Vec4 { component: i32v(&tag["component"], 0).clamp(0, 3) as usize, state: st })
                    }
                    "widthEnd" => (
                        FxKind::WidthEnd,
                        FxCalc::Clamp { mul: f32v(&tag["multiplier"], 1.0), min: f32v(&tag["min"], 0.0), max: f32v(&tag["max"], 1.0) },
                    ),
                    "specMul" => (FxKind::SpecMul, FxCalc::Raw),
                    "move" => {
                        let dir = vec3_of(&tag["dir"]).unwrap_or(Vec3::ZERO);
                        b.op(r, Op::FxMove { fx: fxi, dir, scale: f32v(&tag["scale"], 1.0), rest: rest.translation });
                        (FxKind::Move, FxCalc::Raw)
                    }
                    "scale" => {
                        let (min, max) = (f32v(&tag["min"], 1.0), f32v(&tag["max"], 10.0));
                        let base = vec3_of(&tag["base"]).unwrap_or(rest.scale);
                        b.op(r, Op::FxScale { fx: fxi, min, max, base });
                        (FxKind::Scale, FxCalc::Bounds { min, max })
                    }
                    "goSwitch" => {
                        b.toggle(r, ToggleKind::GameObject, ToggleOp::FxGo { fx: fxi, on0: boolv(&tag["on0"], false) });
                        (FxKind::GoSwitch, FxCalc::Raw)
                    }
                    "goSwitchArray" => {
                        let th: Vec<f32> = tag["thresholds"].as_array().map_or(Vec::new(), |a| a.iter().map(|x| f32v(x, 0.0)).collect());
                        b.toggle(r, ToggleKind::GameObject, ToggleOp::FxGoArray { fx: fxi, idx: i32v(&tag["idx"], 0).max(0) as usize, thresholds: th });
                        (FxKind::GoSwitchArray, FxCalc::Raw)
                    }
                    "sdfRadius" => (FxKind::SdfRadius, FxCalc::Bounds { min: f32v(&tag["min"], 1.0), max: f32v(&tag["max"], 10.0) }),
                    "tpPreset" | "tpParam" | "tpMatSwitch" => {
                        let (min, max) = (f32v(&tag["min"], 0.0), f32v(&tag["max"], 1.0));
                        if r.instance == 0 && ty != "tpMatSwitch" {
                            let parameter = (ty == "tpParam").then(|| (i32v(&tag["channel"], 0).clamp(0, 3) as usize, i32v(&tag["parameter"], 0)));
                            let d = motion::Driver { timeline, min, max, parameter };
                            if ty == "tpPreset" {
                                tp_preset.get_or_insert(d);
                            } else {
                                tp_params.push(d);
                            }
                        }
                        (FxKind::TextureProcessor(ty.to_owned()), FxCalc::Remap { min, max })
                    }
                    other => (FxKind::Other(other.to_owned()), FxCalc::Raw),
                };
                b.rig.fx.push(FxTarget { target: r, kind, property: tag["property"].as_str().map(str::to_owned), group_id: gid, element_id: eid });
                fx_rt.push(FxRt { timeline, cursor: 0, calc });
            }
            // GameObjectIntSwitchEventEffect
            if let Some(tags) = ex["intSwitch"].as_array().filter(|a| !a.is_empty()) {
                let t0 = &tags[0];
                let list = list_idx(i32v(&t0["eventType"], -1), &mut lists);
                let values = tags.iter().map(|t| i32v(&t["value"], i32::MIN)).collect();
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Int { list, default: i32v(&t0["defaultValue"], 0), ignore_on_fail: boolv(&t0["ignoreOnFail"], false), values });
            }
            // GameObjectSwitchEventEffect: SetActive on color boost, overriding the serialized state
            if ex["boostSwitch"].is_object() {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Boost { activate_on_boost: boolv(&ex["boostSwitch"]["activateOnBoost"], false) });
            }
            // MeshRendererSwitchEventEffect
            if let Some(tag) = ex["rendererSwitch"].as_array().and_then(|a| a.first()) {
                let list = list_idx(i32v(&tag["eventType"], -1), &mut lists);
                b.toggle(r, ToggleKind::Renderer, ToggleOp::Renderer { list, activate_on: boolv(&tag["activateOn"], true), initial_on: boolv(&tag["initialOn"], true) });
            }
            // TextureIntSwitchEventEffect
            for tag in ex["texSwitch"].as_array().into_iter().flatten() {
                let list = list_idx(i32v(&tag["eventType"], -1), &mut lists);
                let vals = tag["values"].as_array().cloned().unwrap_or_default();
                b.rig.tex_switches.push(TexSwitch {
                    target: r,
                    property: tag["property"].as_str().unwrap_or("_MainTex").to_owned(),
                    textures: vals.iter().map(|v| v["tex"].as_str().unwrap_or("").to_owned()).collect(),
                });
                tex_ops.push((list, i32v(&tag["defaultIndex"], 0), vals.iter().map(|v| i32v(&v["value"], i32::MIN)).collect()));
            }
        }

        // ---- CopyPosition followers (the exporter links follower and source by a shared id)
        let scene_nodes = || walk.iter().filter(|r| r.instance == 0).map(|r| r.node);
        let sources: HashMap<i64, u32> = scene_nodes().filter_map(|n| Some((env.ex(n)["cpSource"].as_i64()?, n))).collect();
        let mut copies = Vec::new();
        for n in scene_nodes() {
            let Some(id) = env.ex(n)["copyPosition"].as_i64() else { continue };
            let Some(&src) = sources.get(&id) else { continue };
            let k = b.driven(NodeRef::scene(n), env.nodes[n as usize].rest);
            copies.push((k, n, src));
        }

        // ---- directional lights (DirectionalLight + DirectionalLightWithIds)
        let dir_nodes: HashMap<i64, u32> = scene_nodes().filter_map(|n| Some((env.ex(n)["dirLight"].as_i64()?, n))).collect();
        let mut dir_rt = Vec::new();
        for (i, d) in lighting["directionalLights"].as_array().into_iter().flatten().enumerate() {
            let index = d["index"].as_i64().unwrap_or(i as i64);
            let Some(&node) = dir_nodes.get(&index) else { continue };
            // a disabled component never adds itself to DirectionalLight.lights
            if !boolv(&d["enabled"], true) {
                continue;
            }
            let c = color_of(&d["color"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let drv = &d["driven"];
            let driven = drv["lightIds"].as_array().filter(|a| !a.is_empty()).map(|list| {
                let ids: Vec<(i32, f32)> = list.iter().filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 1.0)))).collect();
                // the DirectionalLightWithIds on the light's GameObject: the registrant whose entries are these ids
                let id_list: Vec<i32> = ids.iter().map(|x| x.0).collect();
                let reg = env.ex(node)["lightRegs"].as_array().into_iter().flatten().filter_map(Value::as_i64).find(|r| reg_list.iter().any(|e| e.reg == *r && e.ids == id_list));
                let regs = consumer_entries(&entry_map, 0, reg, ids.len());
                let ids = ids.iter().zip(regs).map(|(&(id, w), e)| (id, w, e)).collect();
                (RuntimeMix::parse(drv), ids, boolv(&drv["setIntensityOnly"], false), color_of(&drv["defaultColor"]).unwrap_or([0.0, 0.0, 0.0, 1.0]))
            });
            b.rig.dir_lights.push(DirLight { index: index as i32, target: NodeRef::scene(node), radius: f32v(&d["radius"], 50.0) });
            dir_rt.push(DirRt { color: c, intensity: f32v(&d["intensity"], 0.0), driven });
        }

        // ---- bake lights (LightmapLightWithIds / LightmapLightsWithIds)
        let mut bakes = Vec::new();
        for tag in lighting["bakeLights"].as_array().into_iter().flatten() {
            let entries = tag["entries"].as_array().cloned().unwrap_or_default();
            if boolv(&tag["selfNormalized"], false) {
                let e: Vec<(i32, usize, f32, f32)> = entries
                    .iter()
                    .filter_map(|e| Some((light_id_of(&e["lightId"])?, i32v(&e["bakeId"], 0).clamp(0, 7) as usize, f32v(&e["intensity"], 0.0), f32v(&e["weight"], 0.0))))
                    .collect();
                let regs = consumer_entries(&entry_map, 0, tag["reg"].as_i64(), e.len());
                bakes.push(BakeRt::Normalized { max_total: f32v(&tag["maxTotalIntensity"], 1.0), entries: e, regs });
            } else {
                let bake_id = i32v(&tag["bakeId"], 0);
                if !(1..=6).contains(&bake_id) || entries.is_empty() {
                    continue;
                }
                let e: Vec<(i32, f32, f32)> = entries.iter().filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 0.0), f32v(&e["probeMult"], 1.0)))).collect();
                let regs = consumer_entries(&entry_map, 0, tag["reg"].as_i64(), e.len());
                bakes.push(BakeRt::Single {
                    bake_id: bake_id as usize,
                    mix_type: i32v(&tag["mixType"], 0),
                    intensity: f32v(&tag["intensity"], 1.0),
                    probe_intensity: f32v(&tag["probeIntensity"], 1.0),
                    entries: e,
                    regs,
                });
            }
        }

        // ---- background gradient tint drivers
        let mut tints = Vec::new();
        for d in lighting["background"]["tintDrivers"].as_array().into_iter().flatten() {
            let ids: Vec<(i32, f32)> = d["lightIds"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(|e| Some((light_id_of(&e["lightId"])?, f32v(&e["intensity"], 1.0)))).collect());
            if ids.is_empty() {
                continue;
            }
            tints.push(TintRt {
                node: d["node"].as_str().and_then(|p| env.find_path(p)),
                enabled: boolv(&d["enabled"], true),
                reg: d["reg"].as_i64(),
                entries: consumer_entries(&entry_map, 0, d["reg"].as_i64(), ids.len()),
                ids,
                mix: RuntimeMix { mix_type: i32v(&d["mixType"], 0), ..RuntimeMix::parse(d) },
                direct: boolv(&d["direct"], false),
                use_grayscale: boolv(&d["useGrayscale"], false),
                grayscale_factor: f32v(&d["grayscaleFactor"], 0.0),
            });
        }

        // ---- Chroma environment enhancement: active toggles, track-driven and moved objects, frozen lights
        let mut env_tracks = environment::EnvTracks::default();
        let mut env_components = environment::EnvComponents::default();
        let mut geometry = Vec::new();
        let mut cinema_screens = Vec::new();
        let mut chroma_frozen = vec![false; b.rig.units.len()];
        let mut entry_frozen = vec![false; b.rig.entries.len()];
        if let Some(p) = &enh {
            env_tracks.v2 = p.v2;
            // sorted: the rig's order must not depend on HashMap iteration
            let mut active: Vec<(NodeRef, bool)> = p.active.iter().map(|(&r, &on)| (r, on)).collect();
            active.sort_by_key(|x| x.0);
            for (r, on) in active {
                if !b.toggle_of.contains_key(&(r, false)) {
                    b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on });
                }
            }
            let mut moved: Vec<NodeRef> = p.rest.keys().copied().collect();
            moved.sort();
            for r in moved {
                let rest = b.rest_of(r);
                b.driven(r, rest);
            }
            for (r, names) in &p.tracks {
                let rest = b.rest_of(*r);
                let i = b.driven(*r, rest);
                let parent = env::parent_world(&env, &b.rest_override, *r);
                env_tracks.entries.push((i, names.clone(), rest, parent));
                // a ring clone's root: TrackLaneRingOffset poses it around what its TransformController writes
                env_tracks.rings.push(env.instance_of(*r).filter(|inst| inst.manager != u32::MAX && inst.template == r.node).and_then(|inst| {
                    let offset = rings.get(inst.manager as usize)?.chroma_offset(inst.index as usize)?;
                    Some(environment::RingLink { system: inst.manager as usize, ring: inst.index as usize, offset })
                }));
                let ops = &b.driven[i].ops;
                env_tracks.drive.push(if ops.iter().any(|op| matches!(op, Op::Ring { .. })) {
                    [false; 3]
                } else {
                    // CopyPosition and the rotation effects write over the track. The position / scale effects write
                    // only while their events drive them, which their ops do not tell apart: they keep the track's pose.
                    [copies.iter().any(|c| c.0 == i), ops.iter().any(|op| matches!(op, Op::Laser { .. } | Op::V3Rot { .. } | Op::Hud { .. })), false]
                });
            }
            // each entry's ancestors from the root down when one of them is track-driven (EnvTracks::write converts world
            // values through the parent's pose at the write)
            let entry_of: HashMap<NodeRef, usize> = p.tracks.iter().enumerate().map(|(k, (r, _))| (*r, k)).collect();
            for (r, _) in &p.tracks {
                let mut chain = Vec::new();
                let mut n = env::parent_ref(&env, *r);
                while let Some(x) = n {
                    chain.push((entry_of.get(&x).copied(), b.rest_of(x)));
                    n = env::parent_ref(&env, x);
                }
                chain.reverse();
                if !chain.iter().any(|c| c.0.is_some()) {
                    chain.clear();
                }
                env_tracks.chains.push(chain);
            }
            for (k, g) in p.geometry.iter().enumerate() {
                if !g.tracks.is_empty() {
                    env_tracks.geometry.push((k, g.tracks.clone(), g.transform));
                }
            }
            geometry = p.geometry.clone();
            // Cinema's screens come from the show only when a lookup found one
            if p.cinema_touched {
                for (k, c) in p.cinema.iter().enumerate() {
                    if !c.tracks.is_empty() {
                        env_tracks.cinema.push((k, c.tracks.clone(), c.transform));
                    }
                }
                cinema_screens = p.cinema.iter().map(|c| (c.transform, c.active && p.theater_root_active)).collect();
            }
            // geometry lights register only when active
            let inactive = |r: NodeRef| {
                if r.instance == GEOMETRY_INSTANCE {
                    return false;
                }
                let mut n = Some(r);
                while let Some(x) = n {
                    if p.active.get(&x) == Some(&false) {
                        return true;
                    }
                    n = env::parent_ref(&env, x);
                }
                false
            };
            chroma_frozen = b.rig.units.iter().map(|u| inactive(u.target)).collect();
            entry_frozen = b.rig.entries.iter().map(|e| e.node.is_some_and(|n| inactive(NodeRef { instance: e.instance, node: n }))).collect();
            b.rig.geometry = p.geometry.clone();
            b.rig.geometry_materials = p.materials.clone();
            env_components = environment_components(&env, &b.rig, p);
        }
        // ---- quality activators deactivate their objects at the scene start (Chroma's `active` wins)
        for n in env.scene_preorder() {
            let r = NodeRef::scene(n);
            if env.nodes[n as usize].activator_off && !b.toggle_of.contains_key(&(r, false)) {
                b.toggle(r, ToggleKind::GameObject, ToggleOp::Fixed { on: false });
            }
        }
        // ---- the lane-rotation components
        let mut spawn_setup = SpawnSetup::default();
        let sr = &lighting["spawnRotation"];
        for n in env.scene_preorder() {
            if let Some(tag) = env.ex(n)["hudRotation"].as_object() {
                let parent = env.nodes[n as usize].parent.map_or(Quat::IDENTITY, |p| env.world_rest(p).rotation);
                spawn_setup.huds.push((n, tag.get("smooth").and_then(Value::as_f64).unwrap_or(8.0) as f32, parent));
            }
        }
        if sr["env"].is_object() {
            spawn_setup.env = Some((f32v(&sr["env"]["aheadTime"], 0.05), f32v(&sr["env"]["smooth"], 2.0)));
        }
        let ch = &sr["chevrons"];
        if let (Some(template), true) = ((0..env.nodes.len() as u32).find(|&i| env.ex(i)["chevron"].is_object()), ch.is_object()) {
            spawn_setup.chevron = Some(ChevronSetup {
                template,
                id: i32v(&env.ex(template)["chevron"]["id"], 5),
                rest: env.nodes[template as usize].rest,
                tubes: env.subtree(template).into_iter().filter(|&n| env.ex(n)["class"].as_str() == Some("TubeBloomPrePassLight")).map(|n| (n, env.ex(n)["reg"].as_i64())).collect(),
                params: spawn_rotation::ChevronParams {
                    fade_in: f32v(&ch["fadeInTime"], 0.3),
                    fade_out: f32v(&ch["fadeOutTime"], 0.3),
                    jump_start_offset: f32v(&ch["jumpStartOffsetTime"], 0.3),
                    cut_offset: f32v(&ch["cutOffsetTime"], -0.3),
                    fade_in_curve: curve_of(&ch["fadeInCurve"]),
                    fade_out_curve: curve_of(&ch["fadeOutCurve"]),
                },
            });
        }

        // the classic environment's twister pulses on the ring events 8 and 9
        let twister = lighting["classicTwister"].is_object().then(|| {
            let mut evs: Vec<BasicEv> = all_of(8).iter().chain(all_of(9).iter()).copied().collect();
            evs.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.ord.cmp(&b.ord)));
            classic::Twister::new(&evs, options.fixed_random)
        });
        // ---- Cinema's environment modifications, after Chroma's (the mod runs later)
        let cinema_applied = options.cinema.as_ref().map(|c| cinema::apply(&env, c, &mut b, &mut rings, lighting["sceneName"].as_str().unwrap_or("")));
        let Builder { rig, driven, toggle_ops, .. } = b;
        let mut driven_of_node = vec![u32::MAX; env.nodes.len()];
        for (k, r) in rig.transforms.iter().enumerate() {
            if r.instance == 0 {
                driven_of_node[r.node as usize] = k as u32;
            }
        }
        let parents = env.nodes.iter().map(|n| n.parent).collect();
        let scene_rest = env.nodes.iter().map(|n| n.rest).collect();
        let vec4_defaults = vec4_states.clone();
        let motion = tp3d.map(|tp| motion::MotionPresetsRt::new(tp, tp_preset, tp_params, &fx_timelines));
        let mut show = LightShow {
            motion,
            rig,
            scheme,
            clock,
            boost,
            switches,
            chroma: Vec::new(),
            chroma_set: Vec::new(),
            chroma_frozen,
            entry_frozen,
            env_tracks,
            env_components,
            geometry,
            env_objects: enh.as_ref().map_or(Vec::new(), |p| p.objects.clone()),
            env_errors: enh.as_ref().map_or(Vec::new(), |p| p.errors.clone()),
            cinema: cinema_applied,
            cinema_screens,
            startup,
            colors,
            color_cursors,
            rot_timelines,
            trans_timelines,
            fx_timelines,
            units,
            driven,
            ring_raw: vec![Vec::new(); rings.len()],
            time_helper: options.time_helper.clone(),
            fire_events,
            fires,
            rings,
            ring_out,
            spins: Vec::new(),
            smooth,
            moves,
            sins: Vec::new(),
            twister,
            clocked,
            lists,
            smooth_lists,
            toggle_ops,
            fx_rt,
            vec4_states,
            vec4_defaults,
            tex_ops,
            dir_rt,
            dir_order: Vec::new(),
            bakes,
            copies,
            driven_of_node,
            parents,
            scene_rest,
            tints,
            tint_active: Vec::new(),
            id_ord: vec![u32::MAX; MAX_LIGHT_ID + 1],
            id_seq: vec![0; MAX_LIGHT_ID + 1],
            smooth_scratch: Vec::new(),
            bake_scratch: Vec::new(),
            spectrum: [0.0; 64],
            spawn_setup,
            lane: None,
            chevrons: None,
            time_scale: options.time_scale,
            freeze_frames: Vec::new(),
            freeze_spins: Vec::new(),
        };
        show.build_activity_timelines(&env);
        // the crossing frame of each capture time (the frame the capture holds)
        show.freeze_frames = options.freezes.iter().filter_map(|&c| show.clock.frames().iter().copied().find(|&f| f >= c - 1e-4)).collect();
        show
    }

    /// Builds the next laser spin, else the next sin move, from its recipe; false once all are in (then the pair spins
    /// the harness freezes hold are listed).
    fn add_clocked(&mut self) -> bool {
        if self.spins.len() < self.clocked.spins.len() {
            let s = self.clocked.spin(self.spins.len(), &self.clock, &self.rings);
            self.spins.push(s);
            return true;
        }
        if self.sins.len() < self.clocked.sins.len() {
            let s = self.clocked.sin(self.sins.len(), &self.clock);
            self.sins.push(s);
            return true;
        }
        if !self.freeze_frames.is_empty() && self.freeze_spins.is_empty() {
            for (i, ..) in &self.env_tracks.entries {
                for op in &self.driven[*i].ops {
                    if let Op::Laser { spin, .. } = op {
                        if self.spins[*spin].pair {
                            self.freeze_spins.push((*i, *spin));
                        }
                    }
                }
            }
        }
        false
    }

    /// Feeds the level to EnvironmentSpawnRotation and the FlyingGameHUDRotations (rotation characteristics only: they
    /// live in the 360 gameplay scene) and to SpawnRotationChevronManager (any level in an environment that has one).
    /// Call once before the rig is bound: it adds a chevron clone per direction the level's objects take. A later call
    /// refreshes the timelines on those clones.
    pub fn set_level(&mut self, level: &crate::Level) {
        let ts = self.time_scale;
        if level.rotation_mode {
            if let Some((ahead, smooth)) = self.spawn_setup.env {
                let smooths: Vec<f32> = self.spawn_setup.huds.iter().map(|h| h.1).collect();
                let first = self.lane.is_none();
                self.lane = Some(spawn_rotation::LaneRotation::new(level, ahead, smooth, smooths, ts));
                if first {
                    for (k, &(node, _, parent)) in self.spawn_setup.huds.iter().enumerate() {
                        let r = NodeRef::scene(node);
                        let i = match self.driven_of_node[node as usize] {
                            u32::MAX => {
                                let i = self.rig.transforms.len();
                                self.rig.transforms.push(r);
                                self.rig.transform_rest.push(self.scene_rest[node as usize]);
                                self.driven.push(Driven { ops: Vec::new() });
                                self.driven_of_node[node as usize] = i as u32;
                                i
                            }
                            i => i as usize,
                        };
                        self.driven[i].ops.push(Op::Hud { k, parent_inv: parent.inverse() });
                    }
                }
            }
        }
        let Some(setup) = &self.spawn_setup.chevron else { return };
        let objects = spawn_rotation::beatmap_objects(level);
        let curve = |keys: &[[f32; 4]], x: f32| eval_curve(keys, x);
        if let Some(c) = &mut self.chevrons {
            c.objects = objects.into_iter().filter(|o| c.dirs.binary_search(&o.2).is_ok()).collect();
            c.movement = level.movement.clone();
            c.data = spawn_rotation::Chevrons::new(&c.objects, &c.dirs, &c.movement, &c.params, self.clock.frames(), curve);
            return;
        }
        let mut dirs: Vec<i32> = objects.iter().map(|o| o.2).collect();
        dirs.sort_unstable();
        dirs.dedup();
        let mut units = Vec::with_capacity(dirs.len());
        for (k, &dir) in dirs.iter().enumerate() {
            // a pooled SpawnRotationChevron: transform.rotation = Euler(0, rotation, 0) (a scene root)
            self.rig.instances.push(RingInstance { manager: u32::MAX, index: k as u32, template: setup.template, parent: None, parent_instance: 0 });
            let instance = self.rig.instances.len() as u32;
            let root = NodeRef { instance, node: setup.template };
            self.rig.transforms.push(root);
            self.rig.transform_rest.push(Trs { rotation: crate::umath::yaw_deg(dir as f32), ..setup.rest });
            self.driven.push(Driven { ops: Vec::new() });
            self.rig.toggles.push(Toggle { target: root, kind: ToggleKind::GameObject });
            self.toggle_ops.push(ToggleOp::Chevron { dir: k as u32 });
            let mut tubes = Vec::new();
            for &(node, reg) in &setup.tubes {
                tubes.push(self.rig.units.len() as u32);
                self.rig.units.push(LightUnit {
                    light_id: setup.id,
                    light_ids: Vec::new(),
                    target: NodeRef { instance, node },
                    kind: UnitKind::Tube,
                    class: "TubeBloomPrePassLight".into(),
                    property: None,
                    alpha_property: None,
                    array_index: 0,
                    reg,
                });
                self.units.push(UnitRt { params: Params::Tube { set_color_only: false, own_alpha: 0.0 }, ids: Vec::new(), entries: Vec::new() });
                self.chroma_frozen.push(false);
            }
            units.push(tubes);
        }
        let movement = level.movement.clone();
        let data = spawn_rotation::Chevrons::new(&objects, &dirs, &movement, &setup.params, self.clock.frames(), curve);
        self.chevrons = Some(ChevronRt { id: setup.id, objects, dirs, movement, params: setup.params.clone(), units, data });
    }

    pub fn rig(&self) -> &LightRig {
        &self.rig
    }

    /// Diagnostics: recomputes the fx switches' toggles after a caller overrode some of `out.fx`.
    pub fn refresh_fx_toggles(&self, out: &mut LightFrame) {
        for (k, op) in self.toggle_ops.iter().enumerate() {
            if let Some(on) = op.fx_active(|fx| out.fx[fx][0]) {
                out.active[k] = on;
            }
        }
    }

    /// The FireEffect elements' color events by light id (the group's start light id + the element id): the fire
    /// groups' v3 color boxes reach only the fire, which sets its light id itself.
    pub fn fire_color_events(&self) -> &[(i32, Vec<FireColorEvent>)] {
        &self.fire_events
    }

    /// Chroma's GameObject list (FullIDs in GetAllGameObjects order, duplicates appended) and the environment entries
    /// that threw. Empty without Chroma.
    pub fn env_objects(&self) -> (&[environment::EnvObject], &[String]) {
        (&self.env_objects, &self.env_errors)
    }

    pub fn cinema_applied(&self) -> Option<&cinema::Applied> {
        self.cinema.as_ref()
    }

    /// Chroma's GeometryFactory objects; their per-frame poses are `LightFrame::geometry`.
    pub fn geometry(&self) -> &[environment::Geometry] {
        &self.geometry
    }

    /// Chroma environment enhancement's track-driven objects (Heck TransformController) at the Game's track frame:
    /// call after [`LightShow::frame`] with the same song time. Overwrites those objects' entries of `out.transforms`,
    /// `out.geometry` and `out.cinema_screens`.
    pub fn frame_tracks(&self, heck: &crate::heck::Heck, tracks: &crate::heck::TrackFrame, out: &mut LightFrame) {
        // pcref: at a harness freeze the TransformControllers write nothing (no track value changes) while an enabled
        // pair side writes its rotation every frame: that rotation stands
        let t = out.song_time;
        let held: Vec<(usize, Quat)> = if self.freeze_frames.iter().any(|&f| (f - t).abs() < 1e-4) {
            self.freeze_spins.iter().filter(|&&(_, s)| self.spins[s].writes_every_frame(t)).map(|&(k, _)| (k, out.transforms[k].rotation)).collect()
        } else {
            Vec::new()
        };
        if !(self.env_tracks.entries.is_empty() && self.env_tracks.geometry.is_empty() && self.env_tracks.cinema.is_empty()) {
            self.env_tracks.write(heck, tracks, &mut out.transforms, &mut out.geometry, &mut out.cinema_screens, &self.ring_raw);
        }
        for (k, q) in held {
            out.transforms[k].rotation = q;
        }
        // MaterialColorAnimator, FogAnimatorV2 / AnimateComponent fog, AnimateComponent tubes
        if !self.env_components.is_empty() || !heck.fog.is_empty() {
            self.env_components.write(heck, tracks, &mut out.material_colors, &mut out.fog, &mut out.tube_multipliers);
        }
    }

    /// Streaming: the replay's frame timeline grew (`frames` = every frame song time so far). Rebuilds the
    /// frame-quantized effects (laser spins, sin moves, Chroma switches, chevrons) on it: the result equals
    /// [`LightShow::new`] on the whole timeline. No-op when the options fixed the frame times.
    pub fn extend_frames(&mut self, frames: &[f32]) {
        let Some(mut job) = self.extend_begin(frames) else { return };
        self.extend_step(&mut job, &mut || true);
        self.extend_finish(job);
    }

    /// [`LightShow::extend_frames`] in steps while the show plays on: the effects are built one at a time into the job
    /// and swapped in at once by [`LightShow::extend_finish`]. None when the options fixed the frame times.
    pub fn extend_begin(&self, frames: &[f32]) -> Option<ExtendJob> {
        if self.clocked.fixed {
            return None;
        }
        Some(ExtendJob { clock: Clock::new(frames.to_vec()), spins: Vec::with_capacity(self.spins.len()), sins: Vec::with_capacity(self.sins.len()), chroma: Vec::with_capacity(self.chroma.len()), chevrons: None, done: false })
    }

    /// Builds the job's next effects while `more()` says so (at least one). True once every one is built.
    pub fn extend_step(&self, job: &mut ExtendJob, more: &mut dyn FnMut() -> bool) -> bool {
        let mut first = true;
        while !job.done && (first || more()) {
            first = false;
            if job.spins.len() < self.spins.len() {
                job.spins.push(self.clocked.spin(job.spins.len(), &job.clock, &self.rings));
            } else if job.sins.len() < self.sins.len() {
                job.sins.push(self.clocked.sin(job.sins.len(), &job.clock));
            } else if job.chroma.len() < self.chroma.len() {
                job.chroma.push(self.clocked.chroma_switch(job.chroma.len(), &self.boost, &job.clock));
            } else {
                if let Some(c) = &self.chevrons {
                    job.chevrons = Some(spawn_rotation::Chevrons::new(&c.objects, &c.dirs, &c.movement, &c.params, job.clock.frames(), |k, x| eval_curve(k, x)));
                }
                job.done = true;
            }
        }
        job.done
    }

    /// Swaps the job's effects in, finishing its build first.
    pub fn extend_finish(&mut self, mut job: ExtendJob) {
        if !job.done {
            self.extend_step(&mut job, &mut || true);
        }
        self.clock = job.clock;
        self.spins = job.spins;
        self.sins = job.sins;
        self.chroma = job.chroma;
        if let (Some(c), Some(data)) = (&mut self.chevrons, job.chevrons) {
            c.data = data;
        }
    }

    /// Chroma's per-light colors (each light's ChromaIDColorTween -> ColorWasSet) into `out.unit_raw`.
    fn chroma_frame(&mut self, t: f32, out: &mut LightFrame) {
        self.chroma_set.clear();
        self.chroma_set.resize(self.rig.units.len(), (f32::NEG_INFINITY, 0, false));
        let units = &self.units;
        let frozen = &self.chroma_frozen;
        let set = &mut self.chroma_set;
        for s in &self.chroma {
            let id = s.lights_id;
            if !valid_id(id) {
                continue;
            }
            let list = &self.rig.id_slots[id as usize];
            let entry_raw = &mut out.entry_raw;
            let unit_raw = &mut out.unit_raw;
            let mut write = |pos: u32, c: Color, smp: &chroma::Sample| {
                let u = match list.get(pos as usize) {
                    Some(Slot::Unit(u)) => *u as usize,
                    Some(Slot::Entry(e)) => {
                        entry_raw[*e as usize] = c;
                        return;
                    }
                    _ => return,
                };
                let (at, ord, touched) = set[u];
                // a tube several LightWithIds drive (one unit here): the light set most recently wins
                if touched && units[u].ids.len() > 1 && (smp.changed_at, smp.changed_ord) < (at, ord) {
                    return;
                }
                set[u] = (smp.changed_at, smp.changed_ord, true);
                unit_raw[u] = c;
            };
            let entry_frozen = &self.entry_frozen;
            let is_frozen = |pos: u32| match list.get(pos as usize) {
                Some(Slot::Unit(u)) => frozen[*u as usize],
                Some(Slot::Entry(e)) => entry_frozen[*e as usize],
                _ => false,
            };
            if let Some(g) = &s.single {
                let smp = s.group_color(g, t, &self.boost, &self.clock);
                let pre = s.group_color(g, f32::NEG_INFINITY, &self.boost, &self.clock);
                for &pos in &g.units {
                    // a light registered after the switch's Start holds Color.clear until an event refreshes it
                    let late = s.late_units.binary_search(&pos).is_ok();
                    let (c, smp) = if is_frozen(pos) { (if late { CLEAR } else { pre.color }, &pre) } else { (if smp.pre_event && late { CLEAR } else { smp.color }, &smp) };
                    write(pos, c, smp);
                }
            } else {
                for g in &s.groups {
                    let smp = s.group_color(g, t, &self.boost, &self.clock);
                    let pre = s.group_color(g, f32::NEG_INFINITY, &self.boost, &self.clock);
                    for &pos in &g.units {
                        if is_frozen(pos) {
                            write(pos, pre.color, &pre);
                        } else {
                            write(pos, smp.color, &smp);
                        }
                    }
                }
            }
        }
    }

    /// The scheme the show uses (after the beatmap / SongCore overrides).
    pub fn scheme(&self) -> &ColorScheme {
        &self.scheme
    }

    /// Whether a node is active at `t`: the show's GameObject toggles override the serialized state.
    fn node_active_at(&self, env: &Env, node: u32, t: f32, toggles: &HashMap<u32, Vec<usize>>) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            let own = match toggles.get(&i) {
                Some(list) => list.iter().all(|&k| self.toggle_value(k, t)),
                None => !env.nodes[i as usize].inactive,
            };
            if !own {
                return false;
            }
            n = env.nodes[i as usize].parent;
        }
        true
    }

    /// DirectionalLight.lights (OnEnable appends, OnDisable removes) and the active tint driver after each GameObject
    /// toggle change, so a seek gives the order continuous play builds.
    fn build_activity_timelines(&mut self, env: &Env) {
        let mut toggles: HashMap<u32, Vec<usize>> = HashMap::new();
        for (k, t) in self.rig.toggles.iter().enumerate() {
            if t.kind == ToggleKind::GameObject && t.target.instance == 0 && !matches!(self.toggle_ops[k], ToggleOp::FxGo { .. } | ToggleOp::FxGoArray { .. }) {
                toggles.entry(t.target.node).or_default().push(k);
            }
        }
        let mut times: Vec<f32> = vec![f32::NEG_INFINITY];
        for (k, op) in self.toggle_ops.iter().enumerate() {
            if self.rig.toggles[k].kind != ToggleKind::GameObject {
                continue;
            }
            match op {
                ToggleOp::Int { list, .. } => times.extend(self.lists[*list].iter().map(|e| e.t)),
                ToggleOp::Boost { .. } => times.extend(self.boost.toggles.iter().copied()),
                _ => {}
            }
        }
        times.sort_by(f32::total_cmp);
        times.dedup();
        let mut order: Vec<u32> = Vec::new();
        let mut last_tint: Option<Option<usize>> = None;
        for &t in &times {
            let at = if t == f32::NEG_INFINITY { f32::MIN } else { t };
            let active: Vec<bool> = self.rig.dir_lights.iter().map(|d| self.node_active_at(env, d.target.node, at, &toggles)).collect();
            order.retain(|&i| active[i as usize]);
            for (i, &a) in active.iter().enumerate() {
                if a && !order.contains(&(i as u32)) {
                    order.push(i as u32);
                }
            }
            if self.dir_order.last().is_none_or(|l| l.1 != order) {
                self.dir_order.push((t, order.clone()));
            }
            // the registered tint driver (enabled, node active); the lowest reg registers last and wins
            let mut best: Option<usize> = None;
            for (i, d) in self.tints.iter().enumerate() {
                if !d.enabled || d.node.is_some_and(|n| !self.node_active_at(env, n, at, &toggles)) {
                    continue;
                }
                best = match best {
                    Some(b) if !(d.reg.is_some() && self.tints[b].reg.is_some() && d.reg < self.tints[b].reg) => Some(b),
                    _ => Some(i),
                };
            }
            if last_tint != Some(best) {
                self.tint_active.push((t, best));
                last_tint = Some(best);
            }
        }
    }

    /// Toggle `k` at `t` (GameObject active / renderer enabled).
    fn toggle_value(&self, k: usize, t: f32) -> bool {
        match &self.toggle_ops[k] {
            ToggleOp::Int { list, default, ignore_on_fail, values } => {
                let cur = effects::int_value_at(&self.lists[*list], *default, *ignore_on_fail, t);
                values.contains(&cur)
            }
            ToggleOp::Boost { activate_on_boost } => self.boost.active_at(t) == *activate_on_boost,
            ToggleOp::Renderer { list, activate_on, initial_on } => effects::renderer_switch_at(&self.lists[*list], *activate_on, *initial_on, t),
            op @ (ToggleOp::FxGo { .. } | ToggleOp::FxGoArray { .. }) => op.fx_active(|fx| self.fx_value(fx, t)) == Some(true),
            ToggleOp::Fixed { on } => *on,
            ToggleOp::Chevron { dir } => self.chevrons.as_ref().is_some_and(|c| c.data.at(t).iter().any(|a| a.0 == *dir)),
        }
    }

    fn fx_value(&self, fx: usize, t: f32) -> f32 {
        let mut cursor = 0;
        self.fx_rt[fx].timeline.map_or(0.0, |tl| v3::fx_at(&self.fx_timelines[tl], t, &mut cursor))
    }

    /// BasicSpectrogramData.ProcessedSamples at the song time of the next [`LightShow::frame`]; missing bands are 0.
    pub fn set_spectrum(&mut self, bands: &[f32]) {
        self.spectrum = [0.0; 64];
        for (s, &b) in self.spectrum.iter_mut().zip(bands) {
            *s = b;
        }
    }

    pub fn frame(&mut self, song_time: f64, out: &mut LightFrame) {
        self.frame_with(song_time, out, None);
    }

    /// [`LightShow::frame`] with a hook between the light id colors and the per-unit class math, which may rewrite
    /// `out.unit_raw`.
    pub fn frame_with(&mut self, song_time: f64, out: &mut LightFrame, mut hook: Option<UnitHook>) {
        let t = song_time as f32;
        let n_units = self.rig.units.len();
        out.song_time = t;
        out.boost = self.boost.active_at(t);
        out.id_colors.resize(MAX_LIGHT_ID + 1, CLEAR);
        out.id_set.resize(MAX_LIGHT_ID + 1, false);
        out.id_changed_at.resize(MAX_LIGHT_ID + 1, f32::NEG_INFINITY);
        out.id_colors.fill(CLEAR);
        out.id_set.fill(false);
        out.id_changed_at.fill(f32::NEG_INFINITY);
        self.id_ord.fill(u32::MAX);
        self.id_seq.fill(0);
        let mut seq = 1u32;

        // ---- LightWithIdManager._colors
        for (id, c) in &self.startup {
            out.id_colors[*id] = *c;
            out.id_set[*id] = true;
            self.id_seq[*id] = seq;
            seq += 1;
        }
        // SetColorForId: the latest change wins (an equal time: the later call)
        let (id_ord, id_seq) = (&mut self.id_ord, &mut self.id_seq);
        let mut set = |i: usize, color: Color, changed_at: f32, ord: u32| {
            if !out.id_set[i] || changed_at >= out.id_changed_at[i] {
                out.id_colors[i] = color;
                out.id_changed_at[i] = changed_at;
                id_ord[i] = ord;
                out.id_set[i] = true;
                id_seq[i] = seq;
                seq += 1;
            }
        };
        for s in self.switches.iter().filter(|s| valid_id(s.lights_id)) {
            let smp = s.sample(t, &self.boost, &self.clock);
            set(s.lights_id as usize, smp.color, smp.changed_at, smp.changed_ord);
        }
        for s in self.chroma.iter().filter(|s| valid_id(s.lights_id)) {
            // the id's own color: every light's on an untargeted map, else the lightID-less events'
            let Some(g) = s.single.as_ref().or(s.aux.as_ref()) else { continue };
            let smp = s.group_color(g, t, &self.boost, &self.clock);
            set(s.lights_id as usize, smp.color, smp.changed_at, smp.changed_ord);
        }
        for (k, c) in self.colors.iter().enumerate() {
            let (color, changed_at) = c.sample(t, &self.scheme, &self.boost, &mut self.color_cursors[k]);
            set(c.light_id as usize, color, changed_at, u32::MAX);
        }
        // FireEffect.NotifyAlphaWasChanged: the fire's contribution color at its bloom alpha
        for f in self.fires.iter().filter(|f| valid_id(f.light_id)) {
            let (when, color) = f.last_write(t);
            set(f.light_id as usize, color, when, u32::MAX);
        }

        // ---- per-unit colors
        out.unit_raw.resize(n_units, CLEAR);
        for (u, rt) in self.units.iter().enumerate() {
            let id = match rt.ids.len() {
                0 => None,
                1 => Some(rt.ids[0]),
                // a tube several ids drive: the id set most recently (changed_at, then callback order, then call order)
                _ => rt.ids.iter().copied().filter(|&i| valid_id(i)).max_by(|&a, &b| {
                    let (a, b) = (a as usize, b as usize);
                    out.id_changed_at[a]
                        .total_cmp(&out.id_changed_at[b])
                        .then(self.id_ord[a].cmp(&self.id_ord[b]))
                        .then(self.id_seq[a].cmp(&self.id_seq[b]))
                }),
            };
            out.unit_raw[u] = id.filter(|&i| valid_id(i)).map_or(CLEAR, |i| out.id_colors[i as usize]);
        }
        // LightWithIds entries get the id's color (Chroma's own colors below)
        out.entry_raw.clear();
        out.entry_raw.extend(self.rig.entries.iter().map(|e| if valid_id(e.id) { out.id_colors[e.id as usize] } else { CLEAR }));
        if !self.chroma.is_empty() {
            self.chroma_frame(t, out);
            for &(a, p) in &self.rig.shared {
                out.unit_raw[a as usize] = out.unit_raw[p as usize];
            }
        }
        // SpawnRotationChevron.UpdateLights: every tube = ColorWithAlpha(its ColorWasSet color, light amount)
        if let Some(c) = &self.chevrons {
            let color = if valid_id(c.id) { out.id_colors[c.id as usize] } else { CLEAR };
            let active = c.data.at(t);
            for (k, tubes) in c.units.iter().enumerate() {
                let amount = active.iter().find(|a| a.0 == k as u32).map_or(0.0, |a| a.1);
                for &u in tubes {
                    out.unit_raw[u as usize] = with_alpha(color, amount);
                }
            }
        }
        if let Some(h) = hook.as_mut() {
            h(&self.rig, out);
        }
        out.units.resize(n_units, UnitFrame::default());
        let entry_color = |ids: &[[f32; 4]], entry_raw: &[[f32; 4]], id: i32, e: Option<u32>| match e {
            Some(e) => entry_raw[e as usize],
            None if valid_id(id) => ids[id as usize],
            None => CLEAR,
        };
        for (u, rt) in self.units.iter().enumerate() {
            let ids = &out.id_colors;
            let applied: Applied = match &rt.params {
                Params::Mixed(m) => {
                    let mut it = m.entries.iter().enumerate().map(|(j, &(id, w))| (entry_color(ids, &out.entry_raw, id, rt.entries.get(j).copied().flatten()), w));
                    rt.params.apply(CLEAR, &mut it)
                }
                p => p.apply(out.unit_raw[u], &mut std::iter::empty()),
            };
            out.units[u] = UnitFrame { color: applied.color, visible: applied.visible };
        }

        // ---- transforms
        for (si, sys) in self.rings.iter_mut().enumerate() {
            sys.advance(t);
            sys.write(t, &mut self.ring_out[si], &mut self.ring_raw[si]);
        }
        out.spawn_rotation = match &mut self.lane {
            Some(l) => {
                l.advance(t);
                l.spawn_rotation(t)
            }
            None => 0.0,
        };
        out.fx.resize(self.fx_rt.len(), [0.0; 4]);
        self.vec4_states.copy_from_slice(&self.vec4_defaults);
        for (i, rt) in self.fx_rt.iter_mut().enumerate() {
            let v = rt.timeline.map_or(0.0, |tl| v3::fx_at(&self.fx_timelines[tl], t, &mut rt.cursor));
            out.fx[i] = match &rt.calc {
                FxCalc::Raw => [v, 0.0, 0.0, 0.0],
                FxCalc::Displace { ranges, curves } => {
                    [eval_curve(&curves[0], v) * ranges[0], eval_curve(&curves[1], v) * ranges[1], eval_curve(&curves[2], v) * ranges[2], 0.0]
                }
                FxCalc::Clamp { mul, min, max } => [(v * mul).clamp(*min, *max), 0.0, 0.0, 0.0],
                FxCalc::Step { factor, size } => [(v / factor).floor() * size, 0.0, 0.0, 0.0],
                FxCalc::Vec4 { component, state } => {
                    self.vec4_states[*state][*component] = v;
                    [0.0; 4]
                }
                FxCalc::Bounds { min, max } => [v.clamp(*min, *max), 0.0, 0.0, 0.0],
                FxCalc::Remap { min, max } => [min + (max - min) * 0.5 * (v + 1.0), 0.0, 0.0, 0.0],
            };
        }
        for (i, rt) in self.fx_rt.iter().enumerate() {
            if let FxCalc::Vec4 { state, .. } = rt.calc {
                out.fx[i] = self.vec4_states[state];
            }
        }
        // TextureProcessor3D.LateUpdate: the Motion Presets volume
        match &mut self.motion {
            Some(m) => m.frame(&self.fx_timelines, t, &mut out.motion_lookup),
            None => out.motion_lookup.clear(),
        }
        out.transforms.resize(self.driven.len(), Trs::IDENTITY);
        out.geometry.clear();
        out.geometry.extend(self.geometry.iter().map(|g| g.transform));
        out.cinema_screens.clear();
        out.cinema_screens.extend_from_slice(&self.cinema_screens);
        // Chroma's static component customizations (frame_tracks adds the animated ones)
        self.env_components.write_static(&mut out.material_colors, &mut out.fog, &mut out.tube_multipliers);
        self.smooth_scratch.clear();
        for (s, &l) in self.smooth.iter().zip(&self.smooth_lists) {
            self.smooth_scratch.push(s.sample(&self.lists[l], t));
        }
        let smooth_pos = &self.smooth_scratch;
        // TimeHelper.Time: the run's dumped value at a pcref freeze, else song time / timeScale (the app-start part of
        // the game's clock is per session)
        let th = self.time_helper.iter().find(|x| (x.0 - t).abs() < 1e-3).map_or(t as f64 / self.time_scale.max(1e-3) as f64, |x| x.1) as f32;
        for (i, d) in self.driven.iter_mut().enumerate() {
            let mut trs = self.rig.transform_rest[i];
            for op in d.ops.iter_mut() {
                match op {
                    Op::Ring { system, ring } => trs = self.ring_out[*system][*ring],
                    Op::Laser { spin, start } => trs.rotation = self.spins[*spin].rotation(t, &self.clock, *start, trs.rotation),
                    Op::SmoothStep { effect, index, rest } => trs.translation = self.smooth[*effect].position(smooth_pos[*effect], *index, *rest),
                    Op::Movement { effect, rest } => trs.translation = *rest + self.moves[*effect].sample(t),
                    Op::SinMove { effect } => trs.translation = self.sins[*effect].position(t, &self.clock),
                    Op::Hud { k, parent_inv } => {
                        if let Some(l) = &self.lane {
                            trs.rotation = *parent_inv * l.hud_rotation(*k, t);
                        }
                    }
                    Op::V3Rot { timeline, axis, mirror, cursor, first } => {
                        let r = timeline.map_or(0.0, |tl| v3::rotation_at(&self.rot_timelines[tl], t, cursor));
                        let r = if *mirror { -r } else { r };
                        let q = Quat::from_axis_angle(*axis, r.to_radians());
                        trs.rotation = if *first { q } else { trs.rotation * q };
                    }
                    Op::V3Trans { axes } => {
                        let mut p = Vec3::ZERO;
                        for (axis, tl, lt, ld, mirror, cursor) in axes.iter_mut() {
                            p[*axis] = tl.map_or(0.0, |tl| v3::translation_at(&self.trans_timelines[tl], t, *lt, *ld, *mirror, cursor));
                        }
                        trs.translation = p;
                    }
                    Op::FxMove { fx, dir, scale, rest } => trs.translation = *rest + *dir * (out.fx[*fx][0] * *scale),
                    Op::FxScale { fx, min, max, base } => trs.scale = *base * out.fx[*fx][0].clamp(*min, *max),
                    // Mathf.Lerp clamps t (ProcessedSamples run past 1: the (i + 1) weighting)
                    Op::Spectrum { band, dir, base, min, max } => {
                        trs.translation = *base + *dir * (*min + (*max - *min) * self.spectrum[*band].clamp(0.0, 1.0));
                    }
                    Op::Float { phase, amp, freq, mult, rest } => {
                        let p = Vec3::from_array([0, 1, 2].map(|k| (((phase[k] as f64 + th as f64) * freq[k] as f64) as f32).sin() * amp[k]));
                        trs.translation = *rest + trs.rotation * (p * *mult);
                    }
                    Op::Twister { factor } => {
                        let twist = self.twister.as_ref().map_or(0.0, |tw| tw.twist(t));
                        trs.rotation *= Quat::from_rotation_z(*factor * twist);
                    }
                }
            }
            out.transforms[i] = trs;
        }
        // CopyPosition.LateUpdate: follower.position = source.position (world), after the effects moved the sources
        for &(k, follower, source) in &self.copies {
            let local = |n: u32| -> Trs {
                match self.driven_of_node[n as usize] {
                    u32::MAX => self.scene_rest[n as usize],
                    d => out.transforms[d as usize],
                }
            };
            let world = |n: u32| -> Trs {
                let mut w = local(n);
                let mut c = self.parents[n as usize];
                while let Some(i) = c {
                    w = local(i).then(&w);
                    c = self.parents[i as usize];
                }
                w
            };
            let p = world(source).translation;
            let parent = self.parents[follower as usize].map_or(Trs::IDENTITY, world);
            let lp = parent.rotation.inverse() * (p - parent.translation) / parent.scale;
            out.transforms[k].translation = lp;
        }

        // ---- toggles and texture switches
        out.active.resize(self.toggle_ops.len(), true);
        for k in 0..self.toggle_ops.len() {
            out.active[k] = self.toggle_ops[k].fx_active(|fx| out.fx[fx][0]).unwrap_or_else(|| self.toggle_value(k, t));
        }
        out.tex_index.resize(self.tex_ops.len(), -1);
        for (k, (list, default, values)) in self.tex_ops.iter().enumerate() {
            let cur = effects::int_value_at(&self.lists[*list], *default, false, t);
            // unknown values fall back to the _defaultIndex entry (SetTextureByIndex)
            out.tex_index[k] = values.iter().position(|&v| v == cur).or_else(|| values.iter().position(|&v| v == *default)).map_or(-1, |i| i as i32);
        }

        // ---- LightManager's five slots
        let ids = &out.id_colors;
        let order = &self.dir_order[self.dir_order.partition_point(|o| o.0 <= t).saturating_sub(1)].1;
        for s in 0..5 {
            out.dir_lights[s] = match order.get(s) {
                None => DirSlot { light: -1, color: [0.0; 3], radius: 100.0 },
                Some(&i) => {
                    let d = &self.dir_rt[i as usize];
                    // DirectionalLightWithIds: ProcessNewColorData of the entries' colors, ColorWasSet -> light.color
                    let c = match &d.driven {
                        None => d.color,
                        Some((mix, entries, intensity_only, default)) => {
                            let m = mix.process(entries.iter().map(|&(id, w, e)| (entry_color(ids, &out.entry_raw, id, e), w)));
                            if *intensity_only {
                                apply::color_with_value(*default, m[3])
                            } else {
                                m
                            }
                        }
                    };
                    DirSlot { light: i as i32, color: apply::dir_light_color(c, d.intensity), radius: self.rig.dir_lights[i as usize].radius }
                }
            };
        }

        // ---- bake ids (Awake: SetDataToShaders(clear, clear))
        out.probe_bake_ids = [[0.0; 4]; 6];
        out.lightmap_bake_ids = [[0.0; 4]; 6];
        for bk in &self.bakes {
            match bk {
                BakeRt::Single { bake_id, mix_type, intensity, probe_intensity, entries, regs } => {
                    let e = &mut self.bake_scratch;
                    e.clear();
                    e.extend(entries.iter().zip(regs).map(|(&(id, i, p), &r)| (entry_color(&out.id_colors, &out.entry_raw, id, r), i, p)));
                    let (lm, pr) = apply::lightmap_light(e, *mix_type, *intensity, *probe_intensity);
                    out.lightmap_bake_ids[bake_id - 1] = lm;
                    out.probe_bake_ids[bake_id - 1] = pr;
                }
                BakeRt::Normalized { max_total, entries, regs } => {
                    let e = &mut self.bake_scratch;
                    e.clear();
                    e.extend(entries.iter().zip(regs).map(|(&(id, _, i, w), &r)| (entry_color(&out.id_colors, &out.entry_raw, id, r), i, w)));
                    let lmb = &mut out.lightmap_bake_ids;
                    let prb = &mut out.probe_bake_ids;
                    apply::lightmap_lights(e, *max_total, |k, lm, pr| {
                        let b = entries[k].1;
                        if (1..=6).contains(&b) {
                            lmb[b - 1] = lm;
                            prb[b - 1] = pr;
                        }
                    });
                }
            }
        }

        // ---- background tint
        let active_tint = self.tint_active.get(self.tint_active.partition_point(|a| a.0 <= t).saturating_sub(1)).and_then(|a| a.1);
        out.background_tint = active_tint.and_then(|k| {
            let d = &self.tints[k];
            // no color reached the driver yet: the gradient keeps its tint
            if !d.ids.iter().any(|&(id, _)| valid_id(id) && out.id_set[id as usize]) {
                return None;
            }
            if d.direct {
                // BloomPrePassBackgroundColorsGradientTintColorWithLightIds: the color verbatim (only rgb reaches the
                // stripped Hidden/SkyGradient)
                let c = entry_color(&out.id_colors, &out.entry_raw, d.ids[0].0, d.entries[0]);
                return Some([c[0], c[1], c[2]]);
            }
            let mut c = d.mix.process(d.ids.iter().zip(&d.entries).map(|(&(id, w), &e)| (entry_color(&out.id_colors, &out.entry_raw, id, e), w)));
            if d.use_grayscale {
                // lerp(color, white x max component, grayscale factor)
                let mc = c[0].max(c[1]).max(c[2]);
                let k = d.grayscale_factor.clamp(0.0, 1.0);
                for x in c.iter_mut().take(3) {
                    *x += (mc - *x) * k;
                }
            }
            Some([c[0], c[1], c[2]])
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trs_compose() {
        let p = Trs { translation: Vec3::new(1.0, 0.0, 0.0), rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), scale: Vec3::splat(2.0) };
        let c = Trs { translation: Vec3::new(0.0, 0.0, 1.0), ..Trs::IDENTITY };
        let w = p.then(&c);
        assert!((w.translation - Vec3::new(3.0, 0.0, 0.0)).length() < 1e-5, "{:?}", w.translation);
    }

    #[test]
    fn curve_eval() {
        let keys = [[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 0.0, 0.0]];
        assert_eq!(eval_curve(&keys, -1.0), 0.0);
        assert_eq!(eval_curve(&keys, 0.5), 0.5);
        assert_eq!(eval_curve(&keys, 2.0), 1.0);
        assert_eq!(eval_curve(&[], 0.3), 0.3);
    }

    /// Chroma's DuplicateInitializer on a ring manager copies the rings under the copied manager node, listed as Chroma
    /// lists them and driven by a ring system of their own: the same local poses as the original's at every time.
    #[test]
    fn duplicated_ring_manager_copies_its_rings() {
        let node = |name: &str, parent: Option<u32>, children: Vec<u32>, z: f32, extras: Value| bsr_pack::Node { name: name.into(), parent, children, translation: [0.0, 0.0, z], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], mesh: None, extras };
        let nodes = vec![
            node("Environment", None, vec![1], 0.0, Value::Null),
            node("RingsR", Some(0), vec![], 10.0, serde_json::json!({"ringManager": 7, "ringSpawn": {"ringCount": 3, "ringPositionStep": 2.0, "spawnAsChildren": true}})),
            node("Ring", None, vec![3], 0.0, serde_json::json!({"prefabRoot": true, "ringTemplate": 7})),
            node("Cube", Some(2), vec![], 0.0, Value::Null),
        ];
        let lighting = serde_json::json!({"sceneName": "TestEnvironment", "rings": [{"id": 7,
            "rotation": {"eventType": 8, "rotation": 90.0, "step": 5.0, "stepType": 1, "propagationSpeed": 1, "flexySpeed": 2.0, "startupAngle": 45.0, "startupStep": 0.0, "startupPropagationSpeed": 1, "startupFlexySpeed": 10.0},
            "positionStep": {"eventType": 9, "minPositionStep": 1.0, "maxPositionStep": 2.0, "moveSpeed": 5.0}}]});
        let tables = EnvTables { nodes: &nodes, extras: None, meshes: &[], materials: &[], lighting: &lighting, light_id_table: None };
        let info = r#"{"_version":"2.0.0","_songName":"r","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,"_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg","_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,"_noteJumpStartBeatOffset":0,"_customData":{"_requirements":["Chroma"]}}]}]}"#;
        let beatmap = r#"{"version":"3.2.0","colorNotes":[],"basicBeatmapEvents":[{"b":2,"et":8,"i":0,"f":1},{"b":3,"et":9,"i":0,"f":1},{"b":6,"et":8,"i":0,"f":1}],
            "customData":{"environment":[{"id":"RingsR$","lookupMethod":"Regex","duplicate":1,"position":[5,1,10],"scale":[2,-1,1]}]}}"#;
        let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry { name: name.into(), data: data.as_bytes().to_vec(), crc_ok: true };
        let map = bsr_format::package::MapFiles::from_entries(vec![entry("Info.dat", info), entry("Expert.dat", beatmap)]).load("Standard", "Expert").unwrap().unwrap();
        let frames: Vec<f32> = (0..600).map(|i| i as f32 / 60.0).collect();
        let mut show = LightShow::from_tables(&map, &tables, &frames, &LightOptions::default());
        let rig = show.rig().clone();
        // the 3 ring clones, the copy (instance 4), its 3 rings under the copy's RingsR node: ring manager 1
        assert_eq!(rig.instances.len(), 7, "{:?}", rig.instances);
        assert_eq!((rig.instances[3].manager, rig.instances[3].template, rig.instances[3].parent_instance), (u32::MAX, 1, 0));
        for k in 0..3u32 {
            let c = &rig.instances[4 + k as usize];
            assert_eq!((c.manager, c.index, c.template, c.parent, c.parent_instance), (1, k, 2, Some(1), 4));
        }
        assert_eq!(rig.ring_managers.len(), 2);
        assert_eq!((rig.ring_managers[1].id, &rig.ring_managers[1].instances[..]), (7, &[5u32, 6, 7][..]));
        // listed as Chroma's GameObjectInfos: after the copy's own children, `{ring}(Clone)` with its subtree
        let (objs, errors) = show.env_objects();
        assert!(errors.is_empty(), "{errors:?}");
        let ids: Vec<&str> = objs.iter().map(|o| o.id.as_str()).collect();
        let copy = "TestEnvironment.[0]Environment.[1]RingsR(Clone)";
        let at = ids.iter().position(|&i| i == copy).expect("the copy");
        let want: Vec<String> = (0..3).flat_map(|k| [format!("{copy}.[{k}]Ring(Clone)"), format!("{copy}.[{k}]Ring(Clone).[0]Cube")]).collect();
        assert_eq!(&ids[at + 1..at + 7], &want.iter().map(String::as_str).collect::<Vec<_>>()[..]);
        // the copies' local poses equal the originals' (the same startup wave, events and offsets), and they moved
        let pos_of = |r: NodeRef| rig.transforms.iter().position(|x| *x == r).expect("a driven ring");
        let mut f = LightFrame::default();
        for &t in &[0.5f64, 1.2, 1.6, 3.1, 4.0] {
            show.frame(t, &mut f);
            for k in 0..3u32 {
                let (a, b) = (f.transforms[pos_of(NodeRef { instance: k + 1, node: 2 })], f.transforms[pos_of(NodeRef { instance: k + 5, node: 2 })]);
                assert_eq!(a, b, "t {t} ring {k}");
            }
        }
        let r0 = f.transforms[pos_of(NodeRef { instance: 5, node: 2 })];
        assert!(r0.rotation.angle_between(Quat::IDENTITY) > 0.1, "{r0:?}");
    }
}
