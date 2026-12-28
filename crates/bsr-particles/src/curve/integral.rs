use super::{curve_at, curve_eval, is_curve_mode, Curve, CurveMode, MinMaxCurve};

fn table_at(table: &[f32], x: f64) -> f64 {
    let f = x.clamp(0.0, 1.0) * (table.len() - 1) as f64;
    let i = (f.floor() as usize).min(table.len() - 2);
    let (a, b) = (table[i] as f64, table[i + 1] as f64);
    a + (b - a) * (f - i as f64)
}

#[derive(Clone, Debug)]
pub struct IntegralTables {
    pub first: Vec<f32>,
    pub second: Vec<f32>,
}

/// 64-node tables over the normalized age; the particle's draw lerps max and min.
#[derive(Clone, Debug)]
pub struct Integrals {
    pub max: IntegralTables,
    pub min: Option<IntegralTables>,
}

impl Integrals {
    pub fn new(curve: Option<&MinMaxCurve>) -> Option<Integrals> {
        if !is_curve_mode(curve) {
            return None;
        }
        let c = curve.unwrap();
        const N: usize = 64;
        let build = |cv: Option<&Curve>| {
            let f = |x: f64| c.scalar * curve_eval(cv, x);
            let keys: Vec<f64> = cv.map_or(Vec::new(), |k| k.keys.iter().map(|k| k.time).collect());
            let mut first = vec![0f32; N + 1];
            let mut second = vec![0f32; N + 1];
            let (mut once, mut twice) = (0.0, 0.0);
            for i in 1..=N {
                let (x0, x1) = ((i - 1) as f64 / N as f64, i as f64 / N as f64);
                let mut ends: Vec<f64> =
                    keys.iter().copied().filter(|&t| t > x0 && t < x1).collect();
                ends.sort_by(f64::total_cmp);
                ends.push(x1);
                let mut a = x0;
                for b in ends {
                    let (d1, d2) = piece_integrals(&f, a, b);
                    twice += once * (b - a) + d2;
                    once += d1;
                    a = b;
                }
                first[i] = once as f32;
                second[i] = twice as f32;
            }
            IntegralTables { first, second }
        };
        Some(Integrals {
            max: build(c.max_curve.as_ref()),
            min: (c.mode == CurveMode::TwoCurves).then(|| build(c.min_curve.as_ref())),
        })
    }
}

fn piece_integrals(f: &impl Fn(f64) -> f64, a: f64, b: f64) -> (f64, f64) {
    let (m, r) = ((a + b) * 0.5, (b - a) * 0.5);
    let k = r * 0.6f64.sqrt();
    let mut out = (0.0, 0.0);
    for (s, w) in [(m - k, 5.0 / 9.0), (m, 8.0 / 9.0), (m + k, 5.0 / 9.0)] {
        let v = f(s) * w * r;
        out.0 += v;
        out.1 += v * (b - s);
    }
    out
}

pub fn integral_at(
    curve: Option<&MinMaxCurve>,
    integrals: Option<&Integrals>,
    x: f64,
    r: f64,
    order: u8,
) -> f64 {
    if curve.is_none() {
        return 0.0;
    }
    if let Some(integrals) = integrals {
        let pick = |t: &IntegralTables| {
            if order == 1 {
                table_at(&t.first, x)
            } else {
                table_at(&t.second, x)
            }
        };
        let hi = pick(&integrals.max);
        return match &integrals.min {
            None => hi,
            Some(min) => {
                let lo = pick(min);
                lo + (hi - lo) * r
            }
        };
    }
    let v = curve_at(curve, 0.0, r);
    if order == 1 {
        v * x
    } else {
        0.5 * v * x * x
    }
}

/// speedModifier scales the whole velocity in the position step, never Particle.velocity.
#[derive(Clone, Debug)]
pub struct SpeedTables {
    max: (Vec<f32>, Vec<f32>),
    min: Option<(Vec<f32>, Vec<f32>)>,
}

impl SpeedTables {
    pub fn new(curve: Option<&MinMaxCurve>) -> Option<SpeedTables> {
        if !is_curve_mode(curve) {
            return None;
        }
        let c = curve.unwrap();
        const N: usize = 256;
        let build = |cv: Option<&Curve>| {
            let mut integral = vec![0f32; N + 1];
            let mut moment = vec![0f32; N + 1];
            let mut prev = c.scalar * curve_eval(cv, 0.0);
            for i in 1..=N {
                let x = i as f64 / N as f64;
                let v = c.scalar * curve_eval(cv, x);
                integral[i] = (integral[i - 1] as f64 + ((prev + v) * 0.5) / N as f64) as f32;
                moment[i] = (moment[i - 1] as f64
                    + ((prev * (x - 1.0 / N as f64) + v * x) * 0.5) / N as f64)
                    as f32;
                prev = v;
            }
            (integral, moment)
        };
        Some(SpeedTables {
            max: build(c.max_curve.as_ref()),
            min: (c.mode == CurveMode::TwoCurves).then(|| build(c.min_curve.as_ref())),
        })
    }
}

