//! BasicSpectrogramData.ProcessedSamples as a pure function of song time: the 64 bands every Spectrogram consumer reads
//! (`_SpectrogramData`); matched the game's raw samples to 1e-4 and its ProcessedSamples at freezes to ~0.01-0.02.
//!
//! - Samples: AudioSource.GetSpectrumData(float[64], 0, BlackmanHarris), FMOD's DSPFFT over the newest 128 mixer-output
//!   frames of channel 0 in the dry group head's history ring: periodic 4-term Blackman-Harris / W, im = 1e-8, unscaled
//!   radix-2 FFT, Samples[k] = min(1, 2.5·|X[k]|) for k < 63 (Samples[63] is never written: 0).
//! - The ring's write position advances in whole mixer blocks (512 frames at 44.1 kHz): the window ends at the block
//!   boundary AFTER the song time's mixer frame. Output frame f carries the clip at f·pitch / 44 100 s (pitch = the
//!   replay's timeScale). The block grid's phase (the session's start mod 512) is unknowable: block 0 at song time 0.
//! - ProcessSamples(Time.deltaTime) per band i: num = ln(Samples[i] + 1)·(i + 1); rising: num if the jump exceeds
//!   _instantChangeThreshold, else Lerp(p, num, dt·8); falling: Lerp(p, num, dt·4) (Mathf.Lerp clamps t). Awake seeds 0.
//! - Seek-pure: the smoothing replays from 0 over the last WARMUP_SECONDS of real time (the truncated history
//!   contributes <= e^-8), on the replay's recorded frames (dt = Δsong / pitch) where they cover the time, else a GRID_FPS
//!   grid. Each frame's targets are cached, so steady play costs about one FFT per new frame.
//!
//! A capture's freeze ([`Spectrogram::at_paused`]): the crossing frame sees the AudioSource already paused,
//! GetSpectrumData returns zeros and ProcessSamples decays once.

/// BasicSpectrogramData.kNumberOfSamples.
pub const NUM_SAMPLES: usize = 64;
/// FMOD's software mixer rate (AudioManager m_SampleRate): the rate the history ring holds the song at.
pub const OUTPUT_RATE: f32 = 44_100.0;
/// DSPFFT window = 2 × the requested sample count.
const WINDOW: usize = 128;
const WRITTEN_BINS: usize = WINDOW / 2 - 1;
const SPECTRUM_GAIN: f64 = 2.5;
const SPECTRUM_IM_BIAS: f64 = 1e-8;
/// m_RequestedDSPBufferSize.
const DSP_BUFFER_SIZE: f64 = 512.0;
const INSTANT_CHANGE_THRESHOLD: f32 = 0.1;
/// Real-time smoothing history replayed per evaluation.
const WARMUP_SECONDS: f32 = 2.0;
/// Frame cadence where no recorded frame timeline covers the time.
const GRID_FPS: f32 = 90.0;
/// Frames replayed per evaluation (and the per-frame cache's capacity).
const MAX_FRAMES: usize = 1024;

/// The song's channel 0 and the per-frame ProcessSamples targets.
pub struct Spectrogram {
    pcm: Vec<f32>,
    rate: f32,
    /// The mixer-rate decode is in: a streamed playback decode no longer replaces it.
    complete: bool,
    /// `pcm` is a whole decode, not streamed chunks.
    whole: bool,
    window: [f64; WINDOW],
    rev: [u16; WINDOW],
    cos: [f64; WINDOW / 2],
    sin: [f64; WINDOW / 2],
    /// Per ring slot: (timeline: 0 recorded frames / 1 grid, frame index, frame time bits) of the cached targets.
    tags: Vec<Option<(u8, i64, u32)>>,
    targets: Vec<f32>,
    /// The pitch the cache was filled with.
    pitch: f32,
    /// (song time, frame count, pause) of the last evaluation.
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
            // × 1/N folded in: DSPFFT feeds re[n] = x[n]·w[n]·(1/N)
            *w = (0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()) / n as f64;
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

    /// The song's channel 0 at `rate` Hz: the mixer-rate decode (`complete`), or a whole playback decode standing in for
    /// it; empty = no song.
    pub fn set_pcm(&mut self, pcm: Vec<f32>, rate: f32, complete: bool) {
        self.pcm = pcm;
        self.rate = rate;
        self.complete = complete;
        self.whole = true;
        self.invalidate();
    }

    /// Channel 0 of a streamed song's playback decode from sample `from` on (a restarted stream starts at 0 again);
    /// ignored once the mixer-rate decode is in.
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

    /// The song's channel 0 and its rate once a whole decode is in (for AudioLink); None while streamed chunks stand in.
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

