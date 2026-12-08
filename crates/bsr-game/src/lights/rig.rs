use super::env::i32v;
use super::{environment, v3, MAX_LIGHT_ID};
use glam::{Quat, Vec3};
use serde_json::Value;

/// A local transform in Unity space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trs {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Trs {
    pub const IDENTITY: Trs = Trs {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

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
    /// Index into [`LightRig::ring_managers`]; u32::MAX for a clone that is no ring
    pub manager: u32,
    pub index: u32,
    pub template: u32,
    pub parent: Option<u32>,
    /// The instance `parent` belongs to (0 = the scene), always an earlier one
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
    /// TubeBloomPrePassLightWithId: TubeBloomPrePassLight.color.
    Tube,
    /// A TubeBloomPrePassLight without a LightWithId: always its serialized color.
    StaticTube,
    /// InstancedMaterialLightWithId: MaterialPropertyBlockColorSetter.SetColor(`property`)
    InstancedMaterial,
    Material,
    /// SpriteLightWithId / SpriteArrayLightWithId: SpriteRenderer.color (8-bit vertex color).
    Sprite,
    FakeGlow,
    Particles,
    /// ColorArrayLightWithIds: slot `array_index` of the subtree's `property` vector array
    ColorArray,
    /// MixedLightsColorSetterRuntimeLightWithIds / MaterialLightWithIds
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LightUnit {
    pub light_id: i32,
    pub light_ids: Vec<i32>,
    pub target: NodeRef,
    pub kind: UnitKind,
    pub class: String,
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
    Entry(u32),
    /// A slot Chroma's LightWithIdRegisterer.ForceUnregister nulled.
    Empty,
}

/// A LightWithIds component's entry
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightEntry {
    pub reg: i64,
    pub instance: u32,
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

#[derive(Clone, Debug, PartialEq)]
pub enum FxKind {
    /// AlphaFloatFxGroupEffectTarget: the subtree's material alpha.
    Alpha,
    /// VertexDisplacementFloatFxGroupEffectTarget: _DisplacementAxisMultiplier from the axis curves
    Displace,
    /// FloatMaterialPropertyEffectTarget: clamp(v * granularity, min, max).
    MatFloat,
    /// StepFloatMaterialPropertyEffectTarget: floor(v / stepFactor) * stepSize.
    MatStep,
    /// CombineGroupIdToVector4FloatFxGroupEffectTarget: the whole Vector4 (xyzw).
    MatVec4,
    /// Parametric3SliceSpriteWidthEndFloatFxEffectTarget: _EndWidth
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
    pub textures: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DirLight {
    pub index: i32,
    pub target: NodeRef,
    pub radius: f32,
}

/// One LightManager slot; position and -forward come from `rig.dir_lights[light].target`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirSlot {
    pub light: i32,
    pub color: [f32; 3],
    pub radius: f32,
}

#[derive(Clone, Debug, Default)]
pub struct LightRig {
    pub instances: Vec<RingInstance>,
    pub ring_managers: Vec<RingManagerInfo>,
    pub units: Vec<LightUnit>,
    pub id_units: Vec<Vec<u32>>,
    /// Per light id, LightWithIdManager._lights[id] in registration order
    pub id_slots: Vec<Vec<Slot>>,
    pub entries: Vec<LightEntry>,
    pub shared: Vec<(u32, u32)>,
    pub transforms: Vec<NodeRef>,
    pub transform_rest: Vec<Trs>,
    pub toggles: Vec<Toggle>,
    pub fx: Vec<FxTarget>,
    pub tex_switches: Vec<TexSwitch>,
    pub dir_lights: Vec<DirLight>,
    /// Chroma's GeometryFactory objects; their per-frame poses are `LightFrame::geometry`.
    pub geometry: Vec<environment::Geometry>,
    /// MaterialsManager's materials (`Geometry::material_index`)
    pub geometry_materials: Vec<environment::GeometryMaterial>,
    /// Per geometry object, the unit of its light preset's TubeBloomPrePassLightWithId.
    pub geometry_units: Vec<Option<u32>>,
    pub light_layer_ids: Option<[Vec<i32>; 4]>,
}

/// ReeSabers' EnvironmentMapManager (Baked reflections)
pub(super) fn light_layer_ids(
    groups: &[v3::GroupDef],
    switches: &[Value],
) -> Option<[Vec<i32>; 4]> {
    let mut layers: [Vec<i32>; 4] = Default::default();
    if !groups.is_empty() {
        let mut n = 0;
        for g in groups
            .iter()
            .filter(|g| !g.ignore_effect_manager && g.count > 0)
        {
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
        if let Some(sw) = switches
            .iter()
            .find(|s| i32v(&s["eventType"], -1) == k as i32 + 1)
        {
            layer.push(i32v(&sw["lightsId"], -1));
        }
    }
    Some(layers)
}

pub fn light_layers(rig: &LightRig, frame: &LightFrame) -> [[f32; 4]; 4] {
    let premultiplied = |id: i32| {
        let c = usize::try_from(id)
            .ok()
            .and_then(|i| frame.id_colors.get(i))
            .copied()
            .unwrap_or([0.0; 4]);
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
        Some(layers) => {
            std::array::from_fn(|k| average(&mut layers[k].iter().map(|&id| premultiplied(id))))
        }
        None => {
            [average(
                &mut (0..=MAX_LIGHT_ID as i32)
                    .map(premultiplied)
                    .filter(|c| c[0] * c[0] + c[1] * c[1] + c[2] * c[2] > 0.0),
            ); 4]
        }
    }
}

/// `NodeRef::instance` of a Chroma geometry object's light unit
pub const GEOMETRY_INSTANCE: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UnitFrame {
    pub color: [f32; 4],
    pub visible: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightFrame {
    pub song_time: f32,
    pub boost: bool,
    /// LightWithIdManager._colors (0..=MAX_LIGHT_ID); `id_set` = HasValue.
    pub id_colors: Vec<[f32; 4]>,
    pub id_set: Vec<bool>,
    pub id_changed_at: Vec<f32>,
    /// The color each unit received (before its class's ColorWasSet math).
    pub unit_raw: Vec<[f32; 4]>,
    /// The color each LightWithIds entry last received, which its component mixes.
    pub entry_raw: Vec<[f32; 4]>,
    pub units: Vec<UnitFrame>,
    pub transforms: Vec<Trs>,
    pub active: Vec<bool>,
    pub fx: Vec<[f32; 4]>,
    pub tex_index: Vec<i32>,
    /// LightManager's five slots.
    pub dir_lights: [DirSlot; 5],
    /// _LightProbeLightBakeIdA..F / _LightmapLightBakeIdA..F, already linear
    pub probe_bake_ids: [[f32; 4]; 6],
    pub lightmap_bake_ids: [[f32; 4]; 6],
    /// BloomPrePassBackgroundColorsGradient.tintColor (gamma rgb); None
    pub background_tint: Option<[f32; 3]>,
    /// Chroma geometry objects' world TRS (track-driven ones after [`LightShow::frame_tracks`]).
    pub geometry: Vec<Trs>,
    /// Cinema's screens (world TRS, active), the mod's own first
    pub cinema_screens: Vec<(Trs, bool)>,
    /// Per `LightRig::geometry_materials`: MaterialColorAnimator's Material.color (gamma rgba)
    pub material_colors: Vec<Option<[f32; 4]>>,
    pub fog: environment::EnvFog,
    /// (tube unit, _colorAlphaMultiplier, bloomFogIntensityMultiplier) of the tubes Chroma changes
    pub tube_multipliers: Vec<(u32, Option<f32>, Option<f32>)>,
    /// EnvironmentSpawnRotation's angle (degrees, game sign); `_SpawnRotation`
    pub spawn_rotation: f32,
    /// TextureProcessor3D's `_LookupTexture3D`
    pub motion_lookup: Vec<[f32; 4]>,
}

/// One LightColorBeatmapEventData of a FireEffect element
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireColorEvent {
    pub time: f32,
    /// EnvironmentColorType: 0 = Color0, 1 = Color1, 2 = White.
    pub color: u32,
    pub brightness: f32,
    /// The easing into this event (EaseType as `ConvertEaseType` maps it), -1 = none.
    pub ease: i32,
    pub strobe_frequency: i32,
    pub strobe_brightness: f32,
    pub strobe_fade: bool,
}
