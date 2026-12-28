//! Noodle Extensions and Chroma object data (customData) and AnimationHelper's per-frame offsets

use std::cell::Cell;

use glam::{Mat4, Quat, Vec3, Vec4};
use serde_json::value::RawValue;

use crate::heck::json::{self, Obj};
use crate::heck::transform::{self, mirror_quat, mirror_vec, NOTE_LINES_DISTANCE};
use crate::heck::{
    Heck, PValue, PathProp, PathState, Prop, ProviderFrame, TrackFrame, N_PATH, PLAYER_ROOT,
};

pub trait TrackView {
    fn heck(&self) -> &Heck;
    fn time(&self) -> f32;
    fn value(&self, track: u32, prop: Prop) -> Option<PValue>;
    fn path(&self, track: u32, prop: PathProp, time: f32) -> Option<PValue>;
    fn providers(&self) -> &ProviderFrame;
}

pub struct FrameView<'a> {
    pub heck: &'a Heck,
    pub frame: &'a TrackFrame,
}

impl TrackView for FrameView<'_> {
    fn heck(&self) -> &Heck {
        self.heck
    }
    fn time(&self) -> f32 {
        self.frame.time
    }
    #[inline]
    fn value(&self, track: u32, prop: Prop) -> Option<PValue> {
        self.heck.value(self.frame, track, prop)
    }
    #[inline]
    fn path(&self, track: u32, prop: PathProp, time: f32) -> Option<PValue> {
        self.heck.path(self.frame, track, prop, time)
    }
    fn providers(&self) -> &ProviderFrame {
        &self.frame.providers
    }
}

pub struct AtTime<'a> {
    pub heck: &'a Heck,
    pub t: f32,
    pub providers: &'a ProviderFrame,
}

impl TrackView for AtTime<'_> {
    fn heck(&self) -> &Heck {
        self.heck
    }
    fn time(&self) -> f32 {
        self.t
    }
    fn value(&self, track: u32, prop: Prop) -> Option<PValue> {
        self.heck.value_at(track, prop, self.t, self.providers)
    }
    fn path(&self, track: u32, prop: PathProp, time: f32) -> Option<PValue> {
        let h = self.heck;
        let s = h.tracks[track as usize].path_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        h.path_value(h.path_state(s as usize, self.t), time, self.providers)
    }
    fn providers(&self) -> &ProviderFrame {
        self.providers
    }
}

#[derive(Clone, Debug, Default)]
pub struct FrameMemo {
    stamp: u32,
    values: Vec<Cell<(u32, Option<PValue>)>>,
    paths: Vec<Cell<(u32, PathState)>>,
}

impl FrameMemo {
    pub fn begin(&mut self, heck: &Heck) {
        if self.values.len() != heck.slots.len()
            || self.paths.len() != heck.path_slots.len()
            || self.stamp == u32::MAX
        {
            self.values = vec![Cell::new((0, None)); heck.slots.len()];
            self.paths = vec![Cell::new((0, PathState::Unset)); heck.path_slots.len()];
            self.stamp = 0;
        }
        self.stamp += 1;
    }
}

pub struct MemoAt<'a> {
    pub at: AtTime<'a>,
    pub memo: &'a FrameMemo,
}

