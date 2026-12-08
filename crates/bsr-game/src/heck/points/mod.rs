//! Heck point definitions (PointDefinition<T>): keyframes with easings, `splineCatmullRom`

use glam::{Quat, Vec3, Vec4};
use serde::de::Deserializer;

use super::easing::Easing;
use super::providers::{ProviderFrame, Providers};
use crate::unity_math::{euler_deg, lerp_unclamped};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointType {
    Float,
    Vec3,
    Vec4,
    /// Unity euler angles in degrees, interpolated as quaternions.
    Quat,
}

impl PointType {
    pub fn size(self) -> usize {
        match self {
            PointType::Float => 1,
            PointType::Vec3 | PointType::Quat => 3,
            PointType::Vec4 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PValue {
    F(f32),
    V3(Vec3),
    V4(Vec4),
    Q(Quat),
}

impl PValue {
    pub fn f(self) -> f32 {
        match self {
            PValue::F(x) => x,
            _ => 0.0,
        }
    }
    pub fn v3(self) -> Vec3 {
        match self {
            PValue::V3(v) => v,
            PValue::V4(v) => v.truncate(),
            _ => Vec3::ZERO,
        }
    }
    pub fn v4(self) -> Vec4 {
        match self {
            PValue::V4(v) => v,
            PValue::V3(v) => v.extend(0.0),
            _ => Vec4::ZERO,
        }
    }
    pub fn q(self) -> Quat {
        match self {
            PValue::Q(q) => q,
            _ => Quat::IDENTITY,
        }
    }
}

/// Heck.Animation.Operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Debug, PartialEq)]
enum Seg {
    Static(Vec<f32>),
    Provider(u32, u32),
}

#[derive(Clone, Debug, PartialEq)]
enum Src {
    /// StaticValues of exactly the needed size.
    Static([f32; 4]),
    Values(Vec<Seg>),
}

#[derive(Clone, Debug, PartialEq)]
struct Modifier {
    op: Op,
    src: Src,
    mods: Vec<Modifier>,
}

#[derive(Clone, Debug, PartialEq)]
struct Point {
    time: f32,
    easing: Easing,
    smooth: bool,
    hsv: bool,
    src: Src,
    mods: Vec<Modifier>,
    folded: Option<([f32; 4], Quat)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PointDef {
    pub ty: PointType,
    points: Vec<Point>,
    /// HasBaseProvider.
    pub dynamic: bool,
}

fn src_dynamic(s: &Src) -> bool {
    matches!(s, Src::Values(segs) if segs.iter().any(|x| matches!(x, Seg::Provider(..))))
}

fn mod_dynamic(m: &Modifier) -> bool {
    src_dynamic(&m.src) || m.mods.iter().any(mod_dynamic)
}

/// Modifier<T>.FillValues: the first `size` floats of the values, in order.
fn fill(src: &Src, size: usize, providers: &ProviderFrame) -> [f32; 4] {
    let segs = match src {
        Src::Static(a) => return *a,
        Src::Values(segs) => segs,
    };
    let mut out = [0.0; 4];
    let mut i = 0;
    let mut put = |x: f32| {
        if i < size {
            out[i] = x;
            i += 1;
        }
    };
    for s in segs {
        match s {
            Seg::Static(v) => v.iter().for_each(|&x| put(x)),
            Seg::Provider(k, n) => {
                let vals = providers
                    .values
                    .get(*k as usize)
                    .copied()
                    .unwrap_or([0.0; 4]);
                vals.iter().take(*n as usize).for_each(|&x| put(x));
            }
        }
    }
    out
}

fn aggregate(src: &Src, mods: &[Modifier], ty: PointType, providers: &ProviderFrame) -> [f32; 4] {
    let size = ty.size();
    let mut cur = fill(src, size, providers);
    for m in mods {
        let mv = aggregate(&m.src, &m.mods, ty, providers);
        for i in 0..size {
            cur[i] = match m.op {
                Op::Add => cur[i] + mv[i],
                Op::Sub => cur[i] - mv[i],
                Op::Mul => cur[i] * mv[i],
                // mod bug not ported: Vector4 DivideByComponent returns a Vector3 (w lost)
                Op::Div => cur[i] / mv[i],
            };
        }
    }
    cur
}

#[inline]
pub(crate) fn quat_euler(v: [f32; 4]) -> Quat {
    euler_deg(v[0], v[1], v[2])
}

impl PointDef {
    /// PointDefinition<T>(list), None where the constructor throws
    pub fn parse(raw: &str, ty: PointType, providers: &mut Providers) -> Option<PointDef> {
        let (mut point, mut flat) = (Vec::new(), Vec::new());
        let mut de = serde_json::Deserializer::from_str(raw);
        let read = de
            .deserialize_seq(DefVisitor {
                ty,
                point: &mut point,
                flat: &mut flat,
            })
            .ok()??;
        de.end().ok()?;
        let ReadPoints {
            mut points,
            general,
            throws,
        } = read;
        let mut dynamic = false;
        if !general.is_empty() || throws.is_some() {
            let mut general = general.into_iter().peekable();
            for i in 0..points.len() {
                if throws == Some(i) {
                    return None;
                }
                if let Some((_, list)) = general.next_if(|g| g.0 == i) {
                    let (p, d) = general_point(&list, ty, providers)?;
                    dynamic |= d;
                    points[i] = p;
                }
            }
        }
        Some(PointDef {
            ty,
            points,
            dynamic,
        })
    }

    pub fn count(&self) -> usize {
        self.points.len()
    }

    pub fn points_equal(&self, a: usize, b: usize) -> bool {
        match (&self.points[a].folded, &self.points[b].folded) {
            (Some((x, _)), Some((y, _))) => (0..self.ty.size()).all(|i| (x[i] - y[i]).abs() < 1e-6),
            _ => false,
        }
    }

    pub fn point_time(&self, i: usize) -> f32 {
        self.points[i].time
    }

    pub fn point_easing(&self, i: usize) -> Easing {
        self.points[i].easing
    }

    pub fn point_smooth(&self, i: usize) -> bool {
        self.points[i].smooth
    }

    /// SearchIndex: the largest l with points[l].time < t.
    pub fn search(&self, t: f32) -> usize {
        let (mut l, mut r) = (0usize, self.points.len());
        while l + 1 < r {
            let m = (l + r) / 2;
            if self.points[m].time < t {
                l = m;
            } else {
                r = m;
            }
        }
        l
    }

    fn point_value(&self, i: usize, providers: &ProviderFrame) -> ([f32; 4], Quat) {
        let p = &self.points[i];
        if let Some(f) = p.folded {
            return f;
        }
        let v = aggregate(&p.src, &p.mods, self.ty, providers);
        (
            v,
            if self.ty == PointType::Quat {
                quat_euler(v)
            } else {
                Quat::IDENTITY
            },
        )
    }

    fn typed(&self, v: ([f32; 4], Quat)) -> PValue {
        match self.ty {
            PointType::Float => PValue::F(v.0[0]),
            PointType::Vec3 => PValue::V3(Vec3::new(v.0[0], v.0[1], v.0[2])),
            PointType::Vec4 => PValue::V4(Vec4::from_array(v.0)),
            PointType::Quat => PValue::Q(v.1),
        }
    }

    /// PointDefinition<T>.Interpolate(time, out last).
    pub fn interpolate(&self, t: f32, providers: &ProviderFrame) -> (PValue, bool) {
        let n = self.points.len();
        if n == 0 {
            return (self.typed(([0.0; 4], Quat::IDENTITY)), false);
        }
        if self.points[n - 1].time <= t {
            return (self.typed(self.point_value(n - 1, providers)), true);
        }
        if self.points[0].time >= t {
            return (self.typed(self.point_value(0, providers)), false);
        }
        let l = self.search(t);
        let r = l + 1;
        let (pl, pr) = (&self.points[l], &self.points[r]);
        let divisor = pr.time - pl.time;
        let k = if divisor != 0.0 {
            ((t as f64 - pl.time as f64) / divisor as f64) as f32
        } else {
            0.0
        };
        let k = pr.easing.apply(k);
        let a = self.point_value(l, providers);
        let b = self.point_value(r, providers);
        let v = match self.ty {
            PointType::Float => PValue::F(lerp_unclamped(a.0[0], b.0[0], k)),
            PointType::Vec3 => {
                if pr.smooth {
                    // SmoothVectorLerp: Catmull-Rom over l-1, l, r, r+1
                    let p0 = if l >= 1 {
                        self.point_value(l - 1, providers).0
                    } else {
                        a.0
                    };
                    let p3 = if r + 1 < n {
                        self.point_value(r + 1, providers).0
                    } else {
                        b.0
                    };
                    let tt = k * k;
                    let ttt = tt * k;
                    let q0 = -ttt + 2.0 * tt - k;
                    let q1 = 3.0 * ttt - 5.0 * tt + 2.0;
                    let q2 = -3.0 * ttt + 4.0 * tt + k;
                    let q3 = ttt - tt;
                    let c = |i: usize| 0.5 * (p0[i] * q0 + a.0[i] * q1 + b.0[i] * q2 + p3[i] * q3);
                    PValue::V3(Vec3::new(c(0), c(1), c(2)))
                } else {
                    PValue::V3(Vec3::new(
                        lerp_unclamped(a.0[0], b.0[0], k),
                        lerp_unclamped(a.0[1], b.0[1], k),
                        lerp_unclamped(a.0[2], b.0[2], k),
                    ))
                }
            }
            PointType::Vec4 => {
                if pr.hsv {
                    let ha = rgb_to_hsv(a.0[0], a.0[1], a.0[2]);
                    let hb = rgb_to_hsv(b.0[0], b.0[1], b.0[2]);
                    let rgb = hsv_to_rgb(
                        lerp_unclamped(ha[0], hb[0], k),
                        lerp_unclamped(ha[1], hb[1], k),
                        lerp_unclamped(ha[2], hb[2], k),
                    );
                    PValue::V4(Vec4::new(
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        lerp_unclamped(a.0[3], b.0[3], k),
                    ))
                } else {
                    PValue::V4(Vec4::new(
                        lerp_unclamped(a.0[0], b.0[0], k),
                        lerp_unclamped(a.0[1], b.0[1], k),
                        lerp_unclamped(a.0[2], b.0[2], k),
                        lerp_unclamped(a.0[3], b.0[3], k),
                    ))
                }
            }
            PointType::Quat => PValue::Q(slerp_unclamped(a.1, b.1, k)),
        };
        (v, false)
    }

    #[inline]
    pub fn at(&self, t: f32, providers: &ProviderFrame) -> PValue {
        self.interpolate(t, providers).0
    }
}

/// Quaternion.SlerpUnclamped: the short way, extrapolating outside [0, 1]; nearly equal ends lerp.
pub(crate) fn slerp_unclamped(a: Quat, b: Quat, t: f32) -> Quat {
    let (ax, ay, az, aw) = (a.x as f64, a.y as f64, a.z as f64, a.w as f64);
    let (mut bx, mut by, mut bz, mut bw) = (b.x as f64, b.y as f64, b.z as f64, b.w as f64);
    let t = t as f64;
    let mut cos = ax * bx + ay * by + az * bz + aw * bw;
    if cos < 0.0 {
        bx = -bx;
        by = -by;
        bz = -bz;
        bw = -bw;
        cos = -cos;
    }
    if cos >= 1.0 {
        return a;
    }
    let sqr_sin = 1.0 - cos * cos;
    if sqr_sin <= f64::from(f32::EPSILON) {
        let s = 1.0 - t;
        let q = Quat::from_xyzw(
            (s * ax + t * bx) as f32,
            (s * ay + t * by) as f32,
            (s * az + t * bz) as f32,
            (s * aw + t * bw) as f32,
        );
        return q.normalize();
    }
    let sin = sqr_sin.sqrt();
    let half = sin.atan2(cos);
    let ra = ((1.0 - t) * half).sin() / sin;
    let rb = (t * half).sin() / sin;
    Quat::from_xyzw(
        (ax * ra + bx * rb) as f32,
        (ay * ra + by * rb) as f32,
        (az * ra + bz * rb) as f32,
        (aw * ra + bw * rb) as f32,
    )
}

/// UnityEngine.Color.RGBToHSV.
pub(crate) fn rgb_to_hsv(r: f32, g: f32, b: f32) -> [f32; 3] {
    let helper = |offset: f32, dominant: f32, one: f32, two: f32| -> [f32; 3] {
        let v = dominant;
        if v == 0.0 {
            return [0.0, 0.0, v];
        }
        let small = if one > two { two } else { one };
        let diff = v - small;
        let (mut h, s) = if diff != 0.0 {
            (offset + (one - two) / diff, diff / v)
        } else {
            (offset + (one - two), 0.0)
        };
        h /= 6.0;
        if h < 0.0 {
            h += 1.0;
        }
        [h, s, v]
    };
    if b > g && b > r {
        helper(4.0, b, r, g)
    } else if g > r {
        helper(2.0, g, b, r)
    } else {
        helper(0.0, r, g, b)
    }
}

/// UnityEngine.Color.HSVToRGB (hdr): no hue wrap and no clamp; a sector outside -1..=6 gives black.
pub(crate) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    if s == 0.0 {
        return [v, v, v];
    }
    if v == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let num = h * 6.0;
    let sector = num.floor();
    let f = num - sector;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match sector as i64 {
        0 | 6 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        5 | -1 => [v, p, q],
        _ => [0.0, 0.0, 0.0],
    }
}

mod parse;
#[cfg(test)]
mod tests;
use parse::{general_point, DefVisitor, ReadPoints};
