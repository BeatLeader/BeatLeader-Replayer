//! The other basic-event effects that move or switch nodes, seek-pure: SmoothStepPosition(Group)EventEffect,
//! MovementBeatmapEventEffect, LightPairSinMoveEventEffect, and the GameObject / MeshRenderer / Texture switches.

use glam::Vec3;
use serde_json::Value;

use super::clock::Clock;
use super::env::{boolv, f32v, i32v, vec3_of};
use super::rng::sin_move_rand;
use super::v2::BasicEv;
use crate::umath::{clamp01, d, interpolate, st};

/// Tweening.EaseType (SmoothStepPosition*EventEffect._easeType) -> the save-data numbering umath::interpolate uses.
const TWEEN_EASE: [i32; 35] = [
    -1, 0, 4, 5, 6, 1, 2, 3, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 100, 101, 102,
];

fn last_at(list: &[BasicEv], now: f32) -> Option<usize> {
    list.partition_point(|e| e.t <= now).checked_sub(1)
}

pub(crate) struct SmoothStep {
    pub event_type: i32,
    single: bool,
    clamp: bool,
    value_min: f32,
    value_max: f32,
    move_vec: Vec3,
    base_offset: Vec3,
    step_size: f32,
    ease: i32,
}

impl SmoothStep {
    pub fn parse(tag: &Value) -> SmoothStep {
        let e = i32v(&tag["ease"], 10) as usize;
        SmoothStep {
            event_type: i32v(&tag["eventType"], -1),
            single: tag["kind"].as_str() == Some("single"),
            clamp: boolv(&tag["clamp"], false),
            value_min: f32v(&tag["valueMin"], 0.0),
            value_max: f32v(&tag["valueMax"], 0.0),
            move_vec: vec3_of(&tag["moveVec"]).unwrap_or(Vec3::Y),
            base_offset: vec3_of(&tag["baseOffset"]).unwrap_or(Vec3::ZERO),
            step_size: f32v(&tag["stepSize"], 1.0),
            ease: TWEEN_EASE.get(e).copied().unwrap_or(9),
        }
    }

    /// Group: moveVec * step * clamp(v) + baseOffset; single: moveVec * step * (clamp(v) - 4), added to the rest.
    fn target(&self, value: i32) -> Vec3 {
        let mut v = value as f32;
        if self.clamp {
            v = v.clamp(self.value_min, self.value_max);
        }
        let s = self.step_size * if self.single { v - 4.0 } else { v };
        let p = self.move_vec * s;
        if self.single {
            p
        } else {
            p + self.base_offset
        }
    }

    /// Each event's target tweens toward the next same-type event's over [event, next]; an event without a successor
    /// never resumes the tween (a lone first event moves nothing). None = rest.
    pub fn sample(&self, list: &[BasicEv], now: f32) -> Option<Vec3> {
        let i = last_at(list, now)?;
        let e = &list[i];
        match list.get(i + 1) {
            Some(n) => {
                let from = self.target(e.value);
                let to = self.target(n.value);
                let seg = n.t - e.t;
                let mut k = if seg > 0.0 { clamp01((now - e.t) / seg) } else { 1.0 };
                if self.ease != -1 {
                    k = interpolate(k, self.ease);
                }
                Some(from + (to - from) * k)
            }
            None if i > 0 => Some(self.target(e.value)),
            None => None,
        }
    }

    /// One element's local position.
    pub fn position(&self, pos: Option<Vec3>, index: f32, rest: Vec3) -> Vec3 {
        match pos {
            None => rest,
            Some(p) if self.single => rest + p,
            Some(p) => p * index,
        }
    }
}

const MOVE_FIXED_DT: f64 = 0.02;

#[derive(Clone, Copy, Debug)]
struct MoveAnchor {
    t: f32,
    from: Vec3,
    target: Vec3,
    stop_step: i32,
}

