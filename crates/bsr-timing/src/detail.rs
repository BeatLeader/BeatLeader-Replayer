//! The song view's spectrogram (the 3D view's, bsr-player): finer than the timeline's in time and frequency. Three
//! window lengths, long for the lows and short for the highs so hits stay sharp in time; a band near a split is
//! crossfaded between its two. Each band is scaled between its own steady level and its peaks as the timeline's
//! ([`crate::spectrogram`]), the levels from every 16th frame first; then the frames come in chunks, those near a given
//! frame first.

use crate::fft::{RealFft, C32};
use crate::spectrogram::{
    hz, mel, GAMMA, MIN_SPAN_DB, QUIET_DB, STEADY_PERCENTILE, TOP_PERCENTILE,
};

pub const DETAIL_RATE: f64 = 300.0;
pub const DETAIL_BINS: usize = 256;
/// Frames made and handed over together.
const DETAIL_CHUNK: usize = 64;
const F_MIN: f64 = 30.0;
const F_MAX: f64 = 16_000.0;
/// Window seconds (2048, 1024 and 512 samples at 44.1 kHz) and the frames from one of its spectra to the next
/// (interpolated between): about 3.5 windows overlap at 300 frames a second.
const TIERS: [(f64, usize); 3] = [
    (2048.0 / 44100.0, 4),
    (1024.0 / 44100.0, 2),
    (512.0 / 44100.0, 1),
];
/// Hz between the tiers; a band within a quarter octave of one mixes the two.
const SPLITS: [f64; 2] = [500.0, 3000.0];
const BLEND_OCTAVES: f64 = 0.5;
const STATS_EVERY: usize = 16;
/// Stats frames between two `more` questions.
const STATS_PER_UNIT: usize = 8;
const HIST_LOW: f32 = -160.0;
const HIST_STEP: f32 = 0.25;
const HIST_BINS: usize = 960;
/// A band above the samples' Nyquist frequency.
const SILENT_DB: f32 = -200.0;

struct Tier {
    n: usize,
    every: usize,
    window: Vec<f32>,
    /// The window's power gain: spectra of every length compare.
    gain: f32,
    fft: RealFft,
    /// Per band: the first FFT bin and the weights from it; None where the band takes nothing from this tier.
    filters: Vec<Option<(usize, Vec<f32>)>>,
}

impl Tier {
    fn new(
        seconds: f64,
        every: usize,
        sample_rate: f64,
        edges: &[f64],
        blend: &[[f32; 3]],
        k: usize,
    ) -> Tier {
        let n = 2f64.powf((seconds * sample_rate).log2().round()).max(16.0) as usize;
        let window: Vec<f32> = (0..n)
            .map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos()) as f32)
            .collect();
        let gain = window.iter().map(|w| w * w).sum();
        let bin_hz = sample_rate / n as f64;
        let half = n / 2;
        let filters = blend
            .iter()
            .enumerate()
            .map(|(b, w)| {
                if w[k] <= 0.0 {
                    return None;
                }
                let (l, c, r) = (
                    edges[b] / bin_hz,
                    edges[b + 1] / bin_hz,
                    edges[b + 2] / bin_hz,
                );
                if c >= (half - 1) as f64 {
                    return None;
                }
                let first = l.ceil().max(0.0) as usize;
                let weights: Vec<f32> = (first..=(r.floor() as usize).min(half))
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
                Some(if weights.iter().sum::<f32>() > 0.0 {
                    (first, weights)
                } else {
                    let k = c.floor();
                    let t = (c - k) as f32;
                    (k as usize, vec![1.0 - t, t])
                })
            })
            .collect();
        Tier {
            n,
            every,
            window,
            gain,
            fft: RealFft::new(n),
            filters,
        }
    }
}

