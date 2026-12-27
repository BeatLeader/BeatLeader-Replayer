use crate::rng::{channel, hash_random, GameStreams, GAME_STREAM_MAX};
use crate::vecmath::{normalize, quat_from_euler_deg, quat_rotate};
use serde_json::Value;

const DEG: f64 = std::f64::consts::PI / 180.0;

/// 0-3 sphere / hemisphere, 4 / 7-9 cone, 5 / 15 / 16 box, 10-12 circle / edge, 17 donut, 18 rect.
#[derive(Clone, Debug)]
pub struct Shape {
    pub kind: i64,
    pub radius: f64,
    pub radius_thickness: f64,
    pub arc_deg: f64,
    pub arc_mode: i64,
    pub arc_spread: f64,
    pub radius_mode: i64,
    pub radius_spread: f64,
    pub angle: f64,
    pub length: f64,
    pub donut_radius: f64,
    pub position: [f64; 3],
    pub rotation_q: Option<[f64; 4]>,
    pub scale: [f64; 3],
    pub box_thickness: [f64; 3],
    pub random_direction: f64,
    pub spherical_direction: f64,
    pub random_position: f64,
    pub align_to_direction: bool,
    pub mesh: Option<std::sync::Arc<ShapeMesh>>,
    pub placement: i64,
    pub normal_offset: f64,
}

#[derive(Debug)]
pub struct ShapeMesh {
    pub positions: Vec<[f64; 3]>,
    pub normals: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Triangle / Edge placement pick a triangle in proportion to its area.
    cumulative_area: Vec<f64>,
}

