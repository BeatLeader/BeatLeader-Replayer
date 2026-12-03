//! Legacy Animation: UnityEngine.Animation playing an m_Legacy AnimationClip (gaga's Logo wobble, halloween's crows and
//! hands). Clips come from lighting.json `animationClips`, in Unity space.
//!
//! - The clip is sampled every frame after Update, overwriting the bound transforms' animated properties (a Chroma
//!   `_environment` write loses to it).
//! - Wrap: the Animation's wrapMode when set, else the clip's.
//! - A rotation's four components evaluate independently, then normalize.
//! - RandomAnimationStartTime sets normalizedTime = IRandom.NextFloat() at Start: the harness's fixed random p, else a
//!   per-object hash stands in.
//! - Culling (BasedOnRenderers) catches the missed time up on the first drawn frame: a pure function of the song time.
//! - A Chroma duplicate's RandomAnimationStartTime starts one frame later, whose deltaTime is the load hitch clamped to
//!   Time.maximumDeltaTime: those clones run CLONE_START_LAG behind.
//!
//! State time = song time / timeScale + the clock offset + phase − lag.

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde_json::Value;

/// Time.maximumDeltaTime.
pub const CLONE_START_LAG: f32 = 0.3;
/// How long the environment scene has played when the song starts (measured).
pub const ENV_SCENE_LEAD: f32 = 0.476;
const WRAP_ONCE: u32 = 1;
const WRAP_LOOP: u32 = 2;
const WRAP_PINGPONG: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prop {
    Rotation,
    Euler,
    Position,
    Scale,
}

/// A clip's curves of one property of one path.
#[derive(Clone, Debug)]
pub struct Curve {
    /// Resolved from the Animation's GameObject like Transform.Find ("" = itself).
    pub path: String,
    pub prop: Prop,
    /// Components (4 for rotation, else 3).
    pub n: usize,
    pub count: usize,
    /// [time, value(n), inSlope(n), outSlope(n)] per key; NaN = a null (stepped) slope.
    pub keys: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub length: f32,
    pub wrap: u32,
    pub curves: Vec<Curve>,
}

impl Clip {
    /// lighting.json `animationClips[name]`; None without a positive length or curves.
    pub fn parse(v: &Value) -> Option<Clip> {
        let length = v["length"].as_f64()? as f32;
        if !(length > 0.0) {
            return None;
        }
        let mut curves = Vec::new();
        for c in v["curves"].as_array().into_iter().flatten() {
            let prop = match c["prop"].as_str() {
                Some("rotation") => Prop::Rotation,
                Some("euler") => Prop::Euler,
                Some("position") => Prop::Position,
                Some("scale") => Prop::Scale,
                _ => continue,
            };
            let n = if prop == Prop::Rotation { 4 } else { 3 };
            let keys: Vec<f32> = c["keys"].as_array().into_iter().flatten().map(|k| k.as_f64().map_or(f32::NAN, |x| x as f32)).collect();
            let count = keys.len() / (1 + 3 * n);
            if count == 0 {
                continue;
            }
            curves.push(Curve { path: c["path"].as_str().unwrap_or("").to_string(), prop, n, count, keys });
        }
        if curves.is_empty() {
            return None;
        }
        Some(Clip { length, wrap: v["wrapMode"].as_u64().unwrap_or(0) as u32, curves })
    }
}

/// Unity AnimationCurve evaluation of component `c` at time `t` (non-weighted Hermite, clamped); a null slope holds the
/// left value.
pub fn eval(curve: &Curve, c: usize, t: f32) -> f32 {
    let n = curve.n;
    let stride = 1 + 3 * n;
    let k = &curve.keys;
    if curve.count == 1 || t <= k[0] {
        return k[1 + c];
    }
    let last = (curve.count - 1) * stride;
    if t >= k[last] {
        return k[last + 1 + c];
    }
    let (mut lo, mut hi) = (0usize, curve.count - 1);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if k[mid * stride] <= t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (a, b) = (lo * stride, hi * stride);
    let t0 = k[a];
    let dt = k[b] - t0;
    let (v0, v1) = (k[a + 1 + c], k[b + 1 + c]);
    let (m0, m1) = (k[a + 1 + 2 * n + c], k[b + 1 + n + c]);
    if !m0.is_finite() || !m1.is_finite() || dt <= 0.0 {
        return v0;
    }
    let s = (t - t0) / dt;
    let (s2, s3) = (s * s, s * s * s);
    (2.0 * s3 - 3.0 * s2 + 1.0) * v0 + (s3 - 2.0 * s2 + s) * m0 * dt + (-2.0 * s3 + 3.0 * s2) * v1 + (s3 - s2) * m1 * dt
}

/// The clip time of state time `t` under `wrap` (Once / ClampForever hold the ends).
pub fn wrap_time(t: f32, length: f32, wrap: u32) -> f32 {
    match wrap {
        WRAP_LOOP => t.rem_euclid(length),
        WRAP_PINGPONG => {
            let p = t.rem_euclid(2.0 * length);
            if p > length {
                2.0 * length - p
            } else {
                p
            }
        }
        _ => t.clamp(0.0, length),
    }
}

