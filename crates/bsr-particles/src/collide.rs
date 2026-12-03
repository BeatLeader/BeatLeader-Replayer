//! Particle collisions as UnityPlayer.dll 1.44.1 does them:
//! - WorldCollision: per particle a ray over the frame's position step, radius r = size x radiusScale x 0.5 (not scaled
//!   by a Local space). ParticleIntersect sweeps a sphere of radius (1 - [`SKIN`]) r over length + SKIN r against the
//!   colliders (skipping triggers); the nearest hit wins, its point SKIN r back along the ray. A sweep that starts
//!   overlapping a collider ends the search with it: PhysX's MTD pushes the particle out on its side of the face (a
//!   zero depth is no hit).
//! - PlaneCollision (the Planes type): the first plane within r of the step's end, the velocity not parallel to it.
//! - PerformPlaneCollisions applies each hit ([`respond`]).
//!
//! [`CollisionWorld`] holds the frame's colliders in world space under one bounding-volume hierarchy. Triangles are
//! single-sided (PhysX culls one facing along the sweep), the cull taken before the initial-overlap test.

use crate::curve::{mmc, Mmc};
use crate::field::Affine;
use crate::vecmath::V3;
use serde_json::Value;
use std::rc::Rc;

/// An enabled CollisionModule.
#[derive(Clone, Debug)]
pub struct CollisionParams {
    /// The World type (else Planes).
    pub world: bool,
    /// 0 3D (1 2D: not ported)
    pub mode: i64,
    pub dampen: Option<Mmc>,
    pub bounce: Option<Mmc>,
    pub loss: Option<Mmc>,
    pub min_kill: f64,
    pub max_kill: f64,
    /// radiusScale x 0.5: a particle's size is its diameter.
    pub radius_scale: f64,
    pub mask: u32,
    /// 0 High (Medium / Low's voxel plane cache is not ported: High stands in)
    pub quality: i64,
    /// The Planes type's plane Transforms (prefab node indices).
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
            dampen: Mmc::parse(&v["m_Dampen"]),
            bounce: Mmc::parse(&v["m_Bounce"]),
            loss: Mmc::parse(&v["m_EnergyLossOnCollision"]),
            min_kill: f("minKillSpeed", 0.0),
            max_kill: f("maxKillSpeed", 10000.0),
            radius_scale: f("radiusScale", 1.0) * 0.5,
            mask: v["collidesWith"].as_u64().or_else(|| v["collidesWith"]["m_Bits"].as_u64()).unwrap_or(u32::MAX as u64) as u32,
            quality: v["quality"].as_i64().unwrap_or(0),
            planes: v["planes"].as_array().map(|a| a.iter().filter_map(|x| x.as_i64()).filter(|&i| i >= 0).map(|i| i as u32).collect()).unwrap_or_default(),
        })
    }

    /// The settings not modelled (for the caller's log). A partial lifetime loss (0 < loss < 1) ages the particle in the
    /// game; here only a kill at loss >= the life left counts.
    pub fn unported(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.mode != 0 {
            out.push("2D collisions");
        }
        if self.world && self.quality != 0 {
            out.push("the Medium / Low quality's voxel cache");
        }
        let l = mmc(self.loss.as_ref(), 0.0, 0.5);
        if l > 0.0 && l < 1.0 {
            out.push("a partial lifetime loss");
        }
        out
    }

    /// PerformPlaneCollisions evaluates its curves at time 0 with the module's RandN draw `u` (one per hit; a constant
    /// ignores it): (dampen, bounce, lifetime loss).
    pub fn factors(&self, u: [f64; 3]) -> (f64, f64, f64) {
        (mmc(self.dampen.as_ref(), 0.0, u[2]), mmc(self.bounce.as_ref(), 0.0, u[0]), mmc(self.loss.as_ref(), 0.0, u[1]))
    }
}

/// ParticleIntersect's skin (see the module doc).
pub const SKIN: f64 = 0.151;