    /// ProcessedSamples at song time `t` on the recorded frame times `frames` (ascending; the replay's), `pitch` = the
    /// replay's timeScale. Zeros (the Awake state) without samples.
    pub fn at(&mut self, t: f32, frames: &[f32], pitch: f32) -> &[f32; NUM_SAMPLES] {
        self.at_paused(t, frames, pitch, None)
    }

    /// [`Spectrogram::at`] with the song's AudioSource paused from song time `paused` on (frames at or past it read zero
    /// samples).
    pub fn at_paused(&mut self, t: f32, frames: &[f32], pitch: f32, paused: Option<f32>) -> &[f32; NUM_SAMPLES] {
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
        // (timeline, first frame, last frame, the time before the first)
        let covered = frames.len() > 1 && t >= frames[0] && t <= frames[frames.len() - 1];
        let (timeline, first, last, mut prev) = if covered {
            let last = frames.partition_point(|&x| x <= t) - 1;
            let mut first = last;
            while first > 0 && last - first + 1 < MAX_FRAMES && frames[first - 1] > t - warm {
                first -= 1;
            }
            let prev = if first > 0 { frames[first - 1] as f64 } else { frames[first] as f64 - grid as f64 };
            (0u8, first as i64, last as i64, prev)
        } else {
            let last = (t as f64 / grid as f64).floor() as i64;
            let first = last - ((MAX_FRAMES - 1) as i64).min((warm as f64 / grid as f64).ceil() as i64);
            (1u8, first, last, (first - 1) as f64 * grid as f64)
        };
        for k in first..=last {
            let ft = if timeline == 0 { frames[k as usize] } else { (k as f64 * grid as f64) as f32 };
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

    /// The ProcessSamples targets (num = ln(Samples[i] + 1)·(i + 1)) of the frame at song time `t` into ring `slot`.
    fn frame_targets(&mut self, t: f32, pitch: f32, slot: usize) {
        // the ring's write position: the end of the mixer block holding the song time's mixer frame, in clip seconds
        let write = ((t as f64 / pitch as f64) * OUTPUT_RATE as f64 / DSP_BUFFER_SIZE).ceil() * DSP_BUFFER_SIZE;
        let end_clip = write * pitch as f64 / OUTPUT_RATE as f64;
        let n = WINDOW;
        let rate = self.rate as f64;
        // clip samples per mixer-output frame; the oldest window frame (DSPFFT: pos -= windowsize)
        let step = pitch as f64 * rate / OUTPUT_RATE as f64;
        let first = end_clip * rate - n as f64 * step;
        let sample = |i: i64| if i >= 0 && (i as usize) < self.pcm.len() { self.pcm[i as usize] as f64 } else { 0.0 };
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
                    // (re + i·im) · e^(-i·2πk/N)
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
            let s = if i < WRITTEN_BINS { (re[i].hypot(im[i]) * SPECTRUM_GAIN).min(1.0) } else { 0.0 };
            *o = ((s + 1.0).ln() * (i + 1) as f64) as f32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_on_a_bin() {
        // a full-scale sine on bin 8 of the window at the mixer rate: Samples[8] = min(1, 2.5 · 0.35875 / 2) = 0.448
        let mut s = Spectrogram::new();
        let f = 8.0 * OUTPUT_RATE / WINDOW as f32;
        s.set_pcm((0..44_100 * 3).map(|i| (2.0 * std::f32::consts::PI * f * i as f32 / OUTPUT_RATE).sin()).collect(), OUTPUT_RATE, true);
        let mut targets = [0.0f32; NUM_SAMPLES];
        s.frame_targets(1.0, 1.0, 0);
        targets.copy_from_slice(&s.targets[..NUM_SAMPLES]);
        let sample8 = (targets[8] / 9.0).exp() - 1.0;
        assert!((sample8 - 0.448).abs() < 2e-3, "{sample8}");
        assert_eq!(targets[63], 0.0);
        // a far bin stays near 0 (Blackman-Harris side lobes)
        assert!((targets[30] / 31.0).exp() - 1.0 < 1e-3);
    }

    #[test]
    fn seek_pure_and_zero_without_samples() {
        let mut s = Spectrogram::new();
        let frames: Vec<f32> = (0..2000).map(|i| i as f32 / 72.0).collect();
        assert!(s.at(5.0, &frames, 1.0).iter().all(|&v| v == 0.0));
        s.set_pcm((0..44_100 * 30).map(|i| ((i as f32 * 0.37).sin() * (i as f32 * 0.0011).cos()) * 0.8).collect(), OUTPUT_RATE, true);
        let a = *s.at(10.0, &frames, 1.0);
        // continuous play up to 10 s, then the same time: the same bands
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