impl ShapeMesh {
    pub fn parse(m: &Value) -> Option<ShapeMesh> {
        let flat = |k: &str| -> Vec<f64> {
            m[k].as_array()
                .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
                .unwrap_or_default()
        };
        let indices: Vec<u32> = m["t"]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_u64().unwrap_or(0) as u32).collect())
            .unwrap_or_default();
        let positions: Vec<[f64; 3]> = flat("v").as_chunks::<3>().0.to_vec();
        if positions.is_empty() {
            return None;
        }
        let normals: Vec<[f64; 3]> = flat("n").as_chunks::<3>().0.to_vec();
        let triangles: Vec<[u32; 3]> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|c| c.iter().all(|&i| (i as usize) < positions.len()))
            .copied()
            .collect();
        let mut area = 0.0;
        let cumulative_area = triangles
            .iter()
            .map(|tr| {
                let [a, b, c] = tr.map(|i| positions[i as usize]);
                let (u, w) = (
                    [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                    [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
                );
                let x = [
                    u[1] * w[2] - u[2] * w[1],
                    u[2] * w[0] - u[0] * w[2],
                    u[0] * w[1] - u[1] * w[0],
                ];
                area += 0.5 * (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
                area
            })
            .collect();
        Some(ShapeMesh {
            positions,
            normals,
            triangles,
            cumulative_area,
        })
    }

    fn normal(&self, i: u32) -> [f64; 3] {
        self.normals
            .get(i as usize)
            .copied()
            .unwrap_or([0.0, 0.0, 1.0])
    }

    fn triangle(&self, u: f64) -> Option<[u32; 3]> {
        let total = *self.cumulative_area.last()?;
        let i = self
            .cumulative_area
            .partition_point(|&a| a < u * total)
            .min(self.triangles.len() - 1);
        Some(self.triangles[i])
    }
}

fn v3(v: &Value, d: [f64; 3]) -> [f64; 3] {
    match v.as_array() {
        Some(a) => [0, 1, 2].map(|i| a.get(i).and_then(Value::as_f64).unwrap_or(d[i])),
        None => d,
    }
}

impl Shape {
    pub fn parse(s: &Value) -> Option<Shape> {
        if !s.is_object() {
            return None;
        }
        let f = |k: &str, d: f64| s[k].as_f64().unwrap_or(d);
        let rot = v3(&s["m_Rotation"], [0.0; 3]);
        Some(Shape {
            kind: s["type"].as_i64().unwrap_or(0),
            radius: s["radius"]["value"].as_f64().unwrap_or(0.0),
            radius_thickness: s["radiusThickness"].as_f64().unwrap_or(1.0),
            arc_deg: s["arc"]["value"].as_f64().unwrap_or(360.0),
            arc_mode: s["arc"]["mode"].as_i64().unwrap_or(0),
            arc_spread: s["arc"]["spread"].as_f64().unwrap_or(0.0),
            radius_mode: s["radius"]["mode"].as_i64().unwrap_or(0),
            radius_spread: s["radius"]["spread"].as_f64().unwrap_or(0.0),
            angle: f("angle", 0.0),
            length: f("length", 0.0),
            donut_radius: f("donutRadius", 0.0),
            position: v3(&s["m_Position"], [0.0; 3]),
            rotation_q: (rot[0] != 0.0 || rot[1] != 0.0 || rot[2] != 0.0)
                .then(|| quat_from_euler_deg(rot)),
            scale: v3(&s["m_Scale"], [1.0; 3]),
            box_thickness: v3(&s["boxThickness"], [0.0; 3]),
            random_direction: f("randomDirectionAmount", 0.0),
            spherical_direction: f("sphericalDirectionAmount", 0.0),
            random_position: f("randomPositionAmount", 0.0),
            align_to_direction: s["alignToDirection"].as_bool().unwrap_or(false),
            mesh: ShapeMesh::parse(&s["mesh"]).map(std::sync::Arc::new),
            placement: s["placementMode"].as_i64().unwrap_or(0),
            normal_offset: f("m_MeshNormalOffset", 0.0),
        })
    }

    /// BurstSpread on the arc, or on an edge's radius.
    pub fn burst_spread(&self) -> bool {
        match self.kind {
            12 => self.radius_mode == BURST_SPREAD,
            0..=4 | 7..=11 | 17 => self.arc_mode == BURST_SPREAD,
            _ => false,
        }
    }

    fn arc_angle(&self, u: f64, slot: Option<BatchSlot>) -> f64 {
        let burst = slot
            .filter(|_| self.arc_mode == BURST_SPREAD)
            .map(|s| s.fraction(self.arc_deg == 360.0));
        multi_mode_value(self.arc_deg * DEG, self.arc_spread, u, burst)
    }

    /// From −radius to +radius.
    fn edge_offset(&self, u: f64, slot: Option<BatchSlot>) -> f64 {
        let burst = slot
            .filter(|_| self.radius_mode == BURST_SPREAD)
            .map(|s| s.fraction(false));
        2.0 * multi_mode_value(self.radius, self.radius_spread, u, burst) - self.radius
    }
}

const BURST_SPREAD: i64 = 3;

/// Particle `index` of the `count` one StartModules call emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchSlot {
    pub index: u64,
    pub count: u64,
}

impl BatchSlot {
    /// The step is 1 / count round a full circle, else 1 / max(count − 1, 1).
    fn fraction(self, full_circle: bool) -> f64 {
        let steps = if full_circle {
            self.count
        } else {
            self.count.saturating_sub(1)
        };
        self.index as f64 / steps.max(1) as f64
    }
}

/// A random draw over `range`, or BurstSpread's fraction of it; a spread snaps both to its
/// multiples.
fn multi_mode_value(range: f64, spread: f64, u: f64, burst: Option<f64>) -> f64 {
    let step = spread * range;
    let v = match burst {
        Some(fraction) => fraction * range,
        None if step > 0.0 => u * (range / step).ceil() * step,
        None => return u * range,
    };
    if step > 0.0 {
        (v / step).floor() * step
    } else {
        v
    }
}

