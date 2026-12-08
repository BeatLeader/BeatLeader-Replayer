//! FireEffect.NotifyAlphaWasChanged with `_contributeCustomLightColor`

use serde_json::Value;

use super::env::{f32v, i32v};
use super::scheme::{color_of, with_alpha, Color};
use super::{curve_of, eval_curve};

pub(crate) struct FireRt {
    pub light_id: i32,
    color: Color,
    burst: bool,
    fade_in: f32,
    fade_out: f32,
    sustain: f32,
    bloom_sustain: Vec<[f32; 4]>,
    bloom_fade_out: Vec<[f32; 4]>,
    events: Vec<(f32, f32)>,
}

fn out_quad(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}

fn in_out_quad(t: f32) -> f32 {
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - 2.0 * (1.0 - t) * (1.0 - t)
    }
}

/// Mathf.InverseLerp.
fn inverse_lerp(a: f32, b: f32, v: f32) -> f32 {
    if a == b {
        0.0
    } else {
        ((v - a) / (b - a)).clamp(0.0, 1.0)
    }
}

impl FireRt {
    pub fn new(tag: &Value, events: Vec<(f32, f32)>) -> Option<FireRt> {
        let color = color_of(&tag["fireColor"])?;
        let curve = |k: &str| curve_of(&tag[k]);
        Some(FireRt {
            light_id: i32v(&tag["lightId"], -1),
            color,
            burst: tag["type"].as_str() == Some("burst"),
            fade_in: f32v(&tag["fadeInDuration"], 1.0),
            fade_out: f32v(&tag["fadeOutDuration"], 1.0),
            sustain: f32v(&tag["sustainDuration"], 1.0),
            bloom_sustain: curve("bloomSustainCurve"),
            bloom_fade_out: curve("bloomFadeOutCurve"),
            events,
        })
    }

    fn curve(keys: &[[f32; 4]], t: f32, default: f32) -> f32 {
        if keys.is_empty() {
            default
        } else {
            eval_curve(keys, t)
        }
    }

    /// The effect's last SetColorForId at or before `t`: (when, color).
    pub fn last_write(&self, t: f32) -> (f32, Color) {
        let n = self.events.partition_point(|e| e.0 <= t);
        let mut last = (f32::NEG_INFINITY, 0.0);
        if self.burst {
            let mut seg: Option<f32> = None;
            for &(et, b) in &self.events[..n] {
                if b > 0.0 && seg.is_none_or(|s| et >= s + self.fade_out) {
                    seg = Some(et);
                }
            }
            if let Some(s) = seg {
                last = if t < s + self.fade_out {
                    (
                        t,
                        Self::curve(&self.bloom_fade_out, (t - s) / self.fade_out, 0.0),
                    )
                } else {
                    (s + self.fade_out, 0.0)
                };
            }
        } else {
            let mut running: Option<(f32, f32)> = None;
            for (i, &(et, b)) in self.events[..n].iter().enumerate() {
                if b <= 0.0 {
                    running = None;
                    last = (et, 0.0);
                } else if running.is_none() {
                    running = Some((et, self.events.get(i + 1).map_or(f32::INFINITY, |e| e.0)));
                }
            }
            if let Some((start, end)) = running {
                let fade_in_end = (start + self.fade_in).min(end);
                let fade_out_start = (end - self.fade_out).max(start);
                let k = out_quad(inverse_lerp(
                    start,
                    fade_in_end,
                    t.clamp(start, fade_in_end),
                )) * in_out_quad(
                    1.0 - inverse_lerp(fade_out_start, end, t.clamp(fade_out_start, end)),
                );
                last = (
                    t,
                    k * Self::curve(&self.bloom_sustain, (t - start) / self.sustain, 1.0),
                );
            }
        }
        (last.0, with_alpha(self.color, last.1))
    }
}
