use super::Vec3f;

pub(super) const NORMALIZE_EPSILON: f32 = 1e-30;
pub(super) const IDENTITY: [Vec3f; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

pub(super) fn add3(a: Vec3f, b: Vec3f) -> Vec3f {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn squared_length(v: Vec3f) -> f32 {
    (v[2] * v[2] + v[1] * v[1]) + v[0] * v[0]
}

/// EmitterStoreData's normalize: +Z below 1e-30.
pub(super) fn normalize_or_forward(v: Vec3f) -> Vec3f {
    let len2 = squared_length(v);
    if NORMALIZE_EPSILON < len2 {
        let inv = 1.0 / len2.sqrt();
        [inv * v[0], inv * v[1], inv * v[2]]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// float3x3 · v (columns).
pub(super) fn rotate(m: &[Vec3f; 3], v: Vec3f) -> Vec3f {
    std::array::from_fn(|i| (m[1][i] * v[1] + m[2][i] * v[2]) + m[0][i] * v[0])
}

/// The shape's affine on a position (no translation).
pub(super) fn place(m: &[Vec3f; 3], v: Vec3f) -> Vec3f {
    std::array::from_fn(|i| ((m[2][i] * v[2] + 0.0) + m[1][i] * v[1]) + m[0][i] * v[0])
}

/// alignToDirection's rotation3D: LookRotation's pitch and yaw of the direction with z mirrored.
pub(super) fn aligned_rotation(d: Vec3f) -> Vec3f {
    [-d[1].clamp(-1.0, 1.0).asin(), d[0].atan2(-d[2]), 0.0]
}
