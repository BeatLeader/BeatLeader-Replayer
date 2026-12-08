//! Heck: point definitions, tracks and the custom events animating them

pub mod easing;
pub mod json;
pub mod noodle;
pub mod points;
pub mod providers;
pub mod transform;

use std::collections::HashMap;

use bsr_format::beatmap::{Beatmap, MapVersion};
use bsr_format::BpmTimeline;
use glam::{Quat, Vec3, Vec4};
use serde_json::value::RawValue;
use serde_json::Value;

pub use easing::Easing;
pub use points::{PValue, PointDef, PointType};
pub use providers::{ProviderFrame, ProviderInputs, Providers};

/// An AnimateTrack / AnimateComponent event on one (track, property).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropEvent {
    pub t: f32,
    pub dur: f32,
    pub easing: Easing,
    pub repeat: u32,
    pub def: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathEvent {
    pub t: f32,
    pub dur: f32,
    pub easing: Easing,
    pub def: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParentAssign {
    pub t: f32,
    pub parent: u32,
    pub world_position_stays: bool,
    /// v2: ApplyV2Transform's _position is an offset (×0.6) and there is no localPosition.
    pub start: StartTransform,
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
pub(crate) const PLAYER_HEAD: usize = 1;
pub(crate) const PLAYER_LEFT: usize = 2;
pub(crate) const PLAYER_RIGHT: usize = 3;

#[derive(Clone, Debug)]
pub struct Track {
    pub name: String,
    pub slot_of: [u32; N_PROPS],
    pub path_of: [u32; N_PATH],
}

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
    Def(u32, Option<u32>, f32),
}

#[derive(Clone, Debug, Default)]
pub struct TrackFrame {
    pub time: f32,
    pub props: Vec<PropState>,
    pub paths: Vec<PathState>,
    pub providers: ProviderFrame,
    pub sampled: u32,
    cache: Vec<(u32, f32)>,
    frozen: Vec<Option<(u32, PropState)>>,
    active: Vec<u32>,
    in_active: Vec<bool>,
    event_cursor: usize,
    last_eval: f32,
    active_ready: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Heck {
    pub v2: bool,
    pub defs: Vec<PointDef>,
    pub providers: Providers,
    pub tracks: Vec<Track>,
    pub track_ids: HashMap<String, u32>,
    pub slots: Vec<Slot>,
    pub path_slots: Vec<PathSlot>,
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
pub(crate) fn f32_of(v: &Value) -> Option<f32> {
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

pub fn track_names(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// IBpmController.currentBpm when an event at `beat` fires: a change on that beat counts.
pub(crate) fn bpm_at(timeline: &BpmTimeline, beat: f32) -> f32 {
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

    pub fn begin(beatmap: &Beatmap) -> Heck {
        let v2 = beatmap.version == MapVersion::V2;
        let mut h = Heck {
            v2,
            ..Heck::default()
        };
        let cd = &beatmap.custom_data;
        // v2 [{_name, _points}], v3 {name: points} (and the rare v3 [{name, points}])
        if let Some(raw) = cd.get(if v2 {
            "_pointDefinitions"
        } else {
            "pointDefinitions"
        }) {
            if let Some(list) = json::list(raw.get()) {
                for d in list {
                    let Some(d) = json::object(d.get()) else {
                        continue;
                    };
                    let name = d
                        .get("_name")
                        .or_else(|| d.get("name"))
                        .and_then(|r| json::string(r));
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
        self.tracks.push(Track {
            name: name.to_owned(),
            slot_of: [u32::MAX; N_PROPS],
            path_of: [u32::MAX; N_PATH],
        });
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
            self.slots.push(Slot {
                track,
                prop,
                events: Vec::new(),
            });
        }
        self.tracks[track as usize].slot_of[prop as usize]
    }

    fn path_slot(&mut self, track: u32, prop: PathProp) -> u32 {
        let t = &mut self.tracks[track as usize];
        if t.path_of[prop as usize] == u32::MAX {
            t.path_of[prop as usize] = self.path_slots.len() as u32;
            self.path_slots.push(PathSlot {
                track,
                prop,
                events: Vec::new(),
            });
        }
        self.tracks[track as usize].path_of[prop as usize]
    }

    /// A point definition name or an inline list: Ok(None) for a missing name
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
                let Some(raw) = self.named_raw.get(&key.0) else {
                    return Ok(None);
                };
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
}

mod evaluate;
mod events;
mod props;
#[cfg(test)]
mod tests;
pub use props::{PathProp, Prop};
pub(crate) use props::{N_PATH, N_PROPS};
