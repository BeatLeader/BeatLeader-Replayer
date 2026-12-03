//! Laser spins: LightRotationEventEffect (one transform) and LightPairRotationEventEffect (an L / R pair), with Chroma's
//! chromafiers.
//!
//! LightRotationEventEffect: value 0 -> localRotation = _startRotation, spin off; value > 0 -> _startRotation, then
//! Rotate(_rotationVector, GetRange(0, 180), Space.Self) and spin at value * _rotationSpeedMultiplier * 20 * (GetBool() ?
//! 1 : -1) deg/s; negative values change nothing. _startRotation is Transform.rotation (world) read in Start, assigned
//! as the local rotation (a game quirk); until the first event the serialized local rotation holds.
//! LightPairRotationEventEffect: once per frame direction = GetBool() ? 1 : -1, start = GetRange(0, 360), or with
//! _overrideRandomValues direction 1 and start = frameCount % 360 + position.z * _zPositionAngleOffsetScale; L takes
//! (start, dir), R (-start, -dir). The switch event sets the override from its sameTypeIndex parity and re-anchors both
//! sides. localRotation = startRotation * Euler(_rotationVector * angle); Update integrates the angle in float per frame
//! (it drifts from the closed form by ~0.2° after 90 s).
//! Events take effect at their delivery frame. IRandom is per instance and clock-seeded in the game: the draws here are
//! stand-ins (frameCount % 360 cannot be reproduced and is omitted).

use glam::{Quat, Vec3};

use super::chroma::EventDataMap;
use super::clock::Clock;
use super::env::{boolv, f32v, i32v, vec3_of, Env};
use super::rng::laser_draws;
use super::v2::BasicEv;
use crate::umath::{euler_deg, st};

#[derive(Clone, Copy, Debug)]
struct Anchor {
    t: f32,
    angle: f32,
    /// 0 while the spin is off.
    speed: f32,
    /// Pairs: RotationData.enabled (Update writes localRotation every frame; a Chroma `speed` 0 keeps it enabled).
    enabled: bool,
    /// Offset of this anchor's per-frame float series in `Spin::series`; u32::MAX: closed form.
    series: u32,
    k0: u32,
    len: u32,
}

pub(crate) struct Spin {
    pub pair: bool,
    /// _rotationVector: singles rotate about it normalized, pairs take Euler(v * angle).
    axis: Vec3,
    start_angle: f32,
    anchors: Vec<Anchor>,
    series: Vec<f32>,
    /// Singles: the first event that assigns localRotation = _startRotation.
    pub first_reset: f32,
}

/// Chroma's `direction` pin: 0 turns left lasers -1 and right ones +1, 1 the reverse.
fn pinned_dir(pin: Option<i32>, left: bool) -> Option<f64> {
    match pin {
        Some(0) => Some(if left { -1.0 } else { 1.0 }),
        Some(1) => Some(if left { 1.0 } else { -1.0 }),
        _ => None,
    }
}

/// The exporter's `laserRot` tag.
#[derive(Clone)]
pub(crate) struct LaserTag {
    pub rot_id: i32,
    pub event_type: i32,
    pub axis: Vec3,
    pub speed_mult: f32,
    pub start_angle: f32,
    pub side: f32,
    pub pair: Option<PairTag>,
}

#[derive(Clone)]
pub(crate) struct PairTag {
    pub switch_event: i32,
    pub override_random: bool,
    pub use_z_offset: bool,
    pub z_offset_scale: f32,
    pub effect_z: f32,
}

impl LaserTag {
    pub fn parse(v: &serde_json::Value) -> Option<LaserTag> {
        let pair = if v["pair"].is_object() {
            let p = &v["pair"];
            Some(PairTag {
                switch_event: i32v(&p["switchEvent"], -1),
                override_random: boolv(&p["overrideRandom"], false),
                use_z_offset: boolv(&p["useZOffset"], false),
                z_offset_scale: f32v(&p["zOffsetScale"], 1.0),
                effect_z: f32v(&p["effectZ"], 0.0),
            })
        } else {
            None
        };
        Some(LaserTag {
            rot_id: i32v(&v["rotId"], 0),
            event_type: i32v(&v["eventType"], -1),
            axis: vec3_of(&v["axis"])?,
            speed_mult: f32v(&v["speedMult"], 1.0),
            start_angle: f32v(&v["startAngle"], 0.0),
            side: if i32v(&v["randomSign"], 1) == -1 { -1.0 } else { 1.0 },
            pair,
        })
    }
}