/// The song view's spectrogram in slices: [`DetailBuilder::step`] works while `more` says so and hands each finished
/// chunk over. Frame i is centred on song time i / [`DETAIL_RATE`]; bin 0 is the lowest band.
pub struct DetailBuilder {
    sample_rate: f64,
    frames: usize,
    tiers: Vec<Tier>,
    blend: Vec<[f32; 3]>,
    frame: Vec<f32>,
    spec: Vec<C32>,
    power: Vec<f32>,
    /// The next stats frame (a multiple of STATS_EVERY).
    stats_next: usize,
    /// Per band HIST_BINS counts of dB.
    hist: Vec<u32>,
    /// Per band (low, span) once the stats are in.
    levels: Vec<(f32, f32)>,
    done: Vec<bool>,
    chunks_done: usize,
    /// Per tier its spectra over a chunk.
    rows: [Vec<f32>; 3],
    db: Vec<f32>,
    out: Vec<u8>,
}

impl DetailBuilder {
    /// For `samples` mono samples at `sample_rate`.
    pub fn new(samples: usize, sample_rate: u32) -> DetailBuilder {
        let sr = sample_rate.max(1) as f64;
        let frames = (samples as f64 / sr * DETAIL_RATE).floor() as usize + 1;
        let (lo, hi) = (mel(F_MIN), mel(F_MAX));
        let edges: Vec<f64> = (0..DETAIL_BINS + 2)
            .map(|i| hz(lo + (hi - lo) * i as f64 / (DETAIL_BINS + 1) as f64))
            .collect();
        let ramp =
            |f: f64, split: f64| ((f.log2() - split.log2()) / BLEND_OCTAVES + 0.5).clamp(0.0, 1.0);
        let blend: Vec<[f32; 3]> = (0..DETAIL_BINS)
            .map(|b| {
                let f = edges[b + 1];
                let (r0, r1) = (ramp(f, SPLITS[0]), ramp(f, SPLITS[1]));
                [(1.0 - r0) as f32, (r0 * (1.0 - r1)) as f32, r1 as f32]
            })
            .collect();
        let tiers: Vec<Tier> = TIERS
            .iter()
            .enumerate()
            .map(|(k, &(seconds, every))| Tier::new(seconds, every, sr, &edges, &blend, k))
            .collect();
        let largest = tiers.iter().map(|t| t.n).max().unwrap_or(16);
        DetailBuilder {
            sample_rate: sr,
            frames,
            tiers,
            blend,
            frame: vec![0f32; largest],
            spec: vec![C32::default(); largest / 2 + 1],
            power: vec![0f32; largest / 2 + 1],
            stats_next: 0,
            hist: vec![0u32; DETAIL_BINS * HIST_BINS],
            levels: Vec::new(),
            done: vec![false; frames.div_ceil(DETAIL_CHUNK)],
            chunks_done: 0,
            rows: Default::default(),
            db: vec![0f32; DETAIL_BINS],
            out: Vec::with_capacity(DETAIL_CHUNK * DETAIL_BINS),
        }
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    /// 0..1.
    pub fn progress(&self) -> f32 {
        // a stats frame costs about as much as a chunk's frame
        let stats = self.frames.div_ceil(STATS_EVERY);
        let done = (self.stats_next / STATS_EVERY).min(stats) + self.chunks_done * DETAIL_CHUNK;
        done as f32 / (stats + self.done.len() * DETAIL_CHUNK) as f32
    }

    /// `mono`: the samples `new` was given; `near`: the frame whose chunk comes first (then the ones after it, then
    /// from the start). Each finished chunk goes to `chunk(first frame, frame-major bytes)`. True once all are done.
    pub fn step(
        &mut self,
        mono: &[f32],
        near: usize,
        more: &mut dyn FnMut() -> bool,
        chunk: &mut dyn FnMut(usize, &[u8]),
    ) -> bool {
        loop {
            if self.stats_next < self.frames {
                for _ in 0..STATS_PER_UNIT {
                    if self.stats_next >= self.frames {
                        break;
                    }
                    self.stats_frame(mono, self.stats_next);
                    self.stats_next += STATS_EVERY;
                }
            } else if self.levels.is_empty() {
                self.levels = levels(&self.hist);
            } else if let Some(c) = self.next_chunk(near) {
                self.make_chunk(mono, c);
                self.done[c] = true;
                self.chunks_done += 1;
                chunk(c * DETAIL_CHUNK, &self.out);
            } else {
                return true;
            }
            if !more() {
                return false;
            }
        }
    }

    fn next_chunk(&self, near: usize) -> Option<usize> {
        let from = (near / DETAIL_CHUNK).min(self.done.len().saturating_sub(1));
        (from..self.done.len())
            .chain(0..from)
            .find(|&c| !self.done[c])
    }

    /// Tier `k`'s band dB at frame `i` into `out` (bands it does not serve untouched).
    fn tier_db(&mut self, mono: &[f32], k: usize, i: usize, out: &mut [f32]) {
        let tier = &mut self.tiers[k];
        let n = tier.n;
        let centre = (i as f64 * self.sample_rate / DETAIL_RATE).round() as isize;
        let start = centre - (n / 2) as isize;
        for (j, f) in self.frame[..n].iter_mut().enumerate() {
            let s = start + j as isize;
            *f = if s >= 0 && (s as usize) < mono.len() {
                mono[s as usize] * tier.window[j]
            } else {
                0.0
            };
        }
        let spec = &mut self.spec[..n / 2 + 1];
        tier.fft.forward(&self.frame[..n], spec);
        for (p, c) in self.power.iter_mut().zip(spec.iter()) {
            *p = (c.re * c.re + c.im * c.im) / tier.gain;
        }
        for (b, filter) in tier.filters.iter().enumerate() {
            out[b] = match filter {
                Some((first, weights)) => {
                    let e: f32 = weights
                        .iter()
                        .zip(self.power.get(*first..n / 2 + 1).unwrap_or(&[]))
                        .map(|(w, p)| w * p)
                        .sum();
                    10.0 * (e + 1e-12).log10()
                }
                None if self.blend[b][k] > 0.0 => SILENT_DB,
                None => out[b],
            };
        }
    }

    fn stats_frame(&mut self, mono: &[f32], i: usize) {
        let mut mixed = vec![0f32; DETAIL_BINS];
        let mut one = vec![0f32; DETAIL_BINS];
        for k in 0..self.tiers.len() {
            self.tier_db(mono, k, i, &mut one);
            for b in 0..DETAIL_BINS {
                mixed[b] += self.blend[b][k] * one[b];
            }
        }
        for (b, &v) in mixed.iter().enumerate() {
            let h =
                (((v - HIST_LOW) / HIST_STEP) as isize).clamp(0, HIST_BINS as isize - 1) as usize;
            self.hist[b * HIST_BINS + h] += 1;
        }
    }

    fn make_chunk(&mut self, mono: &[f32], c: usize) {
        let first = c * DETAIL_CHUNK;
        let count = DETAIL_CHUNK.min(self.frames - first);
        let mut one = vec![0f32; DETAIL_BINS];
        for k in 0..self.tiers.len() {
            let every = self.tiers[k].every;
            // the spectra at the chunk's multiples of `every`, and one past its end to interpolate toward
            let spectra = count.div_ceil(every) + usize::from(every > 1);
            let mut rows = std::mem::take(&mut self.rows[k]);
            rows.clear();
            for j in 0..spectra {
                self.tier_db(mono, k, first + j * every, &mut one);
                rows.extend_from_slice(&one);
            }
            self.rows[k] = rows;
        }
        self.out.clear();
        for m in 0..count {
            self.db.fill(0.0);
            for (k, tier) in self.tiers.iter().enumerate() {
                let rows = &self.rows[k];
                let (j, f) = (m / tier.every, (m % tier.every) as f32 / tier.every as f32);
                for b in 0..DETAIL_BINS {
                    let w = self.blend[b][k];
                    if w > 0.0 {
                        let a = rows[j * DETAIL_BINS + b];
                        let v = if f > 0.0 {
                            a + (rows[(j + 1) * DETAIL_BINS + b] - a) * f
                        } else {
                            a
                        };
                        self.db[b] += w * v;
                    }
                }
            }
            let levels = &self.levels;
            self.out
                .extend(self.db.iter().zip(levels).map(|(&v, &(low, span))| {
                    (((v - low) / span).clamp(0.0, 1.0).powf(GAMMA) * 255.0) as u8
                }));
        }
    }
}

/// The `q` percentile of a histogram's values (the `k`-th smallest, k = floor((n - 1) q), as the timeline's).
fn hist_percentile(hist: &[u32], q: f64) -> f32 {
    let n: u64 = hist.iter().map(|&c| c as u64).sum();
    if n == 0 {
        return HIST_LOW;
    }
    let k = ((n - 1) as f64 * q) as u64;
    let mut seen = 0u64;
    for (h, &c) in hist.iter().enumerate() {
        seen += c as u64;
        if seen > k {
            return HIST_LOW + (h as f32 + 0.5) * HIST_STEP;
        }
    }
    HIST_LOW + HIST_BINS as f32 * HIST_STEP
}

/// Per band (low, span) as the timeline's: between its steady level and its peaks, a near-silent band not raised
/// above the song's loud level less QUIET_DB.
fn levels(hist: &[u32]) -> Vec<(f32, f32)> {
    let mut all = vec![0u32; HIST_BINS];
    for band in hist.as_chunks::<HIST_BINS>().0.iter() {
        for (a, &c) in all.iter_mut().zip(band) {
            *a += c;
        }
    }
    let top = hist_percentile(&all, TOP_PERCENTILE);
    hist.as_chunks::<HIST_BINS>()
        .0
        .iter()
        .map(|band| {
            let high = hist_percentile(band, TOP_PERCENTILE).max(top - QUIET_DB);
            let span = (high - hist_percentile(band, STEADY_PERCENTILE)).max(MIN_SPAN_DB);
            (high - span, span)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spectrogram::Spectrogram;

    /// [`DetailBuilder`] all at once.
    fn detail_spectrogram(mono: &[f32], sample_rate: u32) -> Spectrogram {
        let mut builder = DetailBuilder::new(mono.len(), sample_rate);
        let mut data = vec![0u8; builder.frames() * DETAIL_BINS];
        while !builder.step(mono, 0, &mut || true, &mut |first, chunk| {
            data[first * DETAIL_BINS..first * DETAIL_BINS + chunk.len()].copy_from_slice(chunk);
        }) {}
        Spectrogram {
            rate: DETAIL_RATE,
            bins: DETAIL_BINS,
            data,
        }
    }

    fn centre_hz(b: usize) -> f64 {
        let (lo, hi) = (mel(F_MIN), mel(F_MAX));
        hz(lo + (hi - lo) * (b + 1) as f64 / (DETAIL_BINS + 1) as f64)
    }

    fn noise(len: usize, seed: u32) -> Vec<f32> {
        let mut x = seed.max(1);
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x as f32 / u32::MAX as f32) * 2.0 - 1.0
            })
            .collect()
    }

