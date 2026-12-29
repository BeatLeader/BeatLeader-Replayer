// Unity's Stable Fit split spheres (UnityPlayer 1.44.1) in the player's f32 order of operations

pub(super) type M4 = [f32; 16];
pub(super) type V3 = [f32; 3];

// Matrix4x4f::SetPerspective: cosf / sinf of the f32 half angle
pub(super) fn perspective(fov: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let h = fov * 0.5 / 360.0;
    let rad = (h + h) * std::f32::consts::PI;
    let cot = ((rad as f64).cos() as f32) / ((rad as f64).sin() as f32);
    let mut m = [0.0; 16];
    m[0] = cot / aspect;
    m[5] = cot;
    m[10] = (near + far) / (near - far);
    m[11] = -1.0;
    m[14] = (near + near) * far / (near - far);
    m
}

// Camera::GetWorldToClipMatrix's product: column j = ((b.y * a1 + b.x * a0) + b.z * a2) + b.w * a3
pub(super) fn multiply(a: &M4, b: &M4) -> M4 {
    let mut m = [0.0; 16];
    for j in 0..4 {
        for r in 0..4 {
            m[j * 4 + r] = ((b[j * 4 + 1] * a[4 + r] + b[j * 4] * a[r]) + b[j * 4 + 2] * a[8 + r])
                + b[j * 4 + 3] * a[12 + r];
        }
    }
    m
}

// InvertMatrix4x4_Full is Mesa's invert_matrix_general; a singular matrix comes out all zero
pub(super) fn invert_full(m: &M4) -> M4 {
    invert_general(m).unwrap_or([0.0; 16])
}

fn invert_general(m: &M4) -> Option<M4> {
    let row = |i: usize| {
        let mut r = [0.0f32; 8];
        for c in 0..4 {
            r[c] = m[c * 4 + i];
        }
        r[4 + i] = 1.0;
        r
    };
    let (mut r0, mut r1, mut r2, mut r3) = (row(0), row(1), row(2), row(3));
    if r3[0].abs() > r2[0].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if r2[0].abs() > r1[0].abs() {
        std::mem::swap(&mut r2, &mut r1);
    }
    if r1[0].abs() > r0[0].abs() {
        std::mem::swap(&mut r1, &mut r0);
    }
    if r0[0] == 0.0 {
        return None;
    }
    let (m1, m2, m3) = (r1[0] / r0[0], r2[0] / r0[0], r3[0] / r0[0]);
    for j in 1..8 {
        let s = r0[j];
        if j < 4 || s != 0.0 {
            r1[j] -= m1 * s;
            r2[j] -= m2 * s;
            r3[j] -= m3 * s;
        }
    }
    if r3[1].abs() > r2[1].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if r2[1].abs() > r1[1].abs() {
        std::mem::swap(&mut r2, &mut r1);
    }
    if r1[1] == 0.0 {
        return None;
    }
    let (m2, m3) = (r2[1] / r1[1], r3[1] / r1[1]);
    for j in 2..8 {
        let s = r1[j];
        if j < 4 || s != 0.0 {
            r2[j] -= m2 * s;
            r3[j] -= m3 * s;
        }
    }
    if r3[2].abs() > r2[2].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if r2[2] == 0.0 {
        return None;
    }
    let m3 = r3[2] / r2[2];
    for j in 3..8 {
        r3[j] -= m3 * r2[j];
    }
    if r3[3] == 0.0 {
        return None;
    }
    let s = 1.0 / r3[3];
    for v in &mut r3[4..] {
        *v *= s;
    }
    let (m2, s) = (r2[3], 1.0 / r2[2]);
    let (m1, m0) = (r1[3], r0[3]);
    for j in 4..8 {
        r2[j] = s * (r2[j] - r3[j] * m2);
        r1[j] -= r3[j] * m1;
        r0[j] -= r3[j] * m0;
    }
    let (m1, s) = (r1[2], 1.0 / r1[1]);
    let m0 = r0[2];
    for j in 4..8 {
        r1[j] = s * (r1[j] - r2[j] * m1);
        r0[j] -= r2[j] * m0;
    }
    let (m0, s) = (r0[1], 1.0 / r0[0]);
    for j in 4..8 {
        r0[j] = s * (r0[j] - r1[j] * m0);
    }
    let mut out = [0.0; 16];
    for (i, r) in [r0, r1, r2, r3].iter().enumerate() {
        for c in 0..4 {
            out[c * 4 + i] = r[4 + c];
        }
    }
    Some(out)
}

fn transform(m: &M4, v: V3, r: usize) -> f32 {
    ((v[1] * m[4 + r] + v[0] * m[r]) + v[2] * m[8 + r]) + m[12 + r]
}

pub(super) fn multiply_point3(m: &M4, v: V3) -> V3 {
    [transform(m, v, 0), transform(m, v, 1), transform(m, v, 2)]
}

fn perspective_multiply_point3(m: &M4, v: V3) -> V3 {
    let w = transform(m, v, 3);
    if w.abs() > 1e-7 {
        let s = 1.0 / w;
        let p = multiply_point3(m, v);
        [p[0] * s, p[1] * s, p[2] * s]
    } else {
        [0.0; 3]
    }
}

fn frustum_points(clip_to_view: &M4) -> [V3; 8] {
    const CORNERS: [V3; 8] = [
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    CORNERS.map(|c| perspective_multiply_point3(clip_to_view, c))
}

fn frustum_portion(p: &[V3; 8], t0: f32, t1: f32) -> [V3; 8] {
    let lerp = |n: V3, f: V3, t: f32| {
        [
            t * f[0] + (1.0 - t) * n[0],
            t * f[1] + (1.0 - t) * n[1],
            t * f[2] + (1.0 - t) * n[2],
        ]
    };
    std::array::from_fn(|i| {
        if i < 4 {
            lerp(p[i], p[i + 4], t0)
        } else {
            lerp(p[i - 4], p[i], t1)
        }
    })
}

fn dist2(a: V3, b: V3) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[1] * d[1] + d[0] * d[0]) + d[2] * d[2]
}

