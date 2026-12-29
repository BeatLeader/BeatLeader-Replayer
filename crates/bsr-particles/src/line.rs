//! Unity's LineBuilder (TrailRenderer, LineRenderer): a polyline to a camera-facing strip with
//! mitred joints, caps and per-vertex color and uv, as UnityPlayer builds it on the CPU.

use glam::{Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};
use serde_json::Value;

use crate::curve::Curve;

/// LineAlignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    View,
    TransformZ,
}

/// LineTextureMode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextureMode {
    #[default]
    Stretch,
    Tile,
    DistributePerSegment,
    RepeatPerSegment,
    Static,
}

/// Gradient with its key times in Unity's 16-bit units.
#[derive(Clone, Debug)]
pub struct LineGradient {
    pub color: Vec<(f32, Vec3)>,
    pub alpha: Vec<(f32, f32)>,
    pub fixed: bool,
}

impl Default for LineGradient {
    fn default() -> Self {
        LineGradient {
            color: vec![(0.0, Vec3::ONE), (65535.0, Vec3::ONE)],
            alpha: vec![(0.0, 1.0), (65535.0, 1.0)],
            fixed: false,
        }
    }
}

impl LineGradient {
    /// The exporter's `{"c":[[t,r,g,b]..],"a":[[t,a]..],"mode"}`, times in 0..1.
    pub fn parse(v: &Value) -> Option<LineGradient> {
        let time =
            |x: Option<&Value>| (x.and_then(Value::as_f64).unwrap_or(0.0) * 65535.0).round() as f32;
        let f = |x: Option<&Value>| x.and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let color = v["c"]
            .as_array()?
            .iter()
            .filter_map(Value::as_array)
            .map(|k| {
                (
                    time(k.first()),
                    Vec3::new(f(k.get(1)), f(k.get(2)), f(k.get(3))),
                )
            })
            .collect();
        let alpha = v["a"]
            .as_array()?
            .iter()
            .filter_map(Value::as_array)
            .map(|k| (time(k.first()), f(k.get(1))))
            .collect();
        Some(LineGradient {
            color,
            alpha,
            fixed: v["mode"].as_i64() == Some(1),
        })
    }

    /// Gradient::EvaluateHDR; PerceptualBlend evaluates as Blend.
    pub fn eval(&self, t: f32) -> Vec4 {
        let x = t * 65535.0;
        let rgb =
            keys_eval(&self.color, x, self.fixed, |a, b, f| (b - a) * f + a).unwrap_or(Vec3::ONE);
        let a = keys_eval(&self.alpha, x, self.fixed, |a, b, f| f * (b - a) + a).unwrap_or(1.0);
        rgb.extend(a)
    }
}

fn keys_eval<T: Copy>(
    keys: &[(f32, T)],
    x: f32,
    fixed: bool,
    lerp: impl Fn(T, T, f32) -> T,
) -> Option<T> {
    if keys.len() < 2 {
        return None;
    }
    let x = x.max(keys[0].0).min(keys[keys.len() - 1].0);
    let start = if fixed { 0 } else { 1 };
    let k = (start..keys.len()).find(|&k| !(keys[k].0 < x))?;
    if fixed {
        return Some(keys[k].1);
    }
    let (a, b) = (keys[k - 1], keys[k]);
    let f = ((x - a.0) / (b.0 - a.0).max(1e-6)).min(1.0);
    Some(lerp(a.1, b.1, f))
}

/// LineParameters.
#[derive(Clone, Debug, Default)]
pub struct LineParams {
    pub width_multiplier: f32,
    pub width: Curve,
    pub color: LineGradient,
    pub corner_vertices: u32,
    pub cap_vertices: u32,
    pub alignment: Alignment,
    pub texture_mode: TextureMode,
    pub texture_scale: Vec2,
}