    fn build(mono: &[f32], sr: u32, near: usize) -> Vec<u8> {
        let mut builder = DetailBuilder::new(mono.len(), sr);
        let mut data = vec![0u8; builder.frames() * DETAIL_BINS];
        let mut order = Vec::new();
        let mut steps = 0;
        loop {
            steps += 1;
            let before = builder.progress();
            let all = builder.step(mono, near, &mut || false, &mut |first, chunk| {
                order.push(first);
                data[first * DETAIL_BINS..first * DETAIL_BINS + chunk.len()].copy_from_slice(chunk);
            });
            if all {
                break;
            }
            assert!(builder.progress() >= before);
        }
        assert!(steps > 10);
        assert_eq!(order.len(), builder.frames().div_ceil(DETAIL_CHUNK));
        if near > 0 {
            assert_eq!(
                order[0],
                near / DETAIL_CHUNK * DETAIL_CHUNK,
                "the chunk near the playhead first"
            );
        }
        data
    }

    #[test]
    fn chunks_in_any_order_make_the_same_frames() {
        let sr = 22050;
        let mono: Vec<f32> = noise(sr as usize * 3, 7)
            .iter()
            .enumerate()
            .map(|(i, v)| v * ((i as f32 / 5000.0).sin().abs()))
            .collect();
        let from_start = build(&mono, sr, 0);
        let from_middle = build(&mono, sr, 500);
        assert_eq!(from_start, from_middle);
        assert_eq!(detail_spectrogram(&mono, sr).data, from_start);
    }

