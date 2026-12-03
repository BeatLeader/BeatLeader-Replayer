//! Vivify (Aeroluna/Vivify 1.1.0, MIT) custom events on the song clock, seek-pure. The mod runs only on difficulties
//! that REQUIRE "Vivify" (a suggestion is not enough).
//!
//! - InstantiatePrefab: every prefab is instantiated inactive at load and activated at its event time; a second `id`
//!   that is still loaded throws at deserialization and the event is lost. Its `track` gives it Heck's
//!   TransformController, and a ParentObject on one of the tracks adopts it ([`prefab_root`]).
//! - SetMaterialProperty / SetGlobalProperty / SetRenderingSettings (and a Blit's `properties`): a constant sets the
//!   value at the event; a point definition with a duration runs a coroutine writing `Interpolate(Easing(elapsed /
//!   duration))` while `elapsed < duration` (its last value is taken as the end point); duration 0 sets
//!   `Interpolate(1)`. Coroutines run after the frame's event callbacks, oldest first, so a running coroutine
//!   overrides a later constant and the newest running one wins.
//! - Blit: a post-process entry from its time for `duration` (0 = one frame), higher `priority` first, equal
//!   priorities in event order. Material assets are shared by every renderer using them.
//! - AssignObjectPrefab: a track's set of pools starts as {null} at its first assignment; LoadMode.Single (the
//!   default) clears it first, Additive adds; a `null` asset is the default model, and a set without null hides the
//!   object's own renderers. The mod refreshes the live objects at every change.
//! - SetAnimatorProperty: parameter writes on a prefab instance's Animators.

use std::collections::{BTreeMap, HashMap};

use bsr_format::beatmap::Beatmap;
use bsr_format::timing::BpmTimeline;
use serde_json::Value;

use glam::{Mat4, Quat, Vec3};

use crate::heck::easing::Easing;
use crate::heck::points::PointType;
use crate::heck::providers::{ProviderFrame, ProviderInputs};
use crate::heck::transform::{transform_controller_local_with, ParentInverse};
use crate::heck::{bpm_at, Heck, Prop, StartTransform};
use crate::noodle::{AtTime, TrackView};
use crate::replay::ReplayTrack;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropKind {
    Texture,
    Color,
    Float,
    Vector,
    Keyword,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropSource {
    /// Floats and keywords in .x; colors default alpha 1.
    Const([f32; 4]),
    Texture(String),
    /// Index into `VivifyShow::heck.defs`.
    Def(u32),
}

#[derive(Clone, Debug)]
pub struct PropSet {
    pub id: String,
    pub kind: PropKind,
    pub source: PropSource,
}

/// The property sheet an event writes; RenderSettings / QualitySettings properties by their C# names.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// Lower-case container name.
    Material(String),
    Global,
    RenderSettings,
    QualitySettings,
}

/// The qualitySettings the engine reads (the others are counted in [`VivifyShow::unsupported`]).
pub const QUALITY_MODELLED: [&str; 9] = [
    "pixelLightCount",
    "realtimeReflectionProbes",
    "shadows",
    "shadowResolution",
    "shadowProjection",
    "shadowCascades",
    "shadowDistance",
    "shadowNearPlaneOffset",
    "shadowCascade2Split",
];

/// AssignObjectPrefab's collections: the note and debris track dictionaries, the prefab and trail lists per saber
/// (A = left).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PrefabSlot {
    ColorNote,
    AnyDirectionNote,
    BombNote,
    BurstSlider,
    BurstSliderElement,
    ColorNoteDebris,
    BurstSliderDebris,
    BurstSliderElementDebris,
    SaberA,
    SaberB,
    TrailA,
    TrailB,
}

impl PrefabSlot {
    /// The saber and trail lists (one set, {null} from the start); the others are keyed by track.
    pub fn is_list(self) -> bool {
        matches!(self, PrefabSlot::SaberA | PrefabSlot::SaberB | PrefabSlot::TrailA | PrefabSlot::TrailB)
    }
}

/// A saber trail's TrailProperties with FollowedSaberTrail.InitProperties' defaults applied.
#[derive(Clone, Debug, PartialEq)]
pub struct TrailProps {
    pub top: [f32; 3],
    pub bottom: [f32; 3],
    pub duration: f32,
    pub sampling_frequency: i32,
    pub granularity: i32,
}

/// One assignment of an AssignObjectPrefab event.
#[derive(Clone, Debug)]
pub struct AssignEvent {
    pub time: f32,
    pub ord: u32,
    pub slot: PrefabSlot,
    /// Empty for the saber lists.
    pub tracks: Vec<String>,
    /// Lower-case asset path (a material for the trails); None = `null` (the default model).
    pub asset: Option<String>,
    /// LoadMode.Single (the default) clears the set first; Additive adds.
    pub single: bool,
    pub trail: Option<TrailProps>,
}

#[derive(Clone, Debug)]
pub struct PropEvent {
    pub time: f32,
    /// Seconds.
    pub duration: f32,
    pub easing: Easing,
    pub target: Target,
    pub props: Vec<PropSet>,
    pub ord: u32,
}

#[derive(Clone, Debug, Default)]
pub struct TransformData {
    pub position: Option<[f32; 3]>,
    pub local_position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub local_rotation: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
}

#[derive(Clone, Debug)]
pub struct PrefabEvent {
    pub time: f32,
    /// Lower-case asset path.
    pub asset: String,
    pub id: Option<String>,
    pub tracks: Vec<String>,
    pub transform: TransformData,
    /// DestroyObject's time.
    pub destroyed: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlitOrder {
    BeforeSkybox,
    AfterSkybox,
    BeforeOpaque,
    AfterOpaque,
    BeforeAlpha,
    AfterAlpha,
    BeforeMainEffect,
    AfterMainEffect,
}

#[derive(Clone, Debug)]
pub struct BlitEvent {
    pub time: f32,
    pub duration: f32,
    pub asset: Option<String>,
    pub priority: i32,
    /// None = every pass (Graphics.Blit pass -1).
    pub pass: Option<i32>,
    pub order: BlitOrder,
    pub source: String,
    pub destinations: Vec<String>,
    pub ord: u32,
}

/// CreateScreenTexture: a render texture by `id` (a global texture of that name for the shaders) at the camera's size
/// (or `width` / `height`) divided by the ratios, in the camera's format unless `format` names one. A second event of
/// the same id replaces the first.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTextureEvent {
    pub time: f32,
    pub id: String,
    pub x_ratio: f32,
    pub y_ratio: f32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub format: Option<String>,
    /// FilterMode name.
    pub filter: Option<String>,
    pub destroyed: Option<f32>,
}

/// A camera's culling (CullingTextureTracker): the tracks' objects drawn alone (`whitelist`) or left out.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CullingT {
    pub tracks: Vec<String>,
    pub whitelist: bool,
}

/// CameraProperty: each field set by the event (`Some`) or left as it was; a set field's `None` (JSON null) resets it
/// to the camera's own.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct CameraProps {
    /// DepthTextureMode flags, OR-ed with the camera's own.
    pub depth_texture_mode: Option<Option<u32>>,
    /// CameraClearFlags.
    pub clear_flags: Option<Option<u32>>,
    pub background_color: Option<Option<[f32; 4]>>,
    pub culling: Option<Option<CullingT>>,
    pub bloom_pre_pass: Option<Option<bool>>,
    pub main_effect: Option<Option<bool>>,
}

/// CreateCamera: a second camera at the main camera's pose rendering into the global texture `texture` (its depth into
/// `depth_texture`).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraEvent {
    pub time: f32,
    pub id: String,
    pub texture: Option<String>,
    pub depth_texture: Option<String>,
    pub props: CameraProps,
    pub destroyed: Option<f32>,
}

/// SetCameraProperty on the cameras of `id` ("_Main" by default).
#[derive(Clone, Debug, PartialEq)]
pub struct CameraPropEvent {
    pub time: f32,
    pub id: String,
    pub props: CameraProps,
}

/// AnimatorPropertyType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimatorKind {
    Bool,
    Float,
    Integer,
    Trigger,
}

/// A constant is in .x: a bool 0 / 1, a trigger 1 = SetTrigger / 0 = ResetTrigger.
#[derive(Clone, Debug)]
pub struct AnimatorProp {
    pub name: String,
    pub kind: AnimatorKind,
    pub source: PropSource,
}

/// SetAnimatorProperty: on every Animator the prefab instance `id` has at its time (active at its spawn). Durations in
/// seconds.
#[derive(Clone, Debug)]
pub struct AnimatorEvent {
    pub time: f32,
    pub duration: f32,
    pub easing: Easing,
    pub id: String,
    pub props: Vec<AnimatorProp>,
}

/// What the SetAnimatorProperty events write into one parameter of one prefab instance's Animators: (song time, value)
/// writes (a coroutine sampled once per `dt`, its end point last) and trigger sets / resets.
#[derive(Clone, Debug, Default)]
pub struct AnimatorWrites {
    pub name: String,
    pub kind: Option<AnimatorKind>,
    pub writes: Vec<(f32, f32)>,
    pub triggers: Vec<(f32, bool)>,
}

