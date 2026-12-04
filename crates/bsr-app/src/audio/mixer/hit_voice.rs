use std::sync::Arc;

use super::Mixer;
use crate::audio::dsp::Source;

/// A hit sound: interleaved stereo.
pub(in crate::audio) struct Clip {
    pub(in crate::audio) rate: f64,
    pub(in crate::audio) pcm: Vec<f32>,
}

impl Clip {
    pub(in crate::audio) fn frames(&self) -> i64 {
        (self.pcm.len() / 2) as i64
    }

    pub(in crate::audio) fn duration(&self) -> f64 {
        self.frames() as f64 / self.rate
    }
}

impl Source for Clip {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        if i < 0 || i >= self.frames() {
            return Some([0.0; 2]);
        }
        let k = i as usize * 2;
        Some([self.pcm[k], self.pcm[k + 1]])
    }
}

/// setValueAtTime: from context time `at` (s) on.
#[derive(Clone, Copy, Debug)]
pub(in crate::audio) struct GainEvent {
    pub(in crate::audio) at: f64,
    pub(in crate::audio) value: f32,
}

/// setValueCurveAtTime.
pub(in crate::audio) struct GainCurve {
    pub(in crate::audio) start: f64,
    pub(in crate::audio) duration: f64,
    pub(in crate::audio) values: Vec<f32>,
}

impl GainCurve {
    /// Linear between the values, the last held after the end; None before the start.
    fn value_at(&self, t: f64) -> Option<f32> {
        let values = &self.values;
        let started = t >= self.start && !values.is_empty();
        if !started {
            return None;
        }
        let x = ((t - self.start) / self.duration).min(1.0) * (values.len() - 1) as f64;
        let k = (x as usize).min(values.len() - 1);
        let f = (x - k as f64) as f32;
        Some(if k + 1 < values.len() {
            values[k] + (values[k + 1] - values[k]) * f
        } else {
            values[k]
        })
    }
}

/// A planned hit sound (hitsounds.js start).
pub(in crate::audio) struct Hit {
    pub(in crate::audio) id: u64,
    pub(in crate::audio) clip: Arc<Clip>,
    /// Context time (s) it starts, offset (s) into the clip, playback rate.
    pub(in crate::audio) when: f64,
    pub(in crate::audio) offset: f64,
    pub(in crate::audio) rate: f64,
    /// In order; the initial value first at -inf.
    pub(in crate::audio) gains: Vec<GainEvent>,
    pub(in crate::audio) curve: Option<GainCurve>,
    pub(in crate::audio) stop_at: Option<f64>,
}

pub(super) struct HitVoice {
    pub(super) hit: Box<Hit>,
    pub(super) started: bool,
    /// The clip frame read next; infinite once it ended.
    pub(super) position: f64,
    next_gain: usize,
    gain: f32,
}

impl HitVoice {
    pub(super) fn new(hit: Box<Hit>) -> HitVoice {
        let gain = hit.gains.first().map_or(1.0, |g| g.value);
        HitVoice {
            hit,
            started: false,
            position: 0.0,
            next_gain: 0,
            gain,
        }
    }
}

impl Mixer {
    pub(super) fn hit_sample(&mut self, t: f64) -> [f32; 2] {
        let (mut left, mut right) = (0f32, 0f32);
        let rate = self.rate;
        for voice in &mut self.hits {
            let hit = &voice.hit;
            if !voice.started {
                if t < hit.when {
                    continue;
                }
                voice.started = true;
                voice.position =
                    hit.offset * hit.clip.rate + (t - hit.when) * hit.rate * hit.clip.rate;
            }
            if hit.stop_at.is_some_and(|s| t >= s) || voice.position >= hit.clip.frames() as f64 {
                voice.position = f64::INFINITY;
                continue;
            }
            while voice.next_gain < hit.gains.len() && hit.gains[voice.next_gain].at <= t {
                voice.gain = hit.gains[voice.next_gain].value;
                voice.next_gain += 1;
            }
            let gain = hit
                .curve
                .as_ref()
                .and_then(|curve| curve.value_at(t))
                .unwrap_or(voice.gain);
            let step = hit.rate * hit.clip.rate / rate;
            if let Some([a, b]) = self.kernel.read(hit.clip.as_ref(), voice.position, step) {
                left += a * gain;
                right += b * gain;
            }
            voice.position += step;
        }
        [left, right]
    }
}