/// MovementBeatmapEventEffect: the i-th event targets offsets[(i + 1) % n] (sameTypeIndex is 1-based); FixedUpdate
/// lerps toward it by fixedDeltaTime * speed per 0.02 s step (envelope exp(-λt), λ = -ln(1 - h·s) / h) and disables the
/// component in the first step ending within 0.1 of the target. LateUpdate then no longer runs, so the shown offset
/// freezes at the previous step's value.
pub(crate) struct Movement {
    offsets: Vec<Vec3>,
    decay: f64,
    lambda: f64,
    anchors: Vec<MoveAnchor>,
}

fn move_stop_step(from: Vec3, target: Vec3, decay: f64) -> i32 {
    let dist = (from - target).length() as f64;
    // NaN distances count as reached
    if dist * decay < 0.1 || (dist * decay).is_nan() || decay <= 0.0 {
        return 1;
    }
    let mut s = ((0.1 / dist).ln() / decay.ln()).floor().max(1.0) as i32;
    while dist * decay.powi(s) >= 0.1 {
        s += 1;
    }
    s
}

impl Movement {
    pub fn new(tag: &Value, list: &[BasicEv]) -> Movement {
        let offsets: Vec<Vec3> = tag["offsets"].as_array().map(|a| a.iter().filter_map(vec3_of).collect()).filter(|v: &Vec<Vec3>| !v.is_empty()).unwrap_or(vec![Vec3::ZERO]);
        let speed = f32v(&tag["speed"], 1.0) as f64;
        let hs = MOVE_FIXED_DT * speed;
        let decay = (1.0 - hs).max(0.0);
        let lambda = if hs >= 1.0 { 1e6 } else { -(1.0 - hs).ln() / MOVE_FIXED_DT };
        let mut m = Movement { offsets, decay, lambda, anchors: Vec::new() };
        let mut from = m.offsets[0];
        for (i, e) in list.iter().enumerate() {
            if let Some(prev) = m.anchors.last().copied() {
                from = m.offset_at(&prev, e.t, true);
            }
            let target = m.offsets[(i + 1) % m.offsets.len()];
            let stop_step = move_stop_step(from, target, m.decay);
            m.anchors.push(MoveAnchor { t: e.t, from, target, stop_step });
        }
        m
    }

    /// The offset at `t` from an anchor; `current`: _currentPositionOffset (what the next event lerps from: the
    /// disabling step's value) instead of the shown one (the step before).
    fn offset_at(&self, a: &MoveAnchor, t: f32, current: bool) -> Vec3 {
        let dt = (t as f64 - a.t as f64).max(0.0);
        let k = if dt >= a.stop_step as f64 * MOVE_FIXED_DT {
            self.decay.powi(if current { a.stop_step } else { a.stop_step - 1 })
        } else {
            (-self.lambda * dt).exp()
        };
        a.target + (a.from - a.target) * k as f32
    }