/// A merged pair event.
struct PairEv {
    t: f32,
    raw: f32,
    ty: i32,
    ord: u32,
    sw: bool,
    value: i32,
    same_type_index: i32,
}

impl Spin {
    /// LightRotationEventEffect.HandleBeatmapEvent anchors. With `chroma`, LightRotationChromafier handles every event.
    pub fn single(tag: &LaserTag, events: &[BasicEv], clock: &Clock, fixed_random: Option<f32>, chroma: Option<&EventDataMap>) -> Spin {
        let mut evs: Vec<(f32, u32, i32)> = events.iter().map(|e| (clock.delivery_time(e.t), e.ord, e.value)).collect();
        evs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut anchors: Vec<Anchor> = Vec::new();
        let mut first_reset = f32::INFINITY;
        let default = super::chroma::EventData::default();
        for (t, ord, value) in evs {
            let mut rng = laser_draws(fixed_random, tag.rot_id, t as f64);
            if let Some(map) = chroma {
                // LightRotationChromafier: the pinned direction, else Random.value > 0.5 ? 1 : -1 (drawn first); speed =
                // (`speed` ?? value) * 20 * direction (no _rotationSpeedMultiplier); `lockRotation` keeps the current
                // rotation instead of the reset and Rotate(Random.Range(0, 180))
                let c = map.get(&ord).unwrap_or(&default);
                let dir = pinned_dir(c.direction, tag.event_type == 12).unwrap_or_else(|| if rng.sample() > 0.5 { 1.0 } else { -1.0 });
                let current = anchors.last().map_or(0.0, |a| (a.angle as f64 + a.speed as f64 * (t as f64 - a.t as f64)) as f32);
                let (angle, speed) = if value == 0 {
                    (if c.lock { current } else { 0.0 }, 0.0)
                } else if value > 0 {
                    let speed = st(c.speed.unwrap_or(value as f32) as f64 * 20.0 * dir);
                    (if c.lock { current } else { (rng.sample() * 180.0) as f32 }, speed)
                } else {
                    continue;
                };
                if !c.lock {
                    first_reset = first_reset.min(t);
                }
                anchors.push(Anchor { t, angle, speed, enabled: false, series: u32::MAX, k0: 0, len: 0 });
                continue;
            }
            let (angle, speed) = if value == 0 {
                (0.0, 0.0)
            } else if value > 0 {
                // Rotate(GetRange(0, 180)) draws first, then GetBool() = Next(2) == 0 for the direction
                let a = (rng.sample() * 180.0) as f32;
                let dir = if rng.sample() < 0.5 { 1.0 } else { -1.0 };
                (a, st(value as f64 * tag.speed_mult as f64 * 20.0 * dir))
            } else {
                continue;
            };
            first_reset = first_reset.min(t);
            anchors.push(Anchor { t, angle, speed, enabled: false, series: u32::MAX, k0: 0, len: 0 });
        }
        Spin { pair: false, axis: tag.axis, start_angle: 0.0, anchors, series: Vec::new(), first_reset }
    }

