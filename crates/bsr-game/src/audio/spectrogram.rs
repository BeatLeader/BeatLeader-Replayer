//! BasicSpectrogramData.ProcessedSamples as a function of song time

/// BasicSpectrogramData.kNumberOfSamples.
pub const NUM_SAMPLES: usize = 64;
/// FMOD's software mixer rate (AudioManager m_SampleRate)
pub(crate) const OUTPUT_RATE: f32 = 44_100.0;
const WINDOW: usize = 128;
const WRITTEN_BINS: usize = WINDOW / 2 - 1;
const SPECTRUM_GAIN: f64 = 2.5;
const SPECTRUM_IM_BIAS: f64 = 1e-8;
const DSP_BUFFER_SIZE: f64 = 512.0;
const INSTANT_CHANGE_THRESHOLD: f32 = 0.1;
const WARMUP_SECONDS: f32 = 2.0;
const GRID_FPS: f32 = 90.0;
const MAX_FRAMES: usize = 1024;

pub struct Spectrogram {
    pcm: Vec<f32>,
    rate: f32,
    complete: bool,
    whole: bool,
    window: [f64; WINDOW],
    rev: [u16; WINDOW],
    cos: [f64; WINDOW / 2],
    sin: [f64; WINDOW / 2],
    tags: Vec<Option<(u8, i64, u32)>>,
    targets: Vec<f32>,
    pitch: f32,
    last: Option<(u32, usize, Option<u32>)>,
    out: [f32; NUM_SAMPLES],
}

impl Default for Spectrogram {
    fn default() -> Spectrogram {
        Spectrogram::new()
    }
}

impl Spectrogram {
    pub fn new() -> Spectrogram {
        let n = WINDOW;
        let mut window = [0.0; WINDOW];
        for (i, w) in window.iter_mut().enumerate() {
            let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            *w = (0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos()
                - 0.01168 * (3.0 * a).cos())
                / n as f64;
        }
        let bits = n.trailing_zeros();
        let mut rev = [0u16; WINDOW];
        for (i, r) in rev.iter_mut().enumerate() {
            *r = ((i as u32).reverse_bits() >> (32 - bits)) as u16;
        }
        let (mut cos, mut sin) = ([0.0; WINDOW / 2], [0.0; WINDOW / 2]);
        for k in 0..n / 2 {
            let a = 2.0 * std::f64::consts::PI * k as f64 / n as f64;
            cos[k] = a.cos();
            sin[k] = a.sin();
        }
        Spectrogram {
            pcm: Vec::new(),
            rate: 0.0,
            complete: false,
            whole: false,
            window,
            rev,
            cos,
            sin,
            tags: vec![None; MAX_FRAMES],
            targets: vec![0.0; MAX_FRAMES * NUM_SAMPLES],
            pitch: f32::NAN,
            last: None,
            out: [0.0; NUM_SAMPLES],
        }
    }

    pub fn set_pcm(&mut self, pcm: Vec<f32>, rate: f32, complete: bool) {
        self.pcm = pcm;
        self.rate = rate;
        self.complete = complete;
        self.whole = true;
        self.invalidate();
    }

    pub fn append_pcm(&mut self, chunk: &[f32], rate: f32, from: usize) {
        if self.complete {
            return;
        }
        if rate != self.rate {
            self.pcm.clear();
            self.rate = rate;
        }
        self.pcm.resize(from, 0.0);
        self.pcm.extend_from_slice(chunk);
        self.whole = false;
        self.invalidate();
    }

    pub fn has_pcm(&self) -> bool {
        !self.pcm.is_empty() && self.rate > 0.0
    }

    /// The song's channel 0 and its rate once a whole decode is in (for AudioLink)
    pub fn whole_pcm(&self) -> Option<(&[f32], f32)> {
        (self.has_pcm() && self.whole).then_some((&self.pcm, self.rate))
    }

    pub fn bands(&self) -> &[f32; NUM_SAMPLES] {
        &self.out
    }