/// The event lists are in event order.
#[derive(Clone, Debug, Default)]
pub struct VivifyShow {
    pub heck: Heck,
    pub prefabs: Vec<PrefabEvent>,
    pub props: Vec<PropEvent>,
    pub blits: Vec<BlitEvent>,
    pub assigns: Vec<AssignEvent>,
    pub animator_events: Vec<AnimatorEvent>,
    pub screen_textures: Vec<ScreenTextureEvent>,
    pub cameras: Vec<CameraEvent>,
    pub camera_props: Vec<CameraPropEvent>,
    /// Event types and features read but not modelled, with counts.
    pub unsupported: BTreeMap<String, usize>,
    /// Events the mod drops (malformed data).
    pub dropped: usize,
    pub providers: ShowProviders,
}

/// Heck's base providers as the property events read them: one BaseProviderManager per level, so Vivify definitions
/// read the same live values as Heck's own. `now` is at the frame's time (a running coroutine reads the values of the
/// frame it writes in); a provider-fed event that ended keeps the values of its last write: a duration-0 event's
/// callback frame, a coroutine's last frame before its end.
#[derive(Clone, Debug, Default)]
pub struct ShowProviders {
    /// At the last [`VivifyShow::set_providers`] time.
    pub now: ProviderFrame,
    /// Per provider-fed event (index into `VivifyShow::props`): the values of its last write, once it happened.
    frozen: HashMap<usize, ProviderFrame>,
    /// Indices into `VivifyShow::props`.
    events: Vec<usize>,
    /// The color inputs the frozen values were made with.
    colors: [[f32; 4]; 11],
}

impl ShowProviders {
    /// The provider-fed property events (indices into `VivifyShow::props`).
    pub fn events(&self) -> &[usize] {
        &self.events
    }
}

/// The events writing one property of one target, by start time ([`VivifyShow::writers`]).
#[derive(Clone, Debug, Default)]
pub struct Writers {
    events: Vec<usize>,
    starts: Vec<f32>,
    max_duration: f32,
}

impl Writers {
    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    V([f32; 4]),
    Texture(String),
}

/// The difficulty's info `_requirements` / v4 `requirements` name Vivify.
pub fn requires_vivify(difficulty_custom_data: Option<&str>) -> bool {
    let Some(text) = difficulty_custom_data else { return false };
    let Ok(v) = serde_json::from_str::<Value>(text) else { return false };
    ["_requirements", "requirements"].iter().any(|k| {
        v.get(*k).and_then(|r| r.as_array()).is_some_and(|a| a.iter().any(|x| x.as_str() == Some("Vivify")))
    })
}

/// Heck's TransformController on an InstantiatePrefab instance's root over `rest` (its local pose after
/// TransformData.Apply): (the ParentObject world matrix it hangs under, identity for a scene root; its local pose).
///
/// A ParentObject whose AssignTrackParent already fired on one of the tracks adopts the instance at the callback; a
/// later one takes it in its ParentObject.Init. Like Chroma's environment objects with tracks, a scene root's pose is
/// the track values now over the rest pose; an adopted root keeps its pose under the parent from the controller's last
/// write and rides the parent's later moves. Not modelled: Heck's one-frame delay, the left-handed mirror.
pub fn prefab_root<V: TrackView>(view: &V, tracks: &[u32], spawn: f32, rest: (Vec3, Quat, Vec3)) -> (Mat4, (Vec3, Quat, Vec3)) {
    let heck = view.heck();
    let t = view.time();
    let providers = view.providers();
    let start = |(p, r, s): (Vec3, Quat, Vec3)| StartTransform { position: None, local_position: Some(p), rotation: None, local_rotation: Some(r), scale: Some(s) };
    let now = |p: Prop| crate::lights::environment::controller_value(tracks, p, heck.v2, |tr| view.value(tr, p));
    let Some(a) = crate::noodle::object_parent(heck, tracks, spawn, t) else {
        return (Mat4::IDENTITY, transform_controller_local_with(&start(rest), &now, None));
    };
    // the hand-over: at the callback when the assignment fired first (the ParentObject at its pose then), else in
    // ParentObject.Init (the new ParentObject at its creation pose)
    let rest_m = Mat4::from_scale_rotation_translation(rest.2, rest.1, rest.0);
    let attach = a.t.max(spawn);
    let pa = if a.t <= spawn {
        crate::noodle::parent_world(&AtTime { heck, t: spawn, providers }, a, false, 0)
    } else {
        crate::lights::environment::creation_world(heck, a, providers)
    };
    let under = if a.world_position_stays { pa.inverse() * rest_m } else { rest_m };
    let (s0, r0, p0) = under.to_scale_rotation_translation();
    let pw = crate::noodle::parent_world(view, a, false, 0);
    // the controller's last write: the hand-over, or a later update of one of its tracks
    let tw = tracks.iter().map(|&tr| heck.last_update_time(tr, t)).fold(attach, f32::max).min(t);
    let local = if tw >= t {
        transform_controller_local_with(&start((p0, r0, s0)), &now, Some(ParentInverse::of(pw)))
    } else {
        let pwt = if tw <= attach { pa } else { crate::noodle::parent_world(&AtTime { heck, t: tw, providers }, a, false, 0) };
        let then = |p: Prop| crate::lights::environment::controller_value(tracks, p, heck.v2, |tr| heck.value_at(tr, p, tw, providers));
        transform_controller_local_with(&start((p0, r0, s0)), &then, Some(ParentInverse::of(pwt)))
    };
    (pw, local)
}

fn vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    let a = v?.as_array()?;
    if a.len() < 3 {
        return None;
    }
    Some([a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32])
}

/// When an event's value was last written: an ended coroutine at its end, a constant at its time.
fn write_time(e: &PropEvent, p: &PropSet) -> f32 {
    if matches!(p.source, PropSource::Def(_)) && e.duration > 0.0 {
        e.time + e.duration
    } else {
        e.time
    }
}

fn kind_of(s: &str) -> Option<PropKind> {
    Some(match s {
        "Texture" => PropKind::Texture,
        "Color" => PropKind::Color,
        "Float" => PropKind::Float,
        "Vector" => PropKind::Vector,
        "Keyword" => PropKind::Keyword,
        _ => return None,
    })
}

/// CameraProperty.CreateCameraProperty: each present key sets its field (null resets it). None: a malformed value (the
/// mod throws: the event is lost).
fn camera_props(v: &Value) -> Option<CameraProps> {
    let o = v.as_object()?;
    let mut p = CameraProps::default();
    if let Some(x) = o.get("depthTextureMode") {
        p.depth_texture_mode = Some(match x {
            Value::Null => None,
            Value::Array(a) => {
                let mut m = 0u32;
                for s in a {
                    m |= match s.as_str()? {
                        "None" => 0,
                        "Depth" => 1,
                        "DepthNormals" => 2,
                        "MotionVectors" => 4,
                        _ => return None,
                    };
                }
                Some(m)
            }
            _ => return None,
        });
    }
    if let Some(x) = o.get("clearFlags") {
        p.clear_flags = Some(match x {
            Value::Null => None,
            Value::String(s) => Some(match s.as_str() {
                "Skybox" => 1,
                "SolidColor" | "Color" => 2,
                "Depth" => 3,
                "Nothing" => 4,
                _ => return None,
            }),
            _ => return None,
        });
    }
    if let Some(x) = o.get("backgroundColor") {
        p.background_color = Some(match x {
            Value::Null => None,
            Value::Array(a) => {
                let f: Vec<f32> = a.iter().map(|v| v.as_f64().map(|f| f as f32)).collect::<Option<Vec<f32>>>()?;
                if f.len() < 3 {
                    return None;
                }
                Some([f[0], f[1], f[2], f.get(3).copied().unwrap_or(1.0)])
            }
            _ => return None,
        });
    }
    if let Some(x) = o.get("culling") {
        p.culling = Some(match x {
            Value::Null => None,
            Value::Object(c) => Some(CullingT { tracks: c.get("track").map(crate::heck::track_names).unwrap_or_default(), whitelist: c.get("whitelist").and_then(|w| w.as_bool()).unwrap_or(false) }),
            _ => return None,
        });
    }
    for (key, field) in [("bloomPrePass", &mut p.bloom_pre_pass), ("mainEffect", &mut p.main_effect)] {
        if let Some(x) = o.get(key) {
            *field = Some(match x {
                Value::Null => None,
                Value::Bool(b) => Some(*b),
                _ => return None,
            });
        }
    }
    Some(p)
}

impl VivifyShow {
    /// The CreateScreenTexture textures live at `t`.
    pub fn screen_textures_at(&self, t: f32) -> impl Iterator<Item = &ScreenTextureEvent> + '_ {
        self.screen_textures.iter().filter(move |s| s.time <= t && s.destroyed.is_none_or(|d| t < d))
    }

    /// The properties of camera `id` at `t`: the camera's own (a CreateCamera's), then every SetCameraProperty on that
    /// id in time order, each set field replacing the value.
    pub fn camera_props_at(&self, id: &str, t: f32, own: Option<&CameraProps>) -> CameraProps {
        let mut out = own.cloned().unwrap_or_default();
        for e in self.camera_props.iter().filter(|e| e.id == id && e.time <= t) {
            let p = &e.props;
            if p.depth_texture_mode.is_some() {
                out.depth_texture_mode = p.depth_texture_mode;
            }
            if p.clear_flags.is_some() {
                out.clear_flags = p.clear_flags;
            }
            if p.background_color.is_some() {
                out.background_color = p.background_color;
            }
            if p.culling.is_some() {
                out.culling = p.culling.clone();
            }
            if p.bloom_pre_pass.is_some() {
                out.bloom_pre_pass = p.bloom_pre_pass;
            }
            if p.main_effect.is_some() {
                out.main_effect = p.main_effect;
            }
        }
        out
    }
}

