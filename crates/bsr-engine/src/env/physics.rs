//! Physics.Raycast as the tube lights' effects see it: a ray starting inside a collider reports no
//! hit for it; mesh colliders are hit on their front faces only (PhysX without eMESH_BOTH_SIDES); a
//! sphere's radius x the largest |lossy scale| component, a capsule's radius x the larger off-axis
//! one and its height x the axis one.

use glam::{Mat4, Vec3};
use serde_json::Value;

/// A RaycastHit.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub distance: f32,
    pub normal: Vec3,
    pub collider: u32,
}

enum Shape {
    /// Local bounds.
    Box { min: Vec3, max: Vec3 },
    /// An index into `Colliders::meshes`.
    Mesh(u32),
    /// SphereCollider (`axis` None) / CapsuleCollider.
    Round {
        center: Vec3,
        radius: f32,
        height: f32,
        axis: Option<usize>,
    },
}

pub struct Collider {
    pub instance: u32,
    pub pos: u32,
    pub layer: u32,
    shape: Shape,
    /// The ColliderEventEffect registered for it (EnvironmentCollisionRepository): its _value.
    pub gate: Option<f32>,
    world: Mat4,
    inv: Mat4,
    active: bool,
    lo: Vec3,
    hi: Vec3,
    seg_a: Vec3,
    seg_b: Vec3,
    radius: f32,
}

struct Bvh {
    tris: Vec<[Vec3; 3]>,
    nodes: Vec<BvhNode>,
    lo: Vec3,
    hi: Vec3,
}

struct BvhNode {
    lo: Vec3,
    hi: Vec3,
    /// Leaf: (first triangle, count); inner: (left child, u32::MAX).
    a: u32,
    b: u32,
    right: u32,
}

fn bounds(tris: &[[Vec3; 3]]) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for t in tris {
        for v in t {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
    }
    (lo, hi)
}

impl Bvh {
    fn new(mut tris: Vec<[Vec3; 3]>) -> Bvh {
        let mut nodes = Vec::new();
        let n = tris.len();
        Bvh::split(&mut tris, 0, n, &mut nodes);
        let (lo, hi) = bounds(&tris);
        Bvh {
            tris,
            nodes,
            lo,
            hi,
        }
    }

    fn split(tris: &mut [[Vec3; 3]], start: usize, count: usize, nodes: &mut Vec<BvhNode>) -> u32 {
        let (lo, hi) = bounds(&tris[start..start + count]);
        let me = nodes.len() as u32;
        nodes.push(BvhNode {
            lo,
            hi,
            a: start as u32,
            b: count as u32,
            right: 0,
        });
        if count <= 8 {
            return me;
        }
        let e = hi - lo;
        let axis = if e.x > e.y && e.x > e.z {
            0
        } else if e.y > e.z {
            1
        } else {
            2
        };
        tris[start..start + count].sort_by(|p, q| {
            let c = |t: &[Vec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
            c(p).total_cmp(&c(q))
        });
        let half = count / 2;
        let left = Bvh::split(tris, start, half, nodes);
        let right = Bvh::split(tris, start + half, count - half, nodes);
        nodes[me as usize] = BvhNode {
            lo,
            hi,
            a: left,
            b: u32::MAX,
            right,
        };
        me
    }

    fn raycast(&self, o: Vec3, d: Vec3, max: f32) -> Option<(f32, Vec3)> {
        let mut best: Option<(f32, Vec3)> = None;
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let nd = &self.nodes[i as usize];
            let limit = best.map_or(max, |b| b.0);
            if ray_aabb(o, d, nd.lo, nd.hi, limit).is_none() {
                continue;
            }
            if nd.b != u32::MAX {
                for t in &self.tris[nd.a as usize..(nd.a + nd.b) as usize] {
                    // Moller-Trumbore; Unity's outward face normal is cross(e1, e2): a front-face
                    // hit has det > 0
                    let e1 = t[1] - t[0];
                    let e2 = t[2] - t[0];
                    let p = d.cross(e2);
                    let det = e1.dot(p);
                    if det <= 1e-12 {
                        continue;
                    }
                    let inv = 1.0 / det;
                    let s = o - t[0];
                    let u = s.dot(p) * inv;
                    if !(0.0..=1.0).contains(&u) {
                        continue;
                    }
                    let q = s.cross(e1);
                    let v = d.dot(q) * inv;
                    if v < 0.0 || u + v > 1.0 {
                        continue;
                    }
                    let tt = e2.dot(q) * inv;
                    if tt > 1e-5 && tt < best.map_or(max, |b| b.0) {
                        best = Some((tt, e1.cross(e2)));
                    }
                }
            } else {
                stack.push(nd.right);
                stack.push(nd.a);
            }
        }
        best
    }
}

