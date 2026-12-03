//! Unity's serialized curve types in the exporter's compact form: AnimationCurve
//! `{k: [[time, value, inSlope, outSlope, weightedMode, inWeight, outWeight]]}`, MinMaxCurve `{m, s, n, c, d}`, Gradient
//! `{c: [[t, r, g, b]], a: [[t, a]], mode}`, MinMaxGradient `{m, a, b, g, h}`; their evaluation, the renderer's 8-bit
//! copy of a color-over-lifetime gradient (OptimizedGradient), and the integral tables of the over-lifetime modules.

use serde_json::Value;

/// The nearest float32 as a double: the game's float arithmetic, emulated op by op.
#[inline]
pub fn fr(x: f64) -> f64 {
    x as f32 as f64
}

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub t: f64,
    pub v: f64,
    /// None: a stepped (infinite) tangent (the exporter writes null).
    pub in_slope: Option<f64>,
    pub out_slope: Option<f64>,
}

/// AnimationCurve.
#[derive(Clone, Debug, Default)]
pub struct Curve {
    pub keys: Vec<Key>,
}

impl Curve {
    pub fn parse(v: &Value) -> Option<Curve> {
        let k = v["k"].as_array()?;
        let keys = k
            .iter()
            .filter_map(|r| {
                let a = r.as_array()?;
                Some(Key { t: a.first()?.as_f64()?, v: a.get(1)?.as_f64().unwrap_or(0.0), in_slope: a.get(2).and_then(Value::as_f64), out_slope: a.get(3).and_then(Value::as_f64) })
            })
            .collect();
        Some(Curve { keys })
    }

    /// Cubic Hermite per segment, a stepped tangent holds the left key; clamped outside the key range (particle curves
    /// are sampled on 0..1). Weighted tangents are evaluated as plain Hermite (no exported particle curve uses them).
    pub fn eval(&self, t: f64) -> f64 {
        let k = &self.keys;
        let n = k.len();
        if n == 0 {
            return 0.0;
        }
        if n == 1 || t <= k[0].t {
            return k[0].v;
        }
        if t >= k[n - 1].t {
            return k[n - 1].v;
        }
        let mut i = 0;
        while i < n - 2 && t > k[i + 1].t {
            i += 1;
        }
        let (a, b) = (k[i], k[i + 1]);
        let dt = b.t - a.t;
        if !(dt > 0.0) {
            return b.v;
        }
        let (Some(m0), Some(m1)) = (a.out_slope, b.in_slope) else { return a.v };
        let s = (t - a.t) / dt;
        let s2 = s * s;
        let s3 = s2 * s;
        (2.0 * s3 - 3.0 * s2 + 1.0) * a.v + (s3 - 2.0 * s2 + s) * m0 * dt + (-2.0 * s3 + 3.0 * s2) * b.v + (s3 - s2) * m1 * dt
    }

    fn keys_max_abs(c: Option<&Curve>) -> f64 {
        c.map_or(0.0, |c| c.keys.iter().fold(0.0f64, |m, k| m.max(k.v.abs())))
    }
}

fn curve_eval(c: Option<&Curve>, t: f64) -> f64 {
    c.map_or(0.0, |c| c.eval(t))
}

/// MinMaxCurve: m 0 constant s, 1 s·curve(t), 2 s·lerp(minCurve d, maxCurve c, r), 3 lerp(n, s, r).
#[derive(Clone, Debug, Default)]
pub struct Mmc {
    pub m: i64,
    pub s: f64,
    pub n: f64,
    pub c: Option<Curve>,
    pub d: Option<Curve>,
}

impl Mmc {
    pub fn parse(v: &Value) -> Option<Mmc> {
        if !v.is_object() {
            return None;
        }
        Some(Mmc { m: v["m"].as_i64().unwrap_or(0), s: v["s"].as_f64().unwrap_or(0.0), n: v["n"].as_f64().unwrap_or(0.0), c: Curve::parse(&v["c"]), d: Curve::parse(&v["d"]) })
    }

    pub fn constant(s: f64) -> Mmc {
        Mmc { m: 0, s, ..Default::default() }
    }
}

