//! Heck base providers: point definitions read live game values by name (`"baseHeadPosition"`), chained with
//! swizzles (`.xz`) and exponential smoothing (`.s10`, `_` as the decimal point).
//!
//! Every value is a function of the song time (seek-pure): player transforms from the replay poses (the
//! AssignPlayerToTrack rig composed in for world space), colors from the scheme, movement data from the level. The
//! score family is defaulted (combo 0, multiplier 1, energy 0.5, relative score 1). Smoothing (`Lerp(value, source,
//! deltaTime · mult)` per frame) is replayed over the recorded frames from far enough back that the start no longer
//! matters.

use glam::{Mat4, Quat, Vec3};

use crate::replay::{ReplayTrack, Tracked};

/// A provider's root name; the variants index the name lists below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Base {
    /// (SIDES, FIELDS)
    Transform(u8, u8),
    Color(u8),
    Score(u8),
    Movement(u8),
}

const SIDES: [&str; 3] = ["Head", "LeftHand", "RightHand"];
const FIELDS: [&str; 5] = ["Position", "LocalPosition", "Rotation", "LocalRotation", "LocalScale"];
const COLORS: [&str; 11] = [
    "Note0Color",
    "Note1Color",
    "ObstaclesColor",
    "SaberAColor",
    "SaberBColor",
    "EnvironmentColor0",
    "EnvironmentColor1",
    "EnvironmentColorW",
    "EnvironmentColor0Boost",
    "EnvironmentColor1Boost",
    "EnvironmentColorWBoost",
];
const SCORES: [&str; 10] = [
    "Combo",
    "MultipliedScore",
    "ImmediateMaxPossibleMultipliedScore",
    "ModifiedScore",
    "ImmediateMaxPossibleModifiedScore",
    "RelativeScore",
    "Multiplier",
    "Energy",
    "SongTime",
    "SongLength",
];
const MOVEMENT: [&str; 4] = ["NoteJumpMovementSpeed", "NoteJumpStartBeatOffset", "JumpDistance", "PlayerHeight"];

impl Base {
    fn parse(name: &str) -> Option<Base> {
        let rest = name.strip_prefix("base")?;
        for (s, side) in SIDES.iter().enumerate() {
            if let Some(f) = rest.strip_prefix(side) {
                return FIELDS.iter().position(|x| *x == f).map(|fi| Base::Transform(s as u8, fi as u8));
            }
        }
        if let Some(i) = COLORS.iter().position(|x| *x == rest) {
            return Some(Base::Color(i as u8));
        }
        if let Some(i) = SCORES.iter().position(|x| *x == rest) {
            return Some(Base::Score(i as u8));
        }
        MOVEMENT.iter().position(|x| *x == rest).map(|i| Base::Movement(i as u8))
    }

