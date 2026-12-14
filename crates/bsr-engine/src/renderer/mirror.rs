//! MirrorRendererSO.RenderMirror's camera: worldToCameraMatrix × CalculateReflectionMatrix, and
//! the projection whose near plane is the reflection plane (Camera.CalculateObliqueMatrix), as
//! the reversed-Z D3D11 target gets it. The C# steps round as Mono runs them (double inside an
//! expression, float32 at stores); the native steps are UnityPlayer.dll's float32 sequences (the
//! 1.44 build, read from its disassembly).

use glam::{Mat4, Vec3, Vec4};

/// Unity's Matrix4x4 as rows: `m[r][c]` = mRC.
type Rows = [[f32; 4]; 4];

pub(super) struct MirrorCamera {
    /// The reflected view in the engine's view space (+Z forward).
    pub(super) view: Mat4,
    /// The camera's projection with the oblique matrix's z row.
    pub(super) proj: Mat4,
    pub(super) reflection: Mat4,
    /// Plane(pos, normal), world space.
    pub(super) plane: Vec4,
}

impl MirrorCamera {
    /// `view` / `proj`: the camera's, in the engine's form; `pos` / `normal`: the reflection
    /// plane.
    pub(super) fn new(
        view: Mat4,
        proj: Mat4,
        near: f32,
        far: f32,
        pos: Vec3,
        normal: Vec3,
    ) -> MirrorCamera {
        let plane = plane(pos, normal);
        let reflection = reflection_matrix(plane);
        // Unity's worldToCameraMatrix is ours with the z row negated
        let w2c = mul(&flip_z(&rows(view)), &reflection);
        let clip = camera_space_plane(&w2c, pos, normal);
        let gl = gl_perspective(proj.x_axis.x, proj.y_axis.y, near, far);
        let z = device_z_row(&calculate_oblique(&gl, clip));
        // GetGPUProjectionMatrix's z row, the view's z negated
        let mut p = proj;
        p.x_axis.z = z[0];
        p.y_axis.z = z[1];
        p.z_axis.z = -z[2];
        p.w_axis.z = z[3];
        MirrorCamera {
            view: from_rows(&flip_z(&w2c)),
            proj: p,
            reflection: from_rows(&reflection),
            plane: Vec4::from_array(plane),
        }
    }
}

fn rows(m: Mat4) -> Rows {
    std::array::from_fn(|r| m.row(r).to_array())
}

fn from_rows(m: &Rows) -> Mat4 {
    Mat4::from_cols_array_2d(m).transpose()
}

fn flip_z(m: &Rows) -> Rows {
    let mut o = *m;
    o[2] = o[2].map(|x| -x);
    o
}

fn d(x: f32) -> f64 {
    x as f64
}

/// Vector3.Dot
fn dot(a: Vec3, b: Vec3) -> f32 {
    (d(a.x) * d(b.x) + d(a.y) * d(b.y) + d(a.z) * d(b.z)) as f32
}

/// MirrorRendererSO.Plane
fn plane(pos: Vec3, n: Vec3) -> [f32; 4] {
    [n.x, n.y, n.z, (0.0 - d(dot(pos, n))) as f32]
}

fn reflection_matrix(p: [f32; 4]) -> Rows {
    let p = p.map(d);
    [
        [
            (1.0 - 2.0 * p[0] * p[0]) as f32,
            (-2.0 * p[0] * p[1]) as f32,
            (-2.0 * p[0] * p[2]) as f32,
            (-2.0 * p[3] * p[0]) as f32,
        ],
        [
            (-2.0 * p[1] * p[0]) as f32,
            (1.0 - 2.0 * p[1] * p[1]) as f32,
            (-2.0 * p[1] * p[2]) as f32,
            (-2.0 * p[3] * p[1]) as f32,
        ],
        [
            (-2.0 * p[2] * p[0]) as f32,
            (-2.0 * p[2] * p[1]) as f32,
            (1.0 - 2.0 * p[2] * p[2]) as f32,
            (-2.0 * p[3] * p[2]) as f32,
        ],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Matrix4x4's operator *
fn mul(a: &Rows, b: &Rows) -> Rows {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            (d(a[r][0]) * d(b[0][c])
                + d(a[r][1]) * d(b[1][c])
                + d(a[r][2]) * d(b[2][c])
                + d(a[r][3]) * d(b[3][c])) as f32
        })
    })
}

/// MirrorRendererSO.CameraSpacePlane: MultiplyPoint, MultiplyVector(...).normalized, Plane.
fn camera_space_plane(m: &Rows, pos: Vec3, normal: Vec3) -> [f32; 4] {
    let point = |r: usize| {
        (d(m[r][0]) * d(pos.x) + d(m[r][1]) * d(pos.y) + d(m[r][2]) * d(pos.z) + d(m[r][3])) as f32
    };
    let w = (1.0 / d(point(3))) as f32;
    let p = Vec3::new(point(0), point(1), point(2));
    let p = Vec3::new(
        (d(p.x) * d(w)) as f32,
        (d(p.y) * d(w)) as f32,
        (d(p.z) * d(w)) as f32,
    );
    let vector = |r: usize| {
        (d(m[r][0]) * d(normal.x) + d(m[r][1]) * d(normal.y) + d(m[r][2]) * d(normal.z)) as f32
    };
    let v = Vec3::new(vector(0), vector(1), vector(2));
    let mag = (d(v.x) * d(v.x) + d(v.y) * d(v.y) + d(v.z) * d(v.z)).sqrt() as f32;
    let n = if mag > 0.00001 {
        Vec3::new(
            (d(v.x) / d(mag)) as f32,
            (d(v.y) / d(mag)) as f32,
            (d(v.z) / d(mag)) as f32,
        )
    } else {
        Vec3::ZERO
    };
    plane(p, n)
}

