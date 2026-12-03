//! TrackLaneRings: TrackLaneRingsManager, TrackLaneRing, TrackLaneRingsRotationEffect (startup buildup + waves
//! propagating ring to ring), the rotation / position-step spawners and Chroma's ring chromafiers.
//!
//! FixedUpdateRing lerps rotZ and posZ toward their destinations in float (a settling ring stops short: 44.99999 for
//! 45); LateUpdateRing blends the last two steps by TimeHelper.InterpolationFactor.
//!
//! FixedUpdate runs on real time: here steps close at song times k * 0.02 * timeScale (the game's phase is per
//! session), or at a pcref run's own steps ([`super::FixedSteps`]). Which events share a step matters: the spawner reads
//! GetFirstRingDestinationRotationAngle, which only a FixedUpdate moves, so two events between two steps rotate from the
//! same destination. The random draws are stand-ins. Seek-pure: the state after step k is a function of k; checkpoints
//! every [`CHECKPOINT_STEPS`] steps make a seek a restore plus at most that many steps.

use std::sync::Arc;

use glam::{Quat, Vec3};
use serde_json::Value;

use super::chroma::EventData;
use super::env::{f32v, i32v};
use super::rng::{Draws, Mulberry32};
use super::{FixedSteps, Trs};
use crate::umath::{clamp01, d, st};

/// Time.fixedDeltaTime (Unity default 50 Hz).
pub(crate) const FIXED_DT: f32 = 0.02;
pub(crate) const CHECKPOINT_STEPS: u64 = 256;

