use super::*;

/// SpectrogramRowPropertyAnimator, or SpectrogramRow (the raw sample as _SpectrogramData) without a
/// curve.
pub(super) struct SpecRow {
    pub(super) band: usize,
    pub(super) component: usize,
    pub(super) bit: u32,
    /// SpectrogramMultiplierFloatFxEffectTarget.SetMultiplier replaces it.
    pub(super) multiplier: f32,
    /// Keys [time, value, inSlope, outSlope].
    pub(super) curve: Option<Vec<[f32; 4]>>,
    pub(super) slots: Vec<u32>,
    pub(super) target: (u32, u32),
    pub(super) property: String,
    pub(super) last: f32,
}

/// AnimationCurve.Evaluate: clamped, cubic Hermite, an infinite tangent holds the left key.
pub(super) fn eval_unity_curve(keys: &[[f32; 4]], t: f32) -> f32 {
    let n = keys.len();
    if n == 0 {
        return t;
    }
    if n == 1 || t <= keys[0][0] {
        return keys[0][1];
    }
    if t >= keys[n - 1][0] {
        return keys[n - 1][1];
    }
    let mut i = 0;
    while i < n - 2 && t > keys[i + 1][0] {
        i += 1;
    }
    let (k0, k1) = (keys[i], keys[i + 1]);
    let dt = k1[0] - k0[0];
    if dt <= 0.0 {
        return k1[1];
    }
    let (m0, m1) = (k0[3] * dt, k1[2] * dt);
    if !m0.is_finite() || !m1.is_finite() {
        return k0[1];
    }
    let u = (t - k0[0]) / dt;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * k0[1]
        + (u3 - 2.0 * u2 + u) * m0
        + (-2.0 * u3 + 3.0 * u2) * k1[1]
        + (u3 - u2) * m1
}

impl EnvScene {
    /// BasicSpectrogramData.ProcessedSamples (applied with the next light frame).
    pub fn set_spectrum(&mut self, bands: &[f32]) {
        self.spectrum = [0.0; 64];
        for (s, &b) in self.spectrum.iter_mut().zip(bands) {
            *s = b;
        }
    }
}