fn order_of(s: &str) -> Option<BlitOrder> {
    use BlitOrder::*;
    Some(match s {
        "BeforeSkybox" => BeforeSkybox,
        "AfterSkybox" => AfterSkybox,
        "BeforeOpaque" => BeforeOpaque,
        "AfterOpaque" => AfterOpaque,
        "BeforeAlpha" => BeforeAlpha,
        "AfterAlpha" => AfterAlpha,
        "BeforeMainEffect" => BeforeMainEffect,
        "AfterMainEffect" => AfterMainEffect,
        _ => return None,
    })
}

/// The assignments of one AssignObjectPrefab event; None when the mod's deserialization throws (the event is lost).
fn parse_assign(d: &Value, time: f32, ord: u32) -> Option<Vec<AssignEvent>> {
    let obj = d.as_object()?;
    let single = match obj.get("loadMode") {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => match s.as_str() {
            "Single" => true,
            "Additive" => false,
            _ => return None,
        },
        _ => return None,
    };
    // a missing key is string.Empty (that part not assigned); `null` assigns the default model
    let asset_of = |o: &serde_json::Map<String, Value>, key: &str| -> Option<Option<String>> {
        match o.get(key) {
            None => None,
            Some(Value::String(s)) if s.is_empty() => None,
            Some(Value::String(s)) => Some(Some(s.to_ascii_lowercase())),
            Some(_) => Some(None),
        }
    };
    let mut out = Vec::new();
    for (key, value) in obj.iter().filter(|(k, _)| *k != "loadMode") {
        let o = value.as_object()?;
        if key == "saber" {
            let kind = match o.get("type").and_then(|x| x.as_str())? {
                "Left" => 1,
                "Right" => 2,
                "Both" => 3,
                _ => return None,
            };
            let v3 = |k: &str, def: [f32; 3]| vec3(o.get(k)).unwrap_or(def);
            let trail = TrailProps {
                top: v3("trailTopPos", [0.0, 0.0, 1.0]),
                bottom: v3("trailBottomPos", [0.0, 0.0, 0.0]),
                duration: o.get("trailDuration").and_then(|x| x.as_f64()).map_or(0.4, |x| x as f32),
                sampling_frequency: o.get("trailSamplingFrequency").and_then(|x| x.as_i64()).map_or(50, |x| x as i32),
                granularity: o.get("trailGranularity").and_then(|x| x.as_i64()).map_or(60, |x| x as i32),
            };
            for (bit, prefab, trail_slot) in [(1, PrefabSlot::SaberA, PrefabSlot::TrailA), (2, PrefabSlot::SaberB, PrefabSlot::TrailB)] {
                if kind & bit == 0 {
                    continue;
                }
                if let Some(asset) = asset_of(o, "asset") {
                    out.push(AssignEvent { time, ord, slot: prefab, tracks: Vec::new(), asset, single, trail: None });
                }
                if let Some(asset) = asset_of(o, "trailAsset") {
                    out.push(AssignEvent { time, ord, slot: trail_slot, tracks: Vec::new(), asset, single, trail: Some(trail.clone()) });
                }
            }
            continue;
        }
        let (main, debris) = match key.as_str() {
            "colorNotes" => (PrefabSlot::ColorNote, Some(PrefabSlot::ColorNoteDebris)),
            "bombNotes" => (PrefabSlot::BombNote, None),
            "burstSliders" => (PrefabSlot::BurstSlider, Some(PrefabSlot::BurstSliderDebris)),
            "burstSliderElements" => (PrefabSlot::BurstSliderElement, Some(PrefabSlot::BurstSliderElementDebris)),
            _ => continue,
        };
        let tracks = o.get("track").map(crate::heck::track_names).unwrap_or_default();
        if let Some(asset) = asset_of(o, "asset") {
            out.push(AssignEvent { time, ord, slot: main, tracks: tracks.clone(), asset, single, trail: None });
        }
        if let Some(asset) = asset_of(o, "debrisAsset") {
            // bombs have no debris dictionary: the entry's remaining parts are skipped
            let Some(slot) = debris else { continue };
            out.push(AssignEvent { time, ord, slot, tracks: tracks.clone(), asset, single, trail: None });
        }
        if key == "colorNotes" {
            if let Some(asset) = asset_of(o, "anyDirectionAsset") {
                out.push(AssignEvent { time, ord, slot: PrefabSlot::AnyDirectionNote, tracks, asset, single, trail: None });
            }
        }
    }
    Some(out)
}

impl VivifyShow {
    /// The set of pools `slot` has for `track` at `t` (`track` is ignored for the saber lists), in the order they were
    /// added: None while the track was never assigned; a None asset is the default model's null pool (an asset the
    /// bundle lacks is a null pool too: the engine maps it).
    pub fn pools(&self, slot: PrefabSlot, track: &str, t: f32) -> Option<Vec<Option<String>>> {
        let mut set: Option<Vec<Option<String>>> = slot.is_list().then(|| vec![None]);
        for e in self.assigns.iter().filter(|e| e.slot == slot && e.time <= t) {
            if !slot.is_list() && !e.tracks.iter().any(|x| x == track) {
                continue;
            }
            let s = set.get_or_insert_with(|| vec![None]);
            if e.single {
                s.clear();
            }
            if !s.contains(&e.asset) {
                s.push(e.asset.clone());
            }
        }
        set
    }

    /// The TrailProperties of the trail list's newest assignment of `asset` at `t`.
    pub fn trail_props(&self, slot: PrefabSlot, asset: &str, t: f32) -> Option<&TrailProps> {
        self.assigns.iter().rev().filter(|e| e.slot == slot && e.time <= t && e.asset.as_deref() == Some(asset)).find_map(|e| e.trail.as_ref())
    }

