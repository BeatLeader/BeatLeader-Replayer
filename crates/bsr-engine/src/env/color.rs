/// MaterialPropertyBlock.GetColor of a color SetColor stored linear.
pub(super) fn linear_to_gamma(l: f32) -> f32 {
    if l <= 0.04045 / 12.92 {
        l * 12.92
    } else if l < 1.0 {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    } else {
        l.powf(1.0 / 2.2)
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Mathf.GammaToLinearSpace (exact sRGB below 1, a 2.2 power from 1 up).
pub fn gamma_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else if c < 1.0 {
        ((c + 0.055) / 1.055).powf(2.4)
    } else {
        c.powf(2.2)
    }
}

pub(super) fn linear4(c: [f32; 4]) -> [f32; 4] {
    [
        gamma_to_linear(c[0]),
        gamma_to_linear(c[1]),
        gamma_to_linear(c[2]),
        c[3],
    ]
}