    fn invalidate(&mut self) {
        self.tags.iter_mut().for_each(|t| *t = None);
        self.last = None;
        self.out = [0.0; NUM_SAMPLES];
    }

    /// ProcessedSamples at `t` on the recorded frame times `frames`
    pub fn at(&mut self, t: f32, frames: &[f32], pitch: f32) -> &[f32; NUM_SAMPLES] {
        self.at_paused(t, frames, pitch, None)
    }

    /// [`Spectrogram::at`] with the song's AudioSource paused from song time `paused` on
    pub fn at_paused(
        &mut self,
        t: f32,
        frames: &[f32],
        pitch: f32,
        paused: Option<f32>,
    ) -> &[f32; NUM_SAMPLES] {
        if pitch.to_bits() != self.pitch.to_bits() {
            self.pitch = pitch;
            self.invalidate();
        }
        let key = (t.to_bits(), frames.len(), paused.map(f32::to_bits));
        if self.last == Some(key) {
            return &self.out;
        }
        self.last = Some(key);
        self.out = [0.0; NUM_SAMPLES];
        if !self.has_pcm() {
            return &self.out;
        }
        let warm = WARMUP_SECONDS * pitch;
        let grid = pitch / GRID_FPS;
        let covered = frames.len() > 1 && t >= frames[0] && t <= frames[frames.len() - 1];
        let (timeline, first, last, mut prev) = if covered {
            let last = frames.partition_point(|&x| x <= t) - 1;
            let mut first = last;
            while first > 0 && last - first + 1 < MAX_FRAMES && frames[first - 1] > t - warm {
                first -= 1;
            }
            let prev = if first > 0 {
                frames[first - 1] as f64
            } else {
                frames[first] as f64 - grid as f64
            };
            (0u8, first as i64, last as i64, prev)
        } else {
            let last = (t as f64 / grid as f64).floor() as i64;
            let first =
                last - ((MAX_FRAMES - 1) as i64).min((warm as f64 / grid as f64).ceil() as i64);
            (1u8, first, last, (first - 1) as f64 * grid as f64)
        };
        for k in first..=last {
            let ft = if timeline == 0 {
                frames[k as usize]
            } else {
                (k as f64 * grid as f64) as f32
            };
            // Time.deltaTime (real seconds)
            let dt = ((ft as f64 - prev) / pitch as f64).max(0.0);
            prev = ft as f64;
            let slot = k.rem_euclid(MAX_FRAMES as i64) as usize;
            let tag = Some((timeline, k, ft.to_bits()));
            if paused.is_some_and(|p| ft >= p) {
                self.targets[slot * NUM_SAMPLES..(slot + 1) * NUM_SAMPLES].fill(0.0);
                self.tags[slot] = None;
            } else if self.tags[slot] != tag {
                self.frame_targets(ft, pitch, slot);
                self.tags[slot] = tag;
            }
            // ProcessSamples (Mathf.Lerp clamps its t)
            let (a8, a4) = ((dt * 8.0).min(1.0), (dt * 4.0).min(1.0));
            let vals = &self.targets[slot * NUM_SAMPLES..(slot + 1) * NUM_SAMPLES];
            for (o, &num) in self.out.iter_mut().zip(vals) {
                let cur = *o;
                *o = if cur < num {
                    if num - cur > INSTANT_CHANGE_THRESHOLD {
                        num
                    } else {
                        (cur as f64 + (num as f64 - cur as f64) * a8) as f32
                    }
                } else {
                    (cur as f64 + (num as f64 - cur as f64) * a4) as f32
                };
            }
        }
        &self.out
    }

