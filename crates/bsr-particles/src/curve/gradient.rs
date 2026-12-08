use super::f32_round;
use serde_json::Value;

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
        let rows = |key: &str, n: usize| -> Vec<Vec<f64>> {
            v[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|row| {
                            row.as_array().map(|row| {
                                (0..n)
                                    .map(|i| row.get(i).and_then(Value::as_f64).unwrap_or(0.0))
                                    .collect()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(Gradient {
            color: rows("c", 4)
                .into_iter()
                .map(|r| [r[0], r[1], r[2], r[3]])
                .collect(),
            alpha: rows("a", 2).into_iter().map(|r| [r[0], r[1]]).collect(),
            mode: v["mode"].as_i64().unwrap_or(0),
        })
    }

    pub fn eval(&self, t: f64) -> [f64; 4] {
        let mut out = [1.0; 4];
        let fixed = self.mode == 1;
        let color_keys = &self.color;
        if !color_keys.is_empty() {
            let rgb = if t <= color_keys[0][0] {
                [color_keys[0][1], color_keys[0][2], color_keys[0][3]]
            } else if t >= color_keys[color_keys.len() - 1][0] {
                let last = color_keys[color_keys.len() - 1];
                [last[1], last[2], last[3]]
            } else {
                let mut i = 0;
                while i < color_keys.len() - 2 && t > color_keys[i + 1][0] {
                    i += 1;
                }
                let (a, b) = (color_keys[i], color_keys[i + 1]);
                let f = if fixed {
                    1.0
                } else {
                    (t - a[0]) / (b[0] - a[0]).max(1e-9)
                };
                [
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                    a[3] + (b[3] - a[3]) * f,
                ]
            };
            out[0] = rgb[0];
            out[1] = rgb[1];
            out[2] = rgb[2];
        }
        let alpha_keys = &self.alpha;
        if !alpha_keys.is_empty() {
            out[3] = if t <= alpha_keys[0][0] {
                alpha_keys[0][1]
            } else if t >= alpha_keys[alpha_keys.len() - 1][0] {
                alpha_keys[alpha_keys.len() - 1][1]
            } else {
                let mut i = 0;
                while i < alpha_keys.len() - 2 && t > alpha_keys[i + 1][0] {
                    i += 1;
                }
                let (a, b) = (alpha_keys[i], alpha_keys[i + 1]);
                let f = if fixed {
                    1.0
                } else {
                    (t - a[0]) / (b[0] - a[0]).max(1e-9)
                };
                a[1] + (b[1] - a[1]) * f
            };
        }
        out
    }
}

/// ParticleSystemGradientMode; `Other` evaluates as white.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GradientMode {
    #[default]
    Color,
    Gradient,
    TwoColors,
    TwoGradients,
    RandomColor,
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct MinMaxGradient {
    pub mode: GradientMode,
    pub max_color: [f64; 4],
    pub min_color: [f64; 4],
    pub max_gradient: Option<Gradient>,
    pub min_gradient: Option<Gradient>,
}

fn color4(v: &Value) -> [f64; 4] {
    let a = v.as_array();
    [0, 1, 2, 3].map(|i| {
        a.and_then(|a| a.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(if i == 3 { 1.0 } else { 0.0 })
    })
}

impl MinMaxGradient {
    pub fn parse(v: &Value) -> Option<MinMaxGradient> {
        if !v.is_object() {
            return None;
        }
        let mode = match v["m"].as_i64().unwrap_or(0) {
            0 => GradientMode::Color,
            1 => GradientMode::Gradient,
            2 => GradientMode::TwoColors,
            3 => GradientMode::TwoGradients,
            4 => GradientMode::RandomColor,
            _ => GradientMode::Other,
        };
        Some(MinMaxGradient {
            mode,
            max_color: color4(&v["a"]),
            min_color: color4(&v["b"]),
            max_gradient: Gradient::parse(&v["g"]),
            min_gradient: Gradient::parse(&v["h"]),
        })
    }
}

fn gradient_eval(gradient: Option<&Gradient>, t: f64) -> [f64; 4] {
    gradient.map_or([1.0; 4], |g| g.eval(t))
}

pub fn gradient_at(gradient: Option<&MinMaxGradient>, t: f64, r: f64) -> [f64; 4] {
    let Some(g) = gradient else { return [1.0; 4] };
    match g.mode {
        GradientMode::Color => g.max_color,
        GradientMode::Gradient => gradient_eval(g.max_gradient.as_ref(), t),
        GradientMode::TwoColors => {
            [0, 1, 2, 3].map(|i| g.min_color[i] + (g.max_color[i] - g.min_color[i]) * r)
        }
        GradientMode::TwoGradients => {
            let lo = gradient_eval(g.min_gradient.as_ref(), t);
            let hi = gradient_eval(g.max_gradient.as_ref(), t);
            [0, 1, 2, 3].map(|i| lo[i] + (hi[i] - lo[i]) * r)
        }
        GradientMode::RandomColor => gradient_eval(g.max_gradient.as_ref(), r),
        GradientMode::Other => [1.0; 4],
    }
}

/// OptimizedGradient::Initialize: the renderer's 8-bit copy, keys at u16 times.
#[derive(Clone, Debug)]
pub struct OptimizedGradient {
    times: Vec<f32>,
    colors: Vec<[i32; 4]>,
    inverse_gaps: Vec<f32>,
}

impl OptimizedGradient {
    pub fn new(g: &Gradient) -> OptimizedGradient {
        let mut units: Vec<i64> = g
            .color
            .iter()
            .map(|k| k[0])
            .chain(g.alpha.iter().map(|k| k[0]))
            .map(|x| (x * 65535.0 + 0.5).floor() as i64)
            .collect();
        units.sort_unstable();
        units.dedup();
        let times: Vec<f32> = units.iter().map(|&u| (u as f64 / 65535.0) as f32).collect();
        let colors = times
            .iter()
            .map(|&x| {
                g.eval(x as f64)
                    .map(|c| (f32_round(f32_round(c.clamp(0.0, 1.0) * 255.0) + 0.5)).trunc() as i32)
            })
            .collect();
        let inverse_gaps = times
            .iter()
            .enumerate()
            .map(|(i, &x)| {
                if i > 0 {
                    1.0f32 / (x - times[i - 1])
                } else {
                    0.0
                }
            })
            .collect();
        OptimizedGradient {
            times,
            colors,
            inverse_gaps,
        }
    }

    /// OptimizedGradient::Evaluate<Blend> in float, as bytes.
    pub fn eval(&self, x: f64) -> [i32; 4] {
        let n = self.times.len();
        if n < 2 {
            return self.colors.first().copied().unwrap_or([255; 4]);
        }
        let xf = x as f32;
        let mut i = 1;
        while i < n - 1 && !(xf < self.times[i]) {
            i += 1;
        }
        let f = ((xf - self.times[i - 1]) * self.inverse_gaps[i]).clamp(0.0, 1.0);
        let w = (f * 255.0) as i32;
        let (a, b) = (self.colors[i - 1], self.colors[i]);
        [0, 1, 2, 3].map(|c| (a[c] + (((b[c] - a[c]) * w + 128) >> 8)) & 255)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimized_gradient_bytes() {
        // queen QueenSmoke's alpha: 0 -> 1 at 0.500008 -> 0
        let g = Gradient::parse(&serde_json::json!({"c": [[0.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]], "a": [[0.0, 0.0], [0.500008, 1.0], [1.0, 0.0]], "mode": 0})).unwrap();
        let o = OptimizedGradient::new(&g);
        assert_eq!(o.eval(0.0), [255, 255, 255, 0]);
        // w <= 255: the byte blend 255 + ((0 - 255)·255 + 128 >> 8) stops one short of the last key
        assert_eq!(o.eval(1.0)[3], 1);
        // just before the 0.500008 key: w = 254, (255 · 254 + 128) >> 8 = 253
        assert_eq!(o.eval(0.5)[3], 253);
    }
}