/// The curve at the module's time parameter `t` (normalized loop time or normalized age) and the particle's draw `r`;
/// 0 for an absent curve.
pub fn mmc(c: Option<&Mmc>, t: f64, r: f64) -> f64 {
    let Some(c) = c else { return 0.0 };
    match c.m {
        0 => c.s,
        1 => c.s * curve_eval(c.c.as_ref(), t),
        2 => {
            let lo = curve_eval(c.d.as_ref(), t);
            c.s * (lo + (curve_eval(c.c.as_ref(), t) - lo) * r)
        }
        3 => c.n + (c.s - c.n) * r,
        _ => c.s,
    }
}

/// Upper bound of |mmc| over t and r (cap decisions; a Hermite overshoot margin on curves).
pub fn mmc_max_abs(c: Option<&Mmc>) -> f64 {
    let Some(c) = c else { return 0.0 };
    match c.m {
        0 => c.s.abs(),
        1 => c.s.abs() * Curve::keys_max_abs(c.c.as_ref()) * 1.25,
        2 => c.s.abs() * Curve::keys_max_abs(c.c.as_ref()).max(Curve::keys_max_abs(c.d.as_ref())) * 1.25,
        3 => c.n.abs().max(c.s.abs()),
        _ => c.s.abs(),
    }
}

pub fn mmc_is_curve(c: Option<&Mmc>) -> bool {
    c.is_some_and(|c| c.m == 1 || c.m == 2)
}

pub fn mmc_is_zero(c: Option<&Mmc>) -> bool {
    let Some(c) = c else { return true };
    (c.m == 0 && c.s == 0.0) || (c.m == 3 && c.s == 0.0 && c.n == 0.0) || ((c.m == 1 || c.m == 2) && c.s == 0.0)
}

/// Gradient: Blend (mode 0) lerps between keys, Fixed (1) holds the next key.
#[derive(Clone, Debug, Default)]
pub struct Gradient {
    pub color: Vec<[f64; 4]>,
    pub alpha: Vec<[f64; 2]>,
    pub mode: i64,
}

impl Gradient {
    pub fn parse(v: &Value) -> Option<Gradient> {
        if !v.is_object() {
            return None;
        }
        let rows = |k: &str, n: usize| -> Vec<Vec<f64>> {
            v[k].as_array().map(|a| a.iter().filter_map(|r| r.as_array().map(|r| (0..n).map(|i| r.get(i).and_then(Value::as_f64).unwrap_or(0.0)).collect())).collect()).unwrap_or_default()
        };
        Some(Gradient {
            color: rows("c", 4).into_iter().map(|r| [r[0], r[1], r[2], r[3]]).collect(),
            alpha: rows("a", 2).into_iter().map(|r| [r[0], r[1]]).collect(),
            mode: v["mode"].as_i64().unwrap_or(0),
        })
    }

    pub fn eval(&self, t: f64) -> [f64; 4] {
        let mut out = [1.0; 4];
        let fixed = self.mode == 1;
        let ck = &self.color;
        if !ck.is_empty() {
            let c = if t <= ck[0][0] {
                [ck[0][1], ck[0][2], ck[0][3]]
            } else if t >= ck[ck.len() - 1][0] {
                let l = ck[ck.len() - 1];
                [l[1], l[2], l[3]]
            } else {
                let mut i = 0;
                while i < ck.len() - 2 && t > ck[i + 1][0] {
                    i += 1;
                }
                let (a, b) = (ck[i], ck[i + 1]);
                let f = if fixed { 1.0 } else { (t - a[0]) / (b[0] - a[0]).max(1e-9) };
                [a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f, a[3] + (b[3] - a[3]) * f]
            };
            out[0] = c[0];
            out[1] = c[1];
            out[2] = c[2];
        }
        let ak = &self.alpha;
        if !ak.is_empty() {
            out[3] = if t <= ak[0][0] {
                ak[0][1]
            } else if t >= ak[ak.len() - 1][0] {
                ak[ak.len() - 1][1]
            } else {
                let mut i = 0;
                while i < ak.len() - 2 && t > ak[i + 1][0] {
                    i += 1;
                }
                let (a, b) = (ak[i], ak[i + 1]);
                let f = if fixed { 1.0 } else { (t - a[0]) / (b[0] - a[0]).max(1e-9) };
                a[1] + (b[1] - a[1]) * f
            };
        }
        out
    }
}

