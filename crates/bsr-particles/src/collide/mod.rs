//! Particle collisions as UnityPlayer.dll 1.44.1 does them (WorldCollision, PlaneCollision).

mod geometry;
mod sweep;
mod world;

pub use geometry::closest_on_tri;
pub use sweep::Sweep;
pub use world::{ColliderInstance, CollisionWorld, Geom};

use crate::curve::{curve_at, MinMaxCurve};
use crate::vecmath::Vector3;
use geometry::{dot, len, mad, sub};
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct CollisionParams {
    pub world: bool,
    /// 0 3D (2D not ported)
    pub mode: i64,
    pub dampen: Option<MinMaxCurve>,
    pub bounce: Option<MinMaxCurve>,
    pub loss: Option<MinMaxCurve>,
    pub min_kill: f64,
    pub max_kill: f64,
    /// radiusScale x 0.5: a particle's size is its diameter.
    pub radius_scale: f64,
    pub mask: u32,
    /// 0 High (Medium / Low's voxel cache not ported)
    pub quality: i64,
    /// Prefab node indices.
    pub planes: Vec<u32>,
}

impl CollisionParams {
    pub fn parse(v: &Value) -> Option<CollisionParams> {
        if !v.is_object() || v["enabled"].as_bool() == Some(false) {
            return None;
        }
        let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d);
        Some(CollisionParams {
            world: v["type"].as_i64().unwrap_or(0) == 1,
            mode: v["collisionMode"].as_i64().unwrap_or(0),
            dampen: MinMaxCurve::parse(&v["m_Dampen"]),
            bounce: MinMaxCurve::parse(&v["m_Bounce"]),
            loss: MinMaxCurve::parse(&v["m_EnergyLossOnCollision"]),
            min_kill: f("minKillSpeed", 0.0),
            max_kill: f("maxKillSpeed", 10000.0),
            radius_scale: f("radiusScale", 1.0) * 0.5,
            mask: v["collidesWith"]
                .as_u64()
                .or_else(|| v["collidesWith"]["m_Bits"].as_u64())
                .unwrap_or(u32::MAX as u64) as u32,
            quality: v["quality"].as_i64().unwrap_or(0),
            planes: v["planes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_i64())
                        .filter(|&i| i >= 0)
                        .map(|i| i as u32)
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// For the caller's log; a partial lifetime loss only kills, it doesn't age.
    pub fn unported(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.mode != 0 {
            out.push("2D collisions");
        }
        if self.world && self.quality != 0 {
            out.push("the Medium / Low quality's voxel cache");
        }
        let l = curve_at(self.loss.as_ref(), 0.0, 0.5);
        if l > 0.0 && l < 1.0 {
            out.push("a partial lifetime loss");
        }
        out
    }

    /// PerformPlaneCollisions: the curves at time 0 with one RandN draw per hit.
    pub fn factors(&self, u: [f64; 3]) -> (f64, f64, f64) {
        (
            curve_at(self.dampen.as_ref(), 0.0, u[2]),
            curve_at(self.bounce.as_ref(), 0.0, u[0]),
            curve_at(self.loss.as_ref(), 0.0, u[1]),
        )
    }
}

/// ParticleIntersect sweeps radius (1 - SKIN) r over length + SKIN r.
pub const SKIN: f64 = 0.151;

/// n.p + d = the signed distance (n: the plane Transform's up axis).
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub n: Vector3,
    pub d: f64,
}

/// PlaneCollision: the first plane within r of the step's end, the velocity not parallel.
pub fn plane_hit(planes: &[Plane], p: &Vector3, v: &Vector3, r: f64) -> Option<(Vector3, Vector3)> {
    let sp = len(v);
    for pl in planes {
        let dist = dot(p, &pl.n) + pl.d;
        if dist > r {
            continue;
        }
        let dir = if sp > 1e-5 {
            [v[0] / sp, v[1] / sp, v[2] / sp]
        } else {
            [0.0; 3]
        };
        if dot(&dir, &pl.n).abs() < 1e-4 {
            continue;
        }
        let t = -(dist - r) / dot(v, &pl.n);
        return Some((mad(p, v, t), pl.n));
    }
    None
}

/// PerformPlaneCollisions: reflected, x (1 - dampen), the normal part x bounce.
pub fn respond(
    p: &Vector3,
    v: &Vector3,
    hit: &Vector3,
    n: &Vector3,
    dampen: f64,
    bounce: f64,
) -> (Vector3, Vector3) {
    let keep = 1.0 - dampen;
    let lose_n = 1.0 - bounce;
    let reflect = |x: &Vector3| {
        let k = -2.0 * dot(x, n);
        let mut r = [
            (x[0] + n[0] * k) * keep,
            (x[1] + n[1] * k) * keep,
            (x[2] + n[2] * k) * keep,
        ];
        let rn = dot(&r, n) * lose_n;
        for a in 0..3 {
            r[a] -= n[a] * rn;
        }
        r
    };
    let r = reflect(&sub(p, hit));
    (mad(hit, &r, 1.0), reflect(v))
}

#[cfg(test)]
mod tests {
    use super::geometry::cross;
    use super::*;
    use crate::field::Affine;
    use std::rc::Rc;

    fn quad_world() -> CollisionWorld {
        let tris = vec![
            [[-5.0, 0.0, -5.0], [-5.0, 0.0, 5.0], [5.0, 0.0, 5.0]],
            [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [5.0, 0.0, -5.0]],
        ];
        let id = Affine([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ]);
        CollisionWorld::new(&[ColliderInstance {
            geom: Rc::new(Geom::Tris(tris)),
            world: id,
            layer: 0,
            id: 1,
        }])
    }

    #[test]
    fn sweeps_hit_front_faces_only() {
        let w = quad_world();
        // falling onto the floor: the sphere (radius 0.1) touches at y = 0.1
        match w.sweep(&[1.0, 1.0, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Hit {
                distance: t,
                normal,
            } => {
                assert!((t - 0.9).abs() < 1e-12, "{t}");
                assert!((normal[1] - 1.0).abs() < 1e-12);
            }
            s => panic!("{s:?}"),
        }
        // from below: the back face is culled
        assert_eq!(
            w.sweep(&[1.0, -1.0, 1.0], &[0.0, 1.0, 0.0], 2.0, 0.1, u32::MAX),
            Sweep::Miss
        );
        // starting inside the skin: an overlap (the MTD); from below it pushes down
        match w.sweep(&[1.0, 0.04, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Overlap { depth, normal } => {
                assert!((depth - 0.06).abs() < 1e-12 && (normal[1] - 1.0).abs() < 1e-12)
            }
            s => panic!("{s:?}"),
        }
        match w.sweep(&[1.0, -0.04, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Overlap { depth, normal } => {
                assert!((depth - 0.06).abs() < 1e-12 && (normal[1] + 1.0).abs() < 1e-12)
            }
            s => panic!("{s:?}"),
        }
        // moving away from the face it overlaps: culled, so a miss
        assert_eq!(
            w.sweep(&[1.0, 0.05, 1.0], &[0.0, 1.0, 0.0], 2.0, 0.1, u32::MAX),
            Sweep::Miss
        );
        // past the edge: touches the edge's cylinder (x = 5), the normal from the edge
        let d = [0.0, -1.0, 0.0];
        match w.sweep(&[5.05, 1.0, 0.0], &d, 2.0, 0.1, u32::MAX) {
            Sweep::Hit {
                distance: t,
                normal,
            } => {
                let exp = 1.0 - (0.01f64 - 0.0025).sqrt();
                assert!((t - exp).abs() < 1e-9, "{t} {exp}");
                assert!(normal[0] > 0.0 && normal[1] > 0.0);
            }
            s => panic!("{s:?}"),
        }
        assert_eq!(
            w.sweep(&[1.0, 1.0, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, 0b10),
            Sweep::Miss
        );
        // the clearance is the distance to the floor (exact at a leaf)
        assert!((w.clearance(&[1.0, 3.0, 1.0], u32::MAX) - 3.0).abs() < 1e-12);
        assert!((w.clearance(&[8.0, 0.0, 0.0], u32::MAX) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn heightfield_sweeps_as_its_triangles() {
        let (res, sp) = (5usize, [1.5, 2.0]);
        let heights: Vec<f64> = (0..res * res)
            .map(|k| ((k % res) as f64 * 0.7).sin() + (k / res) as f64 * 0.3)
            .collect();
        let at = |i: usize, j: usize| [i as f64 * sp[0], heights[j * res + i], j as f64 * sp[1]];
        let mut tris = Vec::new();
        for j in 0..res - 1 {
            for i in 0..res - 1 {
                let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1));
                tris.push([a, c, d]);
                tris.push([a, d, b]);
            }
        }
        let world = |geom: Geom| {
            CollisionWorld::new(&[ColliderInstance {
                geom: Rc::new(geom),
                world: Affine([
                    [1.0, 0.0, 0.0, 3.0],
                    [0.0, 1.0, 0.0, -1.0],
                    [0.0, 0.0, 1.0, 2.0],
                ]),
                layer: 0,
                id: 1,
            }])
        };
        let field = world(Geom::Heights {
            resolution: res,
            spacing: sp,
            heights: heights.clone(),
        });
        let mesh = world(Geom::Tris(tris));
        let mut hits = 0;
        for k in 0..400 {
            let (x, z) = (2.0 + (k % 20) as f64 * 0.4, 1.0 + (k / 20) as f64 * 0.5);
            for d in [[0.0, -1.0, 0.0], [0.6, -0.8, 0.0], [0.0, -0.6, -0.8]] {
                let o = [x, 2.5, z];
                let (a, b) = (
                    field.sweep(&o, &d, 6.0, 0.05, u32::MAX),
                    mesh.sweep(&o, &d, 6.0, 0.05, u32::MAX),
                );
                // on a shared edge the two triangles' normals differ in the last bits
                let near = |x: &Vector3, y: &Vector3| (0..3).all(|k| (x[k] - y[k]).abs() < 1e-9);
                let same = match (a, b) {
                    (Sweep::Miss, Sweep::Miss) => true,
                    (
                        Sweep::Hit {
                            distance: t,
                            normal: n,
                        },
                        Sweep::Hit {
                            distance: u,
                            normal: m,
                        },
                    ) => (t - u).abs() < 1e-9 && near(&n, &m),
                    (
                        Sweep::Overlap {
                            depth: t,
                            normal: n,
                        },
                        Sweep::Overlap {
                            depth: u,
                            normal: m,
                        },
                    ) => (t - u).abs() < 1e-9 && near(&n, &m),
                    _ => false,
                };
                assert!(same, "from {o:?} along {d:?}: {a:?} vs {b:?}");
                hits += matches!(a, Sweep::Hit { .. }) as usize;
                assert!(field.clearance(&o, u32::MAX) <= mesh.clearance(&o, u32::MAX) + 1e-12);
            }
        }
        assert!(hits > 600, "{hits}");
    }

    #[test]
    fn box_faces_point_out() {
        let Geom::Tris(t) = Geom::boxed([0.0, 1.0, 0.0], [2.0, 2.0, 2.0]) else {
            panic!()
        };
        assert_eq!(t.len(), 12);
        for tri in &t {
            let n = cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0]));
            let c = [
                (tri[0][0] + tri[1][0] + tri[2][0]) / 3.0,
                (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0 - 1.0,
                (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0,
            ];
            assert!(dot(&n, &c) > 0.0);
        }
    }

    #[test]
    fn response_is_unitys() {
        // bounce 0, dampen 0.4: the normal part removed, the rest x 0.6; the position slides
        let (p, v) = respond(
            &[1.0, -0.2, 0.0],
            &[2.0, -3.0, 0.0],
            &[0.8, 0.0, 0.0],
            &[0.0, 1.0, 0.0],
            0.4,
            0.0,
        );
        assert!((v[0] - 1.2).abs() < 1e-12 && v[1].abs() < 1e-12);
        assert!((p[0] - (0.8 + 0.2 * 0.6)).abs() < 1e-12 && p[1].abs() < 1e-12);
        // bounce 1, dampen 0: a mirror
        let (p, v) = respond(
            &[1.0, -0.2, 0.0],
            &[2.0, -3.0, 0.0],
            &[0.8, 0.0, 0.0],
            &[0.0, 1.0, 0.0],
            0.0,
            1.0,
        );
        assert!((v[1] - 3.0).abs() < 1e-12 && (p[1] - 0.2).abs() < 1e-12);
        // a plane hit backs the particle up along its velocity to the radius
        let pl = [Plane {
            n: [0.0, 1.0, 0.0],
            d: 0.0,
        }];
        let (h, n) = plane_hit(&pl, &[0.0, -0.5, 0.0], &[0.0, -2.0, 0.0], 0.25).unwrap();
        assert!((h[1] - 0.25).abs() < 1e-12 && n[1] == 1.0);
        assert!(plane_hit(&pl, &[0.0, 0.5, 0.0], &[0.0, -2.0, 0.0], 0.25).is_none());
    }
}