    /// One side of a LightPairRotationEventEffect: its L, R and switch events merged (equal times in ascending event
    /// type, then file order), sharing one random draw per frame (so the other side's events count too).
    /// `effect_z_at`: the effect's world z when an event arrives, for a pair inside a ring clone.
    pub fn pair(
        tag: &LaserTag,
        pair_types: &[i32],
        events_of: &dyn Fn(i32) -> Vec<BasicEv>,
        clock: &Clock,
        fixed_random: Option<f32>,
        effect_z_at: Option<&dyn Fn(f32) -> f32>,
        chroma: Option<&EventDataMap>,
    ) -> Spin {
        let p = tag.pair.as_ref().unwrap();
        let mut merged: Vec<PairEv> = Vec::new();
        for &ty in pair_types {
            for e in events_of(ty) {
                merged.push(PairEv { t: clock.delivery_time(e.t), raw: e.t, ty, ord: e.ord, sw: false, value: e.value, same_type_index: 0 });
            }
        }
        if p.switch_event >= 0 {
            // sameTypeIndex is 1-based
            for (i, e) in events_of(p.switch_event).into_iter().enumerate() {
                merged.push(PairEv { t: clock.delivery_time(e.t), raw: e.t, ty: p.switch_event, ord: e.ord, sw: true, value: e.value, same_type_index: i as i32 + 1 });
            }
        }
        merged.sort_by(|a, b| a.raw.total_cmp(&b.raw).then(a.ty.cmp(&b.ty)).then(a.ord.cmp(&b.ord)));

        let s = tag.side;
        let mut angle: f32;
        let mut speed = 0f32;
        let mut enabled = false;
        let mut override_random = p.override_random;
        let mut frame_t = f32::NAN;
        let (mut draw_dir, mut draw_start) = (1.0f64, 0.0f64);
        let mut anchors = Vec::new();
        for m in &merged {
            if m.sw {
                override_random = m.same_type_index % 2 == 1;
            }
            if m.t != frame_t {
                frame_t = m.t;
                if override_random {
                    draw_dir = 1.0;
                    // a ring clone's z from its LateUpdate of the frame before
                    draw_start = if p.use_z_offset { (effect_z_at.map_or(p.effect_z, |f| f(m.t)) * p.z_offset_scale) as f64 } else { 0.0 };
                } else {
                    let mut rng = laser_draws(fixed_random, tag.rot_id, m.t as f64);
                    draw_dir = if rng.sample() < 0.5 { 1.0 } else { -1.0 };
                    draw_start = rng.sample() * 360.0;
                }
            }
            // the other side's events only take part in the frame's draw
            if !m.sw && m.ty != tag.event_type {
                continue;
            }
            if m.sw {
                // the current angle carries on; the switch re-anchors at ±start + startRotationAngle, speed ±|speed|
                angle = (s as f64 * draw_start + tag.start_angle as f64) as f32;
                speed = s * speed.abs();
            } else if let Some(map) = chroma {
                // LightPairRotationChromafier: the pinned direction, else the side's drawn one; speed = (`speed` ??
                // value) * 20 * direction; `lockRotation` keeps rotationAngle
                let c = map.get(&m.ord).cloned().unwrap_or_default();
                let dir = pinned_dir(c.direction, s > 0.0).unwrap_or(s as f64 * draw_dir);
                let current = |anchors: &Vec<Anchor>| match anchors.last() {
                    Some(a) if a.speed != 0.0 => clock.float_sum(a.angle, a.speed, a.t, m.t) as f32,
                    Some(a) => a.angle,
                    None => tag.start_angle,
                };
                if m.value == 0 {
                    enabled = false;
                    angle = if c.lock { current(&anchors) } else { tag.start_angle };
                } else if m.value > 0 {
                    enabled = true;
                    speed = (c.speed.unwrap_or(m.value as f32) as f64 * 20.0 * dir) as f32;
                    angle = if c.lock { current(&anchors) } else { (s as f64 * draw_start + tag.start_angle as f64) as f32 };
                } else {
                    continue;
                }
            } else if m.value == 0 {
                enabled = false;
                angle = tag.start_angle;
            } else if m.value > 0 {
                enabled = true;
                angle = (s as f64 * draw_start + tag.start_angle as f64) as f32;
                speed = (m.value as f64 * 20.0 * s as f64 * draw_dir) as f32;
            } else {
                continue;
            }
            anchors.push(Anchor { t: m.t, angle, speed: if enabled { speed } else { 0.0 }, enabled, series: u32::MAX, k0: 0, len: 0 });
        }
        // the per-frame float accumulation of each spinning anchor, up to the next anchor
        let mut series = Vec::new();
        let mut buf = Vec::new();
        for i in 0..anchors.len() {
            let a = anchors[i];
            if a.speed == 0.0 {
                continue;
            }
            let until = anchors.get(i + 1).map_or(f32::INFINITY, |n| n.t);
            if let Some(k0) = clock.float_series(a.angle, a.speed, a.t, until, &mut buf) {
                anchors[i].series = series.len() as u32;
                anchors[i].k0 = k0 as u32;
                anchors[i].len = buf.len() as u32;
                series.extend_from_slice(&buf);
            }
        }
        Spin { pair: true, axis: tag.axis, start_angle: tag.start_angle, anchors, series, first_reset: f32::NEG_INFINITY }
    }

