use super::geometry::{closest_on_tri, cross, dot, len, sub};
use crate::field::Affine;
use crate::vecmath::Vector3;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum Geom {
    /// MeshCollider, BoxCollider
    Tris(Vec<[Vector3; 3]>),
    Sphere {
        center: Vector3,
        radius: f64,
    },
}

impl Geom {
    pub fn boxed(center: Vector3, size: Vector3) -> Geom {
        let h = [
            size[0].abs() * 0.5,
            size[1].abs() * 0.5,
            size[2].abs() * 0.5,
        ];
        let c = |sx: f64, sy: f64, sz: f64| {
            [
                center[0] + sx * h[0],
                center[1] + sy * h[1],
                center[2] + sz * h[2],
            ]
        };
        let p: Vec<Vector3> = (0..8)
            .map(|i| {
                c(
                    if i & 1 != 0 { 1.0 } else { -1.0 },
                    if i & 2 != 0 { 1.0 } else { -1.0 },
                    if i & 4 != 0 { 1.0 } else { -1.0 },
                )
            })
            .collect();
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let mut t = Vec::with_capacity(12);
        for q in quads {
            let (a, b, cc, d) = (p[q[0]], p[q[1]], p[q[2]], p[q[3]]);
            let n = cross(&sub(&b, &a), &sub(&d, &a));
            let mid = [
                (a[0] + cc[0]) * 0.5 - center[0],
                (a[1] + cc[1]) * 0.5 - center[1],
                (a[2] + cc[2]) * 0.5 - center[2],
            ];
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

#[derive(Clone, Debug)]
pub struct ColliderInstance {
    pub geom: Rc<Geom>,
    pub world: Affine,
    pub layer: u32,
    pub id: u64,
}

#[derive(Clone, Debug)]
pub(super) struct Tri {
    pub(super) p: [Vector3; 3],
    pub(super) n: Vector3,
    pub(super) layer: u32,
}

#[derive(Clone, Debug)]
pub(super) struct Node {
    pub(super) min: Vector3,
    pub(super) max: Vector3,
    /// a leaf's first triangle (count > 0), else its first child
    pub(super) first: u32,
    pub(super) count: u32,
}

#[derive(Clone, Debug, Default)]
pub struct CollisionWorld {
    pub(super) tris: Vec<Tri>,
    pub(super) nodes: Vec<Node>,
    pub(super) spheres: Vec<(Vector3, f64, u32)>,
    pub ids: Vec<u64>,
    pub(super) poses: Vec<[[u64; 4]; 3]>,
}

pub(super) fn det3(m: &Affine) -> f64 {
    let a = &m.0;
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}

pub(super) fn pose_key(m: &Affine) -> [[u64; 4]; 3] {
    m.0.map(|r| r.map(f64::to_bits))
}

impl CollisionWorld {
    pub fn new(colliders: &[ColliderInstance]) -> CollisionWorld {
        let mut w = CollisionWorld {
            ids: colliders.iter().map(|c| c.id).collect(),
            poses: colliders.iter().map(|c| pose_key(&c.world)).collect(),
            ..Default::default()
        };
        for c in colliders {
            match &*c.geom {
                Geom::Tris(tris) => {
                    let det = det3(&c.world);
                    for t in tris {
                        let mut p = [
                            c.world.point(&t[0]),
                            c.world.point(&t[1]),
                            c.world.point(&t[2]),
                        ];
                        // PhysX's mesh scale keeps the outward side under a mirroring matrix
                        if det < 0.0 {
                            p.swap(1, 2);
                        }
                        let n = cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]));
                        let l = len(&n);
                        if !(l > 1e-20) {
                            continue;
                        }
                        w.tris.push(Tri {
                            p,
                            n: [n[0] / l, n[1] / l, n[2] / l],
                            layer: c.layer,
                        });
                    }
                }
                Geom::Sphere { center, radius } => {
                    // Unity scales a SphereCollider's radius by the largest axis scale
                    let s = (0..3)
                        .map(|k| len(&[c.world.0[0][k], c.world.0[1][k], c.world.0[2][k]]))
                        .fold(0.0, f64::max);
                    w.spheres
                        .push((c.world.point(center), radius.abs() * s, c.layer));
                }
            }
        }
        w.build();
        w
    }

    pub fn same(&self, colliders: &[ColliderInstance]) -> bool {
        self.ids.len() == colliders.len()
            && colliders
                .iter()
                .zip(self.ids.iter().zip(&self.poses))
                .all(|(c, (id, p))| c.id == *id && pose_key(&c.world) == *p)
    }

    pub fn is_empty(&self) -> bool {
        self.tris.is_empty() && self.spheres.is_empty()
    }

    pub fn triangles(&self) -> usize {
        self.tris.len()
    }

    pub(super) fn build(&mut self) {
        self.nodes.clear();
        if self.tris.is_empty() {
            return;
        }
        let mut order: Vec<u32> = (0..self.tris.len() as u32).collect();
        let cent: Vec<Vector3> = self
            .tris
            .iter()
            .map(|t| {
                [
                    (t.p[0][0] + t.p[1][0] + t.p[2][0]) / 3.0,
                    (t.p[0][1] + t.p[1][1] + t.p[2][1]) / 3.0,
                    (t.p[0][2] + t.p[1][2] + t.p[2][2]) / 3.0,
                ]
            })
            .collect();
        self.nodes.push(Node {
            min: [0.0; 3],
            max: [0.0; 3],
            first: 0,
            count: 0,
        });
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
            let (mut cmn, mut cmx) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for &ti in &order[a..b] {
                for k in 0..3 {
                    cmn[k] = cmn[k].min(cent[ti as usize][k]);
                    cmx[k] = cmx[k].max(cent[ti as usize][k]);
                }
            }
            let axis = (0..3)
                .max_by(|&x, &y| (cmx[x] - cmn[x]).total_cmp(&(cmx[y] - cmn[y])))
                .unwrap();
            let mid = (a + b) / 2;
            order[a..b].select_nth_unstable_by(mid - a, |x, y| {
                cent[*x as usize][axis].total_cmp(&cent[*y as usize][axis])
            });
            let left = self.nodes.len();
            self.nodes.push(Node {
                min: [0.0; 3],
                max: [0.0; 3],
                first: 0,
                count: 0,
            });
            self.nodes.push(Node {
                min: [0.0; 3],
                max: [0.0; 3],
                first: 0,
                count: 0,
            });
            self.nodes[ni].first = left as u32;
            stack.push((left, a, mid));
            stack.push((left + 1, mid, b));
        }
        let tris = std::mem::take(&mut self.tris);
        self.tris = order.iter().map(|&i| tris[i as usize].clone()).collect();
    }

    /// A lower bound of the distance to the mask's colliders (infinite without one).
    pub fn clearance(&self, p: &Vector3, mask: u32) -> f64 {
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
        let mut best2 = if best.is_finite() {
            best.max(0.0).powi(2)
        } else {
            f64::INFINITY
        };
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
                let (l, r) = (n.first, n.first + 1);
                let (dl, dr) = (
                    box_d2(&self.nodes[l as usize]),
                    box_d2(&self.nodes[r as usize]),
                );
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
}