    pub fn sample(&self, now: f32) -> Vec3 {
        let n = self.anchors.partition_point(|a| a.t <= now);
        match n.checked_sub(1) {
            None => self.offsets[0],
            Some(i) => self.offset_at(&self.anchors[i], now, false),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SinAnchor {
    t: f32,
    enabled: bool,
    mv: f32,
    speed: f32,
    series: u32,
    k0: u32,
    len: u32,
}

/// LightPairSinMoveEventEffect (one side): value 0 rests the pose; value > 0 advances movementValue at `value`/s from
/// ±r + startValueOffset (r: the per-event-frame random draw shared by both sides; 0 while the override is on). The
/// switch event toggles the override by its sameTypeIndex parity and re-anchors at +r with |speed|. Equal times run in
/// ascending event type. Update integrates movementValue in float per frame. localPosition = rest +
/// LerpUnclamped(startOffset, endOffset, sin(mv) * 0.5 + 0.5), x * side.
pub(crate) struct SinMove {
    start_offset: Vec3,
    end_offset: Vec3,
    side: f32,
    start_value_offset: f32,
    anchors: Vec<SinAnchor>,
    series: Vec<f32>,
    pub rest: Vec3,
}

impl SinMove {
    pub fn new(tag: &Value, evs: &[BasicEv], sws: &[BasicEv], clock: &Clock, fixed_random: Option<f32>, rest: Vec3) -> SinMove {
        let event_type = i32v(&tag["eventType"], -1);
        let switch_event = i32v(&tag["switchEvent"], -1);
        let side = f32v(&tag["side"], 1.0);
        let svo = f32v(&tag["startValueOffset"], 0.0);
        let pair_id = i32v(&tag["pairId"], 0);
        // (time, is switch, value or switch index)
        let mut merged: Vec<(f32, bool, i32)> = evs.iter().map(|e| (e.t, false, e.value)).collect();
        if switch_event >= 0 {
            merged.extend(sws.iter().enumerate().map(|(i, e)| (e.t, true, i as i32)));
        }
        let type_of = |m: &(f32, bool, i32)| if m.1 { switch_event } else { event_type };
        merged.sort_by(|a, b| a.0.total_cmp(&b.0).then(type_of(a).cmp(&type_of(b))));
        let mut override_random = boolv(&tag["overrideRandom"], false);
        let mut enabled = false;
        let mut mv = svo;
        let mut speed = 0f32;
        let mut t_anchor = 0f32;
        let mut anchors = Vec::new();
        for m in &merged {
            // effective at its delivery frame, whose delta Update has already added
            let t_event = clock.delivery_time(m.0);
            if enabled {
                mv = clock.float_sum(mv, speed, t_anchor, t_event) as f32;
            }
            t_anchor = t_event;
            if m.1 {
                // sameTypeIndex is 1-based; both sides re-anchor at +r (no side flip)
                override_random = (m.2 + 1) % 2 == 1;
                let r = if override_random { 0.0 } else { sin_move_rand(fixed_random, m.0 as f64, pair_id) };
                mv = st(r + d(svo));
                speed = speed.abs();
            } else if m.2 == 0 {
                enabled = false;
            } else if m.2 > 0 {
                let r = if override_random { 0.0 } else { sin_move_rand(fixed_random, m.0 as f64, pair_id) };
                enabled = true;
                mv = st(if side < 0.0 { -r } else { r } + d(svo));
                // kSpeedMultiplier = 1
                speed = m.2 as f32;
            }
            anchors.push(SinAnchor { t: t_anchor, enabled, mv, speed, series: u32::MAX, k0: 0, len: 0 });
        }
        let mut series = Vec::new();
        let mut buf = Vec::new();
        for i in 0..anchors.len() {
            let a = anchors[i];
            if !a.enabled || a.speed == 0.0 {
                continue;
            }
            let until = anchors.get(i + 1).map_or(f32::INFINITY, |n| n.t);
            if let Some(k0) = clock.float_series(a.mv, a.speed, a.t, until, &mut buf) {
                anchors[i].series = series.len() as u32;
                anchors[i].k0 = k0 as u32;
                anchors[i].len = buf.len() as u32;
                series.extend_from_slice(&buf);
            }
        }
        SinMove {
            start_offset: vec3_of(&tag["startOffset"]).unwrap_or(Vec3::ZERO),
            end_offset: vec3_of(&tag["endOffset"]).unwrap_or(Vec3::ZERO),
            side,
            start_value_offset: svo,
            anchors,
            series,
            rest,
        }
    }

    pub fn position(&self, now: f32, clock: &Clock) -> Vec3 {
        let n = self.anchors.partition_point(|a| a.t <= now);
        let mv = match n.checked_sub(1) {
            None => self.start_value_offset as f64,
            Some(i) => {
                let a = &self.anchors[i];
                if !a.enabled {
                    self.start_value_offset as f64
                } else if a.series != u32::MAX {
                    let k = clock.last_at_or_before(now).unwrap_or(0).min(a.k0 as usize + a.len as usize - 1);
                    if k < a.k0 as usize {
                        a.mv as f64
                    } else {
                        self.series[a.series as usize + k - a.k0 as usize] as f64 + a.speed as f64 * (now as f64 - clock.frames()[k] as f64)
                    }
                } else {
                    a.mv as f64 + a.speed as f64 * (now as f64 - a.t as f64)
                }
            }
        };
        let s = (mv.sin() * 0.5 + 0.5) as f32;
        let o = self.start_offset + (self.end_offset - self.start_offset) * s;
        self.rest + Vec3::new(o.x * self.side, o.y, o.z)
    }
}

/// GameObjectIntSwitchEventEffect / TextureIntSwitchEventEffect: the last event value at `now` (skipping -1 with
/// ignoreOnFail), else the default.
pub(crate) fn int_value_at(list: &[BasicEv], default: i32, ignore_on_fail: bool, now: f32) -> i32 {
    let n = list.partition_point(|e| e.t <= now);
    list[..n].iter().rev().find(|e| !(ignore_on_fail && e.value == -1)).map_or(default, |e| e.value)
}

/// MeshRendererSwitchEventEffect: renderer.enabled = (last value == 1) == activateOn; the serialized m_Enabled before
/// the first event.
pub(crate) fn renderer_switch_at(list: &[BasicEv], activate_on: bool, initial_on: bool, now: f32) -> bool {
    match last_at(list, now) {
        None => initial_on,
        Some(i) => (list[i].value == 1) == activate_on,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f32, value: i32) -> BasicEv {
        BasicEv { t, value, fv: 1.0, ord: 0 }
    }

    #[test]
    fn smooth_step_segments() {
        let tag: Value = serde_json::json!({"kind": "group", "eventType": 9, "moveVec": [0, 0, 1], "stepSize": 2.0, "ease": 1});
        let s = SmoothStep::parse(&tag);
        let list = [ev(1.0, 1), ev(3.0, 3), ev(5.0, 0)];
        assert_eq!(s.sample(&list, 0.5), None);
        // linear from 2 to 6 over [1, 3]
        assert_eq!(s.sample(&list, 2.0), Some(Vec3::new(0.0, 0.0, 4.0)));
        // after the last event: its own target
        assert_eq!(s.sample(&list, 9.0), Some(Vec3::ZERO));
        assert_eq!(s.position(Some(Vec3::new(0.0, 0.0, 4.0)), 3.0, Vec3::ONE), Vec3::new(0.0, 0.0, 12.0));
    }

    #[test]
    fn movement_freezes_short_of_the_target() {
        let tag: Value = serde_json::json!({"eventType": 9, "speed": 4.0, "offsets": [[0, 0, 0], [0, 6, 0]]});
        let m = Movement::new(&tag, &[ev(1.0, 1)]);
        assert_eq!(m.sample(0.5), Vec3::ZERO);
        let y = m.sample(30.0).y;
        // decay 0.92 per step: step 50 reaches within 0.1 and disables the effect, the shown offset is step 49's
        assert!((y - (6.0 - 6.0 * 0.92f32.powi(49))).abs() < 1e-4, "{y}");
        assert!((m.sample(1.0 + 0.02 * 10.0).y - (6.0 - 6.0 * 0.92f32.powi(10))).abs() < 1e-3);
    }

    #[test]
    fn int_switches() {
        let list = [ev(1.0, 2), ev(2.0, -1)];
        assert_eq!(int_value_at(&list, 0, false, 0.5), 0);
        assert_eq!(int_value_at(&list, 0, false, 2.5), -1);
        assert_eq!(int_value_at(&list, 0, true, 2.5), 2);
        assert!(renderer_switch_at(&list, true, true, 0.5));
        assert!(!renderer_switch_at(&list, true, true, 1.5));
    }
}