    /// Rotations are the 3 euler angles.
    fn len(self) -> usize {
        match self {
            Base::Transform(..) => 3,
            Base::Color(_) => 4,
            Base::Score(_) | Base::Movement(_) => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// PartialProviderValues: indices into the previous values.
    Swizzle(Vec<u8>),
    /// SmoothProvidersValues / SmoothRotationProvidersValues.
    Smooth(f32),
}

/// A full provider key ("baseHeadPosition.s10.xz").
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderKey {
    pub text: String,
    base: Base,
    parts: Vec<Part>,
    len: usize,
}

impl ProviderKey {
    /// BaseProviderManager.GetProviderValues' parse; None where the mod throws.
    pub fn parse(text: &str) -> Option<ProviderKey> {
        let mut splits = text.split('.');
        let base = Base::parse(splits.next()?)?;
        let mut len = base.len();
        let mut parts = Vec::new();
        for s in splits {
            if let Some(m) = s.strip_prefix('s') {
                let mult: f32 = m.replace('_', ".").parse().ok()?;
                parts.push(Part::Smooth(mult));
            } else {
                let mut idx = Vec::with_capacity(s.len());
                for c in s.chars() {
                    idx.push(match c {
                        'x' => 0,
                        'y' => 1,
                        'z' => 2,
                        'w' => 3,
                        _ => return None,
                    });
                }
                if idx.is_empty() {
                    return None;
                }
                len = idx.len();
                parts.push(Part::Swizzle(idx));
            }
        }
        Some(ProviderKey { text: text.to_owned(), base, parts, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// What the providers read besides the replay.
#[derive(Clone, Debug, Default)]
pub struct ProviderInputs {
    /// In COLORS order; Note0/Note1 swapped for a left-handed play.
    pub colors: [[f32; 4]; 11],
    /// The static base movement (Noodle maps carry no NJS events).
    pub njs: f32,
    pub note_jump_value: f32,
    pub jump_distance: f32,
    pub song_length: f32,
}

/// The values of every registered provider key at one song time.
#[derive(Clone, Debug, Default)]
pub struct ProviderFrame {
    pub time: f32,
    pub values: Vec<[f32; 4]>,
}

/// UnityEngine.Quaternion.eulerAngles: Z-X-Y decomposition (x within ±90°), each angle made positive like
/// Internal_MakePositive.
pub fn unity_euler_angles(q: Quat) -> Vec3 {
    let (x, y, z, w) = (q.x as f64, q.y as f64, q.z as f64, q.w as f64);
    // R = Ry · Rx · Rz (row, column)
    let m11 = 1.0 - 2.0 * (y * y + z * z);
    let m13 = 2.0 * (x * z + w * y);
    let m21 = 2.0 * (x * y + w * z);
    let m22 = 1.0 - 2.0 * (x * x + z * z);
    let m23 = 2.0 * (y * z - w * x);
    let m31 = 2.0 * (x * z - w * y);
    let m33 = 1.0 - 2.0 * (x * x + y * y);
    let ex = (-m23).clamp(-1.0, 1.0).asin();
    let (ey, ez) = if m23.abs() < 0.999_999_9 {
        (m13.atan2(m33), m21.atan2(m22))
    } else {
        // gimbal lock: the roll folds into the yaw
        ((-m31).atan2(m11), 0.0)
    };
    let pos = |a: f64| -> f32 {
        let deg = a.to_degrees() as f32;
        const NEG: f32 = -0.005_729_578;
        if deg < NEG {
            deg + 360.0
        } else if deg > 360.0 + NEG {
            deg - 360.0
        } else {
            deg
        }
    };
    Vec3::new(pos(ex), pos(ey), pos(ez))
}

/// The registered provider keys of one map.
#[derive(Clone, Debug, Default)]
pub struct Providers {
    pub keys: Vec<ProviderKey>,
}

/// The longest smoothing history replayed (seconds of song time): exp(-mult · t) below 1e-4 for mult >= 0.33.
const SMOOTH_HISTORY_MAX: f32 = 28.0;

impl Providers {
    /// The key's index, registered on first use; None when it does not parse.
    pub fn register(&mut self, text: &str) -> Option<u32> {
        if let Some(i) = self.keys.iter().position(|k| k.text == text) {
            return Some(i as u32);
        }
        let key = ProviderKey::parse(text)?;
        self.keys.push(key);
        Some(self.keys.len() as u32 - 1)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// `player`: the AssignPlayerToTrack Root rig's world matrix (the head and hands hang under it).
    pub fn evaluate(&self, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, player: Option<&dyn Fn(f32) -> Mat4>, out: &mut ProviderFrame) {
        out.time = t;
        out.values.resize(self.keys.len(), [0.0; 4]);
        for (i, k) in self.keys.iter().enumerate() {
            out.values[i] = self.value(k, t, replay, inputs, player);
        }
    }

    fn value(&self, k: &ProviderKey, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, player: Option<&dyn Fn(f32) -> Mat4>) -> [f32; 4] {
        // the first smoothing replays the frames of everything before it (a second one continues the first)
        match k.parts.iter().position(|p| matches!(p, Part::Smooth(_))) {
            None => swizzles(raw(k.base, t, replay, inputs, player), &k.parts),
            Some(si) => {
                let Part::Smooth(mult) = k.parts[si] else { unreachable!() };
                swizzles(smoothed(k.base, &k.parts[..si], mult, t, replay, inputs, player), &k.parts[si + 1..])
            }
        }
    }
}

fn swizzle(v: [f32; 4], idx: &[u8]) -> [f32; 4] {
    let mut out = [0.0; 4];
    for (i, &j) in idx.iter().enumerate().take(4) {
        out[i] = v[j as usize];
    }
    out
}

/// Every swizzle of `parts` applied in order (smoothing parts skipped).
fn swizzles(mut v: [f32; 4], parts: &[Part]) -> [f32; 4] {
    for p in parts {
        if let Part::Swizzle(idx) = p {
            v = swizzle(v, idx);
        }
    }
    v
}

/// World (player rig applied) or local.
fn pose_at(side: u8, world: bool, t: f32, replay: &ReplayTrack, player: Option<&dyn Fn(f32) -> Mat4>) -> (Vec3, Quat) {
    let which = match side {
        0 => Tracked::Head,
        1 => Tracked::Left,
        _ => Tracked::Right,
    };
    let p = replay.pose_at(t, which).unwrap_or_default();
    match (world, player) {
        (true, Some(f)) => {
            let m = f(t);
            let r = crate::noodle::matrix_rotation(&m);
            (m.transform_point3(p.position), r * p.rotation)
        }
        _ => (p.position, p.rotation),
    }
}

/// Rotations as Quaternion.eulerAngles.
fn raw(base: Base, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, player: Option<&dyn Fn(f32) -> Mat4>) -> [f32; 4] {
    match base {
        Base::Transform(side, field) => match field {
            0 | 1 => {
                let (p, _) = pose_at(side, field == 0, t, replay, player);
                [p.x, p.y, p.z, 0.0]
            }
            2 | 3 => {
                let (_, q) = pose_at(side, field == 2, t, replay, player);
                let e = unity_euler_angles(q);
                [e.x, e.y, e.z, 0.0]
            }
            _ => [1.0, 1.0, 1.0, 0.0],
        },
        Base::Color(i) => inputs.colors[i as usize],
        Base::Score(i) => match i {
            8 => [t, 0.0, 0.0, 0.0],
            9 => [inputs.song_length, 0.0, 0.0, 0.0],
            5 | 6 => [1.0, 0.0, 0.0, 0.0],
            7 => [0.5, 0.0, 0.0, 0.0],
            _ => [0.0; 4],
        },
        Base::Movement(i) => match i {
            0 => [inputs.njs, 0.0, 0.0, 0.0],
            1 => [inputs.note_jump_value, 0.0, 0.0, 0.0],
            2 => [inputs.jump_distance, 0.0, 0.0, 0.0],
            _ => [replay.player_height_at(t), 0.0, 0.0, 0.0],
        },
    }
}

/// SmoothProvidersValues / SmoothRotationProvidersValues over the replay frames up to `t`.
fn smoothed(base: Base, prefix: &[Part], mult: f32, t: f32, replay: &ReplayTrack, inputs: &ProviderInputs, player: Option<&dyn Fn(f32) -> Mat4>) -> [f32; 4] {
    let frames = &replay.times;
    let hi = frames.partition_point(|&f| f <= t);
    let window = if mult > 0.0 { (9.21 / mult).min(SMOOTH_HISTORY_MAX) } else { SMOOTH_HISTORY_MAX };
    let lo = frames[..hi].partition_point(|&f| f < t - window);
    if let (Base::Transform(side, field @ (2 | 3)), []) = (base, prefix) {
        // Slerp(last, rotation, deltaTime · mult)
        let world = field == 2;
        let mut last = Quat::IDENTITY;
        let mut prev_t = frames.get(lo).copied().unwrap_or(t);
        for &f in &frames[lo..hi] {
            let (_, q) = pose_at(side, world, f, replay, player);
            let k = ((f - prev_t) * mult).clamp(0.0, 1.0);
            last = last.slerp(q, k);
            prev_t = f;
        }
        let e = unity_euler_angles(last);
        return [e.x, e.y, e.z, 0.0];
    }
    let mut v = [0.0f32; 4];
    let mut prev_t = frames.get(lo).copied().unwrap_or(t);
    let mut first = true;
    for &f in &frames[lo..hi] {
        let src = swizzles(raw(base, f, replay, inputs, player), prefix);
        if first {
            // far enough back that the game's zero start has decayed
            v = src;
            first = false;
        } else {
            let k = ((f - prev_t) * mult).clamp(0.0, 1.0);
            for i in 0..4 {
                v[i] += (src[i] - v[i]) * k;
            }
        }
        prev_t = f;
    }
    if first {
        v = swizzles(raw(base, t, replay, inputs, player), prefix);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::umath::euler_deg;

    #[test]
    fn keys_parse() {
        let k = ProviderKey::parse("baseHeadPosition.s10.xz").unwrap();
        assert_eq!(k.len(), 2);
        assert_eq!(ProviderKey::parse("baseEnvironmentColor0").unwrap().len(), 4);
        assert_eq!(ProviderKey::parse("baseLeftHandLocalRotation").unwrap().len(), 3);
        assert_eq!(ProviderKey::parse("baseSongTime").unwrap().len(), 1);
        assert!(ProviderKey::parse("baseHeadPosition.q").is_none());
        assert!(ProviderKey::parse("baseFoo").is_none());
        assert_eq!(ProviderKey::parse("baseHeadPosition.s0_5").unwrap().parts, vec![Part::Smooth(0.5)]);
    }

    #[test]
    fn euler_angles_roundtrip_positive() {
        let e = unity_euler_angles(euler_deg(-30.0, 200.0, 10.0));
        assert!((e.x - 330.0).abs() < 1e-3 && (e.y - 200.0).abs() < 1e-3 && (e.z - 10.0).abs() < 1e-3, "{e:?}");
        let e = unity_euler_angles(euler_deg(0.0, -30.0, 0.0));
        assert!((e.y - 330.0).abs() < 1e-3, "{e:?}");
        for (x, y, z) in [(10.0, 20.0, 30.0), (80.0, 120.0, 250.0), (-45.0, 10.0, 300.0)] {
            let q = euler_deg(x, y, z);
            let e = unity_euler_angles(q);
            assert!(euler_deg(e.x, e.y, e.z).dot(q).abs() > 0.999_999, "{x} {y} {z} -> {e:?}");
        }
    }
}