    /// The difficulty's Vivify events (the caller checks [`requires_vivify`]).
    pub fn new(beatmap: &Beatmap, timeline: &BpmTimeline) -> VivifyShow {
        let mut show = VivifyShow { heck: Heck::begin(beatmap), ..Default::default() };
        let mut live_ids: Vec<String> = Vec::new();
        for (ord, ev) in beatmap.custom_events.iter().enumerate() {
            let Some(raw) = ev.data.as_deref() else { continue };
            let Ok(d) = serde_json::from_str::<Value>(raw.get()) else { continue };
            let time = timeline.beat_to_time(ev.beat);
            let bpm = bpm_at(timeline, ev.beat);
            let duration = |d: &Value| 60.0 * d.get("duration").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32 / bpm;
            let easing = |d: &Value| d.get("easing").and_then(|x| x.as_str()).and_then(Easing::parse).unwrap_or(Easing::Linear);
            match ev.kind.as_str() {
                "InstantiatePrefab" => {
                    let Some(asset) = d.get("asset").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    let id = d.get("id").and_then(|x| x.as_str()).map(str::to_string);
                    if let Some(id) = &id {
                        if live_ids.contains(id) {
                            show.dropped += 1;
                            continue;
                        }
                        live_ids.push(id.clone());
                    }
                    let tracks = d.get("track").map(crate::heck::track_names).unwrap_or_default();
                    show.prefabs.push(PrefabEvent {
                        time,
                        asset: asset.to_ascii_lowercase(),
                        id,
                        tracks,
                        transform: TransformData {
                            position: vec3(d.get("position")),
                            local_position: vec3(d.get("localPosition")),
                            rotation: vec3(d.get("rotation")),
                            local_rotation: vec3(d.get("localRotation")),
                            scale: vec3(d.get("scale")),
                        },
                        destroyed: None,
                    });
                }
                "DestroyObject" => {
                    let ids: Vec<String> = match d.get("id") {
                        Some(Value::String(s)) => vec![s.clone()],
                        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                        _ => {
                            show.dropped += 1;
                            continue;
                        }
                    };
                    for id in ids {
                        live_ids.retain(|x| *x != id);
                        if let Some(p) = show.prefabs.iter_mut().rev().find(|p| p.id.as_deref() == Some(id.as_str()) && p.destroyed.is_none()) {
                            p.destroyed = Some(time);
                        }
                        if let Some(c) = show.cameras.iter_mut().rev().find(|c| c.id == id && c.destroyed.is_none()) {
                            c.destroyed = Some(time);
                        }
                        if let Some(s) = show.screen_textures.iter_mut().rev().find(|s| s.id == id && s.destroyed.is_none()) {
                            s.destroyed = Some(time);
                        }
                    }
                }
                "SetMaterialProperty" | "SetGlobalProperty" => {
                    let target = if ev.kind == "SetGlobalProperty" {
                        Target::Global
                    } else {
                        match d.get("asset").and_then(|x| x.as_str()) {
                            Some(a) => Target::Material(a.to_ascii_lowercase()),
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        }
                    };
                    match show.parse_props(d.get("properties")) {
                        Some(props) => show.props.push(PropEvent { time, duration: duration(&d), easing: easing(&d), target, props, ord: ord as u32 }),
                        None => show.dropped += 1,
                    }
                }
                "Blit" => {
                    let asset = d.get("asset").and_then(|x| x.as_str()).map(|s| s.to_ascii_lowercase());
                    let order = match d.get("order").and_then(|x| x.as_str()) {
                        None => BlitOrder::AfterMainEffect,
                        Some(s) => match order_of(s) {
                            Some(o) => o,
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        },
                    };
                    let destinations = match d.get("destination") {
                        None => vec!["_Main".to_string()],
                        Some(Value::String(s)) => vec![s.clone()],
                        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
                        _ => {
                            show.dropped += 1;
                            continue;
                        }
                    };
                    let dur = duration(&d);
                    if let (Some(a), Some(p)) = (&asset, d.get("properties")) {
                        match show.parse_props(Some(p)) {
                            Some(props) => show.props.push(PropEvent { time, duration: dur, easing: easing(&d), target: Target::Material(a.clone()), props, ord: ord as u32 }),
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        }
                    }
                    let source = d.get("source").and_then(|x| x.as_str()).unwrap_or("_Main").to_string();
                    if source != "_Main" || destinations.iter().any(|x| x != "_Main") || order != BlitOrder::AfterMainEffect {
                        *show.unsupported.entry("Blit.source/destination/order".into()).or_default() += 1;
                    }
                    show.blits.push(BlitEvent {
                        time,
                        duration: dur,
                        asset,
                        priority: d.get("priority").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                        pass: d.get("pass").and_then(|x| x.as_i64()).map(|p| p as i32),
                        order,
                        source,
                        destinations,
                        ord: ord as u32,
                    });
                }
                "AssignObjectPrefab" => match parse_assign(&d, time, ord as u32) {
                    Some(list) => show.assigns.extend(list),
                    None => show.dropped += 1,
                },
                "SetRenderingSettings" => {
                    // every category but duration / easing must be an object; null values are skipped
                    let Some(obj) = d.as_object() else {
                        show.dropped += 1;
                        continue;
                    };
                    let (mut list, mut quality) = (Vec::new(), Vec::new());
                    let mut ok = true;
                    for (category, props) in obj.iter().filter(|(k, _)| *k != "duration" && *k != "easing") {
                        let Some(props) = props.as_object() else {
                            ok = false;
                            break;
                        };
                        for (key, value) in props.iter().filter(|(_, v)| !v.is_null()) {
                            // a bool setting (`fog`) goes through the float handler (Convert.ToBoolean)
                            let value = match value {
                                Value::Bool(b) => serde_json::json!(*b as i32),
                                v => v.clone(),
                            };
                            if category == "qualitySettings" {
                                if !QUALITY_MODELLED.contains(&key.as_str()) {
                                    *show.unsupported.entry(format!("SetRenderingSettings.{category}.{key}")).or_default() += 1;
                                }
                                quality.push(serde_json::json!({"id": key, "type": "Float", "value": value}));
                                continue;
                            }
                            if category != "renderSettings" {
                                *show.unsupported.entry(format!("SetRenderingSettings.{category}.{key}")).or_default() += 1;
                                continue;
                            }
                            let kind = match key.as_str() {
                                "ambientEquatorColor" | "ambientGroundColor" | "ambientLight" | "ambientSkyColor" | "fogColor" | "subtractiveShadowColor" => "Vector",
                                // the sun (a prefab instance's Light by id) and the skybox (a material) are names
                                "sun" | "skybox" => "Texture",
                                _ => "Float",
                            };
                            list.push(serde_json::json!({"id": key, "type": kind, "value": value}));
                        }
                    }
                    if !ok {
                        show.dropped += 1;
                        continue;
                    }
                    for (target, list) in [(Target::RenderSettings, list), (Target::QualitySettings, quality)] {
                        if list.is_empty() {
                            continue;
                        }
                        match show.parse_props(Some(&Value::Array(list))) {
                            Some(props) => show.props.push(PropEvent { time, duration: duration(&d), easing: easing(&d), target, props, ord: ord as u32 }),
                            None => show.dropped += 1,
                        }
                    }
                }
                "SetAnimatorProperty" => match show.parse_animator(&d) {
                    Some((id, props)) => show.animator_events.push(AnimatorEvent { time, duration: duration(&d), easing: easing(&d), id, props }),
                    None => show.dropped += 1,
                },
                "CreateScreenTexture" => {
                    let Some(id) = d.get("id").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    // a live id throws: the event is lost
                    if show.screen_textures.iter().any(|s| s.id == id && s.destroyed.is_none()) {
                        show.dropped += 1;
                        continue;
                    }
                    let f = |k: &str| d.get(k).and_then(|x| x.as_f64());
                    show.screen_textures.push(ScreenTextureEvent {
                        time,
                        id: id.to_string(),
                        x_ratio: f("xRatio").unwrap_or(1.0) as f32,
                        y_ratio: f("yRatio").unwrap_or(1.0) as f32,
                        width: f("width").map(|w| w as u32),
                        height: f("height").map(|h| h as u32),
                        format: d.get("colorFormat").and_then(|x| x.as_str()).map(str::to_string),
                        filter: d.get("filterMode").and_then(|x| x.as_str()).map(str::to_string),
                        destroyed: None,
                    });
                }
                "CreateCamera" => {
                    let Some(id) = d.get("id").and_then(|x| x.as_str()) else {
                        show.dropped += 1;
                        continue;
                    };
                    let props = match d.get("properties") {
                        Some(p) => match camera_props(p) {
                            Some(p) => p,
                            None => {
                                show.dropped += 1;
                                continue;
                            }
                        },
                        None => CameraProps::default(),
                    };
                    show.cameras.push(CameraEvent {
                        time,
                        id: id.to_string(),
                        texture: d.get("texture").and_then(|x| x.as_str()).map(str::to_string),
                        depth_texture: d.get("depthTexture").and_then(|x| x.as_str()).map(str::to_string),
                        props,
                        destroyed: None,
                    });
                }
                "SetCameraProperty" => {
                    let Some(props) = d.get("properties").and_then(camera_props) else {
                        show.dropped += 1;
                        continue;
                    };
                    let id = d.get("id").and_then(|x| x.as_str()).unwrap_or("_Main").to_string();
                    show.camera_props.push(CameraPropEvent { time, id, props });
                }
                _ => {}
            }
        }
        // the property events whose point definitions read a base provider
        let heck = &show.heck;
        show.providers.events = (0..show.props.len())
            .filter(|&i| show.props[i].props.iter().any(|p| matches!(p.source, PropSource::Def(d) if heck.defs[d as usize].dynamic)))
            .collect();
        show
    }

    fn parse_props(&mut self, v: Option<&Value>) -> Option<Vec<PropSet>> {
        let list = v?.as_array()?;
        let mut out = Vec::new();
        for p in list {
            let id = p.get("id")?.as_str()?.to_string();
            let kind = kind_of(p.get("type")?.as_str()?)?;
            let value = p.get("value")?;
            let source = match (kind, value) {
                (PropKind::Texture, v) => PropSource::Texture(v.as_str().unwrap_or("").to_ascii_lowercase()),
                (PropKind::Keyword, Value::Bool(b)) => PropSource::Const([*b as i32 as f32, 0.0, 0.0, 0.0]),
                (PropKind::Float, Value::Number(n)) => PropSource::Const([n.as_f64()? as f32, 0.0, 0.0, 0.0]),
                // a flat color / vector of numbers is a constant (colors default alpha 1); a flat list holding a string
                // (a base provider or a flag) is a one-point definition at time 0
                (_, Value::Array(a)) if !a.iter().any(|x| x.is_array() || x.is_string()) && kind != PropKind::Float && kind != PropKind::Keyword => {
                    let f: Vec<f32> = a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
                    PropSource::Const([f.first().copied().unwrap_or(0.0), f.get(1).copied().unwrap_or(0.0), f.get(2).copied().unwrap_or(0.0), f.get(3).copied().unwrap_or(if kind == PropKind::Color { 1.0 } else { 0.0 })])
                }
                (_, v) => {
                    // a point definition: an inline list or a name
                    let ty = match kind {
                        PropKind::Color | PropKind::Vector => PointType::Vec4,
                        _ => PointType::Float,
                    };
                    let raw = serde_json::value::to_raw_value(v).ok()?;
                    match self.heck.def(&raw, ty) {
                        Ok(Some(i)) => PropSource::Def(i),
                        _ => return None,
                    }
                }
            };
            out.push(PropSet { id, kind, source });
        }
        Some(out)
    }