fn ray_aabb_face(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3, max: f32) -> Option<(f32, usize, f32)> {
    let mut t0 = 0.0f32;
    let mut t1 = max;
    let mut face = (usize::MAX, 0.0);
    for a in 0..3 {
        if d[a].abs() < 1e-12 {
            if o[a] < lo[a] || o[a] > hi[a] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d[a];
        let (mut ta, mut tb) = ((lo[a] - o[a]) * inv, (hi[a] - o[a]) * inv);
        let mut side = -1.0;
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
            side = 1.0;
        }
        if ta > t0 {
            t0 = ta;
            face = (a, side);
        }
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, face.0, face.1))
}

fn ray_aabb(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3, max: f32) -> Option<f32> {
    ray_aabb_face(o, d, lo, hi, max).map(|x| x.0)
}

fn ray_sphere(c: Vec3, r: f32, o: Vec3, u: Vec3) -> Option<f32> {
    let p = o - c;
    let b = p.dot(u);
    let h = b * b - (p.dot(p) - r * r);
    if h < 0.0 {
        return None;
    }
    Some(-b - h.sqrt())
}

fn ray_capsule(a: Vec3, b: Vec3, r: f32, o: Vec3, u: Vec3, max: f32) -> Option<(f32, Vec3)> {
    let ba = b - a;
    let baba = ba.dot(ba);
    let oa = o - a;
    let baoa = ba.dot(oa);
    let k0 = if baba > 0.0 {
        (baoa / baba).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let q = oa - ba * k0;
    if q.dot(q) <= r * r {
        return None;
    }
    let mut best: Option<f32> = None;
    if baba > 1e-12 {
        let bard = ba.dot(u);
        let rdoa = u.dot(oa);
        let oaoa = oa.dot(oa);
        let aa = baba - bard * bard;
        if aa > 1e-12 {
            let bb = baba * rdoa - baoa * bard;
            let cc = baba * oaoa - baoa * baoa - r * r * baba;
            let h = bb * bb - aa * cc;
            if h >= 0.0 {
                let t = (-bb - h.sqrt()) / aa;
                let y = baoa + t * bard;
                if t > 1e-5 && y > 0.0 && y < baba {
                    best = Some(t);
                }
            }
        }
    }
    for c in [a, b] {
        if let Some(t) = ray_sphere(c, r, o, u).filter(|&t| t > 1e-5) {
            if best.is_none_or(|x| t < x) {
                best = Some(t);
            }
        }
    }
    let t = best.filter(|&t| t <= max)?;
    let hp = o + u * t;
    let k = if baba > 0.0 {
        ((hp - a).dot(ba) / baba).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some((t, hp - (a + ba * k)))
}

fn vec3_of(v: &Value, d: Vec3) -> Vec3 {
    let c = |i: usize, x: f32| v.get(i).and_then(Value::as_f64).map_or(x, |x| x as f32);
    Vec3::new(c(0, d.x), c(1, d.y), c(2, d.z))
}

#[derive(Default)]
pub struct Colliders {
    pub list: Vec<Collider>,
    meshes: Vec<Bvh>,
    mesh_by_key: std::collections::HashMap<String, u32>,
}

impl Colliders {
    /// Extras `collider` are in glTF space (Z negated).
    pub fn add_node(
        &mut self,
        instance: u32,
        pos: u32,
        records: &Value,
        gate: Option<f32>,
        collider_meshes: &Value,
    ) {
        for rec in records.as_array().into_iter().flatten() {
            let unity = |v: Vec3| Vec3::new(v.x, v.y, -v.z);
            let shape = match rec["type"].as_str() {
                Some("box") => {
                    let c = unity(vec3_of(&rec["center"], Vec3::ZERO));
                    let s = vec3_of(&rec["size"], Vec3::ONE);
                    Shape::Box {
                        min: c - s * 0.5,
                        max: c + s * 0.5,
                    }
                }
                Some("sphere") | Some("capsule") => {
                    let capsule = rec["type"] == "capsule";
                    Shape::Round {
                        center: unity(vec3_of(&rec["center"], Vec3::ZERO)),
                        radius: rec["radius"].as_f64().unwrap_or(0.5) as f32,
                        height: if capsule {
                            rec["height"].as_f64().unwrap_or(1.0) as f32
                        } else {
                            0.0
                        },
                        axis: capsule
                            .then(|| rec["direction"].as_u64().unwrap_or(1).min(2) as usize),
                    }
                }
                Some("mesh") => {
                    let Some(key) = rec["mesh"].as_str() else {
                        continue;
                    };
                    let m = match self.mesh_by_key.get(key) {
                        Some(&m) => m,
                        None => {
                            let md = &collider_meshes[key];
                            let (Some(v), Some(t)) =
                                (md["verts"].as_array(), md["tris"].as_array())
                            else {
                                continue;
                            };
                            let vs: Vec<Vec3> = v
                                .chunks_exact(3)
                                .map(|c| {
                                    unity(Vec3::new(
                                        c[0].as_f64().unwrap_or(0.0) as f32,
                                        c[1].as_f64().unwrap_or(0.0) as f32,
                                        c[2].as_f64().unwrap_or(0.0) as f32,
                                    ))
                                })
                                .collect();
                            let tris: Vec<[Vec3; 3]> = t
                                .chunks_exact(3)
                                .filter_map(|c| {
                                    let i = |k: usize| {
                                        c[k].as_u64().map(|x| x as usize).filter(|&x| x < vs.len())
                                    };
                                    Some([vs[i(0)?], vs[i(1)?], vs[i(2)?]])
                                })
                                .collect();
                            if tris.is_empty() {
                                continue;
                            }
                            self.meshes.push(Bvh::new(tris));
                            let m = self.meshes.len() as u32 - 1;
                            self.mesh_by_key.insert(key.to_string(), m);
                            m
                        }
                    };
                    Shape::Mesh(m)
                }
                _ => continue,
            };
            self.list.push(Collider {
                instance,
                pos,
                layer: rec["layer"].as_u64().unwrap_or(0) as u32,
                shape,
                gate,
                world: Mat4::NAN,
                inv: Mat4::IDENTITY,
                active: false,
                lo: Vec3::ZERO,
                hi: Vec3::ZERO,
                seg_a: Vec3::ZERO,
                seg_b: Vec3::ZERO,
                radius: 0.0,
            });
        }
    }

    pub fn update(&mut self, world_of: impl Fn(u32, u32) -> (Mat4, bool)) {
        for c in &mut self.list {
            let (w, active) = world_of(c.instance, c.pos);
            c.active = active;
            if w == c.world {
                continue;
            }
            c.world = w;
            c.inv = w.inverse();
            let corners = |lo: Vec3, hi: Vec3| -> (Vec3, Vec3) {
                let mut a = Vec3::splat(f32::INFINITY);
                let mut b = Vec3::splat(f32::NEG_INFINITY);
                for k in 0..8 {
                    let p = Vec3::new(
                        if k & 1 == 0 { lo.x } else { hi.x },
                        if k & 2 == 0 { lo.y } else { hi.y },
                        if k & 4 == 0 { lo.z } else { hi.z },
                    );
                    let q = w.transform_point3(p);
                    a = a.min(q);
                    b = b.max(q);
                }
                (a, b)
            };
            match &c.shape {
                Shape::Box { min, max } => (c.lo, c.hi) = corners(*min, *max),
                Shape::Mesh(m) => {
                    let b = &self.meshes[*m as usize];
                    (c.lo, c.hi) = corners(b.lo, b.hi);
                }
                Shape::Round {
                    center,
                    radius,
                    height,
                    axis,
                } => {
                    let s = [
                        w.x_axis.truncate().length(),
                        w.y_axis.truncate().length(),
                        w.z_axis.truncate().length(),
                    ];
                    let wc = w.transform_point3(*center);
                    match axis {
                        None => {
                            c.radius = radius * s[0].max(s[1]).max(s[2]);
                            c.seg_a = wc;
                            c.seg_b = wc;
                        }
                        Some(ax) => {
                            let sa = s[*ax];
                            c.radius = radius * s[(ax + 1) % 3].max(s[(ax + 2) % 3]);
                            let hh = (height * sa * 0.5 - c.radius).max(0.0);
                            let col = [w.x_axis, w.y_axis, w.z_axis][*ax].truncate();
                            let dir = if sa > 1e-12 { col / sa } else { Vec3::Y };
                            c.seg_a = wc - dir * hh;
                            c.seg_b = wc + dir * hh;
                        }
                    }
                    c.lo = c.seg_a.min(c.seg_b) - Vec3::splat(c.radius);
                    c.hi = c.seg_a.max(c.seg_b) + Vec3::splat(c.radius);
                }
            }
        }
    }

    /// Physics.Raycast(origin, unit direction, max distance, layer mask).
    pub fn raycast(&self, o: Vec3, d: Vec3, max: f32, mask: u32) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        for (ci, c) in self.list.iter().enumerate() {
            if !c.active || (mask >> c.layer.min(31)) & 1 == 0 {
                continue;
            }
            let limit = best.map_or(max, |b| b.distance);
            if ray_aabb(o, d, c.lo, c.hi, limit).is_none() {
                continue;
            }
            let hit = match &c.shape {
                Shape::Round { .. } => ray_capsule(c.seg_a, c.seg_b, c.radius, o, d, limit),
                Shape::Box { min, max } => {
                    // the local direction stays unnormalized: t stays in world units
                    let lo = c.inv.transform_point3(o);
                    let ld = c.inv.transform_vector3(d);
                    ray_aabb_face(lo, ld, *min, *max, limit)
                        .filter(|x| x.0 > 1e-5 && x.1 != usize::MAX)
                        .map(|(t, axis, side)| {
                            let mut n = Vec3::ZERO;
                            n[axis] = side;
                            (t, c.inv.transpose().transform_vector3(n))
                        })
                }
                Shape::Mesh(m) => {
                    let lo = c.inv.transform_point3(o);
                    let ld = c.inv.transform_vector3(d);
                    self.meshes[*m as usize]
                        .raycast(lo, ld, limit)
                        .map(|(t, n)| (t, c.inv.transpose().transform_vector3(n)))
                }
            };
            if let Some((t, n)) = hit {
                if t <= limit {
                    let mut n = n.normalize_or_zero();
                    if n.dot(d) > 0.0 {
                        n = -n;
                    }
                    best = Some(Hit {
                        distance: t,
                        normal: n,
                        collider: ci as u32,
                    });
                }
            }
        }
        best
    }
}

/// Mathf.InverseLerp.
pub fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a != b {
        ((v - a) / (b - a)).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Vector3.Reflect (n unit).
pub fn reflect(d: Vec3, n: Vec3) -> Vec3 {
    d - 2.0 * d.dot(n) * n
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(rec: Value, world: Mat4, meshes: Value) -> Colliders {
        let mut c = Colliders::default();
        c.add_node(0, 0, &json!([rec]), None, &meshes);
        c.update(|_, _| (world, true));
        c
    }

    #[test]
    fn box_hit_distance_normal_and_inside() {
        let c = one(
            json!({"type": "box", "layer": 14, "center": [0.0, 0.0, 0.0], "size": [2.0, 2.0, 2.0]}),
            Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0)),
            Value::Null,
        );
        let h = c.raycast(Vec3::ZERO, Vec3::Y, 100.0, 1 << 14).unwrap();
        assert!((h.distance - 9.0).abs() < 1e-5 && (h.normal - Vec3::NEG_Y).length() < 1e-6);
        assert!(c.raycast(Vec3::ZERO, Vec3::Y, 8.0, 1 << 14).is_none());
        assert!(c.raycast(Vec3::ZERO, Vec3::Y, 100.0, 1 << 13).is_none());
        assert!(c
            .raycast(Vec3::new(0.0, 10.0, 0.0), Vec3::Y, 100.0, 1 << 14)
            .is_none());
    }

    #[test]
    fn capsule_scaled_like_unity() {
        // CapsuleCollider r 0.5 h 4 along Y under scale (2, 3, 1): radius 0.5 x 2, half segment
        // 4·3/2 − 1 = 5
        let c = one(
            json!({"type": "capsule", "layer": 0, "center": [0.0, 0.0, 0.0], "radius": 0.5, "height": 4.0, "direction": 1}),
            Mat4::from_scale(Vec3::new(2.0, 3.0, 1.0)),
            Value::Null,
        );
        let h = c
            .raycast(Vec3::new(-10.0, 0.0, 0.0), Vec3::X, 100.0, 1)
            .unwrap();
        assert!((h.distance - 9.0).abs() < 1e-4, "{}", h.distance);
        let h = c
            .raycast(Vec3::new(0.0, -10.0, 0.0), Vec3::Y, 100.0, 1)
            .unwrap();
        assert!((h.distance - 4.0).abs() < 1e-4, "{}", h.distance);
    }

    #[test]
    fn mesh_front_faces_only() {
        let a = Vec3::new(-1.0, 5.0, -1.0);
        let b = Vec3::new(1.0, 5.0, -1.0);
        let cc = Vec3::new(0.0, 5.0, 1.0);
        let n = (b - a).cross(cc - a);
        let (b, cc) = if n.y < 0.0 { (b, cc) } else { (cc, b) };
        let g = |v: Vec3| vec![v.x, v.y, -v.z];
        let verts: Vec<f32> = [a, b, cc].iter().flat_map(|v| g(*v)).collect();
        let meshes = json!({"m": {"verts": verts, "tris": [0, 1, 2]}});
        let c = one(
            json!({"type": "mesh", "layer": 0, "mesh": "m"}),
            Mat4::IDENTITY,
            meshes,
        );
        let h = c.raycast(Vec3::ZERO, Vec3::Y, 100.0, 1).unwrap();
        assert!((h.distance - 5.0).abs() < 1e-5 && h.normal.y < -0.99);
        assert!(c
            .raycast(Vec3::new(0.0, 10.0, 0.0), Vec3::NEG_Y, 100.0, 1)
            .is_none());
    }
}