    #[test]
    fn a_tone_lights_its_band() {
        let sr = 44100u32;
        let tone = |f: f64| -> Vec<f32> {
            (0..sr as usize * 2)
                .map(|i| (2.0 * std::f64::consts::PI * f * i as f64 / sr as f64).sin() as f32)
                .collect()
        };
        // a steady tone saturates the bands around it (each scaled to its own level): the middle of that run, on the
        // log scale
        for (f, octaves) in [(110.0, 0.25), (1000.0, 0.1), (4000.0, 0.1), (9000.0, 0.1)] {
            let s = detail_spectrogram(&tone(f), sr);
            let (first, last) = saturated(&s.data[300 * s.bins..301 * s.bins]);
            let middle = (centre_hz(first) * centre_hz(last)).sqrt();
            assert!(
                (middle / f).log2().abs() < octaves,
                "{f} Hz: bands {first}..={last} around {middle} Hz"
            );
        }
    }

    /// The longest run of values near the highest (8-bit rounding): (first, last).
    fn saturated(values: &[u8]) -> (usize, usize) {
        let top = values.iter().max().unwrap().saturating_sub(15);
        let (mut best, mut run) = ((0, 0), None);
        for (i, &v) in values.iter().enumerate() {
            if v >= top {
                let start = *run.get_or_insert(i);
                if i - start >= best.1 - best.0 {
                    best = (start, i);
                }
            } else {
                run = None;
            }
        }
        best
    }

