use super::geometry::{closest_on_tri, dot, len, mad, ray_cylinder, ray_sphere, sub};
use super::world::{CollisionWorld, Tri};
use crate::vecmath::Vector3;

/// The normals point toward the sphere's centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sweep {
    Miss,
    /// PhysX's MTD; a zero depth is no hit.
    Overlap {
        depth: f64,
        normal: Vector3,
    },
    Hit {
        distance: f64,
        normal: Vector3,
    },
}

pub(super) fn sweep_tri(
    o: &Vector3,
    d: &Vector3,
    tmax: f64,
    s: f64,
    t: &Tri,
) -> Option<(f64, Vector3)> {
    let dn = dot(&t.n, d);
    let h0 = dot(&sub(o, &t.p[0]), &t.n);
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
    Some((
        tt,
        if l > 1e-12 {
            [n[0] / l, n[1] / l, n[2] / l]
        } else {
            t.n
        },
    ))
}

fn keep(over: &mut Option<(f64, Vector3)>, dist: f64, n: Vector3) {
    if over.is_none_or(|(od, _)| dist < od) {
        *over = Some((dist, n));
    }
}

/// One triangle of a sweep: an overlap goes to `over`, a contact to `best`.
fn visit(
    t: &Tri,
    o: &Vector3,
    d: &Vector3,
    tmax: f64,
    s: f64,
    best: &mut Option<(f64, Vector3)>,
    over: &mut Option<(f64, Vector3)>,
) {
    // PhysX culls back faces, before the overlap test
    if dot(&t.n, d) > 0.0 {
        return;
    }
    let q = closest_on_tri(o, &t.p[0], &t.p[1], &t.p[2]);
    let od = sub(o, &q);
    let d2 = dot(&od, &od);
    if d2 <= s * s {
        let l = d2.sqrt();
        keep(
            over,
            l,
            if l > 1e-12 {
                [od[0] / l, od[1] / l, od[2] / l]
            } else {
                t.n
            },
        );
        return;
    }
    if over.is_some() {
        return;
    }
    let lim = best.map_or(tmax, |b| b.0);
    if let Some((tt, nn)) = sweep_tri(o, d, lim, s, t) {
        if best.is_none_or(|b| tt < b.0) {
            *best = Some((tt, nn));
        }
    }
}

impl CollisionWorld {
    /// An initial overlap ends the search (PhysX), else the first contact.
    pub fn sweep(&self, o: &Vector3, d: &Vector3, tmax: f64, s: f64, mask: u32) -> Sweep {
        let mut best: Option<(f64, Vector3)> = None;
        let mut over: Option<(f64, Vector3)> = None;
        for (c, r, layer) in &self.spheres {
            if mask & (1 << layer) == 0 {
                continue;
            }
            let rr = r + s;
            let oc = sub(o, c);
            if dot(&oc, &oc) <= rr * rr {
                let l = len(&oc);
                keep(
                    &mut over,
                    l - r,
                    if l > 1e-12 {
                        [oc[0] / l, oc[1] / l, oc[2] / l]
                    } else {
                        [0.0, 1.0, 0.0]
                    },
                );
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
        let e = mad(o, d, tmax);
        let (smin, smax) = (
            [o[0].min(e[0]) - s, o[1].min(e[1]) - s, o[2].min(e[2]) - s],
            [o[0].max(e[0]) + s, o[1].max(e[1]) + s, o[2].max(e[2]) + s],
        );
        if !self.nodes.is_empty() {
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
                    if mask & (1 << t.layer) != 0 {
                        visit(t, o, d, tmax, s, &mut best, &mut over);
                    }
                }
            }
        }
        let mut cells = Vec::new();
        for f in self.fields.iter().filter(|f| mask & (1 << f.layer) != 0) {
            cells.clear();
            f.tris_in(&smin, &smax, &mut cells);
            for t in &cells {
                visit(t, o, d, tmax, s, &mut best, &mut over);
            }
        }
        if let Some((dist, normal)) = over {
            return if s - dist > 0.0 {
                Sweep::Overlap {
                    depth: s - dist,
                    normal,
                }
            } else {
                Sweep::Miss
            };
        }
        match best {
            Some((distance, normal)) => Sweep::Hit { distance, normal },
            None => Sweep::Miss,
        }
    }
}