    /// Degrees.
    pub fn angle_at(&self, now: f32, clock: &Clock) -> f32 {
        let n = self.anchors.partition_point(|a| a.t <= now);
        let Some(i) = n.checked_sub(1) else {
            // before any event: the serialized pose (single), startRotation * Euler(v * startRotationAngle) (pair)
            return if self.pair { self.start_angle } else { 0.0 };
        };
        let a = &self.anchors[i];
        if a.speed == 0.0 {
            return a.angle;
        }
        if a.series != u32::MAX {
            let f = clock.frames();
            let k = clock.last_at_or_before(now).unwrap_or(0).min(a.k0 as usize + a.len as usize - 1);
            if k < a.k0 as usize {
                return a.angle;
            }
            let x = self.series[a.series as usize + k - a.k0 as usize];
            return (x as f64 + a.speed as f64 * (now as f64 - f[k] as f64)) as f32;
        }
        (a.angle as f64 + a.speed as f64 * (now as f64 - a.t as f64)) as f32
    }

    /// A pair side whose Update writes its localRotation every frame at `now`.
    pub fn writes_every_frame(&self, now: f32) -> bool {
        self.pair && self.anchors[..self.anchors.partition_point(|a| a.t <= now)].last().is_some_and(|a| a.enabled)
    }

    /// The local rotation from the start rotation (Transform.rotation at Start) and the serialized one.
    pub fn rotation(&self, now: f32, clock: &Clock, start: Quat, rest: Quat) -> Quat {
        let angle = self.angle_at(now, clock);
        if self.pair {
            let v = self.axis * angle;
            start * euler_deg(v.x, v.y, v.z)
        } else {
            // Transform.Rotate(axis, angle, Space.Self)
            let base = if now >= self.first_reset { start } else { rest };
            let axis = self.axis.normalize_or_zero();
            if axis == Vec3::ZERO {
                return base;
            }
            base * Quat::from_axis_angle(axis, angle.to_radians())
        }
    }
}

pub(crate) fn tags_of(env: &Env, node: u32) -> Vec<LaserTag> {
    env.ex(node)["laserRot"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(LaserTag::parse).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f32, value: i32, ord: u32) -> BasicEv {
        BasicEv { t, value, fv: 1.0, ord }
    }

    #[test]
    fn single_spin() {
        let tag = LaserTag { rot_id: 0, event_type: 12, axis: Vec3::Y, speed_mult: 1.0, start_angle: 0.0, side: 1.0, pair: None };
        let clock = Clock::default();
        let s = Spin::single(&tag, &[ev(1.0, 3, 0), ev(2.0, 0, 1), ev(3.0, -1, 2)], &clock, Some(0.25), None);
        // fixed draws p = 0.25: start 45, GetBool -> +1, 3 * 20 deg/s
        assert_eq!(s.angle_at(0.5, &clock), 0.0);
        assert!((s.angle_at(1.5, &clock) - (45.0 + 30.0)).abs() < 1e-4);
        assert_eq!(s.angle_at(2.5, &clock), 0.0);
        // a negative value changes nothing
        assert_eq!(s.angle_at(3.5, &clock), 0.0);
        assert_eq!(s.first_reset, 1.0);
    }

    #[test]
    fn pair_sides_mirror() {
        let p = PairTag { switch_event: -1, override_random: false, use_z_offset: false, z_offset_scale: 1.0, effect_z: 0.0 };
        let l = LaserTag { rot_id: 1, event_type: 12, axis: Vec3::Y, speed_mult: 1.0, start_angle: 10.0, side: 1.0, pair: Some(p.clone()) };
        let r = LaserTag { rot_id: 1, event_type: 13, axis: Vec3::Y, speed_mult: 1.0, start_angle: -10.0, side: -1.0, pair: Some(p) };
        let events = |ty: i32| if ty == 12 { vec![ev(1.0, 2, 0)] } else { vec![ev(1.0, 2, 1)] };
        let clock = Clock::new((0..200).map(|i| i as f32 / 60.0).collect());
        let sl = Spin::pair(&l, &[12, 13], &events, &clock, Some(0.25), None, None);
        let sr = Spin::pair(&r, &[12, 13], &events, &clock, Some(0.25), None, None);
        // before the first event: startRotationAngle
        assert_eq!(sl.angle_at(0.5, &clock), 10.0);
        // both sides share the frame's draw: L = 90 + 10 spinning +40 deg/s, R = -90 - 10 spinning -40 deg/s
        let t = 2.0;
        let (a, b) = (sl.angle_at(t, &clock), sr.angle_at(t, &clock));
        assert!((a + b).abs() < 1e-3, "{a} {b}");
        assert!((a - (100.0 + 40.0 * (t - clock.delivery_time(1.0)))).abs() < 1e-3, "{a}");
    }
}