    /// A short burst of noise at 1.2 s lights the high bands at frame 360, within a frame.
    #[test]
    fn a_hit_stands_at_its_frame() {
        let sr = 44100usize;
        let mut mono = vec![0f32; sr * 3];
        let at = (1.2 * sr as f64) as usize;
        for (k, v) in noise(sr / 500, 3).iter().enumerate() {
            mono[at + k] = *v;
        }
        // a quiet bed: the bands have a steady level to scale from
        for (m, v) in mono.iter_mut().zip(noise(sr * 3, 9)) {
            *m += v * 1e-3;
        }
        let s = detail_spectrogram(&mono, sr as u32);
        let band = (0..DETAIL_BINS).find(|&b| centre_hz(b) > 6000.0).unwrap();
        let column: Vec<u8> = (330..390).map(|f| s.data[f * s.bins + band]).collect();
        let (first, last) = saturated(&column);
        let peak = 330.0 + (first + last) as f64 / 2.0;
        let want = (1.2 + 0.001) * DETAIL_RATE;
        assert!(
            (peak - want).abs() <= 1.0,
            "peak at frame {peak}, want {want}"
        );
    }

    #[test]
    fn bands_above_the_samples_stay_dark() {
        let sr = 22050u32;
        let s = detail_spectrogram(&noise(sr as usize * 2, 5), sr);
        let band = (0..DETAIL_BINS).find(|&b| centre_hz(b) > 11500.0).unwrap();
        assert!((0..s.data.len() / s.bins).all(|f| s.data[f * s.bins + band] == 0));
        let low = (0..DETAIL_BINS).find(|&b| centre_hz(b) > 1000.0).unwrap();
        assert!((0..s.data.len() / s.bins).any(|f| s.data[f * s.bins + low] > 100));
    }

    /// `cargo test -p bsr-timing --release detail_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn detail_speed() {
        let sr = 44100u32;
        let mono = noise(sr as usize * 197, 11);
        let clock = std::time::Instant::now();
        let s = detail_spectrogram(&mono, sr);
        let detail = clock.elapsed();
        let clock = std::time::Instant::now();
        let old = crate::spectrogram(&mono, sr);
        eprintln!(
            "197 s: detail {} frames x {} bins in {:?} ({} bytes); timeline's {} frames in {:?}",
            s.data.len() / s.bins,
            s.bins,
            detail,
            s.data.len(),
            old.data.len() / old.bins,
            clock.elapsed()
        );
    }
}