    /// SetAnimatorPropertyData: a Trigger's `value` defaults to true; an inline list is a point definition, anything
    /// else a constant.
    fn parse_animator(&mut self, d: &Value) -> Option<(String, Vec<AnimatorProp>)> {
        let id = d.get("id")?.as_str()?.to_string();
        let mut props = Vec::new();
        for p in d.get("properties")?.as_array()? {
            let name = p.get("id")?.as_str()?.to_string();
            let kind = match p.get("type")?.as_str()? {
                "Bool" => AnimatorKind::Bool,
                "Float" => AnimatorKind::Float,
                "Integer" => AnimatorKind::Integer,
                "Trigger" => AnimatorKind::Trigger,
                _ => return None,
            };
            let value = match (kind, p.get("value")) {
                (AnimatorKind::Trigger, None) => &Value::Bool(true),
                (_, v) => v?,
            };
            let source = match value {
                Value::Array(_) => {
                    let raw = serde_json::value::to_raw_value(value).ok()?;
                    match self.heck.def(&raw, PointType::Float) {
                        Ok(Some(i)) => PropSource::Def(i),
                        _ => return None,
                    }
                }
                Value::Bool(b) => PropSource::Const([*b as i32 as f32, 0.0, 0.0, 0.0]),
                v => PropSource::Const([v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))? as f32, 0.0, 0.0, 0.0]),
            };
            props.push(AnimatorProp { name, kind, source });
        }
        Some((id, props))
    }

    /// The writes SetAnimatorProperty makes into prefab instance `instance`'s Animators while it is the live instance
    /// of its id, per parameter; animated writes sampled every `dt` seconds. Mod bug not ported: Integer properties go
    /// through SetFloat, which Unity refuses.
    pub fn animator_writes(&self, instance: usize, dt: f32) -> Vec<AnimatorWrites> {
        let Some(p) = self.prefabs.get(instance) else { return Vec::new() };
        let Some(id) = p.id.as_deref() else { return Vec::new() };
        let end = p.destroyed.unwrap_or(f32::INFINITY);
        let mut out: Vec<AnimatorWrites> = Vec::new();
        for e in self.animator_events.iter().filter(|e| e.id == id && e.time >= p.time && e.time < end) {
            for prop in &e.props {
                let i = match out.iter().position(|w| w.name == prop.name) {
                    Some(i) => i,
                    None => {
                        out.push(AnimatorWrites { name: prop.name.clone(), kind: Some(prop.kind), ..Default::default() });
                        out.len() - 1
                    }
                };
                let w = &mut out[i];
                // provider-fed writes are not modelled (the plan is made once per instance; no surveyed map has one)
                let at = |k: f32| match self.source_at(&prop.source, k, &ProviderFrame::default()) {
                    PropValue::V(v) => v[0],
                    PropValue::Texture(_) => 0.0,
                };
                match (prop.kind, &prop.source) {
                    (AnimatorKind::Trigger, s) => {
                        let set = match s {
                            PropSource::Const(c) => c[0] != 0.0,
                            _ => true,
                        };
                        w.triggers.push((e.time, set));
                    }
                    (kind, PropSource::Def(_)) => {
                        let ease = e.easing;
                        let map = |x: f32| if kind == AnimatorKind::Bool { (x >= 1.0) as i32 as f32 } else { x };
                        if e.duration <= 0.0 {
                            w.writes.push((e.time, map(at(1.0))));
                        } else {
                            let n = ((e.duration / dt).ceil() as usize).max(1);
                            for k in 0..n {
                                let x = k as f32 * dt;
                                w.writes.push((e.time + x, map(at(ease.apply((x / e.duration).min(1.0))))));
                            }
                            w.writes.push((e.time + e.duration, map(at(ease.apply(1.0)))));
                        }
                    }
                    (_, PropSource::Const(c)) => w.writes.push((e.time, c[0])),
                    _ => {}
                }
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.prefabs.is_empty() && self.props.is_empty() && self.blits.is_empty() && self.assigns.is_empty()
    }

    /// The prefab instances active at `t` (indices into `prefabs`).
    pub fn active_prefabs(&self, t: f32) -> impl Iterator<Item = usize> + '_ {
        self.prefabs.iter().enumerate().filter(move |(_, p)| p.time <= t && p.destroyed.is_none_or(|d| t < d)).map(|(i, _)| i)
    }

    /// Every (target, property, kind) any event writes.
    pub fn touched(&self) -> Vec<(Target, String, PropKind)> {
        let mut v: Vec<(Target, String, PropKind)> =
            self.props.iter().flat_map(|e| e.props.iter().map(move |p| (e.target.clone(), p.id.clone(), p.kind))).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The base providers' values at song time `t` for the property events ([`ShowProviders`]); the last-write values
    /// are made once per event (seek-pure). `rig`: the AssignPlayerToTrack Root rig's world matrix at a time.
    pub fn set_providers(&mut self, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, rig: Option<&dyn Fn(f32) -> Mat4>) {
        let keys = &self.heck.providers;
        if keys.is_empty() {
            return;
        }
        let sp = &mut self.providers;
        if sp.colors != inputs.colors {
            sp.frozen.clear();
            sp.colors = inputs.colors;
        }
        // a pcref capture's freeze needs nothing more: timeScale 0 holds Heck's smoothing at the crossing frame
        keys.evaluate(t, replay, inputs, rig, &mut sp.now);
        for &i in &sp.events {
            if sp.frozen.contains_key(&i) {
                continue;
            }
            let e = &self.props[i];
            let at = if e.duration > 0.0 {
                if t - e.time < e.duration {
                    continue;
                }
                // the last frame with elapsed < duration (a callback frame already past the end writes Interpolate(1)
                // there)
                replay.frame_before(e.time + e.duration).max(replay.delivery_time(e.time))
            } else {
                if e.time > t {
                    continue;
                }
                replay.delivery_time(e.time)
            };
            let mut pf = ProviderFrame::default();
            keys.evaluate(at, replay, inputs, rig, &mut pf);
            sp.frozen.insert(i, pf);
        }
    }

    /// [`VivifyShow::set_providers`] with the level's replay, inputs and Heck's player rig.
    pub fn set_level_providers(&mut self, t: f32, level: &crate::level::Level) {
        if self.heck.providers.is_empty() {
            return;
        }
        let heck = level.heck.as_deref();
        let player = |at: f32| heck.and_then(|h| h.player_matrix_at(at)).unwrap_or(Mat4::IDENTITY);
        let rig: Option<&dyn Fn(f32) -> Mat4> = match heck {
            Some(h) if !h.player[crate::heck::PLAYER_ROOT].is_empty() => Some(&player),
            _ => None,
        };
        self.set_providers(t, &level.replay, &level.provider_inputs, rig);
    }

    fn source_at(&self, s: &PropSource, k: f32, pf: &ProviderFrame) -> PropValue {
        match s {
            PropSource::Const(c) => PropValue::V(*c),
            PropSource::Texture(t) => PropValue::Texture(t.clone()),
            PropSource::Def(i) => {
                let pv = self.heck.defs[*i as usize].at(k, pf);
                PropValue::V(match pv {
                    crate::heck::points::PValue::F(x) => [x, 0.0, 0.0, 0.0],
                    crate::heck::points::PValue::V4(v) => v.to_array(),
                    crate::heck::points::PValue::V3(v) => [v.x, v.y, v.z, 0.0],
                    crate::heck::points::PValue::Q(q) => q.to_array(),
                })
            }
        }
    }

    /// None while no event has written the property (the asset's own value).
    pub fn value(&self, target: &Target, id: &str, t: f32) -> Option<PropValue> {
        self.value_over(self.props.iter().enumerate(), target, id, t)
    }

    /// The events that write property `id` of `target`, by start time: [`VivifyShow::value_in`] over them equals
    /// [`VivifyShow::value`] without scanning every event.
    pub fn writers(&self, target: &Target, id: &str) -> Writers {
        let events: Vec<usize> = self.props.iter().enumerate().filter(|(_, e)| e.target == *target && e.props.iter().any(|p| p.id == id)).map(|(i, _)| i).collect();
        self.writers_of(events)
    }

    /// Every (target, property) any property event writes, with its events, in one pass (for [`VivifyShow::writers_of`]).
    pub fn writer_index(&self) -> std::collections::HashMap<(Target, String), Vec<usize>> {
        let mut ix: std::collections::HashMap<(Target, String), Vec<usize>> = std::collections::HashMap::new();
        for (i, e) in self.props.iter().enumerate() {
            for p in &e.props {
                let v = ix.entry((e.target.clone(), p.id.clone())).or_default();
                if v.last() != Some(&i) {
                    v.push(i);
                }
            }
        }
        ix
    }

    /// [`VivifyShow::writers`] from the events already known to write the property.
    pub fn writers_of(&self, mut events: Vec<usize>) -> Writers {
        events.sort_by(|&a, &b| self.props[a].time.total_cmp(&self.props[b].time).then(self.props[a].ord.cmp(&self.props[b].ord)));
        let starts = events.iter().map(|&i| self.props[i].time).collect();
        let max_duration = events.iter().map(|&i| self.props[i].duration.max(0.0)).fold(0.0, f32::max);
        Writers { events, starts, max_duration }
    }

    /// [`VivifyShow::value`] over [`VivifyShow::writers`]: the events started by `t`, newest first, until none of the
    /// older ones can still be running or write later than the newest write found (both bounded by the longest
    /// duration). The pick is the same: the running coroutine and the last write are maxima of (time, event order).
    pub fn value_in(&self, w: &Writers, target: &Target, id: &str, t: f32) -> Option<PropValue> {
        let cut = w.starts.partition_point(|&s| s <= t);
        let mut running: Option<(&PropEvent, &PropSet)> = None;
        let mut last: Option<(&PropEvent, &PropSet)> = None;
        let mut last_i = 0;
        for &i in w.events[..cut].iter().rev() {
            let e = &self.props[i];
            let bound = e.time + w.max_duration;
            if bound <= t && last.is_some_and(|(l, lp)| bound < write_time(l, lp)) {
                break;
            }
            if e.target != *target {
                continue;
            }
            let Some(p) = e.props.iter().rev().find(|p| p.id == id) else { continue };
            let animated = matches!(p.source, PropSource::Def(_)) && e.duration > 0.0;
            if animated && t - e.time < e.duration {
                if running.is_none_or(|(r, _)| (e.time, e.ord) >= (r.time, r.ord)) {
                    running = Some((e, p));
                }
                continue;
            }
            if last.is_none_or(|(l, lp)| (write_time(e, p), e.ord) >= (write_time(l, lp), l.ord)) {
                last = Some((e, p));
                last_i = i;
            }
        }
        self.value_of(running, last.map(|l| (last_i, l)), t)
    }

    fn value_over<'a>(&'a self, events: impl Iterator<Item = (usize, &'a PropEvent)>, target: &Target, id: &str, t: f32) -> Option<PropValue> {
        let mut running: Option<(&PropEvent, &PropSet)> = None;
        let mut last: Option<(&PropEvent, &PropSet)> = None;
        let mut last_i = 0;
        for (i, e) in events {
            if e.time > t || e.target != *target {
                continue;
            }
            let Some(p) = e.props.iter().rev().find(|p| p.id == id) else { continue };
            let animated = matches!(p.source, PropSource::Def(_)) && e.duration > 0.0;
            if animated && t - e.time < e.duration {
                // the newest running coroutine writes last
                if running.is_none_or(|(r, _)| (e.time, e.ord) >= (r.time, r.ord)) {
                    running = Some((e, p));
                }
                continue;
            }
            if last.is_none_or(|(l, lp)| (write_time(e, p), e.ord) >= (write_time(l, lp), l.ord)) {
                last = Some((e, p));
                last_i = i;
            }
        }
        self.value_of(running, last.map(|l| (last_i, l)), t)
    }

    /// The running coroutine wins over the last write (with its index in `props`). A running coroutine reads the
    /// providers of now, a last write those of its write ([`ShowProviders`]).
    fn value_of(&self, running: Option<(&PropEvent, &PropSet)>, last: Option<(usize, (&PropEvent, &PropSet))>, t: f32) -> Option<PropValue> {
        if let Some((e, p)) = running {
            let k = e.easing.apply(((t - e.time) / e.duration).min(1.0));
            return Some(self.source_at(&p.source, k, &self.providers.now));
        }
        let (i, (e, p)) = last?;
        // a constant; a definition with duration 0 (Interpolate(1)); an ended coroutine (its last frame ~ the end)
        let k = if e.duration > 0.0 { e.easing.apply(1.0) } else { 1.0 };
        let pf = self.providers.frozen.get(&i).unwrap_or(&self.providers.now);
        Some(self.source_at(&p.source, k, pf))
    }

    /// The post-process entries of `order` active at `t` in execution order (`dt`: the frame length, for duration-0
    /// entries that run one frame).
    pub fn active_blits(&self, t: f32, dt: f32, order: BlitOrder) -> Vec<&BlitEvent> {
        let mut v: Vec<&BlitEvent> = self
            .blits
            .iter()
            .filter(|b| b.order == order && b.time <= t && if b.duration > 0.0 { t - b.time < b.duration } else { t - b.time < dt.max(1e-4) })
            .collect();
        // priority high first; equal priorities oldest first
        v.sort_by(|a, b| b.priority.cmp(&a.priority).then((a.time, a.ord).partial_cmp(&(b.time, b.ord)).unwrap_or(std::cmp::Ordering::Equal)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(events: &str) -> VivifyShow {
        let text = format!(r#"{{"version":"3.2.0","customData":{{"customEvents":{events}}}}}"#);
        let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).expect("parse");
        let timeline = BpmTimeline::new(&map, 120.0);
        VivifyShow::new(&map, &timeline)
    }

    #[test]
    fn coroutine_overrides_constant_and_ends() {
        let s = show(
            r#"[{"b":0,"t":"SetMaterialProperty","d":{"asset":"A.mat","duration":4,"properties":[{"id":"_X","type":"Float","value":[[0,0],[10,1]]}]}},
                {"b":1,"t":"SetMaterialProperty","d":{"asset":"a.mat","properties":[{"id":"_X","type":"Float","value":5}]}}]"#,
        );
        let t = Target::Material("a.mat".into());
        // 4 beats at 120 BPM = 2 s of coroutine (0 -> 10); the constant 5 at 0.5 s is overwritten while it runs
        assert_eq!(s.value(&t, "_X", 0.25), Some(PropValue::V([1.25, 0.0, 0.0, 0.0])));
        assert_eq!(s.value(&t, "_X", 1.5), Some(PropValue::V([7.5, 0.0, 0.0, 0.0])));
        assert_eq!(s.value(&t, "_Y", 1.0), None);
        // after the end the coroutine's last write stays
        assert_eq!(s.value(&t, "_X", 3.0), Some(PropValue::V([10.0, 0.0, 0.0, 0.0])));
        // a constant after the coroutine's end wins from its time on
        let s2 = show(
            r#"[{"b":0,"t":"SetMaterialProperty","d":{"asset":"a.mat","duration":2,"properties":[{"id":"_X","type":"Float","value":[[0,0],[10,1]]}]}},
                {"b":4,"t":"SetMaterialProperty","d":{"asset":"a.mat","properties":[{"id":"_X","type":"Float","value":5}]}}]"#,
        );
        assert_eq!(s2.value(&t, "_X", 1.5), Some(PropValue::V([10.0, 0.0, 0.0, 0.0])));
        assert_eq!(s2.value(&t, "_X", 2.5), Some(PropValue::V([5.0, 0.0, 0.0, 0.0])));
    }

    #[test]
    fn writers_value_equals_the_full_scan() {
        // constants, coroutines of several lengths overlapping, events out of time order in the file, two targets
        let mut ev = Vec::new();
        for k in 0..60 {
            let b = ((k * 37) % 50) as f32 * 0.5;
            let (asset, dur) = (if k % 3 == 0 { "b.mat" } else { "a.mat" }, [0.0, 0.0, 1.0, 6.0, 0.5][k % 5]);
            let value = if dur > 0.0 { format!("[[{k},0],[{},1]]", k + 1) } else { format!("{k}") };
            ev.push(format!(r#"{{"b":{b},"t":"SetMaterialProperty","d":{{"asset":"{asset}","duration":{dur},"properties":[{{"id":"_X","type":"Float","value":{value}}}]}}}}"#));
        }
        let s = show(&format!("[{}]", ev.join(",")));
        let ix = s.writer_index();
        for target in [Target::Material("a.mat".into()), Target::Material("b.mat".into())] {
            let w = s.writers(&target, "_X");
            assert!(!w.is_empty());
            assert_eq!(s.writers_of(ix[&(target.clone(), "_X".to_string())].clone()).len(), w.len());
            for i in -4..140 {
                let t = i as f32 * 0.1;
                assert_eq!(s.value_in(&w, &target, "_X", t), s.value(&target, "_X", t), "{target:?} at {t}");
            }
        }
    }

    #[test]
    fn blit_order_and_lifetime() {
        let s = show(
            r#"[{"b":0,"t":"Blit","d":{"asset":"a.mat","duration":2}},{"b":0,"t":"Blit","d":{"asset":"b.mat","duration":2,"priority":1}},
                {"b":0,"t":"Blit","d":{"asset":"c.mat","duration":2}}]"#,
        );
        let v: Vec<_> = s.active_blits(0.5, 1.0 / 60.0, BlitOrder::AfterMainEffect).iter().map(|b| b.asset.clone().unwrap()).collect();
        assert_eq!(v, vec!["b.mat", "a.mat", "c.mat"]);
        assert!(s.active_blits(1.0, 1.0 / 60.0, BlitOrder::AfterMainEffect).is_empty());
    }

    #[test]
    fn assign_object_prefab_sets() {
        let s = show(
            r#"[{"b":0,"t":"AssignObjectPrefab","d":{"colorNotes":{"track":["a","b"],"asset":"N.prefab","debrisAsset":"D.prefab"},"bombNotes":{"track":"a","asset":null,"debrisAsset":"x"}}},
                {"b":2,"t":"AssignObjectPrefab","d":{"loadMode":"Additive","colorNotes":{"track":"a","asset":null,"anyDirectionAsset":"dot.prefab"}}},
                {"b":4,"t":"AssignObjectPrefab","d":{"saber":{"type":"Left","asset":"s.prefab","trailAsset":"t.mat","trailDuration":0.2}}},
                {"b":6,"t":"AssignObjectPrefab","d":{"saber":{"type":"Sideways","asset":"s.prefab"}}}]"#,
        );
        // the last event throws (an unknown saber type): lost
        assert_eq!(s.dropped, 1);
        let n = Some("n.prefab".to_string());
        // before any assignment: no entry; Single: {N}; Additive null: {N, null} (the default model shows again)
        assert_eq!(s.pools(PrefabSlot::ColorNote, "a", -1.0), None);
        assert_eq!(s.pools(PrefabSlot::ColorNote, "a", 0.5), Some(vec![n.clone()]));
        assert_eq!(s.pools(PrefabSlot::ColorNote, "a", 1.5), Some(vec![n.clone(), None]));
        assert_eq!(s.pools(PrefabSlot::ColorNote, "b", 1.5), Some(vec![n]));
        assert_eq!(s.pools(PrefabSlot::ColorNoteDebris, "b", 0.0), Some(vec![Some("d.prefab".into())]));
        // an Additive first assignment keeps the initial null
        assert_eq!(s.pools(PrefabSlot::AnyDirectionNote, "a", 1.5), Some(vec![None, Some("dot.prefab".into())]));
        // bombs: `null` asset = the default model; their debris is not recognized
        assert_eq!(s.pools(PrefabSlot::BombNote, "a", 0.0), Some(vec![None]));
        assert!(s.assigns.iter().all(|e| e.slot != PrefabSlot::ColorNoteDebris || e.tracks.len() == 2));
        // the saber lists start {null}; Left only
        assert_eq!(s.pools(PrefabSlot::SaberA, "", 0.0), Some(vec![None]));
        assert_eq!(s.pools(PrefabSlot::SaberA, "", 2.5), Some(vec![Some("s.prefab".into())]));
        assert_eq!(s.pools(PrefabSlot::SaberB, "", 2.5), Some(vec![None]));
        let tp = s.trail_props(PrefabSlot::TrailA, "t.mat", 2.5).unwrap();
        assert_eq!((tp.duration, tp.sampling_frequency, tp.granularity, tp.top), (0.2, 50, 60, [0.0, 0.0, 1.0]));
    }

    #[test]
    fn rendering_settings_values() {
        let s = show(
            r#"[{"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"ambientMode":3,"ambientLight":[0.75,0.5,1,1],"ambientIntensity":0.25,"fog":true},"qualitySettings":{"shadows":2}}}]"#,
        );
        let t = Target::RenderSettings;
        assert_eq!(s.value(&t, "ambientMode", 0.1), Some(PropValue::V([3.0, 0.0, 0.0, 0.0])));
        assert_eq!(s.value(&t, "ambientLight", 0.1), Some(PropValue::V([0.75, 0.5, 1.0, 1.0])));
        assert_eq!(s.value(&t, "fog", 0.1), Some(PropValue::V([1.0, 0.0, 0.0, 0.0])));
        assert_eq!(s.unsupported.get("SetRenderingSettings.qualitySettings.shadows"), None);
        assert_eq!(s.value(&Target::QualitySettings, "shadows", 0.1), Some(PropValue::V([2.0, 0.0, 0.0, 0.0])));
    }

    #[test]
    fn prefab_tracks_drive_the_root() {
        let events = r#"[{"b":0,"t":"AnimateTrack","d":{"track":"a","duration":2,"position":[[0,0,0,0],[10,0,0,1]]}},
                {"b":0,"t":"InstantiatePrefab","d":{"asset":"P.prefab","track":["a","b"],"position":[1,2,3],"scale":[2,2,2]}},
                {"b":4,"t":"AnimateTrack","d":{"track":"b","rotation":[0,90,0],"position":[0,1,0]}},
                {"b":6,"t":"AssignTrackParent","d":{"childrenTracks":["c"],"parentTrack":"p","position":[0,0,5]}},
                {"b":7,"t":"InstantiatePrefab","d":{"asset":"R.prefab","track":"c","position":[1,0,0]}},
                {"b":10,"t":"AnimateTrack","d":{"track":"p","position":[0,3,5]}},
                {"b":12,"t":"AnimateTrack","d":{"track":"c","position":[0,10,0]}}]"#;
        let text = format!(r#"{{"version":"3.2.0","customData":{{"customEvents":{events}}}}}"#);
        let map = bsr_format::beatmap::Beatmap::parse(text.as_bytes(), None, None).expect("parse");
        let timeline = BpmTimeline::new(&map, 120.0);
        let heck = Heck::new(&map, &timeline);
        let pf = ProviderFrame::default();
        let ids = |names: &[&str]| names.iter().map(|n| heck.track_ids[*n]).collect::<Vec<u32>>();
        let rest = (Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY, Vec3::splat(2.0));
        let root = |tracks: &[u32], spawn: f32, rest, t: f32| prefab_root(&AtTime { heck: &heck, t, providers: &pf }, tracks, spawn, rest);
        // 120 BPM: track a's position runs 0 -> 10 over 1 s; the TransformData pose is overwritten where a track has a
        // value, the scale (no track value) stays; a scene root
        let (parent, (p, r, scale)) = root(&ids(&["a", "b"]), 0.0, rest, 0.5);
        assert_eq!(parent, Mat4::IDENTITY);
        assert!((p - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5, "{p}");
        assert_eq!((r, scale), (Quat::IDENTITY, Vec3::splat(2.0)));
        // from 2 s, track b's values join: positions summed, its rotation (euler degrees, the only one) written
        let (_, (p, r, _)) = root(&ids(&["a", "b"]), 0.0, rest, 2.5);
        assert!((p - Vec3::new(10.0, 1.0, 0.0)).length() < 1e-5, "{p}");
        assert!(r.dot(crate::umath::euler_deg(0.0, 90.0, 0.0)).abs() > 0.999_999);
        // adopted at its spawn (3.5 s) by the ParentObject made at 3 s (TransformController: position (0, 0, 5)); its
        // TransformData pose stays local under it (worldPositionStays false)
        let c = ids(&["c"]);
        let rest_c = (Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY, Vec3::ONE);
        let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 4.0);
        assert!((parent.w_axis.truncate() - Vec3::new(0.0, 0.0, 5.0)).length() < 1e-5);
        assert!((p - Vec3::X).length() < 1e-5, "{p}");
        // the parent moves at 5 s: the child rides it
        let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 5.5);
        assert!((parent.w_axis.truncate() - Vec3::new(0.0, 3.0, 5.0)).length() < 1e-5);
        assert!((p - Vec3::X).length() < 1e-5, "{p}");
        // its own track writes a world position at 6 s: converted through the parent then
        let (parent, (p, _, _)) = root(&c, 3.5, rest_c, 6.5);
        assert!(((parent * p.extend(1.0)).truncate() - Vec3::new(0.0, 10.0, 0.0)).length() < 1e-4, "{p}");
    }

    #[test]
    fn prefab_ids() {
        let s = show(
            r#"[{"b":0,"t":"InstantiatePrefab","d":{"asset":"P.prefab","id":"x"}},{"b":1,"t":"InstantiatePrefab","d":{"asset":"q.prefab","id":"x"}},
                {"b":2,"t":"DestroyObject","d":{"id":"x"}},{"b":3,"t":"InstantiatePrefab","d":{"asset":"q.prefab","id":"x"}}]"#,
        );
        // the second "x" is dropped (still loaded), the third is fine after the destroy
        assert_eq!(s.prefabs.len(), 2);
        assert_eq!(s.dropped, 1);
        assert_eq!(s.active_prefabs(0.75).collect::<Vec<_>>(), vec![0]);
        assert_eq!(s.active_prefabs(1.25).count(), 0);
        assert_eq!(s.active_prefabs(1.5).collect::<Vec<_>>(), vec![1]);
        assert_eq!(s.prefabs[0].asset, "p.prefab");
    }

    #[test]
    fn animator_property_writes() {
        // (120 BPM: a beat is 0.5 s) a trigger, an animated float over 2 beats, a constant bool, a second instance
        let s = show(
            r#"[{"b":0,"t":"InstantiatePrefab","d":{"asset":"p.prefab","id":"a"}},
                {"b":2,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"go","type":"Trigger"}]}},
                {"b":4,"t":"SetAnimatorProperty","d":{"id":"a","duration":2,"properties":[{"id":"f","type":"Float","value":[[0,0],[2,1]]}]}},
                {"b":5,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"b","type":"Bool","value":true}]}},
                {"b":6,"t":"DestroyObject","d":{"id":"a"}},
                {"b":6,"t":"InstantiatePrefab","d":{"asset":"p.prefab","id":"a"}},
                {"b":7,"t":"SetAnimatorProperty","d":{"id":"a","properties":[{"id":"go","type":"Trigger","value":false}]}}]"#,
        );
        assert_eq!(s.animator_events.len(), 4);
        let w = s.animator_writes(0, 0.25);
        let go = w.iter().find(|x| x.name == "go").unwrap();
        assert_eq!(go.triggers, vec![(1.0, true)]);
        let f = w.iter().find(|x| x.name == "f").unwrap();
        assert_eq!(f.kind, Some(AnimatorKind::Float));
        assert_eq!(f.writes.first(), Some(&(2.0, 0.0)));
        assert_eq!(f.writes.last(), Some(&(3.0, 2.0)));
        assert_eq!(f.writes[2], (2.5, 1.0));
        assert_eq!(w.iter().find(|x| x.name == "b").unwrap().writes, vec![(2.5, 1.0)]);
        // the second instance gets only the reset
        let w2 = s.animator_writes(1, 0.25);
        assert_eq!(w2.len(), 1);
        assert_eq!(w2[0].triggers, vec![(3.5, false)]);
    }

    #[test]
    fn cameras_textures_and_settings() {
        let s = show(
            r#"[{"b":0,"t":"CreateScreenTexture","d":{"id":"_Half","xRatio":2,"yRatio":2,"colorFormat":"R8"}},
                {"b":1,"t":"CreateScreenTexture","d":{"id":"_Half"}},
                {"b":2,"t":"CreateCamera","d":{"id":"cam","texture":"_Notes","depthTexture":"_Notes_Depth","properties":{"culling":{"track":["a","b"],"whitelist":true},"depthTextureMode":["Depth"],"mainEffect":false}}},
                {"b":3,"t":"SetCameraProperty","d":{"properties":{"culling":{"track":"a"},"depthTextureMode":["Depth","DepthNormals"],"backgroundColor":[0,0,0]}}},
                {"b":5,"t":"SetCameraProperty","d":{"properties":{"culling":null}}},
                {"b":6,"t":"DestroyObject","d":{"id":["_Half","cam"]}},
                {"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"ambientIntensity":1,"sun":"main1"},"qualitySettings":{"pixelLightCount":4,"shadows":1}}}]"#,
        );
        // a second texture of a live id is lost
        assert_eq!(s.screen_textures.len(), 1);
        assert_eq!((s.screen_textures[0].x_ratio, s.screen_textures[0].format.as_deref(), s.screen_textures[0].destroyed), (2.0, Some("R8"), Some(3.0)));
        assert_eq!(s.screen_textures_at(2.0).count(), 1);
        assert_eq!(s.screen_textures_at(3.5).count(), 0);
        let c = &s.cameras[0];
        assert_eq!((c.texture.as_deref(), c.depth_texture.as_deref(), c.destroyed), (Some("_Notes"), Some("_Notes_Depth"), Some(3.0)));
        assert_eq!(c.props.culling, Some(Some(CullingT { tracks: vec!["a".into(), "b".into()], whitelist: true })));
        assert_eq!(c.props.main_effect, Some(Some(false)));
        // the main camera: culling from 1.5 s, reset at 2.5 s; the depth modes OR-ed
        let at = |t: f32| s.camera_props_at("_Main", t, None);
        assert_eq!(at(2.0).culling, Some(Some(CullingT { tracks: vec!["a".into()], whitelist: false })));
        assert_eq!(at(2.0).depth_texture_mode, Some(Some(3)));
        assert_eq!(at(2.0).background_color, Some(Some([0.0, 0.0, 0.0, 1.0])));
        assert_eq!(at(3.0).culling, Some(None));
        assert_eq!(at(1.0).culling, None);
        // qualitySettings: pixelLightCount and shadows read; sun as a name
        assert_eq!(s.value(&Target::QualitySettings, "pixelLightCount", 0.1), Some(PropValue::V([4.0, 0.0, 0.0, 0.0])));
        assert_eq!(s.unsupported.get("SetRenderingSettings.qualitySettings.shadows"), None);
        assert!(!s.unsupported.contains_key("SetRenderingSettings.qualitySettings.pixelLightCount"));
        assert_eq!(s.value(&Target::RenderSettings, "sun", 0.1), Some(PropValue::Texture("main1".into())));
        assert_eq!(s.dropped, 1);
    }

    #[test]
    fn realtime_probes_and_skybox() {
        let s = show(r#"[{"b":0,"t":"SetRenderingSettings","d":{"renderSettings":{"fog":0,"skybox":"assets/materials/black.mat"},"qualitySettings":{"realtimeReflectionProbes":true}}}]"#);
        assert_eq!(s.value(&Target::QualitySettings, "realtimeReflectionProbes", 0.1), Some(PropValue::V([1.0, 0.0, 0.0, 0.0])));
        assert!(!s.unsupported.contains_key("SetRenderingSettings.qualitySettings.realtimeReflectionProbes"));
        assert_eq!(s.value(&Target::RenderSettings, "skybox", 0.1), Some(PropValue::Texture("assets/materials/black.mat".into())));
        assert_eq!(s.dropped, 0);
    }

    /// Flat lists holding a provider (one point at time 0); a running coroutine reads the providers of now, a
    /// duration-0 write its callback frame's, an ended coroutine its last frame's; numeric flat lists stay constants.
    #[test]
    fn base_providers_feed_property_events() {
        use bsr_format::bsor::{Frame, Pose as BPose, Quat as BQuat, Replay, Vec3 as BVec3};
        // 120 BPM: a beat is 0.5 s. _Head: a 4-beat coroutine (0-2 s); _Late: a 2-beat one from 2 s (2-3 s); _Alt: a
        // duration-0 write at 1 s; _Plain: a numeric flat color
        let s = show(
            r#"[{"b":0,"t":"SetGlobalProperty","d":{"duration":4,"properties":[{"id":"_Head","type":"Vector","value":["baseHeadLocalPosition",0]},{"id":"_Rot","type":"Vector","value":["baseHeadLocalRotation.s5",0]}]}},
                {"b":0,"t":"SetGlobalProperty","d":{"duration":4,"properties":[{"id":"_ColorL","type":"Color","value":["baseSaberAColor"]}]}},
                {"b":2,"t":"SetMaterialProperty","d":{"asset":"m.mat","properties":[{"id":"_Alt","type":"Color","value":["baseEnvironmentColor0"]},{"id":"_Plain","type":"Color","value":[0.5,0.25,1,1]}]}},
                {"b":4,"t":"SetMaterialProperty","d":{"asset":"m.mat","duration":2,"properties":[{"id":"_Late","type":"Vector","value":["baseHeadLocalPosition",0]}]}}]"#,
        );
        assert_eq!(s.dropped, 0);
        assert_eq!(s.providers.events(), &[0, 1, 2, 3]);
        // head x = song time, a 10 degree / s yaw; frames every 0.05 s
        let mut r = Replay::default();
        r.frames = (0..=100)
            .map(|i| {
                let t = i as f32 * 0.05;
                let q = glam::Quat::from_rotation_y((10.0 * t).to_radians());
                let mut f = Frame { time: t, fps: 20, ..Default::default() };
                f.head = BPose { position: BVec3 { x: t, y: 1.7, z: 0.0 }, rotation: BQuat { x: q.x, y: q.y, z: q.z, w: q.w } };
                f.left.rotation.w = 1.0;
                f.right.rotation.w = 1.0;
                f
            })
            .collect();
        let track = ReplayTrack::new(&r);
        let mut inputs = ProviderInputs::default();
        inputs.colors[3] = [1.0, 0.0, 0.0, 1.0];
        inputs.colors[5] = [0.0, 0.5, 1.0, 1.0];
        let mut s = s;
        let g = Target::Global;
        let m = Target::Material("m.mat".into());
        let v = |s: &VivifyShow, t: &Target, id: &str, at: f32| match s.value(t, id, at) {
            Some(PropValue::V(v)) => v,
            other => panic!("{id} at {at}: {other:?}"),
        };
        // the providers are zero until they are set
        assert_eq!(v(&s, &g, "_Head", 1.0), [0.0; 4]);
        s.set_providers(1.0, &track, &inputs, None);
        // a running coroutine: now's head position, (x, y, z, 0)
        let h = v(&s, &g, "_Head", 1.0);
        assert!((h[0] - 1.0).abs() < 1e-5 && (h[1] - 1.7).abs() < 1e-5 && h[3] == 0.0, "{h:?}");
        assert_eq!(v(&s, &g, "_ColorL", 1.0), [1.0, 0.0, 0.0, 1.0]);
        // .s5: Slerp(last, rotation, dt x 5) per frame lags the 10 degree yaw (raw 10 degrees at 1 s)
        let yaw = v(&s, &g, "_Rot", 1.0)[1];
        assert!(yaw > 7.0 && yaw < 9.5, "{yaw}");
        // the duration-0 write at 1 s: Interpolate(1) of the provider (no time scaling of the color)
        assert_eq!(v(&s, &m, "_Alt", 1.0), [0.0, 0.5, 1.0, 1.0]);
        assert_eq!(v(&s, &m, "_Plain", 1.0), [0.5, 0.25, 1.0, 1.0]);
        // at 4 s both coroutines have ended: their last frames' values (the frame before 2 s, before 3 s), not now's
        s.set_providers(4.0, &track, &inputs, None);
        let h = v(&s, &g, "_Head", 4.0);
        assert!((h[0] - 1.95).abs() < 1e-5, "{h:?}");
        let l = v(&s, &m, "_Late", 4.0);
        assert!((l[0] - 2.95).abs() < 1e-5, "{l:?}");
        // a color scheme change makes the last writes again
        inputs.colors[3] = [0.0, 1.0, 0.0, 1.0];
        s.set_providers(4.0, &track, &inputs, None);
        assert_eq!(v(&s, &g, "_ColorL", 4.0), [0.0, 1.0, 0.0, 1.0]);
        // value_in over the writers equals value
        for (t, id) in [(&g, "_Head"), (&g, "_Rot"), (&m, "_Alt"), (&m, "_Late")] {
            let w = s.writers(t, id);
            assert_eq!(s.value_in(&w, t, id, 4.0), s.value(t, id, 4.0), "{id}");
        }
    }
}