/// MinMaxGradient: m 0 color a, 1 gradient g(t), 2 lerp(min color b, max color a, r), 3 lerp of two gradients (h, g),
/// 4 gradient g(r).
#[derive(Clone, Debug, Default)]
pub struct Mmg {
    pub m: i64,
    pub a: [f64; 4],
    pub b: [f64; 4],
    pub g: Option<Gradient>,
    pub h: Option<Gradient>,
}

fn color4(v: &Value) -> [f64; 4] {
    let a = v.as_array();
    [0, 1, 2, 3].map(|i| a.and_then(|a| a.get(i)).and_then(Value::as_f64).unwrap_or(if i == 3 { 1.0 } else { 0.0 }))
}

impl Mmg {
    pub fn parse(v: &Value) -> Option<Mmg> {
        if !v.is_object() {
            return None;
        }
        Some(Mmg { m: v["m"].as_i64().unwrap_or(0), a: color4(&v["a"]), b: color4(&v["b"]), g: Gradient::parse(&v["g"]), h: Gradient::parse(&v["h"]) })
    }
}

fn grad_eval(g: Option<&Gradient>, t: f64) -> [f64; 4] {
    g.map_or([1.0; 4], |g| g.eval(t))
}

pub fn mmg(g: Option<&Mmg>, t: f64, r: f64) -> [f64; 4] {
    let Some(g) = g else { return [1.0; 4] };
    match g.m {
        0 => g.a,
        1 => grad_eval(g.g.as_ref(), t),
        2 => [0, 1, 2, 3].map(|i| g.b[i] + (g.a[i] - g.b[i]) * r),
        3 => {
            let lo = grad_eval(g.h.as_ref(), t);
            let hi = grad_eval(g.g.as_ref(), t);
            [0, 1, 2, 3].map(|i| lo[i] + (hi[i] - lo[i]) * r)
        }
        4 => grad_eval(g.g.as_ref(), r),
        _ => [1.0; 4],
    }
}

/// The renderer's copy of a color-over-lifetime gradient (OptimizedGradient::Initialize): one key per color or alpha
/// key time (u16 / 65535 in float), each the gradient's value there as bytes (trunc(clamp(v)·255 + 0.5)), and
/// 1 / (key time gap). The game's GetCurrentColor uses the float Gradient instead.
#[derive(Clone, Debug)]
pub struct OptGradient {
    /// key times and 1 / gaps in float (the player's)
    t: Vec<f32>,
    v: Vec<[i32; 4]>,
    inv: Vec<f32>,
}

impl OptGradient {
    pub fn new(g: &Gradient) -> OptGradient {
        // time · 65535 rounded half up
        let mut us: Vec<i64> = g.color.iter().map(|k| k[0]).chain(g.alpha.iter().map(|k| k[0])).map(|x| (x * 65535.0 + 0.5).floor() as i64).collect();
        us.sort_unstable();
        us.dedup();
        let t: Vec<f32> = us.iter().map(|&u| (u as f64 / 65535.0) as f32).collect();
        let v = t.iter().map(|&x| g.eval(x as f64).map(|c| (fr(fr(c.clamp(0.0, 1.0) * 255.0) + 0.5)).trunc() as i32)).collect();
        let inv = t.iter().enumerate().map(|(i, &x)| if i > 0 { 1.0f32 / (x - t[i - 1]) } else { 0.0 }).collect();
        OptGradient { t, v, inv }
    }

    /// OptimizedGradient::Evaluate<Blend> in float, as bytes: w = trunc(clamp((t − t0)·inv, 0, 1)·255),
    /// c = c0 + ((c1 − c0)·w + 128 >> 8).
    pub fn eval(&self, x: f64) -> [i32; 4] {
        let n = self.t.len();
        if n < 2 {
            return self.v.first().copied().unwrap_or([255; 4]);
        }
        let xf = x as f32;
        let mut i = 1;
        while i < n - 1 && !(xf < self.t[i]) {
            i += 1;
        }
        let f = ((xf - self.t[i - 1]) * self.inv[i]).clamp(0.0, 1.0);
        let w = (f * 255.0) as i32;
        let (a, b) = (self.v[i - 1], self.v[i]);
        [0, 1, 2, 3].map(|c| (a[c] + (((b[c] - a[c]) * w + 128) >> 8)) & 255)
    }
}