/// The ShapeModule's Start* draws of block `b`, then EmitterStoreData's; 0: not identified.
pub fn game_shape_draws(
    sh: Option<&Shape>,
    g: &GameStreams,
    seed: u32,
    b: i64,
    out: &mut [f64; 7],
) -> usize {
    let Some(sh) = sh else { return 0 };
    let burst = sh.burst_spread();
    if b < 0 || sh.spherical_direction != 0.0 || !(sh.arc_mode == 0 || burst) {
        return 0;
    }
    // BurstSpread takes no draw for the arc
    let arc_draw = usize::from(!burst);
    let n = match sh.kind {
        0 | 2 => 2 + arc_draw,
        5 => 3,
        10 => 1 + arc_draw,
        18 => 2,
        4 => 1 + arc_draw,
        8 => 2 + arc_draw,
        17 => 2 + arc_draw,
        16 => 7,
        _ => return 0,
    };
    let n_dir = if sh.random_direction != 0.0 { 2 } else { 0 };
    let n_pos = if sh.random_position != 0.0 { 2 } else { 0 };
    let per = n + n_dir + n_pos;
    if per as i64 * b + per as i64 > GAME_STREAM_MAX as i64 {
        return 0;
    }
    let i0 = per as i64 * b;
    let drawn: [f64; 3] = std::array::from_fn(|i| {
        if i < n {
            g.draw(seed, i0 + i as i64)
        } else {
            0.0
        }
    });
    // the arc's draw first, absent under BurstSpread
    let (arc, rest) = if burst {
        (0.0, [drawn[0], drawn[1]])
    } else {
        (drawn[0], [drawn[1], drawn[2]])
    };
    match sh.kind {
        0 | 2 => {
            out[0] = if sh.kind == 2 {
                (1.0 + rest[0]) / 2.0
            } else {
                rest[0]
            };
            out[1] = arc;
            out[2] = 1.0 - rest[1];
        }
        4 => {
            out[0] = arc;
            out[1] = 1.0 - rest[0];
            out[2] = 0.0;
        }
        // StartConeVolume: the arc, the radius as StartCone's, then the length
        8 => {
            out[0] = arc;
            out[1] = 1.0 - rest[0];
            out[2] = rest[1];
        }
        10 | 17 => {
            out[0] = arc;
            out[1] = rest[0];
            out[2] = rest[1];
        }
        // StartBoxEdge: RangedRandom(0, 3) keeps one axis free, the others on a face; a draw per axis scales by 1 - thickness
        16 => {
            let free = g.raw(seed, i0 + 3).unwrap_or(0) % 3;
            for a in 0..3 {
                let v = if a as u32 == free {
                    drawn[a]
                } else if drawn[a] >= 0.5 {
                    1.0
                } else {
                    0.0
                };
                out[a] = v * (1.0 - sh.box_thickness[a] * g.draw(seed, i0 + 4 + a as i64));
            }
        }
        _ => {
            out[..3].copy_from_slice(&drawn);
        }
    }
    let n = n as i64;
    out[3] = if n_dir > 0 {
        g.draw(seed, i0 + n)
    } else {
        -1.0
    };
    out[4] = if n_dir > 0 {
        g.draw(seed, i0 + n + 1)
    } else {
        -1.0
    };
    out[5] = if n_pos > 0 {
        g.draw(seed, i0 + n + n_dir as i64)
    } else {
        -1.0
    };
    out[6] = if n_pos > 0 {
        g.draw(seed, i0 + n + n_dir as i64 + 1)
    } else {
        -1.0
    };
    per
}

/// The player's polynomial log2 / exp2 cube root (up to 0.55 % high between powers of 8).
pub fn player_cbrt(x: f64) -> f64 {
    let bits = (x as f32).to_bits() as i32;
    let t = f32::from_bits(((bits & 0x807f_ffffu32 as i32) | 0x3f80_0000) as u32) as f64 - 1.0;
    let log2 = ((bits >> 23) - 127) as f64
        + 1.437_907_099_723_816 * t
        + t * t * (0.194_381_132_721_900_94 * t - 0.632_288_217_544_555_7);
    let y = (log2 * 0.333_333_343_267_440_8).max(-127.0);
    let fl = y.floor();
    let f = y - fl;
    (1.0 + 0.682_270_109_653_472_9 * f + 0.317_729_920_148_849_5 * f * f) * 2f64.powf(fl)
}

