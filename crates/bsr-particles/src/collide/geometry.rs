use crate::vecmath::Vector3;

pub(super) fn sub(a: &Vector3, b: &Vector3) -> Vector3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn dot(a: &Vector3, b: &Vector3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: &Vector3, b: &Vector3) -> Vector3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn len(a: &Vector3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn mad(a: &Vector3, d: &Vector3, t: f64) -> Vector3 {
    [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]
}

/// Ericson, Real-Time Collision Detection 5.1.5.
pub fn closest_on_tri(p: &Vector3, a: &Vector3, b: &Vector3, c: &Vector3) -> Vector3 {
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
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

/// The first t in [0, tmax] at distance r from point c (d unit).
pub(super) fn ray_sphere(o: &Vector3, d: &Vector3, c: &Vector3, r: f64, tmax: f64) -> Option<f64> {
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

/// The first t in [0, tmax] at distance r from segment (a, b)'s interior (d unit).
pub(super) fn ray_cylinder(
    o: &Vector3,
    d: &Vector3,
    a: &Vector3,
    b: &Vector3,
    r: f64,
    tmax: f64,
) -> Option<f64> {
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    if !(l2 > 1e-24) {
        return None;
    }
    let ao = sub(o, a);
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