// The tables are f32: every entry rounds to float.
fn table_at(tab: &[f32], x: f64) -> f64 {
    let f = x.clamp(0.0, 1.0) * (tab.len() - 1) as f64;
    let i = (f.floor() as usize).min(tab.len() - 2);
    let (a, b) = (tab[i] as f64, tab[i + 1] as f64);
    a + (b - a) * (f - i as f64)
}

#[derive(Clone, Debug)]
pub struct Tables {
    pub i1: Vec<f32>,
    pub i2: Vec<f32>,
}

/// First / second integrals of a curve-mode MinMaxCurve over normalized lifetime x in [0, 1] (64-step trapezoid tables,
/// max and min curves separately; the particle's draw lerps them). Velocity over lifetime displaces by L·∫v(x), force by
/// L²·∫∫F(x) (x = age / lifetime).
#[derive(Clone, Debug)]
pub struct Integrals {
    pub max: Tables,
    pub min: Option<Tables>,
}

impl Integrals {
    pub fn new(c: Option<&Mmc>) -> Option<Integrals> {
        if !mmc_is_curve(c) {
            return None;
        }
        let c = c.unwrap();
        const N: usize = 64;
        let build = |cv: Option<&Curve>| {
            let mut i1 = vec![0f32; N + 1];
            let mut i2 = vec![0f32; N + 1];
            let mut prev = c.s * curve_eval(cv, 0.0);
            for i in 1..=N {
                let v = c.s * curve_eval(cv, i as f64 / N as f64);
                i1[i] = (i1[i - 1] as f64 + ((prev + v) * 0.5) / N as f64) as f32;
                i2[i] = (i2[i - 1] as f64 + ((i1[i - 1] as f64 + i1[i] as f64) * 0.5) / N as f64) as f32;
                prev = v;
            }
            Tables { i1, i2 }
        };
        Some(Integrals { max: build(c.c.as_ref()), min: (c.m == 2).then(|| build(c.d.as_ref())) })
    }
}

/// ∫0^x (order 1) or ∫∫ (order 2) of the MinMaxCurve at the particle's draw r, in normalized-lifetime units.
pub fn integral_at(c: Option<&Mmc>, ints: Option<&Integrals>, x: f64, r: f64, order: u8) -> f64 {
    if c.is_none() {
        return 0.0;
    }
    if let Some(ints) = ints {
        let pick = |t: &Tables| if order == 1 { table_at(&t.i1, x) } else { table_at(&t.i2, x) };
        let hi = pick(&ints.max);
        return match &ints.min {
            None => hi,
            Some(mn) => {
                let lo = pick(mn);
                lo + (hi - lo) * r
            }
        };
    }
    let v = mmc(c, 0.0, r);
    if order == 1 {
        v * x
    } else {
        0.5 * v * x * x
    }
}

/// VelocityModule.speedModifier scales the particle's WHOLE velocity in the position step (start velocity + gravity,
/// velocity over lifetime, noise; it never accumulates into Particle.velocity), so position(t) = p0 + ∫ v(t')·sm(t'/life)
/// dt'. Tables over the normalized age x (256 trapezoid steps; max and min curves): i1 = ∫0^x sm, ix = ∫0^x x'·sm(x') dx'.
#[derive(Clone, Debug)]
pub struct SpeedTables {
    max: (Vec<f32>, Vec<f32>),
    min: Option<(Vec<f32>, Vec<f32>)>,
}

impl SpeedTables {
    pub fn new(c: Option<&Mmc>) -> Option<SpeedTables> {
        if !mmc_is_curve(c) {
            return None;
        }
        let c = c.unwrap();
        const N: usize = 256;
        let build = |cv: Option<&Curve>| {
            let mut i1 = vec![0f32; N + 1];
            let mut ix = vec![0f32; N + 1];
            let mut prev = c.s * curve_eval(cv, 0.0);
            for i in 1..=N {
                let x = i as f64 / N as f64;
                let v = c.s * curve_eval(cv, x);
                i1[i] = (i1[i - 1] as f64 + ((prev + v) * 0.5) / N as f64) as f32;
                ix[i] = (ix[i - 1] as f64 + ((prev * (x - 1.0 / N as f64) + v * x) * 0.5) / N as f64) as f32;
                prev = v;
            }
            (i1, ix)
        };
        Some(SpeedTables { max: build(c.c.as_ref()), min: (c.m == 2).then(|| build(c.d.as_ref())) })
    }
}

