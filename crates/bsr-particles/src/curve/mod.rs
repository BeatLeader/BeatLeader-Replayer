//! Unity's curve types in the exporter's compact form.

mod gradient;
mod integral;

pub use gradient::{gradient_at, Gradient, GradientMode, MinMaxGradient, OptimizedGradient};
pub use integral::{
    integral_at, product_integral_at, product_tables, speed_integrals, Integrals, SpeedTables,
};

use serde_json::Value;

/// The game's float arithmetic, emulated op by op.
#[inline]
pub fn f32_round(x: f64) -> f64 {
    x as f32 as f64
}

#[derive(Clone, Copy, Debug)]
pub struct CurveKey {
    pub time: f64,
    pub value: f64,
    /// None: a stepped (infinite) tangent.
    pub in_slope: Option<f64>,
    pub out_slope: Option<f64>,
}

/// AnimationCurve.
#[derive(Clone, Debug, Default)]
pub struct Curve {
    pub keys: Vec<CurveKey>,
}

impl Curve {
    pub fn parse(v: &Value) -> Option<Curve> {
        let rows = v["k"].as_array()?;
        let keys = rows
            .iter()
            .filter_map(|row| {
                let a = row.as_array()?;
                Some(CurveKey {
                    time: a.first()?.as_f64()?,
                    value: a.get(1)?.as_f64().unwrap_or(0.0),
                    in_slope: a.get(2).and_then(Value::as_f64),
                    out_slope: a.get(3).and_then(Value::as_f64),
                })
            })
            .collect();
        Some(Curve { keys })
    }

    /// Weighted tangents are evaluated as plain Hermite (no exported particle curve uses them).
    pub fn eval(&self, t: f64) -> f64 {
        let keys = &self.keys;
        let n = keys.len();
        if n == 0 {
            return 0.0;
        }
        if n == 1 || t <= keys[0].time {
            return keys[0].value;
        }
        if t >= keys[n - 1].time {
            return keys[n - 1].value;
        }
        let mut i = 0;
        while i < n - 2 && t > keys[i + 1].time {
            i += 1;
        }
        let (a, b) = (keys[i], keys[i + 1]);
        let dt = b.time - a.time;
        if !(dt > 0.0) {
            return b.value;
        }
        let (Some(m0), Some(m1)) = (a.out_slope, b.in_slope) else {
            return a.value;
        };
        let s = (t - a.time) / dt;
        let s2 = s * s;
        let s3 = s2 * s;
        (2.0 * s3 - 3.0 * s2 + 1.0) * a.value
            + (s3 - 2.0 * s2 + s) * m0 * dt
            + (-2.0 * s3 + 3.0 * s2) * b.value
            + (s3 - s2) * m1 * dt
    }

    fn keys_max_abs(curve: Option<&Curve>) -> f64 {
        curve.map_or(0.0, |c| {
            c.keys.iter().fold(0.0f64, |m, k| m.max(k.value.abs()))
        })
    }
}

fn curve_eval(curve: Option<&Curve>, t: f64) -> f64 {
    curve.map_or(0.0, |c| c.eval(t))
}

/// ParticleSystemCurveMode; `Other` evaluates as its scalar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CurveMode {
    #[default]
    Constant,
    Curve,
    TwoCurves,
    TwoConstants,
    Other,
}

impl CurveMode {
    fn parse(v: &Value) -> CurveMode {
        match v.as_i64().unwrap_or(0) {
            0 => CurveMode::Constant,
            1 => CurveMode::Curve,
            2 => CurveMode::TwoCurves,
            3 => CurveMode::TwoConstants,
            _ => CurveMode::Other,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MinMaxCurve {
    pub mode: CurveMode,
    pub scalar: f64,
    pub min_scalar: f64,
    pub max_curve: Option<Curve>,
    pub min_curve: Option<Curve>,
}

impl MinMaxCurve {
    pub fn parse(v: &Value) -> Option<MinMaxCurve> {
        if !v.is_object() {
            return None;
        }
        Some(MinMaxCurve {
            mode: CurveMode::parse(&v["m"]),
            scalar: v["s"].as_f64().unwrap_or(0.0),
            min_scalar: v["n"].as_f64().unwrap_or(0.0),
            max_curve: Curve::parse(&v["c"]),
            min_curve: Curve::parse(&v["d"]),
        })
    }

    pub fn constant(scalar: f64) -> MinMaxCurve {
        MinMaxCurve {
            mode: CurveMode::Constant,
            scalar,
            ..Default::default()
        }
    }

    pub fn is_two_constants(&self) -> bool {
        self.mode == CurveMode::TwoConstants && self.scalar != self.min_scalar
    }
}

pub fn curve_at(curve: Option<&MinMaxCurve>, t: f64, r: f64) -> f64 {
    let Some(c) = curve else { return 0.0 };
    curve_at_scalars(Some(c), t, r, c.scalar, c.min_scalar)
}

/// With an Animator's scalar and minScalar in place of the serialized ones; no curve: a constant.
pub fn curve_at_scalars(
    curve: Option<&MinMaxCurve>,
    t: f64,
    r: f64,
    scalar: f64,
    min_scalar: f64,
) -> f64 {
    let Some(c) = curve else { return scalar };
    match c.mode {
        CurveMode::Constant => scalar,
        CurveMode::Curve => scalar * curve_eval(c.max_curve.as_ref(), t),
        CurveMode::TwoCurves => {
            let lo = curve_eval(c.min_curve.as_ref(), t);
            scalar * (lo + (curve_eval(c.max_curve.as_ref(), t) - lo) * r)
        }
        CurveMode::TwoConstants => min_scalar + (scalar - min_scalar) * r,
        CurveMode::Other => scalar,
    }
}

/// With a Hermite overshoot margin on curves.
pub fn curve_max_abs(curve: Option<&MinMaxCurve>) -> f64 {
    let Some(c) = curve else { return 0.0 };
    match c.mode {
        CurveMode::Constant => c.scalar.abs(),
        CurveMode::Curve => c.scalar.abs() * Curve::keys_max_abs(c.max_curve.as_ref()) * 1.25,
        CurveMode::TwoCurves => {
            c.scalar.abs()
                * Curve::keys_max_abs(c.max_curve.as_ref())
                    .max(Curve::keys_max_abs(c.min_curve.as_ref()))
                * 1.25
        }
        CurveMode::TwoConstants => c.min_scalar.abs().max(c.scalar.abs()),
        CurveMode::Other => c.scalar.abs(),
    }
}

pub fn is_curve_mode(curve: Option<&MinMaxCurve>) -> bool {
    curve.is_some_and(|c| matches!(c.mode, CurveMode::Curve | CurveMode::TwoCurves))
}

pub fn curve_is_zero(curve: Option<&MinMaxCurve>) -> bool {
    let Some(c) = curve else { return true };
    (c.mode == CurveMode::Constant && c.scalar == 0.0)
        || (c.mode == CurveMode::TwoConstants && c.scalar == 0.0 && c.min_scalar == 0.0)
        || (matches!(c.mode, CurveMode::Curve | CurveMode::TwoCurves) && c.scalar == 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_linear() {
        // the default 0->1 linear curve (tangents 1)
        let c =
            Curve::parse(&serde_json::json!({"k": [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.0]]}))
                .unwrap();
        for t in [0.0, 0.25, 0.5, 0.9, 1.0] {
            assert!((c.eval(t) - t).abs() < 1e-12);
        }
    }
}
