//! Heck.Animation.Easings, each statement in double and stored as a float like Mono

/// Heck.Animation.Functions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Easing {
    #[default]
    Linear,
    Step,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    InSine,
    OutSine,
    InOutSine,
    InCirc,
    OutCirc,
    InOutCirc,
    InExpo,
    OutExpo,
    InOutExpo,
    InElastic,
    OutElastic,
    InOutElastic,
    InBack,
    OutBack,
    InOutBack,
    InBounce,
    OutBounce,
    InOutBounce,
}

const HALFPI: f64 = (std::f32::consts::PI / 2.0) as f64;
const PI: f64 = std::f32::consts::PI as f64;
/// Mathf.Epsilon = float.Epsilon (Mono x64 keeps denormals).
const EPSILON: f64 = 1.401_298_464_324_817e-45;

// Mathf.Sin / Cos / Sqrt / Pow: float in, (float)Math.X(double) out.
fn sin(x: f64) -> f64 {
    (x as f32 as f64).sin() as f32 as f64
}
fn cos(x: f64) -> f64 {
    (x as f32 as f64).cos() as f32 as f64
}
fn sqrt(x: f64) -> f64 {
    (x as f32 as f64).sqrt() as f32 as f64
}
fn pow(a: f64, b: f64) -> f64 {
    (a as f32 as f64).powf(b as f32 as f64) as f32 as f64
}

impl Easing {
    /// Enum.Parse: case-sensitive member names.
    pub fn parse(name: &str) -> Option<Easing> {
        use Easing::*;
        Some(match name.trim() {
            "easeLinear" => Linear,
            "easeStep" => Step,
            "easeInQuad" => InQuad,
            "easeOutQuad" => OutQuad,
            "easeInOutQuad" => InOutQuad,
            "easeInCubic" => InCubic,
            "easeOutCubic" => OutCubic,
            "easeInOutCubic" => InOutCubic,
            "easeInQuart" => InQuart,
            "easeOutQuart" => OutQuart,
            "easeInOutQuart" => InOutQuart,
            "easeInQuint" => InQuint,
            "easeOutQuint" => OutQuint,
            "easeInOutQuint" => InOutQuint,
            "easeInSine" => InSine,
            "easeOutSine" => OutSine,
            "easeInOutSine" => InOutSine,
            "easeInCirc" => InCirc,
            "easeOutCirc" => OutCirc,
            "easeInOutCirc" => InOutCirc,
            "easeInExpo" => InExpo,
            "easeOutExpo" => OutExpo,
            "easeInOutExpo" => InOutExpo,
            "easeInElastic" => InElastic,
            "easeOutElastic" => OutElastic,
            "easeInOutElastic" => InOutElastic,
            "easeInBack" => InBack,
            "easeOutBack" => OutBack,
            "easeInOutBack" => InOutBack,
            "easeInBounce" => InBounce,
            "easeOutBounce" => OutBounce,
            "easeInOutBounce" => InOutBounce,
            _ => return None,
        })
    }

    /// Easings.Interpolate(p, function).
    pub fn apply(self, p: f32) -> f32 {
        use Easing::*;
        let p = p as f64;
        let v = match self {
            Linear => p,
            Step => p.floor(),
            InQuad => p * p,
            OutQuad => (2.0 - p) * p,
            InOutQuad => {
                let x = (p - 0.5) as f32 as f64;
                (x - x * x.abs()) * 2.0 + 0.5
            }
            InCubic => p * p * p,
            OutCubic => {
                let f = (1.0 - p) as f32 as f64;
                1.0 - f * f * f
            }
            InOutCubic => {
                let f = (p - 0.5) as f32 as f64;
                let x = f.abs();
                ((4.0 * x - 6.0) * x + 3.0) * f + 0.5
            }
            InQuart => p * p * p * p,
            OutQuart => {
                let f = (1.0 - p) as f32 as f64;
                1.0 - f * f * f * f
            }
            InOutQuart => {
                let f = (p - 0.5) as f32 as f64;
                let x = f.abs();
                let mut t = (x * -8.0 + 16.0) as f32 as f64;
                t = (t * x - 12.0) as f32 as f64;
                t = (t * x + 4.0) as f32 as f64;
                t * f + 0.5
            }
            InQuint => p * p * p * p * p,
            OutQuint => {
                let f = (1.0 - p) as f32 as f64;
                1.0 - f * f * f * f * f
            }
            InOutQuint => {
                let f = (p - 0.5) as f32 as f64;
                let x = f.abs();
                let mut t = (x * 16.0 - 40.0) as f32 as f64;
                t = (t * x + 40.0) as f32 as f64;
                t = (t * x - 20.0) as f32 as f64;
                t = (t * x + 5.0) as f32 as f64;
                t * f + 0.5
            }
            InSine => 1.0 - cos(HALFPI * p),
            OutSine => sin(p * HALFPI),
            InOutSine => {
                let f = sin(HALFPI * p);
                f * f
            }
            InCirc => 1.0 - sqrt(EPSILON.max(1.0 - p * p)),
            OutCirc => sqrt(EPSILON.max((2.0 - p) * p)),
            InOutCirc => {
                if p < 0.5 {
                    0.5 - sqrt(EPSILON.max(0.25 - p * p))
                } else {
                    let q = (p - 1.0) as f32 as f64;
                    0.5 + sqrt(EPSILON.max(0.25 - q * q))
                }
            }
            InExpo => {
                const S: f64 = (1.0f32 / 1023.0f32) as f64;
                if p <= 0.0 {
                    p
                } else {
                    pow(2.0, 10.0 * p) * S - S
                }
            }
            OutExpo => {
                const S: f64 = (1024.0f32 / 1023.0f32) as f64;
                if p > 1.0 {
                    p
                } else {
                    S - S * pow(2.0, -10.0 * p)
                }
            }
            InOutExpo => {
                if p > 1.0 {
                    p
                } else {
                    let q = (p * 20.0 - 10.0) as f32 as f64;
                    const S: f64 = (512.0f32 / 1023.0f32) as f64;
                    if q < 0.0 {
                        0.5 - (S - S * pow(2.0, q))
                    } else {
                        0.5 + (S - S * pow(2.0, -q))
                    }
                }
            }
            InElastic => sin(13.0 * HALFPI * p) * pow(2.0, 10.0 * (p - 1.0)),
            OutElastic => sin(-13.0 * HALFPI * (p + 1.0)) * pow(2.0, -10.0 * p) + 1.0,
            InOutElastic => {
                if p < 0.5 {
                    0.5 * sin(13.0 * HALFPI * (2.0 * p)) * pow(2.0, 10.0 * (2.0 * p - 1.0))
                } else {
                    0.5 * (sin(-13.0 * HALFPI * (2.0 * p)) * pow(2.0, -10.0 * (2.0 * p - 1.0))
                        + 2.0)
                }
            }
            InBack => p * p * p - p * sin(p * PI),
            OutBack => {
                let f = (1.0 - p) as f32 as f64;
                1.0 - (f * f * f - f * sin(f * PI))
            }
            InOutBack => {
                if p < 0.5 {
                    let f = (2.0 * p) as f32 as f64;
                    0.5 * (f * f * f - f * sin(f * PI))
                } else {
                    let f = (1.0 - (2.0 * p - 1.0)) as f32 as f64;
                    0.5 * (1.0 - (f * f * f - f * sin(f * PI))) + 0.5
                }
            }
            InBounce => 1.0 - out_bounce(1.0 - p),
            OutBounce => out_bounce(p),
            InOutBounce => {
                if p < 0.5 {
                    0.5 * (1.0 - out_bounce(1.0 - p * 2.0))
                } else {
                    0.5 * out_bounce(p * 2.0 - 1.0) + 0.5
                }
            }
        };
        v as f32
    }
}