impl LineParams {
    /// The exporter's form of `m_Parameters`.
    pub fn parse(v: &Value) -> LineParams {
        let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d) as f32;
        let i = |k: &str| v[k].as_i64().unwrap_or(0);
        let scale = &v["textureScale"];
        LineParams {
            width_multiplier: f("widthMultiplier", 1.0),
            width: Curve::parse(&v["widthCurve"]).unwrap_or_default(),
            color: LineGradient::parse(&v["colorGradient"]).unwrap_or_default(),
            corner_vertices: i("numCornerVertices").clamp(0, 90) as u32,
            cap_vertices: i("numCapVertices").clamp(0, 90) as u32,
            alignment: if i("alignment") == 1 {
                Alignment::TransformZ
            } else {
                Alignment::View
            },
            texture_mode: match i("textureMode") {
                1 => TextureMode::Tile,
                2 => TextureMode::DistributePerSegment,
                3 => TextureMode::RepeatPerSegment,
                4 => TextureMode::Static,
                _ => TextureMode::Stretch,
            },
            texture_scale: Vec2::new(
                scale[0].as_f64().unwrap_or(1.0) as f32,
                scale[1].as_f64().unwrap_or(1.0) as f32,
            ),
        }
    }

    pub fn max_width(&self) -> f32 {
        self.width
            .keys
            .iter()
            .fold(0.0f32, |m, k| m.max(k.value as f32))
            * self.width_multiplier
    }

    fn width_at(&self, t: f32) -> f32 {
        self.width.eval(t as f64) as f32 * self.width_multiplier
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineVertex {
    pub position: Vec3,
    pub color: [u8; 4],
    pub uv: Vec2,
}

#[derive(Clone, Debug, Default)]
pub struct LineMesh {
    pub vertices: Vec<LineVertex>,
    pub indices: Vec<u32>,
}

/// The points in line space and the frame they are built in.
pub struct LineInput<'a> {
    /// World positions, head first.
    pub points: &'a [Vec3],
    /// Per-point width factors (a trail's emitting flags).
    pub widths: &'a [f32],
    /// World to line space: the camera's worldToCameraMatrix for View alignment.
    pub to_line: Mat4,
    pub from_line: Mat4,
    pub static_offset: f32,
    /// Vertex colors converted to linear (a linear-space project with applyActiveColorSpace).
    pub linear: bool,
}

/// The frame TransformZ alignment builds in: the transform's axes with Z negated.
pub fn transform_z_frame(world: Mat4) -> (Mat4, Mat4) {
    let from = Mat4::from_cols(world.x_axis, world.y_axis, -world.z_axis, world.w_axis);
    (from.inverse(), from)
}

#[derive(Default)]
struct Store {
    p: Vec<Vec4>,
    seg: Vec<f32>,
    ratio: Vec<f32>,
    side: Vec<Vec2>,
    joint: Vec<Vec2>,
    total: f32,
}

fn normalize2(v: Vec2) -> Vec2 {
    let l2 = v.dot(v);
    if l2 > 0.0 {
        v / l2.sqrt()
    } else {
        Vec2::ZERO
    }
}

fn clamp_slope(m: f32) -> f32 {
    // maxps keeps the bound for a NaN slope
    let m = if m > -1e5 { m } else { -1e5 };
    m.min(1e5)
}

fn joint(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    let d1 = 50.0 * (a - b).length_squared();
    let d2 = 50.0 * (a + b).length_squared();
    let k = (3.0 * t).max(1.0);
    let m1 = clamp_slope(a.x / -a.y);
    let c1 = a.y - m1 * a.x;
    let m2 = clamp_slope(-b.x / b.y);
    let c2 = b.y - m2 * b.x;
    let mut j = if (m1 - m2).abs() < 1e-5 {
        a
    } else {
        let x = (c2 - c1) / (m1 - m2);
        let y = m1 * x + c1;
        let f = d1.min(1.0).min(d2.min(1.0));
        a + (Vec2::new(x, y) - a) * f
    };
    let l2 = j.length_squared();
    if k * k < l2 {
        j = j / l2.sqrt() * k;
    }
    j
}