/// A collider's shape in its node's space.
#[derive(Clone, Debug)]
pub enum Geom {
    /// MeshCollider, BoxCollider
    Tris(Vec<[V3; 3]>),
    Sphere { center: V3, radius: f64 },
}

impl Geom {
    /// A BoxCollider's twelve triangles (outward faces).
    pub fn boxed(center: V3, size: V3) -> Geom {
        let h = [size[0].abs() * 0.5, size[1].abs() * 0.5, size[2].abs() * 0.5];
        let c = |sx: f64, sy: f64, sz: f64| [center[0] + sx * h[0], center[1] + sy * h[1], center[2] + sz * h[2]];
        // corners: bit 0 x, bit 1 y, bit 2 z (+ when set)
        let p: Vec<V3> = (0..8).map(|i| c(if i & 1 != 0 { 1.0 } else { -1.0 }, if i & 2 != 0 { 1.0 } else { -1.0 }, if i & 4 != 0 { 1.0 } else { -1.0 })).collect();
        // quads (a, b, c, d) whose (b - a) x (d - a) points out
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let mut t = Vec::with_capacity(12);
        for q in quads {
            let (a, b, cc, d) = (p[q[0]], p[q[1]], p[q[2]], p[q[3]]);
            let n = cross(&sub(&b, &a), &sub(&d, &a));
            let mid = [(a[0] + cc[0]) * 0.5 - center[0], (a[1] + cc[1]) * 0.5 - center[1], (a[2] + cc[2]) * 0.5 - center[2]];
            if dot(&n, &mid) >= 0.0 {
                t.push([a, b, cc]);
                t.push([a, cc, d]);
            } else {
                t.push([a, cc, b]);
                t.push([a, d, cc]);
            }
        }
        Geom::Tris(t)
    }
}

/// A collider in the frame (`id`: the caller's identity).
#[derive(Clone, Debug)]
pub struct ColliderInstance {
    pub geom: Rc<Geom>,
    pub world: Affine,
    pub layer: u32,
    pub id: u64,
}

#[derive(Clone, Debug)]
struct Tri {
    p: [V3; 3],
    /// unit (p1 - p0) x (p2 - p0)
    n: V3,
    layer: u32,
}

#[derive(Clone, Debug)]
struct Node {
    min: V3,
    max: V3,
    /// a leaf's first triangle (count > 0), else its first child (the second follows it)
    first: u32,
    count: u32,
}

/// The outcome of a sweep. The normals point toward the sphere's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sweep {
    Miss,
    /// An initial overlap as PhysX's MTD reports it (`normal` separates the sphere).
    Overlap { depth: f64, normal: V3 },
    Hit { t: f64, normal: V3 },
}

/// The frame's colliders in world space; `ids` names the set.
#[derive(Clone, Debug, Default)]
pub struct CollisionWorld {
    tris: Vec<Tri>,
    nodes: Vec<Node>,
    spheres: Vec<(V3, f64, u32)>,
    pub ids: Vec<u64>,
    /// The inputs' world matrices ([`CollisionWorld::same`]).
    poses: Vec<[[u64; 4]; 3]>,
}

fn sub(a: &V3, b: &V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: &V3, b: &V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: &V3, b: &V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: &V3) -> f64 {
    dot(a, a).sqrt()
}

fn mad(a: &V3, d: &V3, t: f64) -> V3 {
    [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]
}

