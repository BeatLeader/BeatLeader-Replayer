//! Heck: point definitions, tracks and the custom events that animate them, evaluated once per frame into a
//! [`TrackFrame`] that every consumer reads.
//!
//! AnimateTrack writes eased samples over `duration` beats (× `repeat` + 1, v3); the property holds its last value
//! until a later event replaces it, and a missing point definition name nulls it. AssignPathAnimation crossfades a
//! path definition from the previous one (LerpUnclamped / SlerpUnclamped); paths are sampled at the consumer's time.
//! Chroma's AnimateComponent (v3) runs once, without repeat. AssignTrackParent / AssignPlayerToTrack compose in
//! [`transform`].
//!
//! Seek-pure: per (track, property) the latest event at or before the time defines the value. A provider-fed
//! definition freezes at its window end (the coroutine's last write reads the providers then).
//! Not ported (mod quirks): AnimateTrack values reach transforms one frame late, and Quaternion.EqualsTo's Dot >= 1
//! skips steps below 0.028°.

pub mod easing;
pub mod json;
pub mod points;
pub mod providers;
pub mod transform;

use std::collections::HashMap;

use bsr_format::beatmap::{Beatmap, CustomEvent, MapVersion};
use bsr_format::BpmTimeline;
use glam::{Mat4, Quat, Vec3, Vec4};
use serde_json::value::RawValue;
use serde_json::Value;

use json::Obj;

pub use easing::Easing;
pub use points::{PValue, PointDef, PointType};
pub use providers::{ProviderFrame, ProviderInputs, Providers};

use crate::replay::ReplayTrack;

/// AnimateTrack properties (Track.RegisterProperty), then Chroma's AnimateComponent fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Prop {
    Position,
    LocalPosition,
    Rotation,
    LocalRotation,
    Scale,
    OffsetPosition,
    OffsetWorldRotation,
    Dissolve,
    DissolveArrow,
    Time,
    Interactable,
    Color,
    // the v2 fog track (FogAnimatorV2)
    FogAttenuation,
    FogOffset,
    FogStartY,
    FogHeight,
    // AnimateComponent BloomFogEnvironment / TubeBloomPrePassLight fields
    CompFogAttenuation,
    CompFogOffset,
    CompFogStartY,
    CompFogHeight,
    CompTubeColorAlphaMul,
    CompTubeBloomFogMul,
}

pub const N_PROPS: usize = 22;

impl Prop {
    pub const ALL: [Prop; N_PROPS] = [
        Prop::Position,
        Prop::LocalPosition,
        Prop::Rotation,
        Prop::LocalRotation,
        Prop::Scale,
        Prop::OffsetPosition,
        Prop::OffsetWorldRotation,
        Prop::Dissolve,
        Prop::DissolveArrow,
        Prop::Time,
        Prop::Interactable,
        Prop::Color,
        Prop::FogAttenuation,
        Prop::FogOffset,
        Prop::FogStartY,
        Prop::FogHeight,
        Prop::CompFogAttenuation,
        Prop::CompFogOffset,
        Prop::CompFogStartY,
        Prop::CompFogHeight,
        Prop::CompTubeColorAlphaMul,
        Prop::CompTubeBloomFogMul,
    ];

    pub fn ty(self) -> PointType {
        use Prop::*;
        match self {
            Position | LocalPosition | Scale | OffsetPosition => PointType::Vec3,
            Rotation | LocalRotation | OffsetWorldRotation => PointType::Quat,
            Color => PointType::Vec4,
            _ => PointType::Float,
        }
    }

    /// An AnimateComponent field: no repeat, never marks the track updated.
    pub fn is_component(self) -> bool {
        (self as u8) >= Prop::CompFogAttenuation as u8
    }

    fn v3_name(self) -> Option<&'static str> {
        use Prop::*;
        Some(match self {
            Position => "position",
            LocalPosition => "localPosition",
            Rotation => "rotation",
            LocalRotation => "localRotation",
            Scale => "scale",
            OffsetPosition => "offsetPosition",
            OffsetWorldRotation => "offsetWorldRotation",
            Dissolve => "dissolve",
            DissolveArrow => "dissolveArrow",
            Time => "time",
            Interactable => "interactable",
            Color => "color",
            _ => return None,
        })
    }
}

/// AssignPathAnimation properties (Track.RegisterPathProperty).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathProp {
    OffsetPosition,
    OffsetWorldRotation,
    Scale,
    LocalRotation,
    DefinitePosition,
    Dissolve,
    DissolveArrow,
    Interactable,
    Color,
}

pub const N_PATH: usize = 9;

impl PathProp {
    pub const ALL: [PathProp; N_PATH] = [
        PathProp::OffsetPosition,
        PathProp::OffsetWorldRotation,
        PathProp::Scale,
        PathProp::LocalRotation,
        PathProp::DefinitePosition,
        PathProp::Dissolve,
        PathProp::DissolveArrow,
        PathProp::Interactable,
        PathProp::Color,
    ];

    pub fn ty(self) -> PointType {
        use PathProp::*;
        match self {
            OffsetPosition | Scale | DefinitePosition => PointType::Vec3,
            OffsetWorldRotation | LocalRotation => PointType::Quat,
            Color => PointType::Vec4,
            _ => PointType::Float,
        }
    }

    pub(crate) fn v3_name(self) -> &'static str {
        use PathProp::*;
        match self {
            OffsetPosition => "offsetPosition",
            OffsetWorldRotation => "offsetWorldRotation",
            Scale => "scale",
            LocalRotation => "localRotation",
            DefinitePosition => "definitePosition",
            Dissolve => "dissolve",
            DissolveArrow => "dissolveArrow",
            Interactable => "interactable",
            Color => "color",
        }
    }

    /// The v2 `_animation` key.
    pub fn v2_name(self) -> &'static str {
        use PathProp::*;
        match self {
            OffsetPosition => "_position",
            OffsetWorldRotation => "_rotation",
            Scale => "_scale",
            LocalRotation => "_localRotation",
            DefinitePosition => "_definitePosition",
            Dissolve => "_dissolve",
            DissolveArrow => "_dissolveArrow",
            Interactable => "_interactable",
            Color => "_color",
        }
    }
}