/// False for unsupported shapes (a mesh without data, a sprite).
pub fn sample(
    sh: Option<&Shape>,
    seed: u32,
    k: u64,
    pos: &mut [f64; 3],
    dir: &mut [f64; 3],
    g: Option<&[f64; 7]>,
    slot: Option<BatchSlot>,
) -> bool {
    let Some(sh) = sh else {
        *pos = [0.0; 3];
        *dir = [0.0, 0.0, 1.0];
        return true;
    };
    let r0 = g.map_or_else(|| hash_random(seed, k, channel::SHAPE0), |g| g[0]);
    let r1 = g.map_or_else(|| hash_random(seed, k, channel::SHAPE1), |g| g[1]);
    let r2 = g.map_or_else(|| hash_random(seed, k, channel::SHAPE2), |g| g[2]);
    let r3 = hash_random(seed, k, channel::SHAPE3);
    let rr0 = sh.radius;
    let th = sh.radius_thickness;
    let shell = |u: f64| player_cbrt((1.0 - th).powf(3.0) + (1.0 - (1.0 - th).powf(3.0)) * u);
    let disc = |u: f64| ((1.0 - th) * (1.0 - th) + (1.0 - (1.0 - th) * (1.0 - th)) * u).sqrt();
    // StartCone: the inner fraction neither squared (as StartCircle's) nor ever 0
    let cone_inner = (1.0 - th).max(0.001);
    let cone_disc = |u: f64| (cone_inner + (1.0 - cone_inner) * u).sqrt();
    let random_dir = |i: usize, chn: u32| g.map_or_else(|| hash_random(seed, k, chn), |g| g[i]);
    match sh.kind {
        0..=3 => {
            let zz = 2.0 * r0 - 1.0;
            let ph = sh.arc_angle(r1, slot);
            let s = (1.0 - zz * zz).max(0.0).sqrt();
            dir[0] = s * ph.cos();
            dir[1] = s * ph.sin();
            dir[2] = if sh.kind >= 2 { zz.abs() } else { zz };
            let rr = rr0
                * if sh.kind == 1 || sh.kind == 3 {
                    1.0
                } else {
                    shell(r2)
                };
            *pos = [dir[0] * rr, dir[1] * rr, dir[2] * rr];
        }
        4 | 7 | 8 | 9 => {
            let a = sh.arc_angle(r0, slot);
            let rho = if sh.kind == 7 || sh.kind == 9 {
                1.0
            } else {
                cone_disc(r1)
            };
            let (bx, by) = (a.cos() * rho, a.sin() * rho);
            let (mut dx, mut dy) = (bx, by);
            // StartCone leans its direction toward a random point of the base disc instead
            if sh.random_direction != 0.0 && sh.kind <= 7 {
                let b = 2.0 * std::f64::consts::PI * random_dir(3, channel::RAND_DIR1);
                let u = random_dir(4, channel::RAND_DIR0);
                let r = (0.001 * u + (1.0 - u)).sqrt();
                dx += (b.cos() * r - bx) * sh.random_direction;
                dy += (b.sin() * r - by) * sh.random_direction;
            }
            let t = (sh.angle * DEG).clamp(0.0, 89.9 * DEG).tan();
            *dir = [dx * t, dy * t, 1.0];
            normalize(dir);
            *pos = [bx * rr0, by * rr0, 0.0];
            // StartConeVolume: the length runs along the direction, not the cone's axis
            if sh.kind >= 8 {
                let len = sh.length * r2;
                for c in 0..3 {
                    pos[c] += dir[c] * len;
                }
            }
        }
        5 => {
            *pos = [r0 - 0.5, r1 - 0.5, r2 - 0.5];
            *dir = [0.0, 0.0, 1.0];
        }
        16 if g.is_some() => {
            *pos = [r0 - 0.5, r1 - 0.5, r2 - 0.5];
            *dir = [0.0, 0.0, 1.0];
        }
        15 | 16 => {
            // BoxShell / BoxEdge: boxThickness ignored
            let mut p = [r0 - 0.5, r1 - 0.5, r2 - 0.5];
            let ax = ((r3 * 3.0).floor() as usize) % 3;
            p[ax] = if hash_random(seed, k, channel::SHAPE4) < 0.5 {
                -0.5
            } else {
                0.5
            };
            if sh.kind == 16 {
                let ax2 = (ax + 1 + if r3 * 6.0 >= 3.0 { 1 } else { 0 }) % 3;
                p[ax2] = if (r3 * 12.0) % 1.0 < 0.5 { -0.5 } else { 0.5 };
            }
            *pos = p;
            *dir = [0.0, 0.0, 1.0];
        }
        10 | 11 => {
            let a = sh.arc_angle(r0, slot);
            let rho = if sh.kind == 11 { 1.0 } else { disc(r1) };
            *dir = [a.cos(), a.sin(), 0.0];
            *pos = [dir[0] * rho * rr0, dir[1] * rho * rr0, 0.0];
        }
        12 => {
            *pos = [sh.edge_offset(r0, slot), 0.0, 0.0];
            *dir = [0.0, 1.0, 0.0];
        }
        17 => {
            let a = sh.arc_angle(r0, slot);
            let b = 2.0 * std::f64::consts::PI * r1;
            // StartDonut: the tube radius linear in the draw, from max(1 - thickness, 0.001)
            let inner = (1.0 - th).max(0.001);
            let dr = sh.donut_radius * (inner + (1.0 - inner) * r2);
            let (cx, cy) = (a.cos(), a.sin());
            *pos = [
                cx * (rr0 + dr * b.cos()),
                cy * (rr0 + dr * b.cos()),
                dr * b.sin(),
            ];
            *dir = [cx * b.cos(), cy * b.cos(), b.sin()];
        }
        18 => {
            *pos = [r0 - 0.5, r1 - 0.5, 0.0];
            *dir = [0.0, 0.0, 1.0];
        }
        // mesh shapes: the spawn order modes are not modelled
        6 | 13 | 14 if sh.mesh.is_some() => {
            let m = sh.mesh.as_ref().unwrap();
            match (sh.placement, m.triangle(r0)) {
                (2, Some(t)) => {
                    let a = r1.sqrt();
                    let w = [1.0 - a, a * (1.0 - r2), a * r2];
                    let (p, n) = (t.map(|i| m.positions[i as usize]), t.map(|i| m.normal(i)));
                    *pos = [0, 1, 2].map(|c| w[0] * p[0][c] + w[1] * p[1][c] + w[2] * p[2][c]);
                    *dir = [0, 1, 2].map(|c| w[0] * n[0][c] + w[1] * n[1][c] + w[2] * n[2][c]);
                }
                (1, Some(t)) => {
                    let e = ((r2 * 3.0).floor() as usize).min(2);
                    let (i, j) = (t[e], t[(e + 1) % 3]);
                    let (p, q) = (m.positions[i as usize], m.positions[j as usize]);
                    let (n0, n1) = (m.normal(i), m.normal(j));
                    *pos = [0, 1, 2].map(|c| p[c] + (q[c] - p[c]) * r1);
                    *dir = [0, 1, 2].map(|c| n0[c] + (n1[c] - n0[c]) * r1);
                }
                _ => {
                    let i = ((r0 * m.positions.len() as f64).floor() as usize)
                        .min(m.positions.len() - 1);
                    *pos = m.positions[i];
                    *dir = m.normal(i as u32);
                }
            }
            normalize(dir);
            for c in 0..3 {
                pos[c] += dir[c] * sh.normal_offset;
            }
        }
        _ => return false,
    }
    // EmitterStoreData: the blends on the unit shape, then its transform, scale on the direction
    // too
    normalize_or_forward(dir);
    if sh.random_direction != 0.0 && !matches!(sh.kind, 4 | 7) {
        let zz = 2.0 * random_dir(4, channel::RAND_DIR0) - 1.0;
        let ph = 2.0 * std::f64::consts::PI * random_dir(3, channel::RAND_DIR1);
        let s = (1.0 - zz * zz).max(0.0).sqrt();
        let f = sh.random_direction;
        dir[0] += (s * ph.cos() - dir[0]) * f;
        dir[1] += (s * ph.sin() - dir[1]) * f;
        dir[2] += (zz - dir[2]) * f;
    }
    if sh.spherical_direction != 0.0 {
        let mut l = (pos[0] * pos[0] + pos[1] * pos[1] + pos[2] * pos[2]).sqrt();
        if l == 0.0 {
            l = 1.0;
        }
        let f = sh.spherical_direction;
        for i in 0..3 {
            dir[i] += (pos[i] / l - dir[i]) * f;
        }
    }
    if sh.random_position != 0.0 {
        let f = sh.random_position;
        if let Some(g) = g {
            let zz = 2.0 * g[6] - 1.0;
            let ph = 2.0 * std::f64::consts::PI * g[5];
            let s = (1.0 - zz * zz).max(0.0).sqrt();
            pos[0] += s * ph.cos() * f;
            pos[1] += s * ph.sin() * f;
            pos[2] += zz * f;
        } else {
            pos[0] += (hash_random(seed, k, channel::RAND_POS0) * 2.0 - 1.0) * f;
            pos[1] += (hash_random(seed, k, channel::RAND_POS1) * 2.0 - 1.0) * f;
            pos[2] += (hash_random(seed, k, channel::RAND_POS2) * 2.0 - 1.0) * f;
        }
    }
    for i in 0..3 {
        pos[i] *= sh.scale[i];
        dir[i] *= sh.scale[i];
    }
    let kept = normalize_or_forward(dir);
    if let Some(q) = &sh.rotation_q {
        quat_rotate(q, pos);
        if kept {
            quat_rotate(q, dir);
        }
    }
    for i in 0..3 {
        pos[i] += sh.position[i];
    }
    true
}