fn store(s: &mut Store, input: &LineInput, alignment: Alignment, max_width: f32) {
    let n = input.points.len();
    s.p.clear();
    s.p.extend(input.points.iter().map(|q| input.to_line * q.extend(1.0)));
    s.seg.clear();
    s.ratio.clear();
    s.side.clear();
    s.total = 0.0;
    let eps = if n > 2 { 1e-5 } else { 1e-30 };
    let mut last_valid: Option<Vec4> = None;
    for i in 0..n {
        let j = i.max(1);
        let mut d = s.p[j - 1] - s.p[j];
        let len = d.length();
        let seg = if i > 0 { len } else { 0.0 };
        s.seg.push(seg);
        s.total += seg;
        let ratio = len / (2.0 * max_width);
        s.ratio.push(ratio);
        if d.length_squared() < eps && j < n - 1 {
            d = s.p[j] - s.p[j + 1];
        }
        if d.length_squared() < eps {
            d = last_valid.unwrap_or(Vec4::X);
        } else {
            last_valid = Some(d);
        }
        let side = match alignment {
            Alignment::View => {
                let q = s.p[i];
                let m = |v: f32| v.abs().max(0.01).copysign(v);
                let (sx, sy, sz) = (m(q.x), m(q.y), m(q.z));
                let a = d.x * sz - d.z * sx;
                let b = d.z * sy - d.y * sz;
                normalize2(Vec2::new(b, a))
            }
            Alignment::TransformZ => normalize2(Vec2::new(d.y, -d.x)),
        };
        s.side.push(side);
        if i > 0 && len < 2.0 * max_width {
            let f = (ratio - 0.5).max(0.0) * 2.0;
            let avg = (s.side[i - 1] + s.side[i]) * 0.5;
            for k in [i - 1, i] {
                let v = avg + (s.side[k] - avg) * f;
                if v.length_squared() > 1e-30 {
                    s.side[k] = normalize2(v);
                }
            }
        }
    }
    s.joint.clear();
    if n != 2 {
        for i in 0..n.saturating_sub(2) {
            s.joint.push(joint(
                -s.side[i + 1],
                -s.side[i + 2],
                s.ratio[i].clamp(0.0, 1.0),
            ));
        }
    }
    s.total = s.total.max(1e-6);
}

fn gamma_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else if v < 1.0 {
        ((v + 0.055) / 1.055).powf(2.4)
    } else {
        v.powf(2.2)
    }
}

fn color_bytes(c: Vec4, linear: bool) -> [u8; 4] {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = [byte(c.x), byte(c.y), byte(c.z), byte(c.w)];
    if linear {
        for v in &mut out[..3] {
            *v = byte(gamma_to_linear(*v as f32 / 255.0));
        }
    }
    out
}

struct Builder<'a> {
    mesh: &'a mut LineMesh,
    from_line: Mat4,
}

