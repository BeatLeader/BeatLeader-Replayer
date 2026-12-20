//! The editor's song view: a mel spectrogram, 8-bit, each band scaled between its own steady level and its peaks so
//! hits stand out over sustained sound.

use crate::fft::{RealFft, C32};

pub const SPECTROGRAM_RATE: f64 = 100.0;
pub const SPECTROGRAM_BINS: usize = 128;
const N_FFT: usize = 2048;
const F_MIN: f64 = 30.0;
const F_MAX: f64 = 16_000.0;
pub(crate) const TOP_PERCENTILE: f64 = 0.995;
pub(crate) const STEADY_PERCENTILE: f64 = 0.2;
pub(crate) const MIN_SPAN_DB: f32 = 20.0;
// a near-silent band is not raised above this far under the song's loud level
pub(crate) const QUIET_DB: f32 = 40.0;
pub(crate) const GAMMA: f32 = 1.5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spectrogram {
    /// Frames per second; frame i is centred on song time i / rate.
    pub rate: f64,
    pub bins: usize,
    /// Frame-major; bin 0 is the lowest band.
    pub data: Vec<u8>,
}

pub(crate) fn mel(f: f64) -> f64 {
    2595.0 * (1.0 + f / 700.0).log10()
}

pub(crate) fn hz(m: f64) -> f64 {
    700.0 * (10f64.powf(m / 2595.0) - 1.0)
}

/// Triangular mel filters over the FFT bins; a filter narrower than the bin spacing reads its centre frequency
/// between the two nearest bins.
fn filters(sample_rate: f64) -> Vec<(usize, Vec<f32>)> {
    let bin_hz = sample_rate / N_FFT as f64;
    let top = F_MAX.min(sample_rate / 2.0 - bin_hz);
    let (lo, hi) = (mel(F_MIN), mel(top));
    let edges: Vec<f64> = (0..SPECTROGRAM_BINS + 2)
        .map(|i| hz(lo + (hi - lo) * i as f64 / (SPECTROGRAM_BINS + 1) as f64) / bin_hz)
        .collect();
    (0..SPECTROGRAM_BINS)
        .map(|b| {
            let (l, c, r) = (edges[b], edges[b + 1], edges[b + 2]);
            let first = l.ceil() as usize;
            let weights: Vec<f32> = (first..=r.floor() as usize)
                .map(|k| {
                    let k = k as f64;
                    let w = if k <= c {
                        (k - l) / (c - l)
                    } else {
                        (r - k) / (r - c)
                    };
                    w.max(0.0) as f32
                })
                .collect();
            if weights.iter().sum::<f32>() > 0.0 {
                (first, weights)
            } else {
                let k = c.floor();
                let t = (c - k) as f32;
                (k as usize, vec![1.0 - t, t])
            }
        })
        .collect()
}

pub fn spectrogram(mono: &[f32], sample_rate: u32) -> Spectrogram {
    let mut builder = SpectrogramBuilder::new(mono.len(), sample_rate);
    loop {
        if let Some(s) = builder.step(mono, &mut || true) {
            return s;
        }
    }
}

/// [`spectrogram`] in slices: each [`SpectrogramBuilder::step`] works while `more` says so (asked between small units
/// of work), so a frame loop can spread it over frames. The same result.
pub struct SpectrogramBuilder {
    rate: f64,
    hop: usize,
    frames: usize,
    window: Vec<f32>,
    filters: Vec<(usize, Vec<f32>)>,
    fft: RealFft,
    frame: Vec<f32>,
    spec: Vec<C32>,
    power: Vec<f32>,
    db: Vec<f32>,
    next: usize,
    top: Option<f32>,
    band: Vec<f32>,
    levels: Vec<(f32, f32)>,
    data: Vec<u8>,
}

/// Frames between two `more` questions.
const FRAMES_PER_UNIT: usize = 16;