/// Easings.EaseOutBounce: the lowest of four parabolas.
fn out_bounce(p: f64) -> f64 {
    let p = p as f32 as f64;
    let a = (121.0f32 / 16.0f32) as f64 * p * p;
    let mut x = a as f32 as f64;
    let q1 = (p - (6.0f32 / 11.0f32) as f64) as f32 as f64;
    let b = ((363.0f32 / 40.0f32) as f64 * q1 * q1 + (7.0f32 / 10.0f32) as f64) as f32 as f64;
    if b < x {
        x = b;
    }
    let q2 = (p - (179.0f32 / 220.0f32) as f64) as f32 as f64;
    let c = ((4356.0f32 / 361.0f32) as f64 * q2 * q2 + (91.0f32 / 100.0f32) as f64) as f32 as f64;
    if c < x {
        x = c;
    }
    let q3 = (p - (19.0f32 / 20.0f32) as f64) as f32 as f64;
    let dd = ((54.0f32 / 5.0f32) as f64 * q3 * q3 + (973.0f32 / 1000.0f32) as f64) as f32 as f64;
    if dd < x {
        x = dd;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_and_known_values() {
        let all = [
            "easeLinear",
            "easeInQuad",
            "easeOutQuad",
            "easeInOutQuad",
            "easeInCubic",
            "easeOutCubic",
            "easeInOutCubic",
            "easeInQuart",
            "easeOutQuart",
            "easeInOutQuart",
            "easeInQuint",
            "easeOutQuint",
            "easeInOutQuint",
            "easeInSine",
            "easeOutSine",
            "easeInOutSine",
            "easeInCirc",
            "easeOutCirc",
            "easeInOutCirc",
            "easeInExpo",
            "easeOutExpo",
            "easeInOutExpo",
            "easeInElastic",
            "easeOutElastic",
            "easeInOutElastic",
            "easeInBack",
            "easeOutBack",
            "easeInOutBack",
            "easeInBounce",
            "easeOutBounce",
            "easeInOutBounce",
        ];
        for name in all {
            let e = Easing::parse(name).unwrap();
            assert!(e.apply(0.0).abs() < 2e-3, "{name} at 0: {}", e.apply(0.0));
            assert!(
                (e.apply(1.0) - 1.0).abs() < 2e-3,
                "{name} at 1: {}",
                e.apply(1.0)
            );
        }
        assert_eq!(Easing::parse("EaseLinear"), None);
        assert_eq!(Easing::parse("easeStep").unwrap().apply(0.99), 0.0);
        assert_eq!(Easing::parse("easeStep").unwrap().apply(1.0), 1.0);
        // values computed by hand from Easings.cs
        assert!((Easing::InOutCubic.apply(0.25) - 0.0625).abs() < 1e-7);
        assert!((Easing::InBack.apply(0.5) + 0.375).abs() < 1e-6);
        assert!((Easing::OutBack.apply(0.5) - 1.375).abs() < 1e-6);
        assert!((Easing::OutExpo.apply(0.5) - 0.969_697).abs() < 1e-6);
        // OutExpo doesn't clamp past 1
        assert_eq!(Easing::OutExpo.apply(1.5), 1.5);
        assert!((Easing::OutBounce.apply(4.0 / 11.0) - 1.0).abs() < 1e-6);
        assert!((Easing::InOutQuad.apply(0.25) - 0.125).abs() < 1e-7);
        let want = ((-13.0f64 * HALFPI * 1.5) as f32 as f64).sin() / 32.0 + 1.0;
        assert!((Easing::OutElastic.apply(0.5) as f64 - want).abs() < 1e-6);
    }
}