impl Builder<'_> {
    fn vertex(&mut self, p: Vec3, color: [u8; 4], uv: Vec2) {
        let position = (self.from_line * p.extend(1.0)).xyz();
        self.mesh.vertices.push(LineVertex {
            position,
            color,
            uv,
        });
    }

    fn count(&self) -> u32 {
        self.mesh.vertices.len() as u32
    }

    /// An arc from the incoming segment's side to the outgoing one around the inner miter point.
    #[allow(clippy::too_many_arguments)]
    fn corner(
        &mut self,
        s: &Store,
        i: usize,
        hw: f32,
        corners: u32,
        u: f32,
        v: (f32, f32),
        color: [u8; 4],
    ) {
        use std::f32::consts::{PI, TAU};
        let p = s.p[i];
        let (a, b) = (s.side[i], s.side[i + 1]);
        let mut diff = b.y.atan2(b.x) - a.y.atan2(a.x);
        if diff < -PI {
            diff += TAU;
        }
        if diff > PI {
            diff -= TAU;
        }
        let step = (1.0 / corners as f32) * diff;
        let mut sign = if diff.is_sign_negative() { 1.0 } else { -1.0 };
        if p.z > 0.0 {
            sign = -sign;
        }
        let j = s.joint[i - 1];
        let m = Vec2::new(p.x + hw * j.x * sign, p.y + hw * j.y * sign);
        let reach = sign * 2.0 * hw;
        let outer_first = reach < 0.0;
        let vc = self.count();
        self.mesh.indices.extend_from_slice(&[vc - 2, vc - 1, vc]);
        let mut angle = 0.0f32;
        for k in 0..=corners {
            let (sin, cos) = angle.sin_cos();
            angle += step;
            let o = m + Vec2::new(a.x * cos - a.y * sin, a.x * sin + a.y * cos) * reach;
            let (first, second) = if outer_first { (o, m) } else { (m, o) };
            self.vertex(Vec3::new(first.x, first.y, p.z), color, Vec2::new(u, v.0));
            self.vertex(Vec3::new(second.x, second.y, p.z), color, Vec2::new(u, v.1));
            let vc = self.count();
            let fan = if outer_first && k > 0 { vc - 4 } else { vc - 3 };
            self.mesh.indices.extend_from_slice(&[fan, vc - 1, vc - 2]);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cap(
        &mut self,
        p: Vec4,
        side: Vec2,
        hw: f32,
        steps: u32,
        u: f32,
        v: (f32, f32),
        color: [u8; 4],
        flip: bool,
    ) {
        let flip = flip ^ (p.z > 0.0);
        let steps = steps + 1;
        let step = 1.0 / steps as f32;
        let astep = if flip {
            -std::f32::consts::PI * step
        } else {
            std::f32::consts::PI * step
        };
        let center = self.count();
        self.vertex(p.xyz(), color, Vec2::new(u, 0.5));
        let mut a = 0.0f32;
        for k in 0..=steps {
            let (sin, cos) = a.sin_cos();
            let rim = Vec2::new(cos * side.x - sin * side.y, sin * side.x + cos * side.y) * hw;
            let vv = k as f32 * step * (v.0 - v.1) + v.1;
            self.vertex(
                Vec3::new(p.x + rim.x, p.y + rim.y, p.z),
                color,
                Vec2::new(u, vv),
            );
            a += astep;
            let vc = self.count();
            if vc - center > 2 {
                let tri = if flip {
                    [center, vc - 2, vc - 1]
                } else {
                    [center, vc - 1, vc - 2]
                };
                self.mesh.indices.extend_from_slice(&tri);
            }
        }
    }
}

/// Builds the strip into `mesh` (cleared first).
pub fn build(params: &LineParams, input: &LineInput, mesh: &mut LineMesh) {
    mesh.vertices.clear();
    mesh.indices.clear();
    let n = input.points.len();
    if n < 2 {
        return;
    }
    let mut s = Store::default();
    store(&mut s, input, params.alignment, params.max_width());
    let per_segment = matches!(
        params.texture_mode,
        TextureMode::DistributePerSegment | TextureMode::RepeatPerSegment
    );
    let mul = match params.texture_mode {
        TextureMode::Tile => s.total,
        TextureMode::RepeatPerSegment => (n - 1) as f32,
        _ => 1.0,
    };
    let inv_total = 1.0 / s.total;
    let inv_segments = 1.0 / (n - 1) as f32;
    let sy = params.texture_scale.y;
    let v = (0.5 + 0.5 * sy, 0.5 - 0.5 * sy);
    let mut b = Builder {
        mesh,
        from_line: input.from_line,
    };
    let mut acc = 0.0f32;
    let mut static_acc = 0.0f32;
    for i in 0..n {
        let t_raw = if per_segment {
            i as f32 * inv_segments
        } else {
            acc += s.seg[i];
            acc * inv_total
        };
        if i > 0 {
            static_acc += (input.points[i] - input.points[i - 1]).length();
        }
        let t = t_raw.clamp(0.0, 1.0);
        let u_raw = if params.texture_mode == TextureMode::Static {
            static_acc - input.static_offset
        } else {
            t_raw
        };
        let u = u_raw * params.texture_scale.x * mul;
        let color = color_bytes(params.color.eval(t), input.linear);
        let hw = 0.5 * params.width_at(t) * input.widths[i];
        let p = s.p[i];
        if i > 0 && i < n - 1 && params.corner_vertices > 0 {
            b.corner(&s, i, hw, params.corner_vertices, u, v, color);
            continue;
        }
        let side = s.side[(i + 1).min(n - 1)];
        let (v1, v2) = if i > 0 && i < n - 1 {
            let j = s.joint[i - 1] * hw;
            (
                Vec3::new(p.x + j.x, p.y + j.y, p.z),
                Vec3::new(p.x - j.x, p.y - j.y, p.z),
            )
        } else {
            let o = side * hw;
            (
                Vec3::new(p.x - o.x, p.y - o.y, p.z),
                Vec3::new(p.x + o.x, p.y + o.y, p.z),
            )
        };
        if i == 0 && params.cap_vertices > 0 {
            b.cap(p, side, hw, params.cap_vertices, u, v, color, false);
        }
        b.vertex(v1, color, Vec2::new(u, v.0));
        b.vertex(v2, color, Vec2::new(u, v.1));
        if i > 0 {
            let vc = b.count();
            b.mesh
                .indices
                .extend_from_slice(&[vc - 4, vc - 3, vc - 2, vc - 3, vc - 1, vc - 2]);
        }
        if i == n - 1 && params.cap_vertices > 0 {
            b.cap(p, side, hw, params.cap_vertices, u, v, color, true);
        }
    }
}
