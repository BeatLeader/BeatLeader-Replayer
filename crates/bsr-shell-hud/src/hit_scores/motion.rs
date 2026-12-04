/// AnimationCurve keys: [time, value, in tangent, out tangent].
type Key = [f64; 4];

pub(super) const SCORE_MOVE: [Key; 3] = [
    [0.0, 0.0, 3.3401878, 3.3401878],
    [0.18576352, 0.62048507, 1.5404444, 1.5404444],
    [1.0, 1.0, 0.0, 0.0],
];
pub(super) const SCORE_FADE: [Key; 4] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.2, 1.0, 0.0, 0.0],
    [0.40029904, 1.0, 0.0, 0.0],
    [1.0, 0.0, 0.0, 0.0],
];
pub(super) const SPRITE_MOVE: [Key; 3] = [
    [0.0, 0.0, 4.5314064, 4.5314064],
    [0.15881044, 0.7196346, 1.0496378, 1.0496378],
    [1.0, 1.0, 0.0, 0.0],
];
pub(super) const SPRITE_FADE: [Key; 3] = [
    [0.0, 0.0, 0.0, 0.0],
    [0.15138501, 1.0, 0.024424182, 0.024424182],
    [1.0, 0.0, 0.0, 0.0],
];

/// Unity's AnimationCurve.Evaluate.
pub(super) fn evaluate(keys: &[Key], t: f64) -> f64 {
    if t <= keys[0][0] {
        return keys[0][1];
    }
    let last = keys[keys.len() - 1];
    if t >= last[0] {
        return last[1];
    }
    let mut i = 1;
    while keys[i][0] < t {
        i += 1;
    }
    let [t0, v0, _, out_tangent] = keys[i - 1];
    let [t1, v1, in_tangent, _] = keys[i];
    let dt = t1 - t0;
    let s = (t - t0) / dt;
    let s2 = s * s;
    let s3 = s2 * s;
    (2.0 * s3 - 3.0 * s2 + 1.0) * v0
        + (s3 - 2.0 * s2 + s) * out_tangent * dt
        + (-2.0 * s3 + 3.0 * s2) * v1
        + (s3 - s2) * in_tangent * dt
}

/// `q`: [x, y, z, w].
pub(super) fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let tx = 2.0 * (y * v[2] - z * v[1]);
    let ty = 2.0 * (z * v[0] - x * v[2]);
    let tz = 2.0 * (x * v[1] - y * v[0]);
    [
        v[0] + w * tx + (y * tz - z * ty),
        v[1] + w * ty + (z * tx - x * tz),
        v[2] + w * tz + (x * ty - y * tx),
    ]
}

pub(super) fn inverse(q: [f64; 4]) -> [f64; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

pub(super) fn lerp(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