/// Track.GetAliases: `_position` drives Heck's position AND Noodle's offsetPosition.
fn v2_track_aliases(key: &str) -> &'static [Prop] {
    use Prop::*;
    match key {
        "_position" => &[Position, OffsetPosition],
        "_localPosition" => &[LocalPosition],
        "_rotation" => &[Rotation, OffsetWorldRotation],
        "_localRotation" => &[LocalRotation],
        "_scale" => &[Scale],
        "_dissolve" => &[Dissolve],
        "_dissolveArrow" => &[DissolveArrow],
        "_time" => &[Time],
        "_interactable" => &[Interactable],
        "_color" => &[Color],
        "_attenuation" => &[FogAttenuation],
        "_offset" => &[FogOffset],
        "_startY" => &[FogStartY],
        "_height" => &[FogHeight],
        _ => &[],
    }
}

/// Track.GetPathAliases.
fn v2_path_alias(key: &str) -> Option<PathProp> {
    PathProp::ALL.iter().copied().find(|p| p.v2_name() == key)
}

/// An AnimateTrack / AnimateComponent event on one (track, property).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropEvent {
    pub t: f32,
    /// Seconds, at the BPM in force at the event.
    pub dur: f32,
    pub easing: Easing,
    pub repeat: u32,
    /// None nulls the property.
    pub def: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathEvent {
    pub t: f32,
    pub dur: f32,
    pub easing: Easing,
    pub def: Option<u32>,
}