/// The closest point of triangle (a, b, c) to p (Ericson, Real-Time Collision Detection 5.1.5).
pub fn closest_on_tri(p: &V3, a: &V3, b: &V3, c: &V3) -> V3 {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(&ab, &ap), dot(&ac, &ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return *a;
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(&ab, &bp), dot(&ac, &bp));
    if d3 >= 0.0 && d4 <= d3 {
        return *b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return mad(a, &ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(&ab, &cp), dot(&ac, &cp));
    if d6 >= 0.0 && d5 <= d6 {
        return *c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return mad(a, &ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let bc = sub(c, b);
        return mad(b, &bc, (d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w, a[2] + ab[2] * v + ac[2] * w]
}

/// The smallest t in [0, tmax] at which the ray o + t d (d unit) is at distance r from point c (None: never).
fn ray_sphere(o: &V3, d: &V3, c: &V3, r: f64, tmax: f64) -> Option<f64> {
    let m = sub(o, c);
    let b = dot(&m, d);
    let cc = dot(&m, &m) - r * r;
    if cc > 0.0 && b > 0.0 {
        return None;
    }
    let disc = b * b - cc;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    (t >= 0.0 && t <= tmax).then_some(t)
}

/// The smallest t in [0, tmax] at which the ray o + t d (d unit) is at distance r from segment (a, b)'s interior.
fn ray_cylinder(o: &V3, d: &V3, a: &V3, b: &V3, r: f64, tmax: f64) -> Option<f64> {
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    if !(l2 > 1e-24) {
        return None;
    }
    let ao = sub(o, a);
    // perpendicular to the axis
    let (dd, da) = (dot(d, &ab), dot(&ao, &ab));
    let dp = mad(d, &ab, -dd / l2);
    let op = mad(&ao, &ab, -da / l2);
    let qa = dot(&dp, &dp);
    if !(qa > 1e-24) {
        return None;
    }
    let qb = dot(&op, &dp);
    let qc = dot(&op, &op) - r * r;
    let disc = qb * qb - qa * qc;
    if disc < 0.0 {
        return None;
    }
    let t = (-qb - disc.sqrt()) / qa;
    if !(t >= 0.0 && t <= tmax) {
        return None;
    }
    let s = (da + t * dd) / l2;
    (0.0..=1.0).contains(&s).then_some(t)
}

impl CollisionWorld {
    pub fn new(colliders: &[ColliderInstance]) -> CollisionWorld {
        let mut w = CollisionWorld { ids: colliders.iter().map(|c| c.id).collect(), poses: colliders.iter().map(|c| pose_key(&c.world)).collect(), ..Default::default() };
        for c in colliders {
            match &*c.geom {
                Geom::Tris(tris) => {
                    let det = det3(&c.world);
                    for t in tris {
                        let mut p = [c.world.point(&t[0]), c.world.point(&t[1]), c.world.point(&t[2])];
                        // PhysX's mesh scale keeps the outward side under a mirroring matrix
                        if det < 0.0 {
                            p.swap(1, 2);
                        }
                        let n = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
                        let l = len(&n);
                        if !(l > 1e-20) {
                            continue;
                        }
                        w.tris.push(Tri { p, n: [n[0] / l, n[1] / l, n[2] / l], layer: c.layer });
                    }
                }
                Geom::Sphere { center, radius } => {
                    // Unity scales a SphereCollider's radius by the largest axis scale
                    let s = (0..3).map(|k| len(&[c.world.0[0][k], c.world.0[1][k], c.world.0[2][k]])).fold(0.0, f64::max);
                    w.spheres.push((c.world.point(center), radius.abs() * s, c.layer));
                }
            }
        }
        w.build();
        w
    }

    /// Whether `colliders` are this world's set at the same poses.
    pub fn same(&self, colliders: &[ColliderInstance]) -> bool {
        self.ids.len() == colliders.len() && colliders.iter().zip(self.ids.iter().zip(&self.poses)).all(|(c, (id, p))| c.id == *id && pose_key(&c.world) == *p)
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty() && self.spheres.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    fn build(&mut self) {
        self.nodes.clear();
        if self.tris.is_empty() {
            return;
        }
        let mut order: Vec<u32> = (0..self.tris.len() as u32).collect();
        let cent: Vec<V3> = self.tris.iter().map(|t| [(t.p[0][0] + t.p[1][0] + t.p[2][0]) / 3.0, (t.p[0][1] + t.p[1][1] + t.p[2][1]) / 3.0, (t.p[0][2] + t.p[1][2] + t.p[2][2]) / 3.0]).collect();
        self.nodes.push(Node { min: [0.0; 3], max: [0.0; 3], first: 0, count: 0 });
        let mut stack = vec![(0usize, 0usize, order.len())];
        while let Some((ni, a, b)) = stack.pop() {
            let (mut mn, mut mx) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for &ti in &order[a..b] {
                for p in &self.tris[ti as usize].p {
                    for k in 0..3 {
                        mn[k] = mn[k].min(p[k]);
                        mx[k] = mx[k].max(p[k]);
                    }
                }
            }
            self.nodes[ni].min = mn;
            self.nodes[ni].max = mx;
            if b - a <= 4 {
                self.nodes[ni].first = a as u32;
                self.nodes[ni].count = (b - a) as u32;
                continue;
            }
            // the longest axis of the centroids, split at the median
            let (mut cmn, mut cmx) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for &ti in &order[a..b] {
                for k in 0..3 {
                    cmn[k] = cmn[k].min(cent[ti as usize][k]);
                    cmx[k] = cmx[k].max(cent[ti as usize][k]);
                }
            }
            let axis = (0..3).max_by(|&x, &y| (cmx[x] - cmn[x]).total_cmp(&(cmx[y] - cmn[y]))).unwrap();
            let mid = (a + b) / 2;
            order[a..b].select_nth_unstable_by(mid - a, |x, y| cent[*x as usize][axis].total_cmp(&cent[*y as usize][axis]));
            let left = self.nodes.len();
            self.nodes.push(Node { min: [0.0; 3], max: [0.0; 3], first: 0, count: 0 });
            self.nodes.push(Node { min: [0.0; 3], max: [0.0; 3], first: 0, count: 0 });
            self.nodes[ni].first = left as u32;
            stack.push((left, a, mid));
            stack.push((left + 1, mid, b));
        }
        let tris = std::mem::take(&mut self.tris);
        self.tris = order.iter().map(|&i| tris[i as usize].clone()).collect();
    }

    /// A lower bound of the distance from `p` to every collider of the mask's layers (infinite without one).
    pub fn clearance(&self, p: &V3, mask: u32) -> f64 {
        let mut best = f64::INFINITY;
        for (c, r, layer) in &self.spheres {
            if mask & (1 << layer) != 0 {
                best = best.min(len(&sub(p, c)) - r);
            }
        }
        if self.nodes.is_empty() {
            return best;
        }
        let box_d2 = |n: &Node| {
            let mut s = 0.0;
            for k in 0..3 {
                let v = (n.min[k] - p[k]).max(p[k] - n.max[k]).max(0.0);
                s += v * v;
            }
            s
        };
        let mut best2 = if best.is_finite() { best.max(0.0).powi(2) } else { f64::INFINITY };
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let n = &self.nodes[ni as usize];
            if box_d2(n) >= best2 {
                continue;
            }
            if n.count > 0 {
                for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                    if mask & (1 << t.layer) == 0 {
                        continue;
                    }
                    let q = closest_on_tri(p, &t.p[0], &t.p[1], &t.p[2]);
                    let d = sub(p, &q);
                    best2 = best2.min(dot(&d, &d));
                }
            } else {
                // nearer child first (popped last)
                let (l, r) = (n.first, n.first + 1);
                let (dl, dr) = (box_d2(&self.nodes[l as usize]), box_d2(&self.nodes[r as usize]));
                if dl < dr {
                    stack.push(r);
                    stack.push(l);
                } else {
                    stack.push(l);
                    stack.push(r);
                }
            }
        }
        best.min(best2.sqrt())
    }

    /// A sphere of radius `s` swept from `o` along unit `d` over `tmax` against the mask's colliders: the deepest initial
    /// overlap, else the first contact.
    pub fn sweep(&self, o: &V3, d: &V3, tmax: f64, s: f64, mask: u32) -> Sweep {
        let mut best: Option<(f64, V3)> = None;
        // (the centre's distance from the shape, the separating direction)
        let mut over: Option<(f64, V3)> = None;
        fn keep(over: &mut Option<(f64, V3)>, dist: f64, n: V3) {
            if over.is_none_or(|(od, _)| dist < od) {
                *over = Some((dist, n));
            }
        }
        for (c, r, layer) in &self.spheres {
            if mask & (1 << layer) == 0 {
                continue;
            }
            let rr = r + s;
            let oc = sub(o, c);
            if dot(&oc, &oc) <= rr * rr {
                let l = len(&oc);
                keep(&mut over, l - r, if l > 1e-12 { [oc[0] / l, oc[1] / l, oc[2] / l] } else { [0.0, 1.0, 0.0] });
                continue;
            }
            if let Some(t) = ray_sphere(o, d, c, rr, tmax) {
                if best.is_none_or(|b| t < b.0) {
                    let q = mad(o, d, t);
                    let n = sub(&q, c);
                    let l = len(&n).max(1e-30);
                    best = Some((t, [n[0] / l, n[1] / l, n[2] / l]));
                }
            }
        }
        if !self.nodes.is_empty() {
            let e = mad(o, d, tmax);
            let (smin, smax) = ([o[0].min(e[0]) - s, o[1].min(e[1]) - s, o[2].min(e[2]) - s], [o[0].max(e[0]) + s, o[1].max(e[1]) + s, o[2].max(e[2]) + s]);
            let mut stack = vec![0u32];
            while let Some(ni) = stack.pop() {
                let n = &self.nodes[ni as usize];
                if (0..3).any(|k| n.min[k] > smax[k] || n.max[k] < smin[k]) {
                    continue;
                }
                if n.count == 0 {
                    stack.push(n.first);
                    stack.push(n.first + 1);
                    continue;
                }
                for t in &self.tris[n.first as usize..(n.first + n.count) as usize] {
                    if mask & (1 << t.layer) == 0 {
                        continue;
                    }
                    // back faces are neither hit nor overlapped
                    if dot(&t.n, d) > 0.0 {
                        continue;
                    }
                    let q = closest_on_tri(o, &t.p[0], &t.p[1], &t.p[2]);
                    let od = sub(o, &q);
                    let d2 = dot(&od, &od);
                    if d2 <= s * s {
                        let l = d2.sqrt();
                        keep(&mut over, l, if l > 1e-12 { [od[0] / l, od[1] / l, od[2] / l] } else { t.n });
                        continue;
                    }
                    if over.is_some() {
                        continue;
                    }
                    let lim = best.map_or(tmax, |b| b.0);
                    if let Some((tt, nn)) = sweep_tri(o, d, lim, s, t) {
                        if best.is_none_or(|b| tt < b.0) {
                            best = Some((tt, nn));
                        }
                    }
                }
            }
        }
        if let Some((dist, normal)) = over {
            return if s - dist > 0.0 { Sweep::Overlap { depth: s - dist, normal } } else { Sweep::Miss };
        }
        match best {
            Some((t, normal)) => Sweep::Hit { t, normal },
            None => Sweep::Miss,
        }
    }
}

/// A sphere's sweep against one front-facing triangle it does not overlap at the start: the first contact's t and
/// normal.
fn sweep_tri(o: &V3, d: &V3, tmax: f64, s: f64, t: &Tri) -> Option<(f64, V3)> {
    let dn = dot(&t.n, d);
    let h0 = dot(&sub(o, &t.p[0]), &t.n);
    // the face: the plane reached at distance s with the touching point inside the triangle is the first contact
    if dn < 0.0 && h0 >= s {
        let tf = (h0 - s) / -dn;
        if tf > tmax {
            return None;
        }
        let q = mad(&mad(o, d, tf), &t.n, -s);
        let c = closest_on_tri(&q, &t.p[0], &t.p[1], &t.p[2]);
        let e = sub(&q, &c);
        if dot(&e, &e) <= 1e-18 * (1.0 + dot(&q, &q)) {
            return Some((tf, t.n));
        }
    } else if h0 < -s {
        return None;
    }
    // the edges and the corners
    let mut best: Option<f64> = None;
    for k in 0..3 {
        let (a, b) = (&t.p[k], &t.p[(k + 1) % 3]);
        let lim = best.unwrap_or(tmax);
        if let Some(x) = ray_cylinder(o, d, a, b, s, lim) {
            best = Some(x);
        }
        let lim = best.unwrap_or(tmax);
        if let Some(x) = ray_sphere(o, d, a, s, lim) {
            best = Some(x);
        }
    }
    let tt = best?;
    let c = mad(o, d, tt);
    let q = closest_on_tri(&c, &t.p[0], &t.p[1], &t.p[2]);
    let n = sub(&c, &q);
    let l = len(&n);
    Some((tt, if l > 1e-12 { [n[0] / l, n[1] / l, n[2] / l] } else { t.n }))
}

fn det3(m: &Affine) -> f64 {
    let a = &m.0;
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

fn pose_key(m: &Affine) -> [[u64; 4]; 3] {
    m.0.map(|r| r.map(f64::to_bits))
}

/// A Planes-type CollisionModule's plane in the simulation frame: n.p + d = the signed distance (n: the plane
/// Transform's up axis).
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub n: V3,
    pub d: f64,
}

/// PlaneCollision's (hit point, normal) for a particle at `p` (the step's end) moving at `v` with radius `r`.
pub fn plane_hit(planes: &[Plane], p: &V3, v: &V3, r: f64) -> Option<(V3, V3)> {
    let sp = len(v);
    for pl in planes {
        let dist = dot(p, &pl.n) + pl.d;
        if dist > r {
            continue;
        }
        let dir = if sp > 1e-5 { [v[0] / sp, v[1] / sp, v[2] / sp] } else { [0.0; 3] };
        if dot(&dir, &pl.n).abs() < 1e-4 {
            continue;
        }
        let t = -(dist - r) / dot(v, &pl.n);
        return Some((mad(p, v, t), pl.n));
    }
    None
}

/// PerformPlaneCollisions' response to one hit, in the simulation frame: the particle at `p` (the step's end) with total
/// velocity `v` (x the speed modifier). The remaining displacement and the velocity are reflected about the plane,
/// scaled by 1 - dampen, their normal parts by bounce. Returns (position, velocity); the caller stores
/// velocity / speedModifier - animatedVelocity.
pub fn respond(p: &V3, v: &V3, hit: &V3, n: &V3, dampen: f64, bounce: f64) -> (V3, V3) {
    let keep = 1.0 - dampen;
    let lose_n = 1.0 - bounce;
    let reflect = |x: &V3| {
        let k = -2.0 * dot(x, n);
        let mut r = [(x[0] + n[0] * k) * keep, (x[1] + n[1] * k) * keep, (x[2] + n[2] * k) * keep];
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
    use super::*;

    fn quad_world() -> CollisionWorld {
        // a 10 x 10 floor at y = 0 facing up: (p1 - p0) x (p2 - p0) = +y
        let tris = vec![[[-5.0, 0.0, -5.0], [-5.0, 0.0, 5.0], [5.0, 0.0, 5.0]], [[-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], [5.0, 0.0, -5.0]]];
        let id = Affine([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        CollisionWorld::new(&[ColliderInstance { geom: Rc::new(Geom::Tris(tris)), world: id, layer: 0, id: 1 }])
    }

    #[test]
    fn sweeps_hit_front_faces_only() {
        let w = quad_world();
        // falling onto the floor: the sphere (radius 0.1) touches at y = 0.1
        match w.sweep(&[1.0, 1.0, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Hit { t, normal } => {
                assert!((t - 0.9).abs() < 1e-12, "{t}");
                assert!((normal[1] - 1.0).abs() < 1e-12);
            }
            s => panic!("{s:?}"),
        }
        // from below: the back face is culled
        assert_eq!(w.sweep(&[1.0, -1.0, 1.0], &[0.0, 1.0, 0.0], 2.0, 0.1, u32::MAX), Sweep::Miss);
        // starting inside the skin: an overlap (the MTD: depth, out of the face); from below it pushes down
        match w.sweep(&[1.0, 0.04, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Overlap { depth, normal } => assert!((depth - 0.06).abs() < 1e-12 && (normal[1] - 1.0).abs() < 1e-12),
            s => panic!("{s:?}"),
        }
        match w.sweep(&[1.0, -0.04, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, u32::MAX) {
            Sweep::Overlap { depth, normal } => assert!((depth - 0.06).abs() < 1e-12 && (normal[1] + 1.0).abs() < 1e-12),
            s => panic!("{s:?}"),
        }
        // moving away from the face it overlaps: culled, so a miss
        assert_eq!(w.sweep(&[1.0, 0.05, 1.0], &[0.0, 1.0, 0.0], 2.0, 0.1, u32::MAX), Sweep::Miss);
        // past the edge: touches the edge's cylinder (x = 5), the normal from the edge
        let d = [0.0, -1.0, 0.0];
        match w.sweep(&[5.05, 1.0, 0.0], &d, 2.0, 0.1, u32::MAX) {
            Sweep::Hit { t, normal } => {
                let exp = 1.0 - (0.01f64 - 0.0025).sqrt();
                assert!((t - exp).abs() < 1e-9, "{t} {exp}");
                assert!(normal[0] > 0.0 && normal[1] > 0.0);
            }
            s => panic!("{s:?}"),
        }
        // the layer mask
        assert_eq!(w.sweep(&[1.0, 1.0, 1.0], &[0.0, -1.0, 0.0], 2.0, 0.1, 0b10), Sweep::Miss);
        // the clearance is the distance to the floor (exact at a leaf)
        assert!((w.clearance(&[1.0, 3.0, 1.0], u32::MAX) - 3.0).abs() < 1e-12);
        assert!((w.clearance(&[8.0, 0.0, 0.0], u32::MAX) - 3.0).abs() < 1e-12);
    }

    #[test]
    fn box_faces_point_out() {
        let Geom::Tris(t) = Geom::boxed([0.0, 1.0, 0.0], [2.0, 2.0, 2.0]) else { panic!() };
        assert_eq!(t.len(), 12);
        for tri in &t {
            let n = cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0]));
            let c = [(tri[0][0] + tri[1][0] + tri[2][0]) / 3.0, (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0 - 1.0, (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0];
            assert!(dot(&n, &c) > 0.0);
        }
    }

    #[test]
    fn response_is_unitys() {
        // bounce 0, dampen 0.4: the normal part removed, the rest x 0.6; the position slides
        let (p, v) = respond(&[1.0, -0.2, 0.0], &[2.0, -3.0, 0.0], &[0.8, 0.0, 0.0], &[0.0, 1.0, 0.0], 0.4, 0.0);
        assert!((v[0] - 1.2).abs() < 1e-12 && v[1].abs() < 1e-12);
        assert!((p[0] - (0.8 + 0.2 * 0.6)).abs() < 1e-12 && p[1].abs() < 1e-12);
        // bounce 1, dampen 0: a mirror
        let (p, v) = respond(&[1.0, -0.2, 0.0], &[2.0, -3.0, 0.0], &[0.8, 0.0, 0.0], &[0.0, 1.0, 0.0], 0.0, 1.0);
        assert!((v[1] - 3.0).abs() < 1e-12 && (p[1] - 0.2).abs() < 1e-12);
        // a plane hit backs the particle up along its velocity to the radius
        let pl = [Plane { n: [0.0, 1.0, 0.0], d: 0.0 }];
        let (h, n) = plane_hit(&pl, &[0.0, -0.5, 0.0], &[0.0, -2.0, 0.0], 0.25).unwrap();
        assert!((h[1] - 0.25).abs() < 1e-12 && n[1] == 1.0);
        assert!(plane_hit(&pl, &[0.0, 0.5, 0.0], &[0.0, -2.0, 0.0], 0.25).is_none());
    }
}