/// EmitterStoreData: squared length 1e-30 or less is +z; the second one runs after the shape's rotation
fn normalize_or_forward(v: &mut [f64; 3]) -> bool {
    let l2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if l2 > 1e-30 {
        let l = l2.sqrt();
        v.iter_mut().for_each(|c| *c /= l);
        true
    } else {
        *v = [0.0, 0.0, 1.0];
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mesh_shape_points() {
        let mesh = json!({"v": [0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 10.0, 10.0, 10.0], "n": [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0], "t": [0, 1, 2]});
        let sh = Shape::parse(&json!({"type": 6, "placementMode": 0, "m_MeshNormalOffset": 0.5, "m_Scale": [2.0, 2.0, 2.0], "mesh": mesh})).unwrap();
        let verts = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 2.0, 0.0],
            [10.0, 10.0, 10.0],
        ];
        for k in 0..40u64 {
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 5, k, &mut p, &mut d, None, None));
            // a vertex + 0.5 along its normal, all scaled by 2
            assert!(
                verts.iter().any(|v| {
                    let n = if v[0] == 10.0 {
                        [1.0, 0.0, 0.0]
                    } else {
                        [0.0, 0.0, 1.0]
                    };
                    (0..3).all(|c| (p[c] - 2.0 * (v[c] + 0.5 * n[c])).abs() < 1e-9)
                }),
                "{p:?}"
            );
        }
        let tri = Shape::parse(&json!({"type": 6, "placementMode": 2, "mesh": mesh})).unwrap();
        for k in 0..40u64 {
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&tri), 5, k, &mut p, &mut d, None, None));
            assert!(
                p[0] >= -1e-9 && p[1] >= -1e-9 && p[0] + p[1] <= 2.0 + 1e-9 && p[2].abs() < 1e-9,
                "{p:?}"
            );
            assert!((d[2] - 1.0).abs() < 1e-9);
        }
        // no mesh in the tag: unsupported
        assert!(!sample(
            Some(&Shape::parse(&json!({"type": 6})).unwrap()),
            5,
            0,
            &mut [0.0; 3],
            &mut [0.0; 3],
            None,
            None
        ));
    }

    #[test]
    fn donut_draws_are_arc_tube_angle_then_linear_thickness() {
        let sh = Shape::parse(&json!({"type": 17, "radius": {"value": 75.0}, "donutRadius": 15.0, "radiusThickness": 0.5, "arc": {"value": 360.0}})).unwrap();
        let draws = [0.25, 0.5, 0.5, -1.0, -1.0, -1.0, -1.0];
        let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
        assert!(sample(Some(&sh), 5, 0, &mut p, &mut d, Some(&draws), None));
        let tube = 15.0 * (0.5 + 0.5 * 0.5);
        assert!(
            p[0].abs() < 1e-9 && (p[1] - (75.0 - tube)).abs() < 1e-9 && p[2].abs() < 1e-9,
            "{p:?}"
        );
        assert!((d[1] + 1.0).abs() < 1e-9, "{d:?}");
        let streams = GameStreams::default();
        let mut out = [0.0; 7];
        assert_eq!(game_shape_draws(Some(&sh), &streams, 7, 2, &mut out), 3);
        assert_eq!(out[..3], [6, 7, 8].map(|i| streams.draw(7, i)));
    }

    #[test]
    fn cone_volume_length_runs_along_the_direction() {
        let sh = Shape::parse(&json!({"type": 8, "radius": {"value": 0.0}, "angle": 85.0, "length": 5.0, "arc": {"value": 360.0}})).unwrap();
        for k in 0..64u64 {
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 5, k, &mut p, &mut d, None, None));
            let along = p[0] * d[0] + p[1] * d[1] + p[2] * d[2];
            let reach = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            assert!(
                reach <= 5.0 + 1e-9 && (along - reach).abs() < 1e-9,
                "{p:?} {d:?}"
            );
        }
    }

    #[test]
    fn a_direction_the_scale_flattens_points_along_z() {
        let sh = Shape::parse(
            &json!({"type": 18, "m_Scale": [17.0, 4.0, 0.0], "m_Rotation": [0.0, 90.0, 0.0]}),
        )
        .unwrap();
        for k in 0..16u64 {
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 5, k, &mut p, &mut d, None, None));
            assert_eq!(d, [0.0, 0.0, 1.0]);
            assert!(
                p[0].abs() < 1e-9 && p[1].abs() <= 2.0 && p[2].abs() <= 8.5,
                "{p:?}"
            );
        }
        let edge = Shape::parse(
            &json!({"type": 16, "m_Scale": [3.0, 3.0, 0.0], "m_Rotation": [90.0, 0.0, 0.0]}),
        )
        .unwrap();
        let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
        assert!(sample(Some(&edge), 5, 3, &mut p, &mut d, None, None));
        assert_eq!(d, [0.0, 0.0, 1.0]);
        let tilted = Shape::parse(
            &json!({"type": 5, "m_Scale": [1.0, 1.0, 2.0], "m_Rotation": [90.0, 0.0, 0.0]}),
        )
        .unwrap();
        assert!(sample(Some(&tilted), 5, 3, &mut p, &mut d, None, None));
        assert!((d[1] + 1.0).abs() < 1e-9, "{d:?}");
    }

    #[test]
    fn edge_cone_draws_match_the_game() {
        let sh = Shape::parse(&json!({"type": 4, "radius": {"value": 50.2}, "radiusThickness": 0.0, "arc": {"value": 360.0}, "randomPositionAmount": 8.8})).unwrap();
        let streams = GameStreams::default();
        let seed = 4_128_673_998u32;
        for (lane, block, game) in [
            (0, 0, [-1.05638, -52.09763, 8.52980]),
            (1, 0, [18.68940, -50.63076, -2.95664]),
            (0, 1, [43.84754, 19.19475, 8.09198]),
        ] {
            let mut draws = [0.0; 7];
            let lane_seed = seed.wrapping_add(367 * lane);
            assert_eq!(
                game_shape_draws(Some(&sh), &streams, lane_seed, block, &mut draws),
                4
            );
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 0, 0, &mut p, &mut d, Some(&draws), None));
            assert!(
                (0..3).all(|c| (p[c] - game[c]).abs() < 2e-3),
                "{p:?} vs {game:?}"
            );
        }
    }

    #[test]
    fn cone_volume_draws_match_the_game() {
        let sh = Shape::parse(&json!({"type": 8, "radius": {"value": 0.0001}, "radiusThickness": 1.0, "angle": 0.0, "length": 0.2, "arc": {"value": 360.0}})).unwrap();
        let streams = GameStreams::default();
        let seed = 3_822_297_342u32;
        for (lane, game) in [
            (0, [2e-5, 2e-5, 0.07965]),
            (1, [4e-5, -1e-5, 0.03448]),
            (2, [-2e-5, -8e-5, 0.16918]),
        ] {
            let mut draws = [0.0; 7];
            let lane_seed = seed.wrapping_add(367 * lane);
            assert_eq!(
                game_shape_draws(Some(&sh), &streams, lane_seed, 0, &mut draws),
                3
            );
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 0, 0, &mut p, &mut d, Some(&draws), None));
            assert!(
                (0..3).all(|c| (p[c] - game[c]).abs() < 1e-5),
                "{p:?} vs {game:?}"
            );
        }
    }

    #[test]
    fn box_edge_draws_match_the_game() {
        let sh = Shape::parse(&json!({"type": 16, "m_Scale": [5.0, 5.0, 0.1]})).unwrap();
        let streams = GameStreams::default();
        let seed = 3_243_567_086u32;
        for (lane, block, game) in [
            (0, 24, [-2.5, -2.5, 0.012241]),
            (0, 23, [2.5, 0.533005, 0.05]),
            (1, 5, [-0.452295, 2.5, -0.05]),
        ] {
            let mut draws = [0.0; 7];
            let lane_seed = seed.wrapping_add(367 * lane);
            assert_eq!(
                game_shape_draws(Some(&sh), &streams, lane_seed, block, &mut draws),
                7
            );
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 0, 0, &mut p, &mut d, Some(&draws), None));
            assert!(
                (0..3).all(|c| (p[c] - game[c]).abs() < 1e-5),
                "{p:?} vs {game:?}"
            );
        }
    }

    #[test]
    fn partial_arc_cone_draws_match_the_game() {
        let sh = Shape::parse(&json!({"type": 4, "radius": {"value": 2.7}, "radiusThickness": 0.0, "angle": 33.299999, "arc": {"value": 359.579987}})).unwrap();
        let streams = GameStreams::default();
        let seed = 283_243_160u32;
        for (block, game) in [
            (0, [1.6231f64, 0.06948]),
            (1, [-1.12525, 1.17179]),
            (2, [-0.00303, 1.62458]),
        ] {
            let mut draws = [0.0; 7];
            assert_eq!(
                game_shape_draws(Some(&sh), &streams, seed, block, &mut draws),
                2
            );
            let (mut p, mut d) = ([0.0; 3], [0.0; 3]);
            assert!(sample(Some(&sh), 0, 0, &mut p, &mut d, Some(&draws), None));
            let l = game[0].hypot(game[1]);
            assert!(
                (0..2).all(|c| (p[c] / 2.7 - game[c] / l).abs() < 1e-4),
                "{p:?} vs {game:?}"
            );
        }
    }
}