/// [∫0^x sm, ∫0^x x'·sm] at the particle's draw r (normalized-lifetime units).
pub fn speed_integrals(c: Option<&Mmc>, tabs: Option<&SpeedTables>, x: f64, r: f64) -> [f64; 2] {
    if let Some(t) = tabs {
        let a1 = table_at(&t.max.0, x);
        let ax = table_at(&t.max.1, x);
        return match &t.min {
            Some(mn) => {
                let b1 = table_at(&mn.0, x);
                let bx = table_at(&mn.1, x);
                [b1 + (a1 - b1) * r, bx + (ax - bx) * r]
            }
            None => [a1, ax],
        };
    }
    let v = mmc(c, 0.0, r);
    [v * x, 0.5 * v * x * x]
}

/// ∫0^x vol(x')·sm(x') dx' for a CURVE-mode velocity-over-lifetime axis under a speed modifier: the four
/// (vol max|min) × (sm max|min) product tables, bilinear in the two draws. [aMax·bMax, aMax·bMin, aMin·bMax, aMin·bMin].
pub fn product_tables(a: &Mmc, b: &Mmc) -> [Vec<f32>; 4] {
    const N: usize = 256;
    let ca = [a.c.as_ref(), if a.m == 2 { a.d.as_ref() } else { a.c.as_ref() }];
    let b_curve = mmc_is_curve(Some(b));
    let cb = [b.c.as_ref(), if b.m == 2 { b.d.as_ref() } else { b.c.as_ref() }];
    let mut out: [Vec<f32>; 4] = Default::default();
    for i in 0..2 {
        for j in 0..2 {
            let f = |x: f64| a.s * curve_eval(ca[i], x) * if b_curve { b.s * curve_eval(cb[j], x) } else { mmc(Some(b), x, if j == 0 { 1.0 } else { 0.0 }) };
            let mut t = vec![0f32; N + 1];
            let mut prev = f(0.0);
            for s in 1..=N {
                let v = f(s as f64 / N as f64);
                t[s] = (t[s - 1] as f64 + ((prev + v) * 0.5) / N as f64) as f32;
                prev = v;
            }
            out[i * 2 + j] = t;
        }
    }
    out
}

pub fn product_integral_at(tabs: &[Vec<f32>; 4], x: f64, ra: f64, rb: f64) -> f64 {
    let mm = table_at(&tabs[0], x);
    let mn = table_at(&tabs[1], x);
    let nm = table_at(&tabs[2], x);
    let nn = table_at(&tabs[3], x);
    let hi = mn + (mm - mn) * rb;
    let lo = nn + (nm - nn) * rb;
    lo + (hi - lo) * ra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_linear() {
        // the default 0->1 linear curve (tangents 1)
        let c = Curve::parse(&serde_json::json!({"k": [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 0.0]]})).unwrap();
        for t in [0.0, 0.25, 0.5, 0.9, 1.0] {
            assert!((c.eval(t) - t).abs() < 1e-12);
        }
    }

    #[test]
    fn optimized_gradient_bytes() {
        // queen QueenSmoke's alpha: 0 -> 1 at 0.500008 -> 0
        let g = Gradient::parse(&serde_json::json!({"c": [[0.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]], "a": [[0.0, 0.0], [0.500008, 1.0], [1.0, 0.0]], "mode": 0})).unwrap();
        let o = OptGradient::new(&g);
        assert_eq!(o.eval(0.0), [255, 255, 255, 0]);
        // w <= 255: the byte blend 255 + ((0 - 255)·255 + 128 >> 8) stops one short of the last key
        assert_eq!(o.eval(1.0)[3], 1);
        // just before the 0.500008 key: w = trunc(0.5 · (1 / 0.50000763) · 255) = 254, (255 · 254 + 128) >> 8 = 253
        assert_eq!(o.eval(0.5)[3], 253);
    }
}