impl TrackView for MemoAt<'_> {
    fn heck(&self) -> &Heck {
        self.at.heck
    }
    fn time(&self) -> f32 {
        self.at.t
    }
    fn value(&self, track: u32, prop: Prop) -> Option<PValue> {
        let h = self.at.heck;
        let s = h.tracks[track as usize].slot_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        let cell = &self.memo.values[s as usize];
        let (stamp, v) = cell.get();
        if stamp == self.memo.stamp {
            return v;
        }
        let v = h.slot_value_at(s as usize, self.at.t, self.at.providers);
        cell.set((self.memo.stamp, v));
        v
    }
    fn path(&self, track: u32, prop: PathProp, time: f32) -> Option<PValue> {
        let h = self.at.heck;
        let s = h.tracks[track as usize].path_of[prop as usize];
        if s == u32::MAX {
            return None;
        }
        let cell = &self.memo.paths[s as usize];
        let (stamp, mut state) = cell.get();
        if stamp != self.memo.stamp {
            state = h.path_state(s as usize, self.at.t);
            cell.set((self.memo.stamp, state));
        }
        h.path_value(state, time, self.at.providers)
    }
    fn providers(&self) -> &ProviderFrame {
        self.at.providers
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoodleObject {
    pub tracks: Vec<u32>,
    /// The object's own path definitions (AnimationObjectData, Chroma's LocalPathColor).
    pub anim: [Option<u32>; N_PATH],
    pub has_animation: bool,
    pub world_rotation: Option<Quat>,
    pub local_rotation: Option<Quat>,
    /// v3 `scale` (InternalScale).
    pub scale: Vec3,
    pub uninteractable: bool,
    pub disable_gravity: bool,
    pub disable_look: bool,
    pub njs: Option<f32>,
    pub spawn_offset: Option<f32>,
    pub start_x: Option<f32>,
    pub start_y: Option<f32>,
    pub tail_x: Option<f32>,
    pub tail_y: Option<f32>,
    pub size: [Option<f32>; 3],
    pub flip: [Option<f32>; 2],
    pub cut_direction_angle: Option<f32>,
    /// InternalNoteOffset, computed at setup.
    pub note_offset: Vec3,
    /// InternalWorldRotation: its own or the lane rotation.
    pub init_world_rotation: Quat,
    pub movement: Option<ObjectMovement>,
}

/// NoodleMovementDataProvider with an override: fixed values, positions without the head's z.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObjectMovement {
    pub njs: f32,
    pub half_jump_duration: f32,
    pub jump_duration: f32,
    pub half_jump_distance: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChromaObject {
    pub color: Option<Vec4>,
    pub disable_debris: bool,
    pub spawn_effect: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ObjectOffset {
    pub position: Option<Vec3>,
    pub rotation: Option<Quat>,
    pub scale: Option<Vec3>,
    pub local_rotation: Option<Quat>,
    pub dissolve: Option<f32>,
    pub dissolve_arrow: Option<f32>,
    pub cuttable: Option<f32>,
}

impl NoodleObject {
    pub fn parse(
        custom_data: &Obj,
        heck: &mut Heck,
        v2: bool,
        left_handed: bool,
        note: bool,
        obstacle: bool,
        slider: bool,
    ) -> (NoodleObject, ChromaObject) {
        let raw = |k: &str| -> Option<&RawValue> { custom_data.get(k).copied() };
        let get = |k: &str| -> Option<&RawValue> {
            if v2 { raw(&format!("_{k}")) } else { raw(k) }.filter(|v| !json::is_null(v))
        };
        let mut o = NoodleObject {
            scale: Vec3::ONE,
            ..NoodleObject::default()
        };
        let mirror_q = |q: Quat| if left_handed { mirror_quat(q) } else { q };
        if let Some(r) = raw(if v2 { "_rotation" } else { "worldRotation" }) {
            o.world_rotation = if r.get().trim_start().starts_with('[') {
                json::quat(r)
            } else {
                json::f32(r).map(|y| crate::unity_math::euler_deg(0.0, y, 0.0))
            }
            .map(mirror_q);
        }
        o.local_rotation = get("localRotation").and_then(json::quat).map(mirror_q);
        o.tracks = heck.track_list(get("track")).unwrap_or_default();
        if let Some(anim) = get("animation").and_then(|a| json::object(a.get())) {
            o.has_animation = true;
            for p in PathProp::ALL {
                let key = if v2 { p.v2_name() } else { p.v3_name() };
                if let Some(&v) = anim.get(key) {
                    o.anim[p as usize] = heck.def(v, p.ty()).ok().flatten();
                }
            }
        }
        o.uninteractable = if v2 {
            raw("_interactable").and_then(json::bool) == Some(false)
        } else {
            raw("uninteractable").and_then(json::bool).unwrap_or(false)
        };
        let pos = json::floats(raw(if v2 { "_position" } else { "coordinates" }));
        o.start_x = pos.first().copied().flatten();
        o.start_y = pos.get(1).copied().flatten();
        if !v2 {
            let s = json::floats(raw("scale"));
            if s.iter().any(Option::is_some) {
                o.scale = Vec3::new(
                    s.first().copied().flatten().unwrap_or(1.0),
                    s.get(1).copied().flatten().unwrap_or(1.0),
                    s.get(2).copied().flatten().unwrap_or(1.0),
                );
            }
        }
        o.njs = get("noteJumpMovementSpeed").and_then(json::f32);
        o.spawn_offset = get("noteJumpStartBeatOffset").and_then(json::f32);
        if note || slider {
            o.disable_gravity = get("disableNoteGravity")
                .and_then(json::bool)
                .unwrap_or(false);
            o.disable_look = get("disableNoteLook").and_then(json::bool).unwrap_or(false);
            let f = json::floats(raw(if v2 { "_flip" } else { "flip" }));
            o.flip = [f.first().copied().flatten(), f.get(1).copied().flatten()];
            if v2 && note {
                o.cut_direction_angle =
                    raw("_cutDirection")
                        .and_then(json::f32)
                        .map(|a| if left_handed { -a } else { a });
            }
        }
        if slider {
            let t = json::floats(raw("tailCoordinates"));
            o.tail_x = t.first().copied().flatten();
            o.tail_y = t.get(1).copied().flatten();
        }
        if obstacle {
            let s = json::floats(raw(if v2 { "_scale" } else { "size" }));
            o.size = [
                s.first().copied().flatten(),
                s.get(1).copied().flatten(),
                s.get(2).copied().flatten(),
            ];
        }
        if left_handed {
            // MirrorLineIndex for notes and sliders
            if let Some(x) = o.start_x.filter(|_| !obstacle) {
                o.start_x = Some(-x - 1.0);
            }
            if let Some(x) = o.tail_x {
                o.tail_x = Some(-x - 1.0);
            }
            if let Some(x) = o.flip[0] {
                o.flip[0] = Some(-x - 1.0);
            }
        }
        let mut c = ChromaObject {
            color: get("color").and_then(json::color),
            disable_debris: raw("disableDebris").and_then(json::bool).unwrap_or(false),
            spawn_effect: true,
        };
        if note {
            c.spawn_effect = if v2 {
                raw("_disableSpawnEffect").and_then(json::bool) != Some(true)
            } else {
                raw("spawnEffect").and_then(json::bool).unwrap_or(true)
            };
        }
        (o, c)
    }

    #[inline]
    pub fn animated(&self) -> bool {
        !self.tracks.is_empty() || self.has_animation
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Combine {
    Sum,
    Mult,
}

fn combine(a: Option<PValue>, b: Option<PValue>, how: Combine) -> Option<PValue> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(x), Some(y)) => Some(match (x, y, how) {
            (PValue::V3(p), PValue::V3(q), Combine::Sum) => PValue::V3(p + q),
            (PValue::V3(p), PValue::V3(q), Combine::Mult) => PValue::V3(p * q),
            (PValue::V4(p), PValue::V4(q), _) => PValue::V4(p * q),
            (PValue::Q(p), PValue::Q(q), _) => PValue::Q(p * q),
            (PValue::F(p), PValue::F(q), _) => PValue::F(p * q),
            (_, y, _) => y,
        }),
    }
}

/// One property of AnimationHelper.GetObjectOffset.
fn offset_prop<V: TrackView>(
    noodle: &NoodleObject,
    view: &V,
    path: PathProp,
    prop: Option<Prop>,
    how: Combine,
    time: f32,
) -> Option<PValue> {
    let pf = view.providers();
    let heck = view.heck();
    let mut path_v = noodle.anim[path as usize].map(|d| heck.defs[d as usize].at(time, pf));
    let n = noodle.tracks.len();
    let mut track_v: Option<PValue> = None;
    if n > 0 {
        let own = path_v.is_some();
        let skip_path = path == PathProp::Interactable && n == 1;
        let mut tracks_path: Option<PValue> = None;
        for &t in &noodle.tracks {
            if !own && !skip_path {
                tracks_path = combine(tracks_path, view.path(t, path, time), how);
            }
            if let Some(p) = prop {
                track_v = combine(track_v, view.value(t, p), how);
            }
        }
        if !own {
            path_v = tracks_path;
        }
    }
    combine(track_v, path_v, how)
}

/// AnimationHelper.GetObjectOffset at normalized time `time`.
pub(crate) fn object_offset<V: TrackView>(
    noodle: &NoodleObject,
    view: &V,
    time: f32,
    mirror: bool,
) -> ObjectOffset {
    let mut r = object_transform(noodle, view, time, mirror);
    r.dissolve = offset_prop(
        noodle,
        view,
        PathProp::Dissolve,
        Some(Prop::Dissolve),
        Combine::Mult,
        time,
    )
    .map(PValue::f);
    r.dissolve_arrow = offset_prop(
        noodle,
        view,
        PathProp::DissolveArrow,
        Some(Prop::DissolveArrow),
        Combine::Mult,
        time,
    )
    .map(PValue::f);
    r.cuttable = offset_prop(
        noodle,
        view,
        PathProp::Interactable,
        Some(Prop::Interactable),
        Combine::Mult,
        time,
    )
    .map(PValue::f);
    r
}

pub(crate) fn object_transform<V: TrackView>(
    noodle: &NoodleObject,
    view: &V,
    time: f32,
    mirror: bool,
) -> ObjectOffset {
    let mut r = ObjectOffset {
        position: offset_prop(
            noodle,
            view,
            PathProp::OffsetPosition,
            Some(Prop::OffsetPosition),
            Combine::Sum,
            time,
        )
        .map(|v| v.v3() * NOTE_LINES_DISTANCE),
        rotation: offset_prop(
            noodle,
            view,
            PathProp::OffsetWorldRotation,
            Some(Prop::OffsetWorldRotation),
            Combine::Mult,
            time,
        )
        .map(PValue::q),
        scale: offset_prop(
            noodle,
            view,
            PathProp::Scale,
            Some(Prop::Scale),
            Combine::Mult,
            time,
        )
        .map(PValue::v3),
        local_rotation: offset_prop(
            noodle,
            view,
            PathProp::LocalRotation,
            Some(Prop::LocalRotation),
            Combine::Mult,
            time,
        )
        .map(PValue::q),
        ..ObjectOffset::default()
    };
    if mirror {
        r.position = r.position.map(mirror_vec);
        r.rotation = r.rotation.map(mirror_quat);
        r.scale = r.scale.map(mirror_vec);
        r.local_rotation = r.local_rotation.map(mirror_quat);
    }
    r
}

/// AnimationHelper.GetDefinitePositionOffset: (offsetPosition + definitePosition) × 0.6
pub(crate) fn definite_position<V: TrackView>(
    noodle: &NoodleObject,
    view: &V,
    time: f32,
    mirror: bool,
) -> Option<Vec3> {
    let heck = view.heck();
    let pf = view.providers();
    let mut def = noodle.anim[PathProp::DefinitePosition as usize]
        .map(|d| heck.defs[d as usize].at(time, pf).v3());
    if def.is_none() && !noodle.tracks.is_empty() {
        let mut sum: Option<Vec3> = None;
        for &t in &noodle.tracks {
            if let Some(v) = view.path(t, PathProp::DefinitePosition, time) {
                sum = Some(sum.unwrap_or(Vec3::ZERO) + v.v3());
            }
        }
        def = sum;
    }
    let def = def?;
    let mut path_pos = noodle.anim[PathProp::OffsetPosition as usize]
        .map(|d| heck.defs[d as usize].at(time, pf).v3());
    let mut offset: Option<Vec3> = None;
    if !noodle.tracks.is_empty() {
        let own = path_pos.is_some();
        let mut sum_path: Option<Vec3> = None;
        for &t in &noodle.tracks {
            if !own {
                if let Some(v) = view.path(t, PathProp::OffsetPosition, time) {
                    sum_path = Some(sum_path.unwrap_or(Vec3::ZERO) + v.v3());
                }
            }
            if let Some(v) = view.value(t, Prop::OffsetPosition) {
                offset = Some(offset.unwrap_or(Vec3::ZERO) + v.v3());
            }
        }
        if !own {
            path_pos = sum_path;
        }
    }
    let total = offset.unwrap_or(Vec3::ZERO) + path_pos.unwrap_or(Vec3::ZERO);
    let v = (total + def) * NOTE_LINES_DISTANCE;
    Some(if mirror { mirror_vec(v) } else { v })
}

/// Chroma AnimationHelper.GetColorOffset; consumers REPLACE the colorizer color with it.
pub(crate) fn color_offset<V: TrackView>(
    noodle: &NoodleObject,
    view: &V,
    time: f32,
) -> Option<Vec4> {
    offset_prop(
        noodle,
        view,
        PathProp::Color,
        Some(Prop::Color),
        Combine::Mult,
        time,
    )
    .map(PValue::v4)
}

/// NoodleObjectData.GetTimeProperty: the first of the object's tracks with a `time` value.
pub(crate) fn time_property<V: TrackView>(noodle: &NoodleObject, view: &V) -> Option<f32> {
    noodle
        .tracks
        .iter()
        .find_map(|&t| view.value(t, Prop::Time))
        .map(PValue::f)
}

pub fn matrix_rotation(m: &Mat4) -> Quat {
    let mut x = m.x_axis.truncate();
    let y = m.y_axis.truncate();
    let z = m.z_axis.truncate();
    let (lx, ly, lz) = (x.length(), y.length(), z.length());
    if lx < 1e-12 || ly < 1e-12 || lz < 1e-12 {
        return Quat::IDENTITY;
    }
    if x.cross(y).dot(z) < 0.0 {
        x = -x;
    }
    let q = Quat::from_mat3(&glam::Mat3::from_cols(x / lx, y / ly, z / lz)).normalize();
    if q.is_finite() {
        q
    } else {
        Quat::IDENTITY
    }
}

/// The world matrix of the ParentObject an assignment created
pub fn parent_world<V: TrackView>(
    view: &V,
    a: &crate::heck::ParentAssign,
    mirror: bool,
    depth: u32,
) -> Mat4 {
    let heck = view.heck();
    let grand = if depth < 8 {
        heck.parent_at(a.parent, view.time())
            .map(|g| parent_world(view, g, mirror, depth + 1))
    } else {
        None
    };
    let get = |p: Prop| view.value(a.parent, p);
    let (p, r, s) = if heck.v2 {
        transform::parent_v2_local(&a.start, &get, mirror)
    } else {
        transform::transform_controller_local(&a.start, &get, grand)
    };
    let local = transform::trs(p, r, s);
    match grand {
        Some(g) => g * local,
        None => local,
    }
}

/// The parent of an object spawned at `spawn` (GameObjectTracker + ParentObject)
pub(crate) fn object_parent<'h>(
    heck: &'h Heck,
    tracks: &[u32],
    spawn: f32,
    now: f32,
) -> Option<&'h crate::heck::ParentAssign> {
    if heck.parents.is_empty() || spawn > now {
        return None;
    }
    let mut best: Option<&crate::heck::ParentAssign> = None;
    for &t in tracks {
        if let Some(a) = heck.parent_at(t, spawn) {
            best = Some(a);
        }
    }
    let mut last_t = f32::NEG_INFINITY;
    for &t in tracks {
        let Some(list) = heck.parents.get(&t) else {
            continue;
        };
        for a in list {
            if a.t > spawn && a.t <= now && a.t >= last_t {
                last_t = a.t;
                best = Some(a);
            }
        }
    }
    best
}