pub fn speed_integrals(
    curve: Option<&MinMaxCurve>,
    tables: Option<&SpeedTables>,
    x: f64,
    r: f64,
) -> [f64; 2] {
    if let Some(t) = tables {
        let a1 = table_at(&t.max.0, x);
        let ax = table_at(&t.max.1, x);
        return match &t.min {
            Some(min) => {
                let b1 = table_at(&min.0, x);
                let bx = table_at(&min.1, x);
                [b1 + (a1 - b1) * r, bx + (ax - bx) * r]
            }
            None => [a1, ax],
        };
    }
    let v = curve_at(curve, 0.0, r);
    [v * x, 0.5 * v * x * x]
}

pub fn product_tables(a: &MinMaxCurve, b: &MinMaxCurve) -> [Vec<f32>; 4] {
    const N: usize = 256;
    let curves_a = [
        a.max_curve.as_ref(),
        if a.mode == CurveMode::TwoCurves {
            a.min_curve.as_ref()
        } else {
            a.max_curve.as_ref()
        },
    ];
    let b_is_curve = is_curve_mode(Some(b));
    let curves_b = [
        b.max_curve.as_ref(),
        if b.mode == CurveMode::TwoCurves {
            b.min_curve.as_ref()
        } else {
            b.max_curve.as_ref()
        },
    ];
    let mut out: [Vec<f32>; 4] = Default::default();
    for i in 0..2 {
        for j in 0..2 {
            let f = |x: f64| {
                a.scalar
                    * curve_eval(curves_a[i], x)
                    * if b_is_curve {
                        b.scalar * curve_eval(curves_b[j], x)
                    } else {
                        curve_at(Some(b), x, if j == 0 { 1.0 } else { 0.0 })
                    }
            };
            let mut table = vec![0f32; N + 1];
            let mut prev = f(0.0);
            for s in 1..=N {
                let v = f(s as f64 / N as f64);
                table[s] = (table[s - 1] as f64 + ((prev + v) * 0.5) / N as f64) as f32;
                prev = v;
            }
            out[i * 2 + j] = table;
        }
    }
    out
}

pub fn product_integral_at(tables: &[Vec<f32>; 4], x: f64, ra: f64, rb: f64) -> f64 {
    let max_max = table_at(&tables[0], x);
    let max_min = table_at(&tables[1], x);
    let min_max = table_at(&tables[2], x);
    let min_min = table_at(&tables[3], x);
    let hi = max_min + (max_max - max_min) * rb;
    let lo = min_min + (min_max - min_min) * rb;
    lo + (hi - lo) * ra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_follow_keys_inside_a_cell() {
        let keys = serde_json::json!([
            [0.0, 0.216222, 0.0, 0.0],
            [0.028474, -0.270271, -0.394987, -0.394987],
            [0.03982, 0.621622, -1.674455, -1.674455],
            [0.067535, -0.532211, -1.117821, -1.117821],
            [0.087515, 0.891891, 1.074471, 1.074471],
            [0.587799, 1.0, -1.604239, -1.604239],
            [1.0, 0.0, 0.0, 0.0]
        ]);
        let curve =
            MinMaxCurve::parse(&serde_json::json!({"m": 1, "s": 5.0, "c": {"k": keys}})).unwrap();
        let tables = Integrals::new(Some(&curve)).unwrap().max;
        let steps = 64 * 3125;
        let h = 1.0 / steps as f64;
        let f = |x: f64| curve_at(Some(&curve), x, 0.0);
        let (mut once, mut twice) = (0.0, 0.0);
        for i in 0..steps {
            let x = i as f64 * h;
            let (f0, fm, f1) = (f(x), f(x + 0.5 * h), f(x + h));
            twice += once * h + h * h * (f0 + 2.0 * fm) / 6.0;
            once += h * (f0 + 4.0 * fm + f1) / 6.0;
            if (i + 1) % 3125 == 0 {
                let n = (i + 1) / 3125;
                assert!((tables.first[n] as f64 - once).abs() < 1e-5, "first {n}");
                assert!((tables.second[n] as f64 - twice).abs() < 1e-5, "second {n}");
            }
        }
    }
}
