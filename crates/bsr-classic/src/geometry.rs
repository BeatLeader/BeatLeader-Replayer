use glam::{EulerRot, Quat, Vec2, Vec3};
use std::path::Path;

/// In three.js space (right-handed, -Z forward, counter-clockwise front faces).
#[derive(Clone, Copy)]
pub(crate) struct Vert {
    pub(crate) position: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) uv: Vec2,
    pub(crate) uv1: Vec2,
    pub(crate) color: [u8; 4],
}

pub(crate) type Tri = [Vert; 3];

pub(crate) fn read_obj(path: &Path) -> Vec<Tri> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut v, mut vt, mut vn) = (Vec::new(), Vec::new(), Vec::new());
    let mut tris = Vec::new();
    let num = |s: &str| {
        s.parse::<f32>()
            .unwrap_or_else(|e| panic!("{}: {s}: {e}", path.display()))
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("v") => v.push(Vec3::new(
                num(it.next().unwrap()),
                num(it.next().unwrap()),
                num(it.next().unwrap()),
            )),
            Some("vt") => vt.push(Vec2::new(num(it.next().unwrap()), num(it.next().unwrap()))),
            Some("vn") => vn.push(Vec3::new(
                num(it.next().unwrap()),
                num(it.next().unwrap()),
                num(it.next().unwrap()),
            )),
            Some("f") => {
                let corners: Vec<(usize, Option<usize>, Option<usize>)> = it
                    .map(|c| {
                        let mut s = c.split('/');
                        let i = |x: Option<&str>| {
                            x.filter(|x| !x.is_empty())
                                .map(|x| x.parse::<usize>().unwrap() - 1)
                        };
                        (i(s.next()).unwrap(), i(s.next()), i(s.next()))
                    })
                    .collect();
                for k in 1..corners.len() - 1 {
                    let c = [corners[0], corners[k], corners[k + 1]];
                    let flat = (v[c[1].0] - v[c[0].0])
                        .cross(v[c[2].0] - v[c[0].0])
                        .normalize_or_zero();
                    tris.push(c.map(|(pi, ti, ni)| Vert {
                        position: v[pi],
                        normal: ni.map_or(flat, |n| vn[n]),
                        uv: ti.map_or(Vec2::ZERO, |t| vt[t]),
                        uv1: Vec2::ZERO,
                        color: [255; 4],
                    }));
                }
            }
            _ => {}
        }
    }
    tris
}

/// stageNormal.js's atlas masks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NormalRegion {
    Sky,
    Backglow,
    Plain,
}

pub(crate) fn normal_region(uv: Vec2) -> NormalRegion {
    if uv.x < 0.5 {
        NormalRegion::Sky
    } else if uv.x < 0.75 && uv.y >= 0.5 {
        NormalRegion::Backglow
    } else {
        NormalRegion::Plain
    }
}

/// stageAdditive.js's atlas masks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AdditiveRegion {
    Tunnel,
    Floor,
    LeftLaser,
    RightLaser,
    TextGlow,
    Plain,
}

pub(crate) fn additive_region(uv: Vec2) -> AdditiveRegion {
    let (u, v) = (uv.x, uv.y);
    if (0.87..0.935).contains(&u) && (0.5..0.75).contains(&v) {
        AdditiveRegion::Tunnel
    } else if u >= 0.935 && (0.5..0.75).contains(&v) {
        AdditiveRegion::Floor
    } else if (0.5..0.625).contains(&u) && v < 0.5 {
        AdditiveRegion::LeftLaser
    } else if (0.625..0.75).contains(&u) && v < 0.5 {
        AdditiveRegion::RightLaser
    } else if (0.87..0.935).contains(&u) && (0.25..0.5).contains(&v) {
        AdditiveRegion::TextGlow
    } else {
        AdditiveRegion::Plain
    }
}

/// The JS masks are per fragment; only the tunnel neon's margin reaches over its mask's edge.
pub(crate) fn centroid(t: &Tri) -> Vec2 {
    (t[0].uv + t[1].uv + t[2].uv) / 3.0
}

pub(crate) fn atlas_uv(tris: &mut [Tri]) {
    for t in tris {
        for c in t.iter_mut() {
            c.uv.x = (c.uv.x - 0.5) * 2.0;
        }
    }
}

pub(crate) fn transformed(tris: &[Tri], m: glam::Mat4) -> Vec<Tri> {
    let nm = glam::Mat3::from_mat4(m).inverse().transpose();
    tris.iter()
        .map(|t| {
            t.map(|c| Vert {
                position: m.transform_point3(c.position),
                normal: (nm * c.normal).normalize_or_zero(),
                ..c
            })
        })
        .collect()
}

pub(crate) fn unity(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, -v.z)
}

pub(crate) fn unity_rot(q: Quat) -> [f32; 4] {
    [-q.x, -q.y, q.z, q.w]
}

pub(crate) fn euler(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(EulerRot::XYZ, x, y, z)
}