/// AssignTrackParent: a new ParentObject on `parent` adopting the children tracks' objects from `t` on.
#[derive(Clone, Debug, PartialEq)]
pub struct ParentAssign {
    pub t: f32,
    pub parent: u32,
    pub world_position_stays: bool,
    /// v2: ApplyV2Transform's _position is an offset (×0.6) and there is no localPosition.
    pub start: StartTransform,
    /// File order, for equal-time ties.
    pub ord: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartTransform {
    pub position: Option<Vec3>,
    pub local_position: Option<Vec3>,
    pub rotation: Option<Quat>,
    pub local_rotation: Option<Quat>,
    pub scale: Option<Vec3>,
}

/// NoodleController PlayerObject targets.
pub const PLAYER_ROOT: usize = 0;
pub const PLAYER_HEAD: usize = 1;
pub const PLAYER_LEFT: usize = 2;
pub const PLAYER_RIGHT: usize = 3;

#[derive(Clone, Debug)]
pub struct Track {
    pub name: String,
    /// Index into [`Heck::slots`] per property, u32::MAX = never animated.
    pub slot_of: [u32; N_PROPS],
    pub path_of: [u32; N_PATH],
}

/// The events of one (track, property).
#[derive(Clone, Debug)]
pub struct Slot {
    pub track: u32,
    pub prop: Prop,
    pub events: Vec<PropEvent>,
}

#[derive(Clone, Debug)]
pub struct PathSlot {
    pub track: u32,
    pub prop: PathProp,
    pub events: Vec<PathEvent>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PropState {
    /// No event yet: the consumer keeps its own value.
    #[default]
    Unset,
    Null,
    Value(PValue),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PathState {
    #[default]
    Unset,
    Null,
    /// (base definition, the previous one while crossfading, interpolation time).
    Def(u32, Option<u32>, f32),
}

/// Every track property and path at one song time, plus the providers' values.
#[derive(Clone, Debug, Default)]
pub struct TrackFrame {
    pub time: f32,
    pub props: Vec<PropState>,
    pub paths: Vec<PathState>,
    pub providers: ProviderFrame,
    /// Slots sampled by the last evaluation (the others were settled).
    pub sampled: u32,
    /// Per slot: (event index evaluated, the time from which its value can't change until the next event; +inf while
    /// it varies).
    cache: Vec<(u32, f32)>,
    /// Per slot: a provider-fed event's value frozen past its window (event index, value).
    frozen: Vec<Option<(u32, PropState)>>,
    // incremental evaluation: slots that can change, the next event to activate, the last evaluated time
    active: Vec<u32>,
    in_active: Vec<bool>,
    event_cursor: usize,
    last_eval: f32,
    active_ready: bool,
}

/// Everything Heck parsed from one difficulty.
#[derive(Clone, Debug, Default)]
pub struct Heck {
    pub v2: bool,
    pub defs: Vec<PointDef>,
    pub providers: Providers,
    pub tracks: Vec<Track>,
    pub track_ids: HashMap<String, u32>,
    pub slots: Vec<Slot>,
    pub path_slots: Vec<PathSlot>,
    /// Every slot event as (time, slot), by time.
    pub event_times: Vec<(f32, u32)>,
    /// Per child track: its AssignTrackParent events by time (later ones take the objects over).
    pub parents: HashMap<u32, Vec<ParentAssign>>,
    /// AssignPlayerToTrack (time, track) per PlayerObject target.
    pub player: [Vec<(f32, u32)>; 4],
    /// v2 AssignFogTrack (time, track).
    pub fog: Vec<(f32, u32)>,
    named_raw: HashMap<String, Box<RawValue>>,
    named: HashMap<(String, PointType), Option<u32>>,
    /// Events lost because a point list failed to parse (the mod throws and loses the whole event).
    pub malformed_events: u32,
    pub malformed_example: Option<String>,
    pub event_count: u32,
}

/// CustomData.Get<float?> on a Value ([`json::f32`] on raw text).
pub fn f32_of(v: &Value) -> Option<f32> {
    match v {
        Value::Number(n) => n.as_f64().map(|x| x as f32),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|x| x as f32),
        _ => None,
    }
}

/// CustomData.GetColor: 3 or 4 numbers (alpha 1 when absent).
pub fn color_of(v: &Value) -> Option<Vec4> {
    let a = v.as_array()?;
    if a.len() < 3 {
        return None;
    }
    let f = |i: usize, d: f32| a.get(i).and_then(f32_of).unwrap_or(d);
    Some(Vec4::new(f(0, 0.0), f(1, 0.0), f(2, 0.0), f(3, 1.0)))
}

/// A string, or a list of strings (non-strings dropped).
pub fn track_names(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

/// IBpmController.currentBpm when an event at `beat` fires: a change on that beat counts.
pub fn bpm_at(timeline: &BpmTimeline, beat: f32) -> f32 {
    let mut bpm = timeline.start_bpm;
    for r in &timeline.regions {
        if r.start_beat <= beat {
            bpm = r.bpm;
        } else {
            break;
        }
    }
    bpm
}

impl Heck {
    pub fn new(beatmap: &Beatmap, timeline: &BpmTimeline) -> Heck {
        let mut h = Heck::begin(beatmap);
        h.add_events(&beatmap.custom_events, 0, timeline);
        h.finish_events();
        h
    }

    /// [`Heck::new`] in steps: this (the point definitions), [`Heck::add_events`] over the custom events in order (in
    /// slices, spread over frames), then [`Heck::finish_events`].
    pub fn begin(beatmap: &Beatmap) -> Heck {
        let v2 = beatmap.version == MapVersion::V2;
        let mut h = Heck { v2, ..Heck::default() };
        let cd = &beatmap.custom_data;
        // v2 [{_name, _points}], v3 {name: points} (and the rare v3 [{name, points}])
        if let Some(raw) = cd.get(if v2 { "_pointDefinitions" } else { "pointDefinitions" }) {
            if let Some(list) = json::list(raw.get()) {
                for d in list {
                    let Some(d) = json::object(d.get()) else { continue };
                    let name = d.get("_name").or_else(|| d.get("name")).and_then(|r| json::string(r));
                    let pts = d.get("_points").or_else(|| d.get("points"));
                    if let (Some(n), Some(p)) = (name, pts) {
                        h.named_raw.insert(n.into_owned(), (*p).to_owned());
                    }
                }
            } else if let Some(map) = json::object(raw.get()) {
                for (k, v) in map {
                    h.named_raw.insert(k.into_owned(), v.to_owned());
                }
            }
        }
        h
    }

    /// Created on first use, like TrackBuilder.
    pub fn track(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.track_ids.get(name) {
            return id;
        }
        let id = self.tracks.len() as u32;
        self.tracks.push(Track { name: name.to_owned(), slot_of: [u32::MAX; N_PROPS], path_of: [u32::MAX; N_PATH] });
        self.track_ids.insert(name.to_owned(), id);
        id
    }

    /// GetNullableTrackArray: None when absent / empty.
    pub fn track_list(&mut self, v: Option<&RawValue>) -> Option<Vec<u32>> {
        let v = v?;
        if json::is_null(v) {
            return None;
        }
        let names = json::track_names(v);
        if names.is_empty() {
            return None;
        }
        Some(names.iter().map(|n| self.track(n)).collect())
    }

    fn slot(&mut self, track: u32, prop: Prop) -> u32 {
        let t = &mut self.tracks[track as usize];
        if t.slot_of[prop as usize] == u32::MAX {
            t.slot_of[prop as usize] = self.slots.len() as u32;
            self.slots.push(Slot { track, prop, events: Vec::new() });
        }
        self.tracks[track as usize].slot_of[prop as usize]
    }

    fn path_slot(&mut self, track: u32, prop: PathProp) -> u32 {
        let t = &mut self.tracks[track as usize];
        if t.path_of[prop as usize] == u32::MAX {
            t.path_of[prop as usize] = self.path_slots.len() as u32;
            self.path_slots.push(PathSlot { track, prop, events: Vec::new() });
        }
        self.tracks[track as usize].path_of[prop as usize]
    }

    /// A point definition name or an inline list. A missing name gives Ok(None) (GetPointData returns null); Err: the
    /// list fails to parse (the mod throws).
    pub fn def(&mut self, v: &RawValue, ty: PointType) -> Result<Option<u32>, ()> {
        let text = v.get().trim_start();
        match text.as_bytes().first() {
            Some(b'n') => Ok(None),
            Some(b'"') => {
                let name = json::string(v).ok_or(())?.into_owned();
                let key = (name, ty);
                if let Some(&cached) = self.named.get(&key) {
                    return cached.map(Some).ok_or(());
                }
                let Some(raw) = self.named_raw.get(&key.0) else { return Ok(None) };
                let parsed = PointDef::parse(raw.get(), ty, &mut self.providers).map(|d| {
                    self.defs.push(d);
                    self.defs.len() as u32 - 1
                });
                self.named.insert(key, parsed);
                parsed.map(Some).ok_or(())
            }
            Some(b'[') => match PointDef::parse(text, ty, &mut self.providers) {
                Some(d) => {
                    self.defs.push(d);
                    Ok(Some(self.defs.len() as u32 - 1))
                }
                None => Err(()),
            },
            _ => Err(()),
        }
    }

    /// `first`: the file index of `events[0]` (AssignTrackParent ties keep file order).
    pub fn add_events(&mut self, events: &[CustomEvent], first: usize, timeline: &BpmTimeline) {
        let v2 = self.v2;
        let key = |v2_key: &'static str, v3_key: &'static str| if v2 { v2_key } else { v3_key };
        for (ord, ev) in events.iter().enumerate().map(|(i, e)| (first + i, e)) {
            let Some(data) = ev.data.as_deref() else { continue };
            let Some(obj) = json::object(data.get()) else { continue };
            let t = timeline.beat_to_time(ev.beat);
            match ev.kind.as_str() {
                "AssignFogTrack" if v2 => {
                    if let Some(name) = obj.get("_track").and_then(|r| json::string(r)) {
                        let id = self.track(&name);
                        self.fog.push((t, id));
                        self.event_count += 1;
                    }
                }
                "AssignTrackParent" => {
                    let children = obj.get(key("_childrenTracks", "childrenTracks")).map(|r| json::track_names(r)).unwrap_or_default();
                    let Some(parent) = obj.get(key("_parentTrack", "parentTrack")).and_then(|r| json::string(r)) else { continue };
                    // ParentObject.Init throws "How could a track contain itself?": the event is lost.
                    if children.is_empty() || children.iter().any(|c| *c == parent) {
                        continue;
                    }
                    let parent_id = self.track(&parent);
                    let get = |k: &str| obj.get(k).copied();
                    let start = if v2 {
                        StartTransform {
                            position: get("_position").and_then(json::vec3),
                            rotation: get("_rotation").and_then(json::quat),
                            local_rotation: get("_localRotation").and_then(json::quat),
                            scale: get("_scale").and_then(json::vec3),
                            local_position: None,
                        }
                    } else {
                        StartTransform {
                            position: get("position").and_then(json::vec3),
                            local_position: get("localPosition").and_then(json::vec3),
                            rotation: get("rotation").and_then(json::quat),
                            local_rotation: get("localRotation").and_then(json::quat),
                            scale: get("scale").and_then(json::vec3),
                        }
                    };
                    let wps = get(key("_worldPositionStays", "worldPositionStays")).and_then(json::bool).unwrap_or(false);
                    let a = ParentAssign { t, parent: parent_id, world_position_stays: wps, start, ord: ord as u32 };
                    for c in &children {
                        let cid = self.track(c);
                        self.parents.entry(cid).or_default().push(a.clone());
                    }
                    self.event_count += 1;
                }
                "AssignPlayerToTrack" => {
                    let Some(name) = obj.get(key("_track", "track")).and_then(|r| json::string(r)) else { continue };
                    let target = match obj.get(key("_target", "target")).and_then(|r| json::string(r)).as_deref() {
                        None => PLAYER_ROOT,
                        Some("Root") => PLAYER_ROOT,
                        Some("Head") => PLAYER_HEAD,
                        Some("LeftHand") => PLAYER_LEFT,
                        Some("RightHand") => PLAYER_RIGHT,
                        Some(_) => continue,
                    };
                    let id = self.track(&name);
                    self.player[target].push((t, id));
                    self.event_count += 1;
                }
                "AnimateTrack" | "AssignPathAnimation" => self.add_coroutine_event(&obj, data, ev.kind == "AssignPathAnimation", t, ev.beat, timeline),
                "AnimateComponent" if !v2 => self.add_component_event(&obj, data, t, ev.beat, timeline),
                _ => {}
            }
        }
    }

    /// After the last [`Heck::add_events`]: sorts every event list by time.
    pub fn finish_events(&mut self) {
        for s in &mut self.slots {
            s.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        self.event_times = self.slots.iter().enumerate().flat_map(|(i, s)| s.events.iter().map(move |e| (e.t, i as u32))).collect();
        self.event_times.sort_by(|a, b| a.0.total_cmp(&b.0));
        for s in &mut self.path_slots {
            s.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        for list in self.parents.values_mut() {
            list.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.ord.cmp(&b.ord)));
        }
        for list in self.player.iter_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        self.fog.sort_by(|a, b| a.0.total_cmp(&b.0));
    }

    /// HeckCoroutineEventData: every non-excluded key resolved against the property registry (v2 through its
    /// aliases). A point list that fails to parse loses the whole event.
    fn add_coroutine_event(&mut self, obj: &Obj, raw: &RawValue, path: bool, t: f32, beat: f32, timeline: &BpmTimeline) {
        let v2 = self.v2;
        let k = |v2_key: &'static str, v3_key: &'static str| if v2 { v2_key } else { v3_key };
        let names = obj.get(k("_track", "track")).map(|r| json::track_names(r)).unwrap_or_default();
        if names.is_empty() {
            return;
        }
        // CoroutineEvent.StartEventCoroutine: 60 · beats / currentBpm
        let beats = obj.get(k("_duration", "duration")).and_then(|r| json::f32(r)).unwrap_or(0.0);
        let dur = (60.0 * beats as f64 / bpm_at(timeline, beat) as f64).max(0.0) as f32;
        let easing = match obj.get(k("_easing", "easing")).and_then(|r| json::string(r)) {
            None => Easing::Linear,
            Some(e) => match Easing::parse(&e) {
                Some(e) => e,
                // GetStringToEnum throws: the event is lost
                None => {
                    self.malformed(raw);
                    return;
                }
            },
        };
        let repeat = if v2 { 0 } else { obj.get("repeat").and_then(|r| json::int(r)).unwrap_or(0).max(0) as u32 };
        const EXCLUDED: [&str; 7] = ["_track", "_duration", "_easing", "track", "duration", "easing", "repeat"];
        let mut props: Vec<(Prop, Option<u32>)> = Vec::new();
        let mut paths: Vec<(PathProp, Option<u32>)> = Vec::new();
        for (key, &value) in obj {
            let key: &str = key;
            if EXCLUDED.contains(&key) {
                continue;
            }
            if path {
                let prop = if v2 { v2_path_alias(key) } else { PathProp::ALL.iter().copied().find(|p| p.v3_name() == key) };
                // an unregistered key is logged and skipped
                let Some(p) = prop else { continue };
                match self.def(value, p.ty()) {
                    Ok(d) => paths.push((p, d)),
                    Err(()) => {
                        self.malformed(raw);
                        return;
                    }
                }
            } else {
                let list: Vec<Prop> = if v2 {
                    v2_track_aliases(key).to_vec()
                } else {
                    Prop::ALL.iter().copied().filter(|p| p.v3_name() == Some(key)).collect()
                };
                // v2 aliases of one type share the parse: each gets a copy of the first definition (a second parse
                // would register no provider anew)
                let mut first: Option<(PointType, Option<u32>)> = None;
                for p in list {
                    let d = match first {
                        Some((ty, Some(i))) if ty == p.ty() && value.get().trim_start().starts_with('[') => {
                            self.defs.push(self.defs[i as usize].clone());
                            Ok(Some(self.defs.len() as u32 - 1))
                        }
                        _ => self.def(value, p.ty()),
                    };
                    match d {
                        Ok(d) => {
                            first.get_or_insert((p.ty(), d));
                            props.push((p, d));
                        }
                        Err(()) => {
                            self.malformed(raw);
                            return;
                        }
                    }
                }
            }
        }
        for n in &names {
            let track = self.track(n);
            for &(p, def) in &props {
                let s = self.slot(track, p);
                self.slots[s as usize].events.push(PropEvent { t, dur, easing, repeat, def });
            }
            for &(p, def) in &paths {
                let s = self.path_slot(track, p);
                self.path_slots[s as usize].events.push(PathEvent { t, dur, easing, def });
            }
        }
        self.event_count += 1;
    }

    /// ChromaAnimateComponentData: {track, duration, easing, BloomFogEnvironment: {field: points}, TubeBloomPrePassLight: {..}}.
    fn add_component_event(&mut self, obj: &Obj, raw: &RawValue, t: f32, beat: f32, timeline: &BpmTimeline) {
        let names = obj.get("track").map(|r| json::track_names(r)).unwrap_or_default();
        if names.is_empty() {
            return;
        }
        let beats = obj.get("duration").and_then(|r| json::f32(r)).unwrap_or(0.0);
        let dur = (60.0 * beats as f64 / bpm_at(timeline, beat) as f64).max(0.0) as f32;
        let easing = obj.get("easing").and_then(|r| json::string(r)).and_then(|e| Easing::parse(&e)).unwrap_or(Easing::Linear);
        let fields: [(&str, &str, Prop); 6] = [
            ("BloomFogEnvironment", "attenuation", Prop::CompFogAttenuation),
            ("BloomFogEnvironment", "offset", Prop::CompFogOffset),
            ("BloomFogEnvironment", "startY", Prop::CompFogStartY),
            ("BloomFogEnvironment", "height", Prop::CompFogHeight),
            ("TubeBloomPrePassLight", "colorAlphaMultiplier", Prop::CompTubeColorAlphaMul),
            ("TubeBloomPrePassLight", "bloomFogIntensityMultiplier", Prop::CompTubeBloomFogMul),
        ];
        let components = ["BloomFogEnvironment", "TubeBloomPrePassLight"].map(|c| obj.get(c).and_then(|r| json::object(r.get())));
        let mut props = Vec::new();
        for (comp, field, prop) in fields {
            let c = &components[usize::from(comp == "TubeBloomPrePassLight")];
            let Some(v) = c.as_ref().and_then(|c| c.get(field).copied()) else { continue };
            match self.def(v, PointType::Float) {
                Ok(d) => props.push((prop, d)),
                Err(()) => {
                    self.malformed(raw);
                    return;
                }
            }
        }
        for n in &names {
            let track = self.track(n);
            for &(p, def) in &props {
                let s = self.slot(track, p);
                self.slots[s as usize].events.push(PropEvent { t, dur, easing, repeat: 0, def });
            }
        }
        self.event_count += 1;
    }

    /// An event lost to a throw.
    fn malformed(&mut self, raw: &RawValue) {
        self.malformed_events += 1;
        if self.malformed_example.is_none() {
            let text = serde_json::from_str::<Value>(raw.get()).map(|v| v.to_string()).unwrap_or_default();
            self.malformed_example = Some(text.chars().take(400).collect());
        }
    }

    /// Nothing animates.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty() && self.path_slots.is_empty() && self.parents.is_empty() && self.player.iter().all(Vec::is_empty) && self.fog.is_empty()
    }

    /// Evaluates every property and path at song time `t` into `out` (reused; seek-pure).
    pub fn evaluate(&self, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, out: &mut TrackFrame) {
        out.time = t;
        out.props.resize(self.slots.len(), PropState::Unset);
        out.cache.resize(self.slots.len(), (u32::MAX, f32::INFINITY));
        out.frozen.resize(self.slots.len(), None);
        out.paths.resize(self.path_slots.len(), PathState::Unset);
        out.sampled = 0;
        if !self.providers.is_empty() {
            self.evaluate_providers(t, replay, inputs, &mut out.providers);
        }
        // Forward play re-samples only the active slots (inside a window, provider-fed, or with an event since the last
        // evaluation); a first evaluation or a backward seek walks them all. Both give the same table.
        let forward = out.active_ready && t >= out.last_eval;
        if forward {
            while out.event_cursor < self.event_times.len() && self.event_times[out.event_cursor].0 <= t {
                let slot = self.event_times[out.event_cursor].1;
                if !out.in_active[slot as usize] {
                    out.in_active[slot as usize] = true;
                    out.active.push(slot);
                }
                out.event_cursor += 1;
            }
            let mut k = 0;
            while k < out.active.len() {
                let i = out.active[k] as usize;
                if self.update_slot(i, t, replay, inputs, out) {
                    k += 1;
                } else {
                    out.in_active[i] = false;
                    out.active.swap_remove(k);
                }
            }
        } else {
            out.in_active.clear();
            out.in_active.resize(self.slots.len(), false);
            out.active.clear();
            for i in 0..self.slots.len() {
                if self.update_slot(i, t, replay, inputs, out) {
                    out.in_active[i] = true;
                    out.active.push(i as u32);
                }
            }
            out.event_cursor = self.event_times.partition_point(|e| e.0 <= t);
            out.active_ready = true;
        }
        out.last_eval = t;
        for (i, p) in out.paths.iter_mut().enumerate() {
            *p = self.path_state(i, t);
        }
    }

    /// Path slot `i`'s state at song time `t`.
    pub(crate) fn path_state(&self, i: usize, t: f32) -> PathState {
        let events = &self.path_slots[i].events;
        let idx = events.partition_point(|e| e.t <= t);
        if idx == 0 {
            return PathState::Unset;
        }
        let cur = &events[idx - 1];
        let Some(d) = cur.def else { return PathState::Null };
        // AssignPathAnimationCoroutine: ease(elapsed / duration) in the window, the base alone after it
        let progress = if cur.dur <= 0.0 { 1.0 } else { ((t as f64 - cur.t as f64) / cur.dur as f64) as f32 };
        let prev = if idx >= 2 { events[idx - 2].def } else { None };
        if progress >= 1.0 || prev.is_none() {
            PathState::Def(d, None, 1.0)
        } else {
            PathState::Def(d, prev, cur.easing.apply(progress.min(1.0)))
        }
    }

    /// A path state sampled at the consumer's time `time`; None when unset or nulled.
    pub(crate) fn path_value(&self, state: PathState, time: f32, pf: &ProviderFrame) -> Option<PValue> {
        let PathState::Def(base, prev, k) = state else { return None };
        let b = self.defs[base as usize].at(time, pf);
        Some(match prev {
            None => b,
            Some(p) => lerp_value(self.defs[p as usize].at(time, pf), b, k),
        })
    }

    /// The player rig of the providers' world-space transforms comes from the player track's non-provider values.
    fn evaluate_providers(&self, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, out: &mut ProviderFrame) {
        let player = |at: f32| self.player_matrix_at(at).unwrap_or(Mat4::IDENTITY);
        let rig: Option<&dyn Fn(f32) -> Mat4> = if self.player[PLAYER_ROOT].is_empty() { None } else { Some(&player) };
        self.providers.evaluate(t, replay, inputs, rig, out);
    }

    /// Re-samples slot `i` at `t` unless its cached value is settled; true while it can still change before its next
    /// event.
    fn update_slot(&self, i: usize, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, out: &mut TrackFrame) -> bool {
        let s = &self.slots[i];
        let idx = s.events.partition_point(|e| e.t <= t);
        if idx == 0 {
            out.props[i] = PropState::Unset;
            out.cache[i] = (u32::MAX, f32::INFINITY);
            return false;
        }
        let ei = (idx - 1) as u32;
        let (ce, from) = out.cache[i];
        if ce == ei && t >= from {
            return false;
        }
        out.sampled += 1;
        let (state, settled) = self.sample_slot(i, ei as usize, t, replay, inputs, &out.providers, &mut out.frozen[i]);
        out.props[i] = state;
        let from = if settled { settle_time(&s.events[ei as usize]) } else { f32::INFINITY };
        out.cache[i] = (ei, from);
        !(settled && t >= from)
    }

    /// The value of slot `i` after its event `ei` at `t`, and whether it is settled.
    #[allow(clippy::too_many_arguments)]
    fn sample_slot(
        &self,
        i: usize,
        ei: usize,
        t: f32,
        replay: &ReplayTrack,
        inputs: &ProviderInputs,
        pf: &ProviderFrame,
        frozen: &mut Option<(u32, PropState)>,
    ) -> (PropState, bool) {
        let s = &self.slots[i];
        let ev = &s.events[ei];
        let Some(d) = ev.def else { return (PropState::Null, true) };
        let def = &self.defs[d as usize];
        let (k, ended) = event_progress(ev, t);
        if !def.dynamic {
            return (PropState::Value(def.at(k, pf)), ended);
        }
        if !ended {
            return (PropState::Value(def.at(k, pf)), false);
        }
        // a provider-fed event past its window keeps the providers of the window end
        if let Some((fe, v)) = *frozen {
            if fe == ei as u32 {
                return (v, true);
            }
        }
        let mut at_end = ProviderFrame::default();
        // the coroutine's last write runs on the first frame at or past the window end
        self.evaluate_providers(replay.delivery_time(settle_time(ev)), replay, inputs, &mut at_end);
        let v = PropState::Value(def.at(k, &at_end));
        *frozen = Some((ei as u32, v));
        (v, true)
    }

    /// A property of `track` in `frame`.
    #[inline]
    pub fn prop(&self, frame: &TrackFrame, track: u32, prop: Prop) -> PropState {
        let s = self.tracks[track as usize].slot_of[prop as usize];
        if s == u32::MAX {
            PropState::Unset
        } else {
            frame.props[s as usize]
        }
    }

    /// Track.GetProperty<T>: the value, None when unset or nulled.
    #[inline]
    pub fn value(&self, frame: &TrackFrame, track: u32, prop: Prop) -> Option<PValue> {
        match self.prop(frame, track, prop) {
            PropState::Value(v) => Some(v),
            _ => None,
        }
    }

    /// Get*PathProperty: the path at the consumer's time `time`; None when unset or nulled.
    pub fn path(&self, frame: &TrackFrame, track: u32, prop: PathProp, time: f32) -> Option<PValue> {
        let s = self.tracks[track as usize].path_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        self.path_value(frame.paths[s as usize], time, &frame.providers)
    }

    #[inline]
    pub fn has_path(&self, track: u32, prop: PathProp) -> bool {
        self.tracks[track as usize].path_of[prop as usize] != u32::MAX
    }

    #[inline]
    pub fn has_prop(&self, track: u32, prop: Prop) -> bool {
        self.tracks[track as usize].slot_of[prop as usize] != u32::MAX
    }

    /// Whether any AnimateTrack event on `(track, prop)` assigns a non-null point definition.
    pub fn has_prop_value(&self, track: u32, prop: Prop) -> bool {
        let Some(t) = self.tracks.get(track as usize) else { return false };
        let s = t.slot_of[prop as usize];
        s != u32::MAX && self.slots[s as usize].events.iter().any(|e| e.def.is_some())
    }

    /// Whether any AssignPathAnimation event on `(track, prop)` assigns a non-null point definition.
    pub fn has_path_value(&self, track: u32, prop: PathProp) -> bool {
        let Some(t) = self.tracks.get(track as usize) else { return false };
        let s = t.path_of[prop as usize];
        s != u32::MAX && self.path_slots[s as usize].events.iter().any(|e| e.def.is_some())
    }

    /// A property at any time without a frame (the slow path: past frames of a recursion).
    pub fn value_at(&self, track: u32, prop: Prop, t: f32, pf: &ProviderFrame) -> Option<PValue> {
        let s = self.tracks[track as usize].slot_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        let events = &self.slots[s as usize].events;
        let idx = events.partition_point(|e| e.t <= t);
        let ev = events.get(idx.checked_sub(1)?)?;
        let def = &self.defs[ev.def? as usize];
        let (k, _) = event_progress(ev, t);
        Some(def.at(k, pf))
    }

    /// Track.UpdatedThisFrame over time: the latest song time <= `t` at which an AnimateTrack changed one of the
    /// track's properties (SetPropertyValue marks only changes); -inf: never. Component fields never mark it.
    pub fn last_update_time(&self, track: u32, t: f32) -> f32 {
        let mut best = f32::NEG_INFINITY;
        for &s in self.tracks[track as usize].slot_of.iter() {
            if s == u32::MAX {
                continue;
            }
            let slot = &self.slots[s as usize];
            if slot.prop.is_component() {
                continue;
            }
            let idx = slot.events.partition_point(|e| e.t <= t);
            let Some(ev) = idx.checked_sub(1).map(|i| &slot.events[i]) else { continue };
            let def = ev.def.map(|d| &self.defs[d as usize]);
            let animated = def.is_some_and(|d| ev.dur > 0.0 && (d.count() > 1 || d.dynamic));
            let end = if animated { ev.t + ev.dur * (ev.repeat + 1) as f32 } else { ev.t };
            let u = match def {
                Some(d) if animated && !d.dynamic => last_change_time(ev, d, t),
                _ => t.min(end),
            };
            if u > best {
                best = u;
            }
        }
        best
    }

    /// Chroma AnimateComponent's last write to a component field by `t`: (value, write time, writing event's time).
    /// The coroutine writes every frame until its duration elapsed; a later event on the same (field, track) stops it,
    /// and one without a point definition only stops it.
    pub fn component_write(&self, track: u32, prop: Prop, t: f32, pf: &ProviderFrame) -> Option<(f32, f32, f32)> {
        let s = self.tracks.get(track as usize)?.slot_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        let events = &self.slots[s as usize].events;
        let mut idx = events.partition_point(|e| e.t <= t);
        let mut stop = t;
        while idx > 0 {
            idx -= 1;
            let ev = &events[idx];
            if let Some(d) = ev.def {
                let end = if ev.dur <= 0.0 { ev.t } else { ev.t + ev.dur };
                let wt = stop.min(end);
                let (k, _) = event_progress(ev, wt);
                return Some((self.defs[d as usize].at(k, pf).f(), wt, ev.t));
            }
            stop = ev.t;
        }
        None
    }

    pub fn parent_at(&self, child: u32, t: f32) -> Option<&ParentAssign> {
        let list = self.parents.get(&child)?;
        let n = list.partition_point(|a| a.t <= t);
        n.checked_sub(1).map(|i| &list[i])
    }

    /// The AssignPlayerToTrack Root rig at `t` (the slow path, no providers).
    pub(crate) fn player_matrix_at(&self, t: f32) -> Option<Mat4> {
        let list = &self.player[PLAYER_ROOT];
        let n = list.partition_point(|a| a.0 <= t);
        let track = list.get(n.checked_sub(1)?)?.1;
        let pf = ProviderFrame::default();
        let get = |p: Prop| self.value_at(track, p, t, &pf);
        Some(transform::player_local(self.v2, &get, None))
    }
}

/// The song time from which an event's value no longer changes.
fn settle_time(ev: &PropEvent) -> f32 {
    if ev.dur <= 0.0 || ev.def.is_none() {
        ev.t
    } else {
        (ev.t as f64 + ev.dur as f64 * (ev.repeat + 1) as f64) as f32
    }
}

/// An AnimateTrack event's eased point time at `t` (in the current repeat) and whether its window has ended.
pub fn event_progress(ev: &PropEvent, t: f32) -> (f32, bool) {
    if ev.dur <= 0.0 {
        return (1.0, true);
    }
    let elapsed = t as f64 - ev.t as f64;
    let total = ev.dur as f64 * (ev.repeat + 1) as f64;
    if elapsed >= total {
        return (ev.easing.apply(1.0), true);
    }
    let r = (elapsed / ev.dur as f64).floor();
    let within = elapsed - r * ev.dur as f64;
    let k = ((within / ev.dur as f64) as f32).min(1.0);
    (ev.easing.apply(k), false)
}

/// The latest time <= `t` (clamped to the window) at which a static animated event's value changed: `t` while a
/// varying segment runs, else the start of the current held run. The easing is inverted by bisection (monotonic where
/// it matters).
fn last_change_time(ev: &PropEvent, def: &PointDef, t: f32) -> f32 {
    let n = def.count();
    let dur = ev.dur as f64;
    let total = dur * (ev.repeat + 1) as f64;
    let t_end = (t as f64).min(ev.t as f64 + total);
    let elapsed = t_end - ev.t as f64;
    let done = elapsed >= total;
    let r = if done { ev.repeat as f64 } else { (elapsed / dur).floor() };
    let k = if done { 1.0 } else { ((elapsed - r * dur) / dur) as f32 };
    let tau = ev.easing.apply(k);
    let varies = |l: usize| def.point_smooth(l + 1) || (def.point_easing(l + 1) != Easing::Step && !def.points_equal(l, l + 1));
    let jumps = |l: usize| def.point_easing(l + 1) == Easing::Step && !def.points_equal(l, l + 1);
    let mut run_start = 0.0f32;
    if n > 1 && tau > def.point_time(0) {
        let l = if tau >= def.point_time(n - 1) { n - 1 } else { def.search(tau) };
        if l < n - 1 && varies(l) {
            return t_end as f32;
        }
        let mut b = l;
        while b > 0 {
            if varies(b - 1) || jumps(b - 1) {
                run_start = def.point_time(b);
                break;
            }
            b -= 1;
        }
    }
    let rep_start = ev.t as f64 + r * dur;
    if run_start <= 0.0 {
        return rep_start as f32;
    }
    let (mut lo, mut hi) = (0.0f32, k);
    for _ in 0..32 {
        let mid = (lo + hi) * 0.5;
        if ev.easing.apply(mid) >= run_start {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    (rep_start + hi as f64 * dur) as f32
}

/// PointDefinitionInterpolation.InterpolatePoints: LerpUnclamped / SlerpUnclamped(previous, base, time).
pub fn lerp_value(a: PValue, b: PValue, k: f32) -> PValue {
    use crate::umath::lerp_unclamped as l;
    match (a, b) {
        (PValue::F(x), PValue::F(y)) => PValue::F(l(x, y, k)),
        (PValue::V3(x), PValue::V3(y)) => PValue::V3(Vec3::new(l(x.x, y.x, k), l(x.y, y.y, k), l(x.z, y.z, k))),
        (PValue::V4(x), PValue::V4(y)) => PValue::V4(Vec4::new(l(x.x, y.x, k), l(x.y, y.y, k), l(x.z, y.z, k), l(x.w, y.w, k))),
        (PValue::Q(x), PValue::Q(y)) => PValue::Q(points::slerp_unclamped(x, y, k)),
        (_, b) => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(json: &str) -> Beatmap {
        Beatmap::parse(json.as_bytes(), None, None).unwrap()
    }

    fn replay() -> ReplayTrack {
        ReplayTrack::default()
    }

    #[test]
    fn animate_track_holds_repeats_and_nulls() {
        // 60 BPM: one beat = 1 s
        let m = map(
            r#"{"version":"3.2.0","colorNotes":[],"customData":{
                "pointDefinitions":{"up":[[0,0,0,0],[0,10,0,1]]},
                "customEvents":[
                  {"b":2,"t":"AnimateTrack","d":{"track":"a","duration":2,"position":"up","repeat":1}},
                  {"b":10,"t":"AnimateTrack","d":{"track":"a","position":"missing"}},
                  {"b":12,"t":"AnimateTrack","d":{"track":["a","b"],"dissolve":[[0,0],[1,1]],"duration":1,"easing":"easeInQuad"}}
                ]}}"#,
        );
        let tl = BpmTimeline::new(&m, 60.0);
        let h = Heck::new(&m, &tl);
        let a = h.track_ids["a"];
        let b = h.track_ids["b"];
        let mut f = TrackFrame::default();
        let r = replay();
        let inputs = ProviderInputs::default();
        let mut at = |t: f32, track: u32, p: Prop| {
            h.evaluate(t, &r, &inputs, &mut f);
            h.prop(&f, track, p)
        };
        assert_eq!(at(1.0, a, Prop::Position), PropState::Unset);
        assert_eq!(at(3.0, a, Prop::Position), PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0))));
        // second repeat: back to 0.5 of the way at 5 s
        assert_eq!(at(5.0, a, Prop::Position), PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0))));
        // after both repeats the last write (k = 1) holds
        assert_eq!(at(8.0, a, Prop::Position), PropState::Value(PValue::V3(Vec3::new(0.0, 10.0, 0.0))));
        // a missing point name nulls the property
        assert_eq!(at(11.0, a, Prop::Position), PropState::Null);
        // easeInQuad over 1 s on both tracks
        assert_eq!(at(12.5, b, Prop::Dissolve), PropState::Value(PValue::F(0.25)));
        assert_eq!(at(12.5, a, Prop::Dissolve), PropState::Value(PValue::F(0.25)));
        // seek back: same as a fresh evaluation
        assert_eq!(at(3.0, a, Prop::Position), PropState::Value(PValue::V3(Vec3::new(0.0, 5.0, 0.0))));
    }

    #[test]
    fn v2_aliases_and_paths_crossfade() {
        let m = map(
            r#"{"_version":"2.2.0","_notes":[],"_customData":{
                "_customEvents":[
                  {"_time":0,"_type":"AnimateTrack","_data":{"_track":"t","_position":[[1,2,3,0]]}},
                  {"_time":0,"_type":"AssignPathAnimation","_data":{"_track":"t","_dissolve":[[0,0],[1,1]]}},
                  {"_time":4,"_type":"AssignPathAnimation","_data":{"_track":"t","_dissolve":[[1,0],[1,1]],"_duration":2,"_easing":"easeLinear"}}
                ]}}"#,
        );
        let tl = BpmTimeline::new(&m, 60.0);
        let h = Heck::new(&m, &tl);
        let t = h.track_ids["t"];
        let mut f = TrackFrame::default();
        let r = replay();
        h.evaluate(1.0, &r, &ProviderInputs::default(), &mut f);
        // `_position` drives both Heck's position and Noodle's offsetPosition
        assert_eq!(h.value(&f, t, Prop::Position), Some(PValue::V3(Vec3::new(1.0, 2.0, 3.0))));
        assert_eq!(h.value(&f, t, Prop::OffsetPosition), Some(PValue::V3(Vec3::new(1.0, 2.0, 3.0))));
        assert_eq!(h.path(&f, t, PathProp::Dissolve, 0.5), Some(PValue::F(0.5)));
        // half way through the 2 s crossfade from [0..1] to the constant 1: lerp(0.5, 1, 0.5) = 0.75
        h.evaluate(5.0, &r, &ProviderInputs::default(), &mut f);
        assert_eq!(h.path(&f, t, PathProp::Dissolve, 0.5), Some(PValue::F(0.75)));
        h.evaluate(7.0, &r, &ProviderInputs::default(), &mut f);
        assert_eq!(h.path(&f, t, PathProp::Dissolve, 0.5), Some(PValue::F(1.0)));
    }

    #[test]
    fn malformed_list_drops_the_event() {
        let m = map(
            r#"{"version":"3.0.0","colorNotes":[],"customData":{"customEvents":[
                {"b":0,"t":"AnimateTrack","d":{"track":"x","position":[[0,0,0]],"dissolve":[[1,0]]}}]}}"#,
        );
        let tl = BpmTimeline::new(&m, 60.0);
        let h = Heck::new(&m, &tl);
        assert_eq!(h.malformed_events, 1);
        assert!(h.slots.is_empty());
    }

    #[test]
    fn overshooting_path_crossfade_is_unclamped() {
        let m = map(
            r#"{"version":"3.0.0","colorNotes":[],"customData":{"customEvents":[
                {"b":0,"t":"AssignPathAnimation","d":{"track":"x","scale":[0,0,0]}},
                {"b":1,"t":"AssignPathAnimation","d":{"track":"x","scale":[1,1,1],"duration":1,"easing":"easeOutBack"}}]}}"#,
        );
        let tl = BpmTimeline::new(&m, 60.0);
        let h = Heck::new(&m, &tl);
        let x = h.track_ids["x"];
        let mut f = TrackFrame::default();
        h.evaluate(1.5, &replay(), &ProviderInputs::default(), &mut f);
        let v = h.path(&f, x, PathProp::Scale, 0.0).unwrap().v3();
        assert!((v.x - 1.375).abs() < 1e-5, "{v}");
    }
}