/// Matrix4x4f::SetPerspective's matrix with the camera's x / y scales (column-major, OpenGL clip
/// space).
fn gl_perspective(p00: f32, p11: f32, near: f32, far: f32) -> [f32; 16] {
    let mut m = [0.0; 16];
    m[0] = p00;
    m[5] = p11;
    m[10] = (near + far) / (near - far);
    m[11] = -1.0;
    m[14] = (near + near) * far / (near - far);
    m
}

/// InvertMatrix4x4_Full (Mesa's invert_matrix_general: Gauss-Jordan with partial pivoting);
/// column-major.
fn invert_full(m: &[f32; 16]) -> Option<[f32; 16]> {
    let mut w = [[0.0f32; 8]; 4];
    for (r, row) in w.iter_mut().enumerate() {
        for c in 0..4 {
            row[c] = m[c * 4 + r];
        }
        row[4 + r] = 1.0;
    }
    let [mut r0, mut r1, mut r2, mut r3] = [0, 1, 2, 3];
    if w[r3][0].abs() > w[r2][0].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if w[r2][0].abs() > w[r1][0].abs() {
        std::mem::swap(&mut r2, &mut r1);
    }
    if w[r1][0].abs() > w[r0][0].abs() {
        std::mem::swap(&mut r1, &mut r0);
    }
    if w[r0][0] == 0.0 {
        return None;
    }
    let m1 = w[r1][0] / w[r0][0];
    let m2 = w[r2][0] / w[r0][0];
    let m3 = w[r3][0] / w[r0][0];
    for j in 1..8 {
        let s = w[r0][j];
        if j < 4 || s != 0.0 {
            w[r1][j] -= m1 * s;
            w[r2][j] -= m2 * s;
            w[r3][j] -= m3 * s;
        }
    }
    if w[r3][1].abs() > w[r2][1].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if w[r2][1].abs() > w[r1][1].abs() {
        std::mem::swap(&mut r2, &mut r1);
    }
    if w[r1][1] == 0.0 {
        return None;
    }
    let m2 = w[r2][1] / w[r1][1];
    let m3 = w[r3][1] / w[r1][1];
    for j in 2..8 {
        let s = w[r1][j];
        if j < 4 || s != 0.0 {
            w[r2][j] -= m2 * s;
            w[r3][j] -= m3 * s;
        }
    }
    if w[r3][2].abs() > w[r2][2].abs() {
        std::mem::swap(&mut r3, &mut r2);
    }
    if w[r2][2] == 0.0 {
        return None;
    }
    let m3 = w[r3][2] / w[r2][2];
    for j in 3..8 {
        w[r3][j] -= m3 * w[r2][j];
    }
    if w[r3][3] == 0.0 {
        return None;
    }
    let s = 1.0 / w[r3][3];
    for x in &mut w[r3][4..] {
        *x *= s;
    }
    let m2 = w[r2][3];
    let s = 1.0 / w[r2][2];
    for j in 4..8 {
        w[r2][j] = s * (w[r2][j] - w[r3][j] * m2);
    }
    let m1 = w[r1][3];
    let m0 = w[r0][3];
    for j in 4..8 {
        w[r1][j] -= w[r3][j] * m1;
        w[r0][j] -= w[r3][j] * m0;
    }
    let m1 = w[r1][2];
    let s = 1.0 / w[r1][1];
    for j in 4..8 {
        w[r1][j] = s * (w[r1][j] - w[r2][j] * m1);
    }
    let m0 = w[r0][2];
    for j in 4..8 {
        w[r0][j] -= w[r2][j] * m0;
    }
    let m0 = w[r0][1];
    let s = 1.0 / w[r0][0];
    for j in 4..8 {
        w[r0][j] = s * (w[r0][j] - w[r1][j] * m0);
    }
    let order = [r0, r1, r2, r3];
    Some(std::array::from_fn(|i| w[order[i % 4]][4 + i / 4]))
}

fn sign(x: f32) -> f32 {
    ((x > 0.0) as i32 - (x < 0.0) as i32) as f32
}

/// CameraScripting::CalculateObliqueMatrix (Lengyel): q = inverse(P)·(sgn c.x, sgn c.y, 1, 1),
/// row 2 = c·(2 / dot(c, q)) − row 3. The camera's matrix has no oblique terms (m20 = m21 = 0),
/// so it is used as is; a singular inverse is all zeros.
fn calculate_oblique(m: &[f32; 16], c: [f32; 4]) -> [f32; 16] {
    let inv = invert_full(m).unwrap_or([0.0; 16]);
    let (sx, sy) = (sign(c[0]), sign(c[1]));
    let qx = sx * inv[0] + sy * inv[4] + inv[8] + inv[12];
    let qy = sx * inv[1] + sy * inv[5] + inv[9] + inv[13];
    let qz = sx * inv[2] + sy * inv[6] + inv[10] + inv[14];
    let qw = sy * inv[7] + sx * inv[3] + inv[11] + inv[15];
    let s = 2.0 / (qx * c[0] + qy * c[1] + qz * c[2] + qw * c[3]);
    let mut o = *m;
    for i in 0..4 {
        o[i * 4 + 2] = s * c[i] - m[i * 4 + 3];
    }
    o
}

/// GfxDevice::CalculateDeviceProjectionMatrix's z row for a reversed-Z D3D target:
/// −0.5·row 2 + 0.5·row 3.
fn device_z_row(m: &[f32; 16]) -> [f32; 4] {
    std::array::from_fn(|i| -0.5 * m[i * 4 + 2] + m[i * 4 + 3] * 0.5)
}

#[cfg(test)]
mod tests;