// CalculateBoundingSphereFromFrustumPoints: points 0, 3, 5, 7, a diagonal when the others fit
fn bounding_sphere(p: &[V3; 8]) -> (V3, f32) {
    let q = [p[0], p[3], p[5], p[7]];
    for (a, b, t) in [(q[2], q[3], [q[0], q[1]]), (q[0], q[1], [q[2], q[3]])] {
        let c = [
            (b[0] + a[0]) * 0.5,
            (b[1] + a[1]) * 0.5,
            (b[2] + a[2]) * 0.5,
        ];
        let r2 = dist2(a, c);
        if r2 >= dist2(t[0], c) && r2 >= dist2(t[1], c) {
            return (c, r2.sqrt());
        }
    }
    sphere_from_4_points(&q)
}

// Matrix4x4f::GetDeterminant, in f64
pub(super) fn determinant(m: &M4) -> f32 {
    let g = |r: usize, c: usize| m[c * 4 + r] as f64;
    let (m00, m01, m02, m03) = (g(0, 0), g(0, 1), g(0, 2), g(0, 3));
    let (m10, m11, m12, m13) = (g(1, 0), g(1, 1), g(1, 2), g(1, 3));
    let (m20, m21, m22, m23) = (g(2, 0), g(2, 1), g(2, 2), g(2, 3));
    let (m30, m31, m32, m33) = (g(3, 0), g(3, 1), g(3, 2), g(3, 3));
    (m03 * m12 * m21 * m30 - m02 * m13 * m21 * m30 - m03 * m11 * m22 * m30
        + m01 * m13 * m22 * m30
        + m02 * m11 * m23 * m30
        - m01 * m12 * m23 * m30
        - m03 * m12 * m20 * m31
        + m02 * m13 * m20 * m31
        + m03 * m10 * m22 * m31
        - m00 * m13 * m22 * m31
        - m02 * m10 * m23 * m31
        + m00 * m12 * m23 * m31
        + m03 * m11 * m20 * m32
        - m01 * m13 * m20 * m32
        - m03 * m10 * m21 * m32
        + m00 * m13 * m21 * m32
        + m01 * m10 * m23 * m32
        - m00 * m11 * m23 * m32
        - m02 * m11 * m20 * m33
        + m01 * m12 * m20 * m33
        + m02 * m10 * m21 * m33
        - m00 * m12 * m21 * m33
        - m01 * m10 * m22 * m33
        + m00 * m11 * m22 * m33) as f32
}

pub(super) fn sphere_from_4_points(q: &[V3; 4]) -> (V3, f32) {
    let n: [f32; 4] = q.map(|p| (p[1] * p[1] + p[0] * p[0]) + p[2] * p[2]);
    let col = |k: usize| q.map(|p| p[k]);
    let det = |c: [[f32; 4]; 4]| {
        let mut m = [0.0; 16];
        for (j, c) in c.iter().enumerate() {
            m[j * 4..j * 4 + 4].copy_from_slice(c);
        }
        determinant(&m)
    };
    let (x, y, z, one) = (col(0), col(1), col(2), [1.0; 4]);
    let a = det([x, y, z, one]);
    let dx = det([n, y, z, one]);
    let dy = det([x, n, z, one]);
    let dz = det([x, y, n, one]);
    let half = |d: f32| (d as f64 * 0.5 / a as f64) as f32;
    let c = [half(dx), half(dy), half(dz)];
    let r2 = (c[1] * c[1] + c[0] * c[0]) + c[2] * c[2] - det([n, x, y, z]) / a;
    (c, r2.sqrt())
}

pub(super) struct Lens {
    pub fov: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

// The split spheres in view space; the game fails every split under 1e-5 of the frustum
pub(super) fn cascade_spheres(
    lens: &Lens,
    clip_to_world: impl Fn() -> M4,
    distance: f32,
    ratios: &[f32],
) -> Option<Vec<(V3, f32)>> {
    let (n, f) = (lens.near, lens.far);
    let inv = invert_full(&perspective(lens.fov, lens.aspect, n, f));
    let s: [f32; 4] = std::array::from_fn(|r| ((inv[r] + inv[4 + r]) + inv[8 + r]) + inv[12 + r]);
    let (factor, points) = if s[3].abs() > 1e-7 {
        let w = 1.0 / s[3];
        let c = [s[0] * w, s[1] * w, s[2] * w];
        let a = ((c[0] * c[0] + c[1] * c[1]) + c[2] * c[2]).sqrt() / f;
        let o = sphere_offset(lens.fov);
        let (aa, om) = (a * a, 1.0 - o);
        let t = (aa * om * om - aa * o * o) + o * o;
        ((t.sqrt() + o) / aa, frustum_points(&inv))
    } else {
        // |w| <= 1e-7: the world-space frustum, which the game still transforms as view space
        (1.0, frustum_points(&clip_to_world()))
    };
    let t = (distance - n) * factor / (f - n);
    if t <= 1e-5 {
        return None;
    }
    Some(
        ratios
            .windows(2)
            .map(|w| bounding_sphere(&frustum_portion(&points, t * w[0], t * w[1])))
            .collect(),
    )
}

// CalculateShadowSphereOffset for a perspective camera
pub(super) fn sphere_offset(fov: f32) -> f32 {
    let k = 1.0 - fov / 180.0;
    (if 0.0 > k { 0.0 } else { k.min(1.0) }) * 0.4
}