/// The Animation's wrap mode: its own when set, else the clip's, else Once.
pub fn wrap_of(tag_wrap: u32, clip_wrap: u32) -> u32 {
    if tag_wrap != 0 {
        tag_wrap
    } else if clip_wrap != 0 {
        clip_wrap
    } else {
        WRAP_ONCE
    }
}

/// The stand-in random start phase (fraction of the clip) per GameObject id.
pub fn hash01(id: i64) -> f32 {
    let mut h = (id as i32 as u32) ^ 0x9e37_79b9;
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h as f64 / 4294967296.0) as f32
}

/// The clock of the environment's Animations.
#[derive(Clone, Debug)]
pub struct AnimClock {
    /// Song seconds per game second.
    pub time_scale: f32,
    /// State time − song time / timeScale − phase: ENV_SCENE_LEAD in a normal session.
    pub offset: f32,
    /// pcref: (capture song time, offset) per capture (the harness freezes advance the game clock, not the song).
    pub offsets: Vec<(f32, f32)>,
    pub clone_lag: f32,
    /// The harness's fixed IRandom answer.
    pub fixed_random: Option<f32>,
}

impl Default for AnimClock {
    fn default() -> AnimClock {
        AnimClock { time_scale: 1.0, offset: ENV_SCENE_LEAD, offsets: Vec::new(), clone_lag: CLONE_START_LAG, fixed_random: None }
    }
}

impl AnimClock {
    /// An Animation's state time at `song_time`, before wrapping (`duplicate`: a Chroma duplicate).
    pub fn state_time(&self, song_time: f32, length: f32, random_start: bool, go_id: i64, duplicate: bool) -> f32 {
        let offset = self.offsets.iter().find(|o| (o.0 - song_time).abs() < 0.01).map_or(self.offset, |o| o.1);
        let phase = if random_start { self.fixed_random.unwrap_or_else(|| hash01(go_id)) * length } else { 0.0 };
        let lag = if random_start && duplicate { self.clone_lag } else { 0.0 };
        song_time / self.time_scale + offset + phase - lag
    }
}

/// A bound transform's animated properties written over its current local TRS.
pub fn pose(curves: &[&Curve], t: f32, base: (Vec3, Quat, Vec3)) -> Mat4 {
    let (mut s, mut r, mut p) = base;
    for c in curves {
        match c.prop {
            Prop::Rotation => {
                let q = [eval(c, 0, t), eval(c, 1, t), eval(c, 2, t), eval(c, 3, t)];
                let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
                let len = if len > 0.0 { len } else { 1.0 };
                r = Quat::from_xyzw(q[0] / len, q[1] / len, q[2] / len, q[3] / len);
            }
            // Quaternion.Euler: Z, then X, then Y (degrees)
            Prop::Euler => r = Quat::from_euler(EulerRot::YXZ, eval(c, 1, t).to_radians(), eval(c, 0, t).to_radians(), eval(c, 2, t).to_radians()),
            Prop::Position => p = Vec3::new(eval(c, 0, t), eval(c, 1, t), eval(c, 2, t)),
            Prop::Scale => s = Vec3::new(eval(c, 0, t), eval(c, 1, t), eval(c, 2, t)),
        }
    }
    Mat4::from_scale_rotation_translation(s, r, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_and_steps() {
        // two keys 0 -> 1 over 1 s with zero slopes: smoothstep; a null slope holds
        let c = Curve { path: String::new(), prop: Prop::Position, n: 3, count: 2, keys: vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] };
        assert!((eval(&c, 0, 0.5) - 0.5).abs() < 1e-6);
        assert!((eval(&c, 0, 0.25) - 0.15625).abs() < 1e-6);
        assert_eq!(eval(&c, 0, 2.0), 1.0);
        let mut st = c.clone();
        st.keys[7] = f32::NAN;
        assert_eq!(eval(&st, 0, 0.9), 0.0);
        assert!((wrap_time(10.5, 4.0, WRAP_LOOP) - 2.5).abs() < 1e-6);
        assert!((wrap_time(5.0, 4.0, WRAP_PINGPONG) - 3.0).abs() < 1e-6);
        assert_eq!(wrap_time(5.0, 4.0, WRAP_ONCE), 4.0);
    }

    #[test]
    fn clock() {
        // the harness's fixed random: phase p · length; a random-start duplicate lags; the per-capture offset wins
        let k = AnimClock { fixed_random: Some(0.25), offsets: vec![(29.64, 0.44)], ..AnimClock::default() };
        assert!((k.state_time(29.64, 9.383333, true, 7, false) - (29.64 + 0.44 + 0.25 * 9.383333)).abs() < 1e-4);
        assert!((k.state_time(10.0, 9.383333, true, 7, true) - (10.0 + ENV_SCENE_LEAD + 0.25 * 9.383333 - 0.3)).abs() < 1e-4);
        assert!((k.state_time(10.0, 33.55, false, 7, true) - (10.0 + ENV_SCENE_LEAD)).abs() < 1e-4);
    }
}