#[derive(Clone, Debug)]
pub(crate) struct RotParams {
    pub event_type: i32,
    pub rotation: f32,
    pub step: f32,
    /// RotationStepType: 0 Range0ToMax, 1 Range, 2 MaxOr0.
    pub step_type: i32,
    pub propagation: f32,
    pub flexy: f32,
    pub startup_angle: f32,
    pub startup_step: f32,
    pub startup_propagation: f32,
    pub startup_flexy: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct StepParams {
    pub event_type: i32,
    pub min: f32,
    pub max: f32,
    pub move_speed: f32,
}

impl RotParams {
    pub fn parse(v: &Value) -> Option<RotParams> {
        if !v.is_object() {
            return None;
        }
        Some(RotParams {
            event_type: i32v(&v["eventType"], -1),
            rotation: f32v(&v["rotation"], 90.0),
            step: f32v(&v["step"], 5.0),
            step_type: i32v(&v["stepType"], 1),
            propagation: f32v(&v["propagationSpeed"], 1.0),
            flexy: f32v(&v["flexySpeed"], 1.0),
            startup_angle: f32v(&v["startupAngle"], 0.0),
            startup_step: f32v(&v["startupStep"], 10.0),
            startup_propagation: f32v(&v["startupPropagationSpeed"], 1.0),
            startup_flexy: f32v(&v["startupFlexySpeed"], 0.5),
        })
    }
}

impl StepParams {
    pub fn parse(v: &Value) -> Option<StepParams> {
        if !v.is_object() {
            return None;
        }
        Some(StepParams {
            event_type: i32v(&v["eventType"], -1),
            min: f32v(&v["minPositionStep"], 1.0),
            max: f32v(&v["maxPositionStep"], 2.0),
            move_speed: f32v(&v["moveSpeed"], 1.0),
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Ring {
    rot_z: f32,
    prev_rot_z: f32,
    dest_rot_z: f32,
    rot_speed: f32,
    pos_z: f32,
    prev_pos_z: f32,
    dest_pos_z: f32,
    move_speed: f32,
}

#[derive(Clone, Copy, Debug)]
struct Wave {
    angle: f32,
    step: f32,
    propagation: f32,
    flexy: f32,
    progress: f32,
}

#[derive(Debug)]
struct SimState {
    rings: Vec<Ring>,
    waves: Vec<Wave>,
    draws: Draws,
    next_rot: usize,
    next_step: usize,
    /// Steps run: 0 = the pre-song state.
    step: u64,
}

impl Clone for SimState {
    fn clone(&self) -> SimState {
        SimState { rings: self.rings.clone(), waves: self.waves.clone(), draws: self.draws, next_rot: self.next_rot, next_step: self.next_step, step: self.step }
    }

    /// Reuses the vectors: a seek restores a checkpoint without allocating.
    fn clone_from(&mut self, src: &SimState) {
        self.rings.clone_from(&src.rings);
        self.waves.clone_from(&src.waves);
        self.draws = src.draws;
        self.next_rot = src.next_rot;
        self.next_step = src.next_step;
        self.step = src.step;
    }
}

pub(crate) struct RingSystem {
    /// _positionOffset: the manager's world position for scene-root rings, zero for child rings.
    offset: Vec3,
    /// Each ring's Init localPosition and its prefab root rotation / scale.
    pub rest: Vec<Trs>,
    rot: Option<RotParams>,
    step: Option<StepParams>,
    rot_events: Vec<f32>,
    step_events: Vec<f32>,
    /// Chroma: each event's ChromaEventData (parallel to the event lists) and the spawners' GameObject name.
    rot_chroma: Vec<EventData>,
    step_chroma: Vec<EventData>,
    name: String,
    /// Song seconds per fixed step.
    span: f64,
    /// A pcref run's own steps (None: the song-time grid).
    sched: Option<Arc<FixedSteps>>,
    /// Chroma's TrackLaneRingOffset per ring.
    chroma: Option<Vec<RingOffset>>,
    /// An inactive manager Chroma started: no updates, the rings keep Init's pose.
    pub frozen: bool,
    checkpoints: Vec<SimState>,
    live: SimState,
}

/// Chroma's TrackLaneRingOffset (every ring of a Chroma map): _posZ / _rotZ become offsets from a pose. Init's postfix
/// sets _posZ = position.z (positionOffset left out), FixedUpdateRing lerps _posZ toward _destPosZ (no
/// positionOffset.z), LateUpdateRing writes localRotation = rotationOffset · AngleAxis(rotZ, forward), localPosition =
/// _positionOffset + rotationOffset · forward · posZ. A TransformData (SetTransform, which also zeroes _posZ / _rotZ) and
/// the ring's TransformController take the local pose as the new offsets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RingOffset {
    pub position: Vec3,
    pub rotation: Quat,
    /// SetTransform's `_posZ = 0` / `_rotZ = 0`.
    pub zero_pos: bool,
    pub zero_rot: bool,
}

impl RingOffset {
    /// LateUpdateRing's local pose from the interpolated (rotZ, posZ).
    pub fn pose(&self, rot_z: f32, pos_z: f32, scale: Vec3) -> Trs {
        Trs { translation: self.position + self.rotation * (Vec3::Z * pos_z), rotation: self.rotation * Quat::from_rotation_z(rot_z.to_radians()), scale }
    }
}

impl RingSystem {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: i32,
        offset: Vec3,
        rest: Vec<Trs>,
        rot: Option<RotParams>,
        step: Option<StepParams>,
        rot_events: Vec<f32>,
        step_events: Vec<f32>,
        time_scale: f32,
        fixed_random: Option<f32>,
        sched: Option<Arc<FixedSteps>>,
        chroma: Option<Vec<RingOffset>>,
    ) -> RingSystem {
        let n = rest.len();
        let mut rings = vec![Ring::default(); n];
        for (i, r) in rings.iter_mut().enumerate() {
            // Init: _posZ = position.z + positionOffset.z; TrackLaneRingOffset leaves the offset out
            r.pos_z = match &chroma {
                Some(c) if c[i].zero_pos => 0.0,
                Some(_) => rest[i].translation.z - offset.z,
                None => rest[i].translation.z,
            };
            r.prev_pos_z = r.pos_z;
        }
        let draws = match fixed_random {
            Some(p) => Draws::Fixed(p as f64),
            // a deterministic per-system seed
            None => Draws::Stream(Mulberry32::new(0x9e37_79b9u32.wrapping_add((id as u32).wrapping_mul(0x85eb_ca6b)))),
        };
        let mut live = SimState { rings, waves: Vec::new(), draws, next_rot: 0, next_step: 0, step: 0 };
        // a run's steps are song-time cuts of their own; the grid's step covers fixedDeltaTime of real time
        let span = match &sched {
            Some(s) => s.dt as f64,
            None => FIXED_DT as f64 * time_scale.max(1e-3) as f64,
        };
        let mut sys = RingSystem {
            offset,
            rest,
            rot,
            step,
            rot_events,
            step_events,
            rot_chroma: Vec::new(),
            step_chroma: Vec::new(),
            name: String::new(),
            span,
            sched,
            chroma,
            frozen: false,
            checkpoints: Vec::new(),
            live: live.clone(),
        };
        // TrackLaneRingsRotationEffect.Start adds the startup wave. StandardLevelGameplayManager.Start yields frames before
        // the song's first callbacks, so at least one FixedUpdate has propagated it to ring 0 when a ring event at song
        // time 0 fires. One step is the guaranteed minimum; a run's schedule carries its own pre-song steps.
        if let Some(r) = &sys.rot {
            live.waves.push(Wave { angle: r.startup_angle, step: r.startup_step, propagation: r.startup_propagation, flexy: r.startup_flexy, progress: 0.0 });
            if sys.sched.is_none() {
                sys.effects_step(&mut live);
                sys.rings_step(&mut live);
            }
        }
        sys.live = live.clone();
        sys.checkpoints.push(live);
        sys
    }

    /// RingRotationChromafier / RingStepChromafier handle the events (`rot` / `step` parallel to the event lists).
    /// Before the first advance.
    pub fn set_chroma(&mut self, name: String, rot: Vec<EventData>, step: Vec<EventData>) {
        self.name = name;
        self.rot_chroma = rot;
        self.step_chroma = step;
    }

    /// Steps run by song time `t`: step k runs at k * span; a run's schedule: its cuts before `t`.
    fn steps_at(&self, t: f32) -> u64 {
        if let Some(s) = &self.sched {
            return s.cuts.partition_point(|&c| c < t) as u64;
        }
        if t < 0.0 {
            0
        } else {
            ((t as f64 + 1e-6) / self.span).floor() as u64
        }
    }

    /// The song time step `k` (1-based) closes: the events up to it apply in that step. Past a run's last step: on the
    /// grid from there.
    fn cut_of(&self, k: u64) -> f32 {
        match &self.sched {
            Some(s) => match s.cuts.get(k as usize - 1) {
                Some(&c) => c,
                None => (s.cuts.last().copied().filter(|c| c.is_finite()).unwrap_or(0.0) as f64 + (k as usize - s.cuts.len()) as f64 * self.span) as f32,
            },
            None => (k as f64 * self.span) as f32,
        }
    }

    fn fixed_dt(&self) -> f32 {
        self.sched.as_ref().map_or(FIXED_DT, |s| s.dt)
    }

    /// TrackLaneRingsRotationEffectSpawner.HandleBeatmapEvent (the step drawn first, then the direction), or
    /// RingRotationChromafier with `ev`.
    fn rotation_event(&self, s: &mut SimState, ev: Option<&EventData>) {
        let Some(rot) = &self.rot else { return };
        let rs = rot.step as f64;
        let step = match rot.step_type {
            0 => s.draws.sample() * rs,
            2 => {
                if s.draws.sample() < 0.5 {
                    rs
                } else {
                    0.0
                }
            }
            _ => -rs + s.draws.sample() * (2.0 * rs),
        };
        let first = s.rings.first().map_or(0.0, |r| r.dest_rot_z);
        if let Some(c) = ev {
            // The step is drawn before the name filter (a filtered spawner still consumed it). rotRight = `direction` ==
            // 1, else Random.value < 0.5; v2 `_counterSpin` flips it unless the name contains "Big"; v2 `_reset`:
            // (rotation, 0, 50, 50). ChromaRingsRotationEffect keeps the propagation a float.
            if c.name_filter.as_ref().is_some_and(|f| *f != self.name.to_lowercase()) {
                return;
            }
            let mut right = match c.direction {
                None => s.draws.sample() < 0.5,
                Some(d) => d == 1,
            };
            if c.counter_spin && !self.name.contains("Big") {
                right = !right;
            }
            let sign = if right { -1.0 } else { 1.0 };
            let (rotation, step, prop, flexy) = if c.reset {
                (rot.rotation, 0.0, 50.0, 50.0)
            } else {
                (
                    c.rotation.unwrap_or(rot.rotation),
                    st(d(c.step.unwrap_or(step as f32)) * d(c.step_mult)),
                    st(d(c.prop.unwrap_or(rot.propagation)) * d(c.prop_mult)),
                    st(d(c.speed.unwrap_or(rot.flexy)) * d(c.speed_mult)),
                )
            };
            s.waves.push(Wave { angle: st(d(first) + d(rotation) * sign), step, propagation: prop, flexy, progress: 0.0 });
            return;
        }
        // int num = !GetBool() ? 1 : -1
        let dir = if s.draws.sample() < 0.5 { -1.0 } else { 1.0 };
        s.waves.push(Wave {
            angle: st(d(first) + d(rot.rotation) * dir),
            step: step as f32,
            propagation: rot.propagation,
            flexy: rot.flexy,
            progress: 0.0,
        });
    }

    /// TrackLaneRingsPositionStepEffectSpawner.HandleBeatmapEvent: sameTypeIndex (1-based) parity picks max / min.
    /// RingStepChromafier: `step` replaces the amount, `speed` the move speed.
    fn step_event(&self, s: &mut SimState, same_type_index: usize, ev: Option<&EventData>) {
        let Some(ps) = &self.step else { return };
        let mut amount = if same_type_index.is_multiple_of(2) { ps.max } else { ps.min };
        let mut speed = ps.move_speed;
        if let Some(c) = ev {
            amount = c.step.unwrap_or(amount);
            speed = c.speed.unwrap_or(speed);
        }
        for (i, r) in s.rings.iter_mut().enumerate() {
            r.dest_pos_z = st(i as f64 * d(amount));
            r.move_speed = speed;
        }
    }

    /// TrackLaneRingsRotationEffect.FixedUpdate (execution order -3): each active wave sets the destinations of the
    /// next `propagation` rings, last added first.
    fn effects_step(&self, s: &mut SimState) {
        let n = s.rings.len();
        let mut w = s.waves.len();
        while w > 0 {
            w -= 1;
            let e = &mut s.waves[w];
            let mut i = e.progress.floor() as i64;
            e.progress += e.propagation;
            while (i as f32) < e.progress && (i as usize) < n {
                if i >= 0 {
                    let r = &mut s.rings[i as usize];
                    r.dest_rot_z = st(d(e.angle) + i as f64 * d(e.step));
                    r.rot_speed = e.flexy;
                }
                i += 1;
            }
            if e.progress >= n as f32 {
                s.waves.remove(w);
            }
        }
    }

    /// TrackLaneRingsManager.FixedUpdate (execution order -2) -> TrackLaneRing.FixedUpdateRing.
    fn rings_step(&self, s: &mut SimState) {
        // TrackLaneRingOffset's FixedUpdateRing lerps toward _destPosZ alone
        let oz = if self.chroma.is_some() { 0.0 } else { self.offset.z };
        let dt = self.fixed_dt();
        for r in s.rings.iter_mut() {
            r.prev_rot_z = r.rot_z;
            r.rot_z = st(d(r.rot_z) + (d(r.dest_rot_z) - d(r.rot_z)) * d(clamp01(st(d(dt) * d(r.rot_speed)))));
            r.prev_pos_z = r.pos_z;
            let dest = st(d(oz) + d(r.dest_pos_z));
            r.pos_z = st(d(r.pos_z) + (d(dest) - d(r.pos_z)) * d(clamp01(st(d(dt) * d(r.move_speed)))));
        }
    }

    /// One fixed step: the events delivered up to its song time apply, then the waves propagate and the rings lerp.
    fn fixed_step(&self, s: &mut SimState) {
        s.step += 1;
        let cut = self.cut_of(s.step);
        while s.next_rot < self.rot_events.len() && self.rot_events[s.next_rot] <= cut {
            let ev = self.rot_chroma.get(s.next_rot);
            self.rotation_event(s, ev);
            s.next_rot += 1;
        }
        while s.next_step < self.step_events.len() && self.step_events[s.next_step] <= cut {
            let index = s.next_step + 1;
            let ev = self.step_chroma.get(s.next_step);
            self.step_event(s, index, ev);
            s.next_step += 1;
        }
        self.effects_step(s);
        self.rings_step(s);
    }

    /// Advances the live state to the steps of song time `t` (a seek: from the nearest checkpoint).
    pub fn advance(&mut self, t: f32) {
        let k = self.steps_at(t);
        if k < self.live.step || k - self.live.step > CHECKPOINT_STEPS {
            let c = ((k / CHECKPOINT_STEPS) as usize).min(self.checkpoints.len() - 1);
            if !(self.live.step <= k && self.live.step >= self.checkpoints[c].step) {
                self.live.clone_from(&self.checkpoints[c]);
            }
        }
        let mut live = std::mem::replace(&mut self.live, SimState { rings: Vec::new(), waves: Vec::new(), draws: Draws::Fixed(0.0), next_rot: 0, next_step: 0, step: 0 });
        while live.step < k {
            self.fixed_step(&mut live);
            if live.step.is_multiple_of(CHECKPOINT_STEPS) && (live.step / CHECKPOINT_STEPS) as usize == self.checkpoints.len() {
                self.checkpoints.push(live.clone());
            }
        }
        self.live = live;
    }

    /// LateUpdateRing's local poses at `t`, after [`RingSystem::advance`]`(t)`.
    pub fn write(&self, t: f32, out: &mut [Trs], raw: &mut Vec<(f32, f32)>) {
        let f = match &self.sched {
            // InterpolationFactor as the run dumped it, else 1
            Some(s) => s.interp_at(t).unwrap_or(1.0) as f64,
            None => 1.0 + (t as f64 - self.live.step as f64 * self.span).max(0.0) / self.span,
        };
        raw.clear();
        for (i, r) in self.live.rings.iter().enumerate() {
            let rot = st(d(r.prev_rot_z) + (d(r.rot_z) - d(r.prev_rot_z)) * f);
            let pos = st(d(r.prev_pos_z) + (d(r.pos_z) - d(r.prev_pos_z)) * f);
            raw.push((rot, pos));
            let rest = &self.rest[i];
            out[i] = match &self.chroma {
                _ if self.frozen => *rest,
                Some(c) => c[i].pose(rot, pos, rest.scale),
                None => Trs { translation: Vec3::new(self.offset.x, self.offset.y, pos), rotation: Quat::from_rotation_z(rot.to_radians()), scale: rest.scale },
            };
        }
    }

    pub fn chroma_offset(&self, i: usize) -> Option<RingOffset> {
        self.chroma.as_ref().and_then(|c| c.get(i).copied())
    }

    /// Every ring's posZ after each step up to song time `end` (step k at index k - 1), for effects that read a ring's
    /// z when an event arrives.
    pub fn pos_history(&self, end: f32) -> (usize, Vec<f32>) {
        let mut s = self.checkpoints[0].clone();
        let n = s.rings.len();
        let steps = self.steps_at(end) + 1;
        let mut out = Vec::with_capacity(steps as usize * n);
        while s.step < steps {
            self.fixed_step(&mut s);
            out.extend(s.rings.iter().map(|r| r.pos_z));
        }
        (n, out)
    }

    /// The z a callback reads off ring `ring`: its LateUpdate of the frame before, blending the last two steps run by
    /// then.
    pub fn pos_z_at(&self, history: &(usize, Vec<f32>), ring: usize, frame_before: f32) -> f32 {
        let (n, h) = history;
        let steps = (h.len() / n.max(&1)) as u64;
        let lo = self.steps_at(frame_before).min(steps);
        let init = self.rest[ring].translation.z;
        if lo == 0 {
            return init;
        }
        let cur = h[(lo as usize - 1) * n + ring];
        let prev = if lo > 1 { h[(lo as usize - 2) * n + ring] } else { init };
        // that frame's factor: 1 + its song time past the last step's (a run's schedule: its cut) / the step
        let last = if self.sched.is_some() { self.cut_of(lo) as f64 } else { lo as f64 * self.span };
        let f = if last.is_finite() { 1.0 + (frame_before as f64 - last) / self.span } else { 1.0 };
        let z = st(d(prev) + (d(cur) - d(prev)) * f);
        match self.chroma_offset(ring) {
            // TrackLaneRingOffset's localPosition z (a track-driven pose is not followed here)
            Some(c) => c.pose(0.0, z, Vec3::ONE).translation.z,
            None => z,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(rot_events: Vec<f32>) -> RingSystem {
        let n = 5;
        let rest: Vec<Trs> = (0..n).map(|i| Trs { translation: Vec3::new(0.0, 0.0, 10.0 + i as f32 * 2.0), ..Trs::IDENTITY }).collect();
        let rot = RotParams {
            event_type: 8,
            rotation: 90.0,
            step: 5.0,
            step_type: 1,
            propagation: 1.0,
            flexy: 2.0,
            startup_angle: 45.0,
            startup_step: 0.0,
            startup_propagation: 1.0,
            startup_flexy: 10.0,
        };
        let step = StepParams { event_type: 9, min: 1.0, max: 2.0, move_speed: 5.0 };
        RingSystem::new(0, Vec3::new(0.0, 0.0, 10.0), rest, Some(rot), Some(step), rot_events, vec![3.0], 1.0, None, None, None)
    }

    #[test]
    fn startup_wave_and_seek_equivalence() {
        let mut a = system(vec![1.0, 1.01, 2.5, 7.0]);
        let mut b = system(vec![1.0, 1.01, 2.5, 7.0]);
        let mut oa = vec![Trs::IDENTITY; 5];
        let mut ob = vec![Trs::IDENTITY; 5];
        // continuous play at 90 Hz vs a direct seek, and a backward seek
        let mut t = 0.0f32;
        while t < 12.0 {
            a.advance(t);
            t += 1.0 / 90.0;
        }
        let mut raw = Vec::new();
        a.advance(12.0);
        a.write(12.0, &mut oa, &mut raw);
        b.advance(20.0);
        b.advance(12.0);
        b.write(12.0, &mut ob, &mut raw);
        assert_eq!(oa, ob);
        // the startup wave settles every ring at 45 deg; the zoom moved ring i to offset + i * 1
        let mut c = system(vec![]);
        c.advance(10.0);
        c.write(10.0, &mut oa, &mut raw);
        let (axis, angle) = oa[3].rotation.to_axis_angle();
        assert!((angle.to_degrees() * axis.z - 45.0).abs() < 1e-2, "{angle}");
        assert!((oa[3].translation.z - 13.0).abs() < 1e-3, "{}", oa[3].translation.z);
    }

    fn sys_with(rot_events: Vec<f32>, sched: Option<FixedSteps>, chroma: Option<Vec<RingOffset>>) -> RingSystem {
        let rest: Vec<Trs> = (0..3).map(|i| Trs { translation: Vec3::new(0.0, 0.0, 10.0 + i as f32 * 2.0), ..Trs::IDENTITY }).collect();
        let rot = RotParams { event_type: 8, rotation: 90.0, step: 0.0, step_type: 1, propagation: 1.0, flexy: 50.0, startup_angle: 0.0, startup_step: 0.0, startup_propagation: 1.0, startup_flexy: 50.0 };
        RingSystem::new(0, Vec3::new(0.0, 0.0, 10.0), rest, Some(rot), None, rot_events, Vec::new(), 1.0, Some(0.25), sched.map(Arc::new), chroma)
    }

    /// A run's own steps decide which events share a step: two events between the same two steps both rotate from the
    /// unchanged GetFirstRingDestinationRotationAngle (one 90 deg turn), a step between them makes it two.
    #[test]
    fn run_schedule_groups_events() {
        let dest_at = |s: &mut RingSystem, t: f32| {
            s.advance(t);
            s.live.rings[0].dest_rot_z
        };
        // the grid (0.02 s steps): events at 1.001 and 1.015 close in the same step
        let mut grid = sys_with(vec![1.001, 1.015], None, None);
        // a run whose step between them closed at 1.01 (cuts: two pre-song steps, then 0.01 apart)
        let cuts: Vec<f32> = [f32::NEG_INFINITY; 2].into_iter().chain((0..300).map(|k| k as f32 * 0.01)).collect();
        let mut run = sys_with(vec![1.001, 1.015], Some(FixedSteps { dt: 0.02, cuts, interp: vec![(2.0, 1.25)] }), None);
        // fixed random 0.25: GetBool() is true, every event turns -90
        assert_eq!(dest_at(&mut grid, 2.0), -90.0);
        assert_eq!(dest_at(&mut run, 2.0), -180.0);
        // the steps run by a frame are the cuts before it; the dumped factor blends the last two
        assert_eq!(run.steps_at(1.005), 2 + 101);
        let (mut out, mut raw) = (vec![Trs::IDENTITY; 3], Vec::new());
        run.write(2.0, &mut out, &mut raw);
        let r = run.live.rings[0];
        assert_eq!(raw[0].0, st(d(r.prev_rot_z) + (d(r.rot_z) - d(r.prev_rot_z)) * 1.25));
    }

    /// TrackLaneRingOffset: the same poses as the base game without a TransformData; a TransformData position zeroes
    /// _posZ and the ring sits at its pose plus the zoom along its rotated forward.
    #[test]
    fn chroma_ring_offset() {
        let plain = |_: usize| RingOffset { position: Vec3::new(0.0, 0.0, 10.0), rotation: Quat::IDENTITY, zero_pos: false, zero_rot: false };
        let mut a = sys_with(vec![1.0], None, None);
        let mut b = sys_with(vec![1.0], None, Some((0..3).map(plain).collect()));
        let (mut oa, mut ob, mut raw) = (vec![Trs::IDENTITY; 3], vec![Trs::IDENTITY; 3], Vec::new());
        a.advance(3.0);
        a.write(3.0, &mut oa, &mut raw);
        b.advance(3.0);
        b.write(3.0, &mut ob, &mut raw);
        for (x, y) in oa.iter().zip(&ob) {
            assert!(x.translation.distance(y.translation) < 1e-5 && x.rotation.dot(y.rotation).abs() > 1.0 - 1e-6, "{x:?} {y:?}");
        }
        let turned = Quat::from_rotation_y(90f32.to_radians());
        let mut moved: Vec<RingOffset> = (0..3).map(plain).collect();
        moved[1] = RingOffset { position: Vec3::new(5.0, 1.0, 0.0), rotation: turned, zero_pos: true, zero_rot: true };
        let mut c = sys_with(vec![], None, Some(moved));
        c.advance(3.0);
        c.write(3.0, &mut ob, &mut raw);
        assert!(ob[1].translation.distance(Vec3::new(5.0, 1.0, 0.0)) < 1e-5, "{:?}", ob[1]);
        assert!(ob[1].rotation.dot(turned).abs() > 1.0 - 1e-6, "{:?}", ob[1]);
    }
}