    fn frame_targets(&mut self, t: f32, pitch: f32, slot: usize) {
        let write = ((t as f64 / pitch as f64) * OUTPUT_RATE as f64 / DSP_BUFFER_SIZE).ceil()
            * DSP_BUFFER_SIZE;
        let end_clip = write * pitch as f64 / OUTPUT_RATE as f64;
        let n = WINDOW;
        let rate = self.rate as f64;
        let step = pitch as f64 * rate / OUTPUT_RATE as f64;
        let first = end_clip * rate - n as f64 * step;
        let sample = |i: i64| {
            if i >= 0 && (i as usize) < self.pcm.len() {
                self.pcm[i as usize] as f64
            } else {
                0.0
            }
        };
        let mut input = [0.0f64; WINDOW];
        for (j, x) in input.iter_mut().enumerate() {
            let pos = first + j as f64 * step;
            let i0 = pos.floor();
            let f = pos - i0;
            let (a, b) = (sample(i0 as i64), sample(i0 as i64 + 1));
            *x = (a + (b - a) * f) * self.window[j];
        }
        let (mut re, mut im) = ([0.0f64; WINDOW], [SPECTRUM_IM_BIAS; WINDOW]);
        for i in 0..n {
            re[i] = input[self.rev[i] as usize];
        }
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let tstep = n / size;
            for s in (0..n).step_by(size) {
                for j in 0..half {
                    let (c, sn) = (self.cos[j * tstep], self.sin[j * tstep]);
                    let o = s + j + half;
                    let tr = re[o] * c + im[o] * sn;
                    let ti = im[o] * c - re[o] * sn;
                    re[o] = re[s + j] - tr;
                    im[o] = im[s + j] - ti;
                    re[s + j] += tr;
                    im[s + j] += ti;
                }
            }
            size *= 2;
        }
        let out = &mut self.targets[slot * NUM_SAMPLES..(slot + 1) * NUM_SAMPLES];
        for (i, o) in out.iter_mut().enumerate() {
            let s = if i < WRITTEN_BINS {
                (re[i].hypot(im[i]) * SPECTRUM_GAIN).min(1.0)
            } else {
                0.0
            };
            *o = ((s + 1.0).ln() * (i + 1) as f64) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_on_a_bin() {
        let mut s = Spectrogram::new();
        let f = 8.0 * OUTPUT_RATE / WINDOW as f32;
        s.set_pcm(
            (0..44_100 * 3)
                .map(|i| (2.0 * std::f32::consts::PI * f * i as f32 / OUTPUT_RATE).sin())
                .collect(),
            OUTPUT_RATE,
            true,
        );
        let mut targets = [0.0f32; NUM_SAMPLES];
        s.frame_targets(1.0, 1.0, 0);
        targets.copy_from_slice(&s.targets[..NUM_SAMPLES]);
        let sample8 = (targets[8] / 9.0).exp() - 1.0;
        assert!((sample8 - 0.448).abs() < 2e-3, "{sample8}");
        assert_eq!(targets[63], 0.0);
        assert!((targets[30] / 31.0).exp() - 1.0 < 1e-3);
    }

    #[test]
    fn seek_pure_and_zero_without_samples() {
        let mut s = Spectrogram::new();
        let frames: Vec<f32> = (0..2000).map(|i| i as f32 / 72.0).collect();
        assert!(s.at(5.0, &frames, 1.0).iter().all(|&v| v == 0.0));
        s.set_pcm(
            (0..44_100 * 30)
                .map(|i| ((i as f32 * 0.37).sin() * (i as f32 * 0.0011).cos()) * 0.8)
                .collect(),
            OUTPUT_RATE,
            true,
        );
        let a = *s.at(10.0, &frames, 1.0);
        for k in 0..=720 {
            s.at(k as f32 / 72.0, &frames, 1.0);
        }
        let b = *s.at(10.0, &frames, 1.0);
        assert_eq!(a, b);
        let mut fresh = Spectrogram::new();
        fresh.set_pcm(s.pcm.clone(), OUTPUT_RATE, true);
        assert_eq!(*fresh.at(10.0, &frames, 1.0), a);
        assert!(a.iter().any(|&v| v > 0.0));
    }
}
