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
    pub angle: f64,
    pub length: f64,
    pub donut_radius: f64,
    pub position: [f64; 3],
    pub rotation_q: Option<[f64; 4]>,
    pub scale: [f64; 3],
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
            angle: f("angle", 0.0),
            length: f("length", 0.0),
            donut_radius: f("donutRadius", 0.0),
            position: v3(&s["m_Position"], [0.0; 3]),
            rotation_q: (rot[0] != 0.0 || rot[1] != 0.0 || rot[2] != 0.0)
                .then(|| quat_from_euler_deg(rot)),
            scale: v3(&s["m_Scale"], [1.0; 3]),
            random_direction: f("randomDirectionAmount", 0.0),
            spherical_direction: f("sphericalDirectionAmount", 0.0),
            random_position: f("randomPositionAmount", 0.0),
            align_to_direction: s["alignToDirection"].as_bool().unwrap_or(false),
            mesh: ShapeMesh::parse(&s["mesh"]).map(std::sync::Arc::new),
            placement: s["placementMode"].as_i64().unwrap_or(0),
            normal_offset: f("m_MeshNormalOffset", 0.0),
        })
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
    if b < 0 || sh.spherical_direction != 0.0 || sh.arc_mode != 0 {
        return 0;
    }
    let arc360 = (sh.arc_deg - 360.0).abs() < 1e-3;
    let n = match sh.kind {
        0 | 2 | 5 => 3,
        10 | 18 => 2,
        4 if sh.radius_thickness == 1.0 && arc360 => 2,
        _ => return 0,
    };
    let n_dir = if sh.random_direction != 0.0 { 2 } else { 0 };
    let n_pos = if sh.random_position != 0.0 { 2 } else { 0 };
    let per = n + n_dir + n_pos;
    if per as i64 * b + per as i64 > GAME_STREAM_MAX as i64 {
        return 0;
    }
    let i0 = per as i64 * b;
    let u0 = g.draw(seed, i0);
    let u1 = g.draw(seed, i0 + 1);
    let u2 = if n == 3 { g.draw(seed, i0 + 2) } else { 0.0 };
    match sh.kind {
        0 => {
            out[0] = u1;
            out[1] = (u0 * sh.arc_deg) / 360.0;
            out[2] = 1.0 - u2;
        }
        2 => {
            out[0] = (1.0 + u1) / 2.0;
            out[1] = (u0 * sh.arc_deg) / 360.0;
            out[2] = 1.0 - u2;
        }
        4 => {
            out[0] = u0;
            out[1] = 1.0 - u1;
            out[2] = 0.0;
        }
        _ => {
            out[0] = u0;
            out[1] = u1;
            out[2] = u2;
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
    let arc = sh.arc_deg * DEG;
    match sh.kind {
        0..=3 => {
            let zz = 2.0 * r0 - 1.0;
            let ph = 2.0 * std::f64::consts::PI * r1;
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
            let a = arc * r0;
            let rho = if sh.kind == 7 || sh.kind == 9 {
                1.0
            } else {
                disc(r1)
            };
            let (bx, by) = (a.cos() * rho, a.sin() * rho);
            let t = (sh.angle * DEG).clamp(0.0, 89.9 * DEG).tan();
            *dir = [bx * t, by * t, 1.0];
            normalize(dir);
            *pos = [bx * rr0, by * rr0, 0.0];
            if sh.kind >= 8 {
                let len = sh.length * r2;
                pos[0] += (dir[0] / dir[2]) * len;
                pos[1] += (dir[1] / dir[2]) * len;
                pos[2] += len;
            }
        }
        5 => {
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
            let a = arc * r0;
            let rho = if sh.kind == 11 { 1.0 } else { disc(r1) };
            *dir = [a.cos(), a.sin(), 0.0];
            *pos = [dir[0] * rho * rr0, dir[1] * rho * rr0, 0.0];
        }
        12 => {
            *pos = [(r0 * 2.0 - 1.0) * rr0, 0.0, 0.0];
            *dir = [0.0, 1.0, 0.0];
        }
        17 => {
            let a = arc * r0;
            let b = 2.0 * std::f64::consts::PI * r1;
            let dr = sh.donut_radius * disc(r2);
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
    normalize(dir);
    if sh.random_direction != 0.0 {
        let zz = 2.0 * g.map_or_else(|| hash_random(seed, k, channel::RAND_DIR0), |g| g[4]) - 1.0;
        let ph = 2.0
            * std::f64::consts::PI
            * g.map_or_else(|| hash_random(seed, k, channel::RAND_DIR1), |g| g[3]);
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
    normalize(dir);
    if let Some(q) = &sh.rotation_q {
        quat_rotate(q, pos);
        quat_rotate(q, dir);
    }
    for i in 0..3 {
        pos[i] += sh.position[i];
    }
    true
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
            assert!(sample(Some(&sh), 5, k, &mut p, &mut d, None));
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
            assert!(sample(Some(&tri), 5, k, &mut p, &mut d, None));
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
            None
        ));
    }
}