/// The AssignPlayerToTrack rig of `target`: Root in world space, Head / hands local to the root.
pub fn player_matrix<V: TrackView>(view: &V, target: usize) -> Option<Mat4> {
    let heck = view.heck();
    let list = &heck.player[target];
    let n = list.partition_point(|a| a.0 <= view.time());
    let track = list.get(n.checked_sub(1)?)?.1;
    let get = |p: Prop| view.value(track, p);
    let parent = if target != PLAYER_ROOT {
        player_matrix(view, PLAYER_ROOT)
    } else {
        None
    };
    Some(transform::player_local(heck.v2, &get, parent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_format::beatmap::Beatmap;
    use bsr_format::BpmTimeline;
    use serde_json::json;

    #[test]
    fn offsets_combine_like_animation_helper() {
        let m = Beatmap::parse(
            br#"{"version":"3.0.0","colorNotes":[],"customData":{"customEvents":[
                {"b":0,"t":"AnimateTrack","d":{"track":"a","offsetPosition":[1,0,0],"dissolve":[0.5]}},
                {"b":0,"t":"AnimateTrack","d":{"track":"b","offsetPosition":[0,2,0],"dissolve":[0.5]}},
                {"b":0,"t":"AssignPathAnimation","d":{"track":"a","offsetPosition":[[0,0,10,0],[0,0,20,1]]}}]}}"#,
            None,
            None,
        )
        .unwrap();
        let tl = BpmTimeline::new(&m, 60.0);
        let mut heck = Heck::new(&m, &tl);
        let text =
            json!({"track": ["a", "b"], "animation": {"dissolve": [[1, 0], [0, 1]]}}).to_string();
        let cd = json::object(&text).unwrap();
        let (o, _) = NoodleObject::parse(&cd, &mut heck, false, false, true, false, false);
        let mut f = TrackFrame::default();
        heck.evaluate(
            1.0,
            &crate::replay::ReplayTrack::default(),
            &Default::default(),
            &mut f,
        );
        let view = FrameView {
            heck: &heck,
            frame: &f,
        };
        let off = object_offset(&o, &view, 0.5, false);
        let p = off.position.unwrap();
        assert!((p - Vec3::new(1.0, 2.0, 15.0) * 0.6).length() < 1e-5, "{p}");
        assert!((off.dissolve.unwrap() - 0.125).abs() < 1e-6);
        assert!(definite_position(&o, &view, 0.5, false).is_none());
    }
}