impl SpectrogramBuilder {
    /// For `samples` mono samples at `sample_rate`.
    pub fn new(samples: usize, sample_rate: u32) -> SpectrogramBuilder {
        let sr = sample_rate.max(1) as f64;
        let hop = (sr / SPECTROGRAM_RATE).round().max(1.0) as usize;
        let frames = samples / hop + 1;
        SpectrogramBuilder {
            rate: sr / hop as f64,
            hop,
            frames,
            window: (0..N_FFT)
                .map(|i| {
                    (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / N_FFT as f64).cos())
                        as f32
                })
                .collect(),
            filters: filters(sr),
            fft: RealFft::new(N_FFT),
            frame: vec![0f32; N_FFT],
            spec: vec![C32::default(); N_FFT / 2 + 1],
            power: vec![0f32; N_FFT / 2 + 1],
            db: vec![0f32; frames * SPECTROGRAM_BINS],
            next: 0,
            top: None,
            band: Vec::new(),
            levels: Vec::with_capacity(SPECTROGRAM_BINS),
            data: Vec::new(),
        }
    }

    /// 0..1.
    pub fn progress(&self) -> f32 {
        let total = self.frames + 2 * SPECTROGRAM_BINS + self.frames / FRAMES_PER_UNIT + 1;
        let done = self.next
            + self.top.map_or(0, |_| 1)
            + 2 * self.levels.len()
            + self.data.len() / (SPECTROGRAM_BINS * FRAMES_PER_UNIT);
        done as f32 / total as f32
    }

    /// `mono`: the samples `new` was given. Some once done.
    pub fn step(&mut self, mono: &[f32], more: &mut dyn FnMut() -> bool) -> Option<Spectrogram> {
        loop {
            if self.next < self.frames {
                let end = (self.next + FRAMES_PER_UNIT).min(self.frames);
                for i in self.next..end {
                    self.frame_db(mono, i);
                }
                self.next = end;
            } else if self.top.is_none() {
                self.top = Some(lower_percentile(&mut self.db.clone(), TOP_PERCENTILE));
                self.band = vec![0f32; self.frames];
            } else if self.levels.len() < SPECTROGRAM_BINS {
                let b = self.levels.len();
                for (i, v) in self.band.iter_mut().enumerate() {
                    *v = self.db[i * SPECTROGRAM_BINS + b];
                }
                let top = self.top.unwrap_or(0.0);
                let high = lower_percentile(&mut self.band, TOP_PERCENTILE).max(top - QUIET_DB);
                let span =
                    (high - lower_percentile(&mut self.band, STEADY_PERCENTILE)).max(MIN_SPAN_DB);
                self.levels.push((high - span, span));
            } else if self.data.len() < self.db.len() {
                let from = self.data.len();
                let end = (from + SPECTROGRAM_BINS * FRAMES_PER_UNIT * 16).min(self.db.len());
                let levels = &self.levels;
                self.data
                    .extend(self.db[from..end].iter().enumerate().map(|(k, &v)| {
                        let (low, span) = levels[(from + k) % SPECTROGRAM_BINS];
                        (((v - low) / span).clamp(0.0, 1.0).powf(GAMMA) * 255.0) as u8
                    }));
            } else {
                return Some(Spectrogram {
                    rate: self.rate,
                    bins: SPECTROGRAM_BINS,
                    data: std::mem::take(&mut self.data),
                });
            }
            if !more() {
                return None;
            }
        }
    }

    fn frame_db(&mut self, mono: &[f32], i: usize) {
        let start = (i * self.hop) as isize - (N_FFT / 2) as isize;
        for (j, f) in self.frame.iter_mut().enumerate() {
            let s = start + j as isize;
            *f = if s >= 0 && (s as usize) < mono.len() {
                mono[s as usize] * self.window[j]
            } else {
                0.0
            };
        }
        self.fft.forward(&self.frame, &mut self.spec);
        for (p, c) in self.power.iter_mut().zip(&self.spec) {
            *p = c.re * c.re + c.im * c.im;
        }
        for (b, (first, weights)) in self.filters.iter().enumerate() {
            let e: f32 = weights
                .iter()
                .zip(self.power.get(*first..).unwrap_or(&[]))
                .map(|(w, p)| w * p)
                .sum();
            self.db[i * SPECTROGRAM_BINS + b] = 10.0 * (e + 1e-10).log10();
        }
    }
}

/// The `k`-th smallest value, k = floor((n - 1) q); reorders `values`.
fn lower_percentile(values: &mut [f32], q: f64) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let k = ((values.len() - 1) as f64 * q) as usize;
    *values.select_nth_unstable_by(k, f32::total_cmp).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_make_the_same_spectrogram() {
        let sr = 22050u32;
        let mono: Vec<f32> = (0..sr as usize * 3)
            .map(|i| {
                let t = i as f64 / sr as f64;
                ((2.0 * std::f64::consts::PI * 440.0 * t).sin() * (t * 3.0).fract()) as f32
            })
            .collect();
        let whole = spectrogram(&mono, sr);
        let mut builder = SpectrogramBuilder::new(mono.len(), sr);
        let mut steps = 0;
        let sliced = loop {
            steps += 1;
            let before = builder.progress();
            if let Some(s) = builder.step(&mono, &mut || false) {
                break s;
            }
            assert!(builder.progress() > before);
        };
        assert!(steps > 100);
        assert_eq!(whole, sliced);
    }

    #[test]
    fn a_tone_lights_its_band() {
        let sr = 44100u32;
        let tone = |f: f64| -> Vec<f32> {
            (0..sr as usize * 2)
                .map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / sr as f64).sin() as f32)
                .collect()
        };
        let low = spectrogram(&tone(110.0), sr);
        let high = spectrogram(&tone(4000.0), sr);
        assert_eq!(low.bins, SPECTROGRAM_BINS);
        assert!((low.rate - 100.0).abs() < 1e-9);
        let peak = |s: &Spectrogram| {
            let f = 100 * s.bins;
            (0..s.bins).max_by_key(|&b| s.data[f + b]).unwrap()
        };
        let (pl, ph) = (peak(&low), peak(&high));
        let centre = |b: usize| {
            let (lo, hi) = (mel(F_MIN), mel(F_MAX));
            hz(lo + (hi - lo) * (b + 1) as f64 / (SPECTROGRAM_BINS + 1) as f64)
        };
        assert!(
            (centre(pl) / 110.0).log2().abs() < 0.2,
            "{pl} {}",
            centre(pl)
        );
        assert!(
            (centre(ph) / 4000.0).log2().abs() < 0.1,
            "{ph} {}",
            centre(ph)
        );
    }
}
