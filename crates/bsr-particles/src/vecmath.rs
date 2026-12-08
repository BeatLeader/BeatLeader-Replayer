pub type Vector3 = [f64; 3];
pub type Quaternion = [f64; 4];

const DEG: f64 = std::f64::consts::PI / 180.0;

pub fn normalize(v: &mut Vector3) {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        v[0] /= l;
        v[1] /= l;
        v[2] /= l;
    }
}

/// Unity's order: Z, then X, then Y.
pub fn quat_from_euler_deg(e: Vector3) -> Quaternion {
    let (hx, hy, hz) = (e[0] * DEG * 0.5, e[1] * DEG * 0.5, e[2] * DEG * 0.5);
    let (cx, sx) = (hx.cos(), hx.sin());
    let (cy, sy) = (hy.cos(), hy.sin());
    let (cz, sz) = (hz.cos(), hz.sin());
    [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ]
}

pub fn quat_rotate(q: &Quaternion, v: &mut Vector3) {
    let (x, y, z) = (v[0], v[1], v[2]);
    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let ix = qw * x + qy * z - qz * y;
    let iy = qw * y + qz * x - qx * z;
    let iz = qw * z + qx * y - qy * x;
    let iw = -qx * x - qy * y - qz * z;
    v[0] = ix * qw + iw * -qx + iy * -qz - iz * -qy;
    v[1] = iy * qw + iw * -qy + iz * -qx - ix * -qz;
    v[2] = iz * qw + iw * -qz + ix * -qy - iy * -qx;
}

pub fn quat_conjugate(q: &Quaternion) -> Quaternion {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Quaternion.LookRotation(dir, Y); Y-up degenerate case X.
pub fn look_rotation(dir: Vector3) -> Quaternion {
    let mut f = dir;
    normalize(&mut f);
    let up_ref = if f[1].abs() > 0.999 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let mut r = cross(up_ref, f);
    normalize(&mut r);
    let u = cross(f, r);
    quat_from_basis(r, u, f)
}

pub fn cross(a: Vector3, b: Vector3) -> Vector3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn quat_from_basis(x: Vector3, y: Vector3, z: Vector3) -> Quaternion {
    let (m11, m12, m13) = (x[0], y[0], z[0]);
    let (m21, m22, m23) = (x[1], y[1], z[1]);
    let (m31, m32, m33) = (x[2], y[2], z[2]);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}
