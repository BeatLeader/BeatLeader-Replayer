//! AudioLink's global `_AudioTexture` (128 x 64 float RGBA): the audio analysis the AudioLink mod computes every frame.
//!
//! Sources (both MIT): the Beat Saber mod Aeroluna/BSAudioLink v1.1.1 (commit 0b127ea4, the installed
//! `AudioLink 1.1.1+1.44.1`), which runs upstream llealloo/vrc-udon-audio-link 3.1.2 (commit 5bd23af5; AudioLink.cs equal
//! to upstream's but for the listener lookup).
//!
//! A fresh component (the C# field defaults) reads the song's AudioSource; the CustomRenderTexture's update zones run
//! AudioLink.shader's passes in order (waveform, DFT, 4-band, VU, filtered bands + chronotensity, filtered VU; ColorChord
//! and the autocorrelator are not ported), each reading this frame's earlier zones and its own pixels' previous values.
//!
//! Seek-pure: the state is a function of the song and the frame times. The DFT is linear in the gained waveform, so each
//! frame's band sums are cached from the raw samples and only the cheap recursion replays from a checkpoint; frames whose
//! gained waveform clamps at +-2 take the exact DFT. The menu's history before the level is unknowable: the level starts
//! from the init state.
//!
//! A capture's freeze (`paused`): the crossing frame reads the paused source (zeros) with its full delta, then each
//! frozen frame zeros at delta 0 (Time.timeScale 0): the DFT and the 4-band head decay, the rest holds.

use std::collections::VecDeque;

pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 64;

// AudioLink.cginc
const SAMPHIST: usize = 3069;
const EXPBINS: f32 = 24.0;
const EXPOCT: f32 = 10.0;
const ETOTALBINS: usize = 240;
const SPS: f32 = 48000.0;
const FREQFLOOR: f32 = 0.123;
const FREQCEILING: f32 = 1.0;
const BOTTOM_FREQUENCY: f32 = 13.75;
const BASE_AMPLITUDE: f32 = 2.5;
const DELAY_COEFFICIENT_MIN: f32 = 0.3;
const DELAY_COEFFICIENT_MAX: f32 = 0.9;
const DFT_Q: f32 = 4.0;
const TREBLE_CORRECTION: f32 = 5.0;
const TARGET_RATE: f32 = 90.0;
#[rustfmt::skip]
const LUT: [f32; 240] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.001, 0.002, 0.003, 0.004, 0.005, 0.006,
    0.008, 0.01, 0.012, 0.014, 0.017, 0.02, 0.022, 0.025, 0.029, 0.032, 0.036,
    0.04, 0.044, 0.048, 0.053, 0.057, 0.062, 0.067, 0.072, 0.078, 0.083, 0.089,
    0.095, 0.101, 0.107, 0.114, 0.121, 0.128, 0.135, 0.142, 0.149, 0.157, 0.164,
    0.172, 0.18, 0.188, 0.196, 0.205, 0.213, 0.222, 0.23, 0.239, 0.248, 0.257,
    0.266, 0.276, 0.285, 0.294, 0.304, 0.313, 0.323, 0.333, 0.342, 0.352, 0.362,
    0.372, 0.381, 0.391, 0.401, 0.411, 0.421, 0.431, 0.441, 0.451, 0.46, 0.47,
    0.48, 0.49, 0.499, 0.509, 0.519, 0.528, 0.538, 0.547, 0.556, 0.565, 0.575,
    0.584, 0.593, 0.601, 0.61, 0.619, 0.627, 0.636, 0.644, 0.652, 0.66, 0.668,
    0.676, 0.684, 0.691, 0.699, 0.706, 0.713, 0.72, 0.727, 0.734, 0.741, 0.747,
    0.754, 0.76, 0.766, 0.772, 0.778, 0.784, 0.79, 0.795, 0.801, 0.806, 0.811,
    0.816, 0.821, 0.826, 0.831, 0.835, 0.84, 0.844, 0.848, 0.853, 0.857, 0.861,
    0.864, 0.868, 0.872, 0.875, 0.879, 0.882, 0.885, 0.888, 0.891, 0.894, 0.897,
    0.899, 0.902, 0.904, 0.906, 0.909, 0.911, 0.913, 0.914, 0.916, 0.918, 0.919,
    0.921, 0.922, 0.924, 0.925, 0.926, 0.927, 0.928, 0.928, 0.929, 0.929, 0.93,
    0.93, 0.93, 0.931, 0.931, 0.93, 0.93, 0.93, 0.93, 0.929, 0.929, 0.928, 0.927,
    0.926, 0.925, 0.924, 0.923, 0.922, 0.92, 0.919, 0.917, 0.915, 0.913, 0.911,
    0.909, 0.907, 0.905, 0.903, 0.9,
];
// AudioLink.shader
const LOG_ATTENUATION: f32 = 0.68;
const CONTRAST_SLOPE: f32 = 0.63;
const CONTRAST_OFFSET: f32 = 0.62;
const WAVE_IN_CLAMP: f32 = 2.0;
// AudioLink.cs field defaults
const GAIN: f32 = 1.0;
const BASS: f32 = 1.0;
const TREBLE: f32 = 1.0;
const CROSSOVER: [f32; 4] = [0.0, 0.25, 0.5, 0.75];
const THRESHOLD: [f32; 4] = [0.45; 4];
const FADE_LENGTH: f32 = 0.25;
const FADE_EXP_FALLOFF: f32 = 0.75;
const AUTOGAIN_DERATE: f32 = 0.1;
/// The DFT's IIR keep factor (magFilt = lerp(mag, last, this)).
const DFT_KEEP: f32 = DELAY_COEFFICIENT_MIN + (DELAY_COEFFICIENT_MAX - DELAY_COEFFICIENT_MIN) * FADE_LENGTH;
/// GetOutputData's sample count per channel (4 x 1023).
const SAMPLES: usize = 4092;
/// The DFT reads waveform frames 0 .. SAMPHIST / 2.
const DFT_FRAMES: usize = SAMPHIST / 2;
/// The AudioSource's play position advances in whole mixer blocks (as in spectrogram.rs).
const DSP_BUFFER_SIZE: f64 = 512.0;
/// FMOD's mixer rate: GetOutputData returns the source's output at it.
const MIXER_RATE: f64 = 44_100.0;
/// Checkpoints of the recursion every this many frames.
pub const CHECKPOINT: usize = 64;
/// Frames the DFT rows' per-note IIR (x 0.45 per frame) runs over before a frame (0.45^13: 3e-5 of the oldest).
const DFT_WARMUP: usize = 12;
/// The frames whose full DFT (every note's magnitude and phase) is kept for the DFT rows.
pub const RECENT: usize = DFT_WARMUP + 4;
/// A window missing at most this many frames is completed outside the caller's budget (consecutive play needs one to
/// three, a 0.3 s stall ~40 at 120 Hz).
pub const CATCH_UP_FREE: usize = 48;
/// A seek's recent window, computed before the prefix: the slowest recursions converge within it (the filtered bands'
/// x 0.55 per second: 0.8 %; the autogain's x 0.995 per frame at 72 Hz: 6 %; the history spans 1.4 s).
const WINDOW_SECONDS: f32 = 8.0;

/// One DFT note's fixed terms.
#[derive(Clone, Copy, Debug)]
struct Note {
    /// The first waveform frame with a nonzero window (its table runs from here to DFT_FRAMES).
    first: usize,
    /// Offset of the note's table in `wsin` / `wcos`.
    off: usize,
    /// 1 / totalWindow x BASE_AMPLITUDE x GAIN x (lut x TREBLE_CORRECTION + 1).
    scale: f32,
    /// (1 - f) bass + f treble.
    eq: f32,
}

/// What the recursion needs from one frame's samples, linear in the gain: per band the band's mean of DFT magnitude x
/// scale x eq, and the 1024-frame VU sums.
#[derive(Clone, Copy, Debug, Default)]
struct FrameRaw {
    band: [f32; 4],
    peak: [f32; 2],
    sq: [f32; 2],
    /// max |x| over the DFT's frames and max |w| over the VU's (the clamp test).
    absmax: f32,
}

/// The texture state the next frame reads (pixel coordinates (x, y)).
#[derive(Clone, Debug)]
struct State {
    /// The 4-band rows: the head x = 0 and the history.
    bands: [[f32; WIDTH]; 4],
    /// The DFT's filtered magnitudes, as per-band sums.
    band_filt: [f32; 4],
    /// (4, 23).x: the history roll's fractional accumulator.
    timing: f32,
    /// (11, 22).
    autogain: [f32; 2],
    /// (9, 22) / (10, 22): the VU markers' values and times.
    marker: [f32; 4],
    marker_time: [f32; 4],
    /// (8, 22).
    rms_peak: [f32; 4],
    /// Rows 28-31 x 0..15.
    filtered: [[f32; 16]; 4],
    /// Rows 28-31 x 16..23, as the packed uint.
    chrono: [[u32; 8]; 4],
    /// Rows 28-31 x 24..27 (y 0 intensity, 1 marker, 2 marker values, 3 timers).
    fvu: [[f32; 4]; 4],
    /// Rows 28-31 x 29 (the beat detection prototype).
    beat: [[f32; 4]; 4],
    /// (1, 22): frames since the level.
    frames: f32,
    /// The gain the last frame's waveform took: 1 / (the autogain before it + derate).
    gain: f32,
}

impl State {
    fn init() -> State {
        // CustomRenderTexture initialization: (0, 0, 0, 1) everywhere
        State {
            bands: [[0.0; WIDTH]; 4],
            band_filt: [0.0; 4],
            timing: 0.0,
            autogain: [0.0, 0.0],
            marker: [0.0; 4],
            marker_time: [0.0; 4],
            rms_peak: [0.0; 4],
            filtered: [[0.0; 16]; 4],
            chrono: [[1 << 30; 8]; 4],
            fvu: [[0.0; 4]; 4],
            beat: [[0.0, 0.0, 0.0, 1.0]; 4],
            frames: 0.0,
            gain: 1.0 / AUTOGAIN_DERATE,
        }
    }
}

/// The song's samples: both channels at `rate` Hz (44 100 in the game; another rate is resampled linearly), a mono song's
/// channel 0 twice. One [`AudioLink`] must be given the same samples on every call.
#[derive(Clone, Copy, Debug)]
pub struct Pcm<'a> {
    pub left: &'a [f32],
    pub right: &'a [f32],
    pub rate: f32,
}

/// The last evaluation's recursion state, continued by the next one at a later frame.
#[derive(Clone, Debug)]
struct Eval {
    exact: bool,
    /// The first frame stepped from the initial state (exact: 0; else the recent window's start).
    origin: usize,
    /// The frames before this one are stepped.
    f: usize,
    state: State,
    /// (frame, gain) of the last frames stepped, oldest first.
    gains: VecDeque<(usize, f32)>,
}

/// The analysis of one song over one frame timeline.
pub struct AudioLink {
    notes: Vec<Note>,
    /// Per note over its window (Note::first .. DFT_FRAMES): window x sin / cos of the DFT's phase
    /// (-phaseDelta x SAMPHIST / 2 + idx x phaseDelta).
    wsin: Vec<f32>,
    wcos: Vec<f32>,
    /// None outside the 4-band range.
    band_of: Vec<Option<u8>>,
    band_count: [f32; 4],
    times: Vec<f32>,
    raw: Vec<Option<FrameRaw>>,
    /// Frames 0 .. `prefix` are all computed (the exact recursion's reach); `cursor` is the state after them.
    prefix: usize,
    cursor: State,
    /// The state after frame k x CHECKPOINT - 1 (index k; [0] = before frame 0).
    checkpoints: Vec<State>,
    /// GetOutputData's order: true when the newest sample is the array's last.
    pub newest_last: bool,
    /// Recent frames' full DFTs (every note's magnitude before scale and gain, its phase), by the window's first mixer
    /// frame, oldest first.
    recent: VecDeque<(i64, Vec<[f32; 2]>)>,
    eval: Option<Eval>,
    /// Full DFTs computed (diagnostics).
    pub dfts: u64,
}

/// A mono sample of the song at mixer frame `i` (0 outside).
#[inline]
fn at(v: &[f32], i: i64) -> f32 {
    if i >= 0 && (i as usize) < v.len() {
        v[i as usize]
    } else {
        0.0
    }
}

/// The dot products of `x` with the sine and cosine tables: four partial sums each (lane j sums the elements j mod 4,
/// mul then add, never fused), the same natively and in wasm simd128.
#[inline]
fn dot2(ws: &[f32], wc: &[f32], x: &[f32]) -> (f32, f32) {
    #[cfg(target_arch = "wasm32")]
    {
        // SAFETY: simd128 is part of every engine that runs this module's WebGPU (the module validates only there)
        unsafe { dot2_simd(ws, wc, x) }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        dot2_scalar(ws, wc, x)
    }
}

#[cfg(target_arch = "wasm32")]
#[target_feature(enable = "simd128")]
unsafe fn dot2_simd(ws: &[f32], wc: &[f32], x: &[f32]) -> (f32, f32) {
    use core::arch::wasm32::*;
    let n = x.len().min(ws.len()).min(wc.len());
    let (mut re, mut im) = (f32x4_splat(0.0), f32x4_splat(0.0));
    let mut j = 0;
    while j + 4 <= n {
        // SAFETY: j + 4 <= n, each slice holds at least n floats (unaligned loads are allowed)
        let v = v128_load(x.as_ptr().add(j) as *const v128);
        re = f32x4_add(re, f32x4_mul(v128_load(ws.as_ptr().add(j) as *const v128), v));
        im = f32x4_add(im, f32x4_mul(v128_load(wc.as_ptr().add(j) as *const v128), v));
        j += 4;
    }
    let mut r = [f32x4_extract_lane::<0>(re), f32x4_extract_lane::<1>(re), f32x4_extract_lane::<2>(re), f32x4_extract_lane::<3>(re)];
    let mut m = [f32x4_extract_lane::<0>(im), f32x4_extract_lane::<1>(im), f32x4_extract_lane::<2>(im), f32x4_extract_lane::<3>(im)];
    for k in j..n {
        r[0] += ws[k] * x[k];
        m[0] += wc[k] * x[k];
    }
    ((r[0] + r[1]) + (r[2] + r[3]), (m[0] + m[1]) + (m[2] + m[3]))
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn dot2_scalar(ws: &[f32], wc: &[f32], x: &[f32]) -> (f32, f32) {
    let n = x.len().min(ws.len()).min(wc.len());
    let (ws, wc, x) = (&ws[..n], &wc[..n], &x[..n]);
    let (mut re, mut im) = ([0.0f32; 4], [0.0f32; 4]);
    for ((s, c), v) in ws.chunks_exact(4).zip(wc.chunks_exact(4)).zip(x.chunks_exact(4)) {
        for j in 0..4 {
            re[j] += s[j] * v[j];
            im[j] += c[j] * v[j];
        }
    }
    let tail = n - n % 4;
    for j in tail..n {
        re[0] += ws[j] * x[j];
        im[0] += wc[j] * x[j];
    }
    ((re[0] + re[1]) + (re[2] + re[3]), (im[0] + im[1]) + (im[2] + im[3]))
}

impl Default for AudioLink {
    fn default() -> AudioLink {
        AudioLink::new()
    }
}

impl AudioLink {
    pub fn new() -> AudioLink {
        let mut notes = Vec::with_capacity(2 * WIDTH);
        let total = ETOTALBINS as f32;
        let mut band_of = vec![None; 2 * WIDTH];
        let mut band_count = [0.0f32; 4];
        let remap = |x: f32| (x * (FREQCEILING * total - FREQFLOOR * total) + FREQFLOOR * total) as u32;
        for b in 0..4 {
            let start = remap(CROSSOVER[b]);
            let end = if b != 3 { remap(CROSSOVER[b + 1]) } else { (FREQCEILING * total) as u32 };
            for i in start..end {
                band_of[i as usize] = Some(b as u8);
            }
            band_count[b] = (end - start) as f32;
        }
        let (mut wsin, mut wcos) = (Vec::new(), Vec::new());
        for note in 0..2 * WIDTH {
            let pd = (2.0f32).powf(note as f32 / EXPBINS);
            let pd = ((pd * BOTTOM_FREQUENCY) / SPS) * std::f32::consts::TAU * 2.0;
            let h = DFT_Q / (pd / std::f32::consts::TAU);
            let mut total_window = 0.0f32;
            let mut first = DFT_FRAMES;
            for idx in 0..DFT_FRAMES {
                let w = (h - (idx as f32 - (DFT_FRAMES as f32 - h)).abs()).max(0.0);
                if w > 0.0 && first == DFT_FRAMES {
                    first = idx;
                }
                total_window += w;
            }
            // the table in double before the f32 store
            let off = wsin.len();
            let base = DFT_FRAMES as f64 - h as f64;
            for idx in first..DFT_FRAMES {
                let win = (h as f64 - (idx as f64 - base).abs()).max(0.0);
                let (s, c) = (-(pd as f64) * SAMPHIST as f64 / 2.0 + idx as f64 * pd as f64).sin_cos();
                wsin.push((s * win) as f32);
                wcos.push((c * win) as f32);
            }
            let f = note as f32 / (EXPOCT * EXPBINS);
            let scale = BASE_AMPLITUDE * GAIN * (LUT[note.min(239)] * TREBLE_CORRECTION + 1.0) / total_window;
            notes.push(Note { first, off, scale, eq: (1.0 - f) * BASS + f * TREBLE });
        }
        AudioLink {
            notes,
            wsin,
            wcos,
            band_of,
            band_count,
            times: Vec::new(),
            raw: Vec::new(),
            prefix: 0,
            cursor: State::init(),
            checkpoints: vec![State::init()],
            newest_last: true,
            recent: VecDeque::with_capacity(RECENT + 1),
            eval: None,
            dfts: 0,
        }
    }

    /// The frame timeline the analysis steps on (song times, ascending). A new timeline drops what was computed for
    /// another.
    pub fn set_frames(&mut self, times: &[f32]) {
        let keep = self.times.iter().zip(times).take_while(|(a, b)| a == b).count();
        self.times = times.to_vec();
        self.raw.truncate(keep);
        self.raw.resize(times.len(), None);
        if self.prefix > keep {
            // back to the checkpoint at or before what is kept
            let k = keep / CHECKPOINT;
            self.checkpoints.truncate(k + 1);
            self.prefix = k * CHECKPOINT;
            self.cursor = self.checkpoints[k].clone();
        }
        if self.eval.as_ref().is_some_and(|e| e.f > keep) {
            self.eval = None;
        }
    }

    /// Whether song time `t` is covered exactly (every frame up to it computed), or only by its recent window.
    pub fn exact_at(&self, t: f32) -> bool {
        self.prefix >= self.times.partition_point(|&f| f <= t)
    }

    pub fn frame_count(&self) -> usize {
        self.times.len()
    }

    /// Frames 0 .. this are computed (the exact recursion's reach).
    pub fn prefix(&self) -> usize {
        self.prefix
    }

    /// Frames whose raw terms are computed.
    pub fn computed(&self) -> usize {
        self.raw.iter().filter(|r| r.is_some()).count()
    }

    /// What the analysis holds (bytes).
    pub fn heap_bytes(&self) -> usize {
        (self.wsin.capacity() + self.wcos.capacity()) * 4
            + self.raw.capacity() * std::mem::size_of::<Option<FrameRaw>>()
            + self.times.capacity() * 4
            + (self.checkpoints.capacity() + 2) * std::mem::size_of::<State>()
            + self.recent.iter().map(|(_, v)| v.capacity() * 8 + 16).sum::<usize>()
    }

    /// The first mixer frame of the 4092-sample window of frame time `t`: it ends at the mixer block after the song
    /// time's frame (the AudioSource's play position runs ahead in whole blocks; block 0 at song time 0).
    fn window(&self, t: f32) -> i64 {
        let f = (t as f64 * MIXER_RATE).max(0.0);
        let end = ((f / DSP_BUFFER_SIZE).floor() + 1.0) * DSP_BUFFER_SIZE;
        end as i64 - SAMPLES as i64
    }

    /// The raw (ungained) waveform of frame time `t`: x (24 k mono), w (24 k left - right), per waveform frame in
    /// AudioLink's order (frame 0 = the array's first sample pair); `y` (48 k mono) when asked for.
    fn waveform(&self, pcm: Pcm, t: f32, x: &mut [f32; SAMPLES / 2], w: &mut [f32; SAMPLES / 2], y: Option<&mut [f32; SAMPLES]>) {
        let start = self.window(t);
        let (l, r) = (pcm.left, pcm.right);
        let idx = |k: usize| if self.newest_last { start + k as i64 } else { start + (SAMPLES - 1 - k) as i64 };
        // another rate than the mixer's: resampled linearly (the mixer's resampling)
        let ratio = pcm.rate as f64 / MIXER_RATE;
        let at = |v: &[f32], f: i64| -> f32 {
            if ratio == 1.0 {
                return at(v, f);
            }
            let p = f as f64 * ratio;
            let i = p.floor() as i64;
            let k = (p - i as f64) as f32;
            at(v, i) + (at(v, i + 1) - at(v, i)) * k
        };
        for i in 0..SAMPLES / 2 {
            let (a, b) = (idx(2 * i), idx(2 * i + 1));
            let (la, ra, lb, rb) = (at(l, a), at(r, a), at(l, b), at(r, b));
            x[i] = (la + ra + lb + rb) / 4.0;
            w[i] = (la - ra + lb - rb) / 4.0;
        }
        if let Some(y) = y {
            for (k, v) in y.iter_mut().enumerate() {
                let a = idx(k);
                *v = (at(l, a) + at(r, a)) / 2.0;
            }
        }
    }

    /// One note's DFT magnitude (before the scale) and phase over waveform frames `x`.
    #[inline]
    fn dft(&self, note: usize, x: &[f32]) -> (f32, f32) {
        let n = &self.notes[note];
        let len = DFT_FRAMES - n.first;
        let (re, im) = dot2(&self.wsin[n.off..n.off + len], &self.wcos[n.off..n.off + len], &x[n.first..DFT_FRAMES]);
        // amplitude = (sin sum, cos sum); magPhase = atan2(amplitude.y, amplitude.x)
        ((re * re + im * im).sqrt(), im.atan2(re))
    }

    /// The DFT band sums, the VU peaks and sums of squares of waveform frames `x`, `w`; with `notes` every note's
    /// magnitude and phase too.
    #[allow(clippy::type_complexity)]
    fn analyze(&self, x: &[f32; SAMPLES / 2], w: &[f32; SAMPLES / 2], notes: bool) -> ([f32; 4], [f32; 2], [f32; 2], Vec<[f32; 2]>) {
        let mut band = [0.0f32; 4];
        let mut all = if notes { Vec::with_capacity(2 * WIDTH) } else { Vec::new() };
        for (note, n) in self.notes.iter().enumerate() {
            let b = self.band_of[note];
            if b.is_none() && !notes {
                continue;
            }
            let (m, phase) = self.dft(note, x);
            if let Some(b) = b {
                band[b as usize] += m * n.scale * n.eq;
            }
            if notes {
                all.push([m, phase]);
            }
        }
        for b in 0..4 {
            band[b] /= self.band_count[b];
        }
        let (mut peak, mut sq) = ([0.0f32; 2], [0.0f32; 2]);
        for i in 0..1024 {
            let (lf, rt) = (x[i] + w[i], x[i] - w[i]);
            peak[0] = peak[0].max(lf.abs());
            peak[1] = peak[1].max(rt.abs());
            sq[0] += lf * lf;
            sq[1] += rt * rt;
        }
        (band, peak, sq, all)
    }

    /// Frame `k`'s raw terms; `full`: its full DFT too, kept among the recent frames'.
    fn raw_frame(&mut self, pcm: Pcm, k: usize, full: bool) -> FrameRaw {
        let mut x = [0.0f32; SAMPLES / 2];
        let mut w = [0.0f32; SAMPLES / 2];
        self.waveform(pcm, self.times[k], &mut x, &mut w, None);
        let (band, peak, sq, all) = self.analyze(&x, &w, full);
        let absmax = x[..DFT_FRAMES].iter().chain(&w[..1024]).fold(0.0f32, |m, v| m.max(v.abs()));
        self.dfts += 1;
        if full {
            // the entry farthest from this frame makes room: the frames around the play head stay, either way of a seek
            let start = self.window(self.times[k]);
            if self.recent.len() >= RECENT {
                if let Some(i) = (0..self.recent.len()).max_by_key(|&i| (self.recent[i].0 - start).abs()) {
                    self.recent.remove(i);
                }
            }
            self.recent.push_back((start, all));
        }
        FrameRaw { band, peak, sq, absmax }
    }

    /// Frame `k`'s index among the recent full DFTs (computed when missing).
    fn full_dft(&mut self, pcm: Pcm, k: usize) -> usize {
        let start = self.window(self.times[k]);
        if let Some(i) = self.recent.iter().position(|(s, _)| *s == start) {
            return i;
        }
        let r = self.raw_frame(pcm, k, true);
        self.raw[k] = Some(r);
        self.recent.len() - 1
    }

    /// The first frame of song time `t`'s recent window (WINDOW_SECONDS before it) and the frame count up to `t`.
    fn window_frames(&self, t: f32) -> (usize, usize) {
        let need = self.times.partition_point(|&f| f <= t);
        (self.times.partition_point(|&f| f < t - WINDOW_SECONDS).min(need), need)
    }

    /// Computes frame `k`'s raw terms if missing (`full`: its full DFT too): copied from a neighbour frame that reads the
    /// same mixer block, else computed after `more()` allows it. False: the budget is spent.
    fn compute(&mut self, pcm: Pcm, k: usize, full: bool, more: &mut dyn FnMut() -> bool) -> bool {
        let start = self.window(self.times[k]);
        let has_full = !full || self.recent.iter().any(|(s, _)| *s == start);
        if self.raw[k].is_some() && has_full {
            return true;
        }
        if has_full {
            let twin = [k.checked_sub(1), Some(k + 1)].into_iter().flatten().filter(|&j| j < self.times.len()).find(|&j| self.raw[j].is_some() && self.window(self.times[j]) == start);
            if let Some(j) = twin {
                self.raw[k] = self.raw[j];
                return true;
            }
        }
        if !more() {
            return false;
        }
        let r = self.raw_frame(pcm, k, full);
        self.raw[k] = Some(r);
        true
    }

    /// Computes what song time `t` needs while `more()` allows (asked before each DFT): its recent window first (the last
    /// [`RECENT`] frames with their full DFTs), then the prefix from frame 0 (chronotensity integrates from the level's
    /// start). Returns whether the window is covered. A window missing at most [`CATCH_UP_FREE`] frames is completed
    /// whatever `more()` says: a frame's texture never falls back for a few frames' work.
    pub fn prepare(&mut self, pcm: Pcm, t: f32, more: &mut dyn FnMut() -> bool) -> bool {
        let (from, need) = self.window_frames(t);
        let missing = (from..need).filter(|&k| self.raw[k].is_none()).count();
        let mut free = || true;
        let window_more: &mut dyn FnMut() -> bool = if missing <= CATCH_UP_FREE { &mut free } else { &mut *more };
        for k in from..need {
            if !self.compute(pcm, k, k + RECENT >= need, window_more) {
                return false;
            }
        }
        self.fill_prefix(pcm, need, more);
        true
    }

    /// Extends the exact prefix (and the cursor and its checkpoints) toward frame `end` while `more()` allows.
    fn fill_prefix(&mut self, pcm: Pcm, end: usize, more: &mut dyn FnMut() -> bool) {
        let end = end.min(self.times.len());
        while self.prefix < end {
            let p = self.prefix;
            if !self.compute(pcm, p, false, more) {
                return;
            }
            let dt = if p == 0 { 0.0 } else { self.times[p] - self.times[p - 1] };
            let mut s = std::mem::replace(&mut self.cursor, State::init());
            self.step(pcm, &mut s, Some(p), dt);
            self.cursor = s;
            self.prefix += 1;
            if self.prefix % CHECKPOINT == 0 && self.prefix / CHECKPOINT == self.checkpoints.len() {
                self.checkpoints.push(self.cursor.clone());
            }
        }
    }

    /// Extends the exact prefix toward the timeline's end (the background part of the analysis).
    pub fn fill_ahead(&mut self, pcm: Pcm, more: &mut dyn FnMut() -> bool) {
        self.fill_prefix(pcm, self.times.len(), more);
    }

    /// One frame of the CRT: frame `k` at delta `dt`, or a paused frame (zero samples) for None.
    fn step(&self, pcm: Pcm, s: &mut State, k: Option<usize>, dt: f32) {
        // the waveform's gain from last frame's autogain
        let gain = 1.0 / (s.autogain[0] + AUTOGAIN_DERATE);
        s.gain = gain;
        let raw = k.map(|k| self.raw[k].expect("a prepared frame")).unwrap_or_default();
        let clamps = raw.absmax * gain > WAVE_IN_CLAMP;
        let (band_now, peak, sq) = if clamps {
            let (band, peak, sq, _) = self.exact(pcm, k.expect("silence never clamps"), gain, false);
            (band, peak, sq)
        } else {
            (raw.band.map(|v| v * gain), raw.peak.map(|v| v * gain), raw.sq.map(|v| v * gain * gain))
        };
        // DFT: magFilt as band sums of magEQ
        for b in 0..4 {
            s.band_filt[b] = band_now[b] + (s.band_filt[b] - band_now[b]) * DFT_KEEP;
        }
        // 4-band: the head
        let tan = (1.57f32 * CONTRAST_SLOPE).tan();
        let mut head = [0.0f32; 4];
        for (b, h) in head.iter_mut().enumerate() {
            let m = s.band_filt[b];
            let m = (m * (1.1f32.ln() / (1.1 + LOG_ATTENUATION.powi(4) * (1.0 - m)).ln())).clamp(0.0, 1.0) / (THRESHOLD[b] * THRESHOLD[b]);
            let m = (m * tan + m + CONTRAST_OFFSET * tan - tan).clamp(0.0, 1.0);
            let mut last = s.bands[b][0];
            last -= -(FADE_LENGTH - 1.0).powi(3);
            let last = (last * (1.0 + (last - 1.0).powi(4) * FADE_EXP_FALLOFF - FADE_EXP_FALLOFF)).clamp(0.0, 1.0);
            *h = last.max(m);
        }
        // the history roll at 90 Hz
        let acc = s.timing + dt * TARGET_RATE;
        let roll = acc.floor() as i64;
        for b in 0..4 {
            let prev = s.bands[b];
            let row = &mut s.bands[b];
            if roll > 0 {
                let r = roll as usize;
                for x in 1..WIDTH {
                    row[x] = if x > r { prev[x - r] } else { prev[0] + (prev[1] - prev[0]) * ((x - 1) as f32 / r as f32) };
                }
            }
            row[0] = head[b];
        }
        s.timing = acc - roll as f32;
        // VU: RMS / peak of the gained waveform, markers, autogain
        let rms = [(sq[0] / 1024.0).sqrt(), (sq[1] / 1024.0).sqrt()];
        let rp = [rms[0], peak[0], rms[1], peak[1]];
        for i in 0..4 {
            s.marker_time[i] += dt;
            if s.marker[i] < rp[i] || s.marker_time[i] > 1.0 {
                s.marker_time[i] = 0.0;
                s.marker[i] = rp[i];
            }
        }
        let derate_peak = peak[0] * (s.autogain[0] + AUTOGAIN_DERATE);
        s.autogain[0] = if derate_peak > s.autogain[0] { derate_peak + (s.autogain[0] - derate_peak) * 0.5 } else { derate_peak + (s.autogain[0] - derate_peak) * 0.995 };
        s.autogain[1] = peak[0] + (s.autogain[1] - peak[0]) * 0.95;
        s.rms_peak = rp;
        s.frames += 1.0;
        // filtered bands and chronotensity
        let prev_f = s.filtered;
        let f055 = 0.55f32.powf(dt);
        for b in 0..4 {
            let base = s.bands[b][0];
            for x in 0..16 {
                s.filtered[b][x] = base + (prev_f[b][x] - base) * f055.powi(x as i32 + 1);
            }
            for x in 0..8 {
                let comparing = if x & 1 == 1 { prev_f[b][4] } else { base };
                let diff = comparing - prev_f[b][0];
                let v = match x / 2 {
                    0 => diff.max(0.0),
                    1 => diff,
                    2 => (-diff).max(0.0),
                    _ => {
                        if x & 1 == 1 {
                            (-(base - 0.05)).max(0.0) * 2.0
                        } else {
                            (base - 0.05).max(0.0) * 0.5
                        }
                    }
                };
                // uint Value += float: the sum in float, truncated back
                let sum = s.chrono[b][x] as f32 + v * dt * 1_048_576.0;
                s.chrono[b][x] = sum as u32;
            }
        }
        // filtered VU
        let prev_v = s.fvu;
        let f046 = 0.046f32.powf(dt);
        for x in 0..4 {
            let f = rp[0] + (prev_v[0][x] - rp[0]) * f046.powi(x as i32 + 1);
            let marker = prev_v[2][x];
            let timer = prev_v[3][x];
            let peak_now = f > marker || timer > 0.5;
            let speed = 0.1 + (0.05 - 0.1) * (prev_v[1][x] - marker).abs();
            let res = prev_v[1][x] + (marker - prev_v[1][x]) * speed;
            s.fvu[0][x] = f;
            s.fvu[1][x] = f.max(res);
            s.fvu[2][x] = if peak_now { f } else { marker };
            s.fvu[3][x] = if peak_now { 0.0 } else { timer + dt };
        }
        // the beat detection prototype: (now, prev.x, prev.z + 1, beat distance)
        for b in 0..4 {
            let prev = s.beat[b];
            let nowv = s.bands[b][0];
            let (mut z, mut dist) = (prev[2], 0.0);
            if prev[0] > prev[1] && prev[0] > nowv {
                dist = prev[2];
                z = 0.0;
            }
            s.beat[b] = [nowv, prev[0], z + 1.0, dist];
        }
    }

    /// [`AudioLink::analyze`] of frame `k`'s waveform at `gain`, with the waveform's clamp.
    #[allow(clippy::type_complexity)]
    fn exact(&self, pcm: Pcm, k: usize, gain: f32, notes: bool) -> ([f32; 4], [f32; 2], [f32; 2], Vec<[f32; 2]>) {
        let mut x = [0.0f32; SAMPLES / 2];
        let mut w = [0.0f32; SAMPLES / 2];
        self.waveform(pcm, self.times[k], &mut x, &mut w, None);
        for v in x.iter_mut().chain(w.iter_mut()) {
            *v = (*v * gain).clamp(-WAVE_IN_CLAMP, WAVE_IN_CLAMP);
        }
        self.analyze(&x, &w, notes)
    }

    /// The state after the frames up to song time `t` (frame 0's delta 0), then `paused` frozen frames, with the gains of
    /// the last frames stepped. [`AudioLink::prepare`] must cover `t`.
    fn state_at(&mut self, pcm: Pcm, t: f32, paused: Option<u32>) -> (State, usize, VecDeque<(usize, f32)>) {
        let (from, need) = self.window_frames(t);
        let last = match paused {
            // the crossing frame (the last at or before t) plays as a paused one
            Some(_) => need.saturating_sub(1),
            None => need,
        };
        let exact = self.prefix >= last;
        // Continue the last evaluation when it is a little behind in the same mode. Else exact: from the checkpoint at
        // least DFT_WARMUP frames before; else (the prefix still filling after a seek) from the initial state at the recent
        // window's start, by which the history, bands, filtered values and gain have converged.
        let near = |f: usize| if exact { f + CHECKPOINT + DFT_WARMUP + 1 >= last } else { f >= from };
        let mut e = match self.eval.take() {
            Some(e) if e.exact == exact && e.f <= last && near(e.f) => e,
            _ if exact => {
                let k = (last.saturating_sub(DFT_WARMUP + 1) / CHECKPOINT).min(self.checkpoints.len() - 1);
                Eval { exact, origin: 0, f: k * CHECKPOINT, state: self.checkpoints[k].clone(), gains: VecDeque::new() }
            }
            _ => Eval { exact, origin: from, f: from, state: State::init(), gains: VecDeque::new() },
        };
        while e.f < last {
            let f = e.f;
            let dt = if f == 0 || (!exact && f == e.origin) { 0.0 } else { self.times[f] - self.times[f - 1] };
            self.step(pcm, &mut e.state, Some(f), dt);
            if e.gains.len() > DFT_WARMUP + 1 {
                e.gains.pop_front();
            }
            e.gains.push_back((f, e.state.gain));
            e.f += 1;
        }
        let mut s = e.state.clone();
        let gains = e.gains.clone();
        self.eval = Some(e);
        if let Some(n) = paused {
            let dt = if last > 0 && last < self.times.len() { self.times[last] - self.times[last - 1] } else { 0.0 };
            self.step(pcm, &mut s, None, dt);
            for _ in 0..n {
                self.step(pcm, &mut s, None, 0.0);
            }
        }
        (s, last, gains)
    }

    /// The texture at song time `t` as AudioLink's rows (row 0 first, RGBA). Theme row 23 x 0..3 = `theme` as given; not
    /// ported: ColorChord (rows 22 x 12..36, 24..27), the autocorrelator, the global strings (zero). `paused`: a capture's
    /// frozen frames after the crossing frame; `song_length` for the media time. [`AudioLink::prepare`] must have covered
    /// `t`'s window (exact once the prefix reaches it).
    #[allow(clippy::too_many_arguments)]
    pub fn texture(&mut self, pcm: Pcm, t: f32, paused: Option<u32>, song_length: f32, theme: &[[f32; 4]; 4], out: &mut Vec<f32>) {
        let (s, k, gains) = self.state_at(pcm, t, paused);
        out.clear();
        out.resize(WIDTH * HEIGHT * 4, 0.0);
        let mut put = |x: usize, y: usize, v: [f32; 4]| out[(y * WIDTH + x) * 4..(y * WIDTH + x) * 4 + 4].copy_from_slice(&v);
        for b in 0..4 {
            for x in 0..WIDTH {
                let v = s.bands[b][x];
                put(x, b, [v, v, v, 1.0]);
            }
        }
        // the DFT and waveform rows of this frame (a paused frame: zeros; the DFT's IIR decayed)
        let frame = (paused.is_none() && k > 0).then(|| k - 1);
        let mut x = [0.0f32; SAMPLES / 2];
        let mut w = [0.0f32; SAMPLES / 2];
        let mut y = [0.0f32; SAMPLES];
        let gain = s.gain;
        if let Some(f) = frame {
            self.waveform(pcm, self.times[f], &mut x, &mut w, Some(&mut y));
        }
        for i in 0..2048 {
            let xv = if i < SAMPLES / 2 { (x[i] * gain).clamp(-2.0, 2.0) } else { 0.0 };
            let wv = if i < SAMPLES / 2 { (w[i] * gain).clamp(-2.0, 2.0) } else { 0.0 };
            let yv = (y[i] * gain).clamp(-2.0, 2.0);
            let zv = if i < 1023 { ((y[4 * i] + y[4 * i + 1] + y[4 * i + 2] + y[4 * i + 3]) / 4.0 * gain).clamp(-2.0, 2.0) } else { 0.0 };
            put(i % WIDTH, 6 + i / WIDTH, [xv, yv, zv, wv]);
        }
        // the DFT rows: this frame's magnitudes and phases; magFilt from the DFT_WARMUP frames before it, each at its own
        // gain; a frame whose gained waveform clamps takes its clamped DFT
        let end = frame.unwrap_or(k);
        let gain_of = |f: usize| gains.iter().find(|(g, _)| *g == f).map_or(gain, |(_, g)| *g);
        let mut iir = vec![0.0f32; 2 * WIDTH];
        let gained = |al: &mut AudioLink, f: usize, g: f32| -> Vec<[f32; 2]> {
            let clamps = al.raw[f].is_some_and(|r| r.absmax * g > WAVE_IN_CLAMP);
            if clamps {
                return al.exact(pcm, f, g, true).3.iter().zip(&al.notes).map(|(v, n)| [v[0] * n.scale, v[1]]).collect();
            }
            let i = al.full_dft(pcm, f);
            al.recent[i].1.iter().zip(&al.notes).map(|(v, n)| [v[0] * g * n.scale, v[1]]).collect()
        };
        for f in end.saturating_sub(DFT_WARMUP)..end {
            let g = gain_of(f);
            for (note, v) in gained(self, f, g).iter().enumerate() {
                iir[note] = v[0] + (iir[note] - v[0]) * DFT_KEEP;
            }
        }
        let now: Vec<[f32; 2]> = match frame {
            Some(f) => gained(self, f, gain),
            None => vec![[0.0, f32::NAN]; 2 * WIDTH],
        };
        // a capture's freeze: the crossing frame and each frozen frame read zeros
        let steps = paused.map_or(1, |p| p as i32 + 1);
        for (note, n) in self.notes.iter().enumerate() {
            let (mag, phase) = (now[note][0], now[note][1]);
            let f = mag + (iir[note] - mag) * DFT_KEEP.powi(steps);
            put(note % WIDTH, 4 + note / WIDTH, [mag, f * n.eq, f, phase]);
        }
        // VU / info row 22
        let fps = 60.0;
        put(0, 22, [3.02, 3.0, fps, 1.02]);
        put(1, 22, [s.frames, 0.0, fps, t]);
        put(5, 22, [1.0, (t / song_length.max(1e-3)).clamp(0.0, 1.0), if paused.is_some() { 3.0 } else { 1.0 }, 0.0]);
        put(7, 22, [0.0, 0.0, s.marker_time[1], 1.0]);
        put(8, 22, s.rms_peak);
        put(9, 22, s.marker);
        put(10, 22, s.marker_time);
        put(11, 22, [s.autogain[0], s.autogain[1], 0.0, 1.0]);
        for (i, c) in theme.iter().enumerate() {
            put(i, 23, *c);
        }
        put(4, 23, [s.timing, 0.0, 0.0, 1.0]);
        for b in 0..4 {
            for x in 0..16 {
                let v = s.filtered[b][x];
                put(x, 28 + b, [v, v, v, v]);
            }
            for x in 0..8 {
                let v = s.chrono[b][x];
                put(16 + x, 28 + b, [(v & 0x3ff) as f32, ((v >> 10) & 0x3ff) as f32, ((v >> 20) & 0x3ff) as f32, ((v >> 30) & 0x3ff) as f32]);
            }
            for x in 0..4 {
                let v = s.fvu[b][x];
                put(24 + x, 28 + b, [v, v, v, v]);
            }
            put(28, 28 + b, [1.0; 4]);
            put(29, 28 + b, s.beat[b]);
            for x in 30..40 {
                put(x, 28 + b, [1.0; 4]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(tex: &[f32], x: usize, y: usize) -> [f32; 4] {
        let i = (y * WIDTH + x) * 4;
        [tex[i], tex[i + 1], tex[i + 2], tex[i + 3]]
    }

    fn all() -> impl FnMut() -> bool {
        || true
    }

    fn budget(n: usize) -> impl FnMut() -> bool {
        let mut left = n;
        move || {
            if left == 0 {
                return false;
            }
            left -= 1;
            true
        }
    }

    /// A 1 kHz tone lands in band 2 (AudioLink assumes 48 kHz: it reads as ~1088 Hz, note ~151); the filtered rows
    /// follow, chronotensity grows; a freeze holds the history and decays the head; evaluations are seek-pure.
    #[test]
    fn tone_bands_freeze_and_seek() {
        let rate = 44_100.0f32;
        let n = (rate * 3.0) as usize;
        let tone: Vec<f32> = (0..n).map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate).sin()).collect();
        let pcm = Pcm { left: &tone, right: &tone, rate };
        let times: Vec<f32> = (0..=270).map(|i| i as f32 / 90.0).collect();
        let theme = [[0.0; 4]; 4];
        let mut a = AudioLink::new();
        a.set_frames(&times);
        let mut tex = Vec::new();
        assert!(a.prepare(pcm, 2.0, &mut all()) && a.exact_at(2.0));
        a.texture(pcm, 2.0, None, 3.0, &theme, &mut tex);
        let head: Vec<f32> = (0..4).map(|b| px(&tex, 0, b)[0]).collect();
        assert!(head[2] > 0.5 && head[2] > head[0] && head[2] > head[3], "{head:?}");
        assert!(px(&tex, 0, 30)[0] > 0.3, "filtered band 2 {:?}", px(&tex, 0, 30));
        let chrono = |tex: &[f32], x: usize, y: usize| {
            let v = px(tex, x, y);
            v[0] as u32 + v[1] as u32 * 1024 + v[2] as u32 * 1_048_576 + v[3] as u32 * 1_073_741_824
        };
        assert!(chrono(&tex, 16, 30) > 1 << 30, "chronotensity grows");
        // one history column per 90 Hz frame, the tone's columns full
        assert!(px(&tex, 40, 2)[0] > 0.5, "history {:?}", px(&tex, 40, 2));
        // a freeze of 20 frames at 2 s: the head decays, the history and the filtered rows hold
        let mut frozen = Vec::new();
        a.texture(pcm, 2.0, Some(20), 3.0, &theme, &mut frozen);
        assert!(px(&frozen, 0, 2)[0] < 0.01, "head {:?}", px(&frozen, 0, 2));
        // (the crossing frame rolls as the played one did; the frozen frames' delta 0 rolls nothing)
        assert_eq!(px(&frozen, 40, 2), px(&tex, 40, 2), "the history holds");
        // seek-pure: a fresh analysis gives the same texture; going back and forth too
        let mut b = AudioLink::new();
        b.set_frames(&times);
        let mut other = Vec::new();
        b.prepare(pcm, 1.0, &mut all());
        b.texture(pcm, 1.0, None, 3.0, &theme, &mut other);
        b.prepare(pcm, 2.0, &mut all());
        b.texture(pcm, 2.0, None, 3.0, &theme, &mut other);
        assert_eq!(other, tex);
        b.prepare(pcm, 1.5, &mut all());
        b.texture(pcm, 1.5, None, 3.0, &theme, &mut other);
        b.texture(pcm, 2.0, None, 3.0, &theme, &mut other);
        assert_eq!(other, tex);
        // a seek: the recent window first in budgeted steps (the prefix not yet), the history and bands as the exact ones
        let long: Vec<f32> = (0..=1800).map(|i| i as f32 / 90.0).collect();
        let n = (rate * 21.0) as usize;
        let tone2: Vec<f32> = (0..n).map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate).sin()).collect();
        let pcm2 = Pcm { left: &tone2, right: &tone2, rate };
        let mut c = AudioLink::new();
        c.set_frames(&long);
        let mut steps = 0;
        while !c.prepare(pcm2, 19.0, &mut budget(100)) {
            steps += 1;
        }
        assert!(steps >= 5 && !c.exact_at(19.0), "the window takes {steps} budgets; the prefix is not filled");
        let mut window = Vec::new();
        c.texture(pcm2, 19.0, None, 21.0, &theme, &mut window);
        let mut d = AudioLink::new();
        d.set_frames(&long);
        d.prepare(pcm2, 19.0, &mut all());
        let mut exact = Vec::new();
        d.texture(pcm2, 19.0, None, 21.0, &theme, &mut exact);
        for x in [0, 10, 100] {
            assert!((px(&window, x, 2)[0] - px(&exact, x, 2)[0]).abs() < 1e-3, "history x {x}");
        }
        assert!((px(&window, 0, 30)[0] - px(&exact, 0, 30)[0]).abs() < 0.02, "filtered");
        // the background fill makes it exact
        while !c.exact_at(19.0) {
            c.fill_ahead(pcm2, &mut budget(500));
        }
        c.texture(pcm2, 19.0, None, 21.0, &theme, &mut window);
        assert_eq!(window, exact);
    }

    /// The table DFT equals the direct evaluation (double, AudioLink.shader's sum) to f32 precision, and the DFT rows'
    /// per-note IIR equals the game's per-frame recursion run over every frame from the start.
    #[test]
    fn table_dft_and_rows_match_the_direct_sums() {
        let rate = 44_100.0f32;
        let n = (rate * 2.0) as usize;
        // a chirp plus noise (an LCG): every note sees energy
        let mut seed = 12345u32;
        let sig: Vec<f32> = (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let t = i as f32 / rate;
                0.3 * (std::f32::consts::TAU * (50.0 + 2000.0 * t) * t).sin() + 0.05 * ((seed >> 8) as f32 / 16_777_216.0 - 0.5)
            })
            .collect();
        let right: Vec<f32> = sig.iter().map(|v| v * 0.7).collect();
        let pcm = Pcm { left: &sig, right: &right, rate };
        let a = AudioLink::new();
        let mut x = [0.0f32; SAMPLES / 2];
        let mut w = [0.0f32; SAMPLES / 2];
        a.waveform(pcm, 1.3, &mut x, &mut w, None);
        let mut worst = 0.0f64;
        for note in 0..2 * WIDTH {
            // the shader's sum: sin / cos of the phase x sample x window over every waveform frame
            let pd = (2.0f64).powf(note as f64 / EXPBINS as f64) * BOTTOM_FREQUENCY as f64 / SPS as f64 * std::f64::consts::TAU * 2.0;
            let pd = pd as f32 as f64;
            let h = (DFT_Q as f64 / (pd / std::f64::consts::TAU)) as f32 as f64;
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (idx, &v) in x.iter().enumerate().take(DFT_FRAMES) {
                let win = (h - (idx as f64 - (DFT_FRAMES as f64 - h)).abs()).max(0.0);
                let phase = -pd * SAMPHIST as f64 / 2.0 + idx as f64 * pd;
                re += phase.sin() * v as f64 * win;
                im += phase.cos() * v as f64 * win;
            }
            let direct = (re * re + im * im).sqrt();
            let (m, _) = a.dft(note, &x);
            let scale = x.iter().take(DFT_FRAMES).map(|v| v.abs() as f64).sum::<f64>() * h.min(DFT_FRAMES as f64);
            worst = worst.max((m as f64 - direct).abs() / scale.max(1e-9));
        }
        assert!(worst < 1e-5, "table DFT vs direct, relative to the window's mass: {worst}");
        // the rows' IIR against the per-frame recursion from frame 0 (the game's magFilt at every frame)
        let times: Vec<f32> = (0..=150).map(|i| i as f32 / 90.0).collect();
        let mut al = AudioLink::new();
        al.set_frames(&times);
        let mut tex = Vec::new();
        al.prepare(pcm, times[150], &mut all());
        al.texture(pcm, times[150], None, 2.0, &[[0.0; 4]; 4], &mut tex);
        let mut s = State::init();
        let mut iir = vec![0.0f32; 2 * WIDTH];
        for f in 0..=150 {
            let dt = if f == 0 { 0.0 } else { times[f] - times[f - 1] };
            al.step(pcm, &mut s, Some(f), dt);
            al.waveform(pcm, times[f], &mut x, &mut w, None);
            let clamped = (al.raw[f].unwrap().absmax * s.gain > WAVE_IN_CLAMP).then(|| al.exact(pcm, f, s.gain, true).3);
            for (note, nt) in al.notes.iter().enumerate() {
                let mag = match &clamped {
                    Some(c) => c[note][0] * nt.scale,
                    None => al.dft(note, &x).0 * s.gain * nt.scale,
                };
                iir[note] = mag + (iir[note] - mag) * DFT_KEEP;
            }
        }
        let mut worst = 0.0f32;
        for note in 0..2 * WIDTH {
            let got = px(&tex, note % WIDTH, 4 + note / WIDTH)[2];
            worst = worst.max((got - iir[note]).abs() / iir[note].abs().max(1e-3));
        }
        assert!(worst < 1e-3, "the rows' magFilt vs every frame's recursion: {worst}");
    }

    /// The cost natively: per band-only DFT frame (the prefix fill), per texture while playing (60 fps over 90 Hz frames),
    /// a whole 30 s song. `cargo test --release -p bsr-game --lib audio_link -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost() {
        let rate = 44_100.0f32;
        let secs = 30.0;
        let n = (rate * secs) as usize;
        let mut seed = 7u32;
        let sig: Vec<f32> = (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                0.3 * (i as f32 * 0.05).sin() + 0.1 * ((seed >> 8) as f32 / 16_777_216.0 - 0.5)
            })
            .collect();
        let pcm = Pcm { left: &sig, right: &sig, rate };
        let times: Vec<f32> = (0..(secs * 90.0) as usize).map(|i| i as f32 / 90.0).collect();
        let mut a = AudioLink::new();
        a.set_frames(&times);
        let c = std::time::Instant::now();
        a.fill_ahead(pcm, &mut all());
        let whole = c.elapsed().as_secs_f64() * 1000.0;
        println!("whole {secs} s: {whole:.1} ms, {} DFTs, {:.4} ms each (band notes), heap {:.2} MB", a.dfts, whole / a.dfts as f64, a.heap_bytes() as f64 / 1e6);
        let mut tex = Vec::new();
        let c = std::time::Instant::now();
        let mut k = 0;
        let mut t = 10.0f32;
        while t < 20.0 {
            a.prepare(pcm, t, &mut all());
            a.texture(pcm, t, None, secs, &[[0.0; 4]; 4], &mut tex);
            t += 1.0 / 60.0;
            k += 1;
        }
        println!("texture while playing: {:.4} ms per rendered frame ({k} frames, {} DFTs in all)", c.elapsed().as_secs_f64() * 1000.0 / k as f64, a.dfts);
        // the page's loop after a seek to 20 s: per rendered frame (60 fps) the work under a 2 ms budget, then the texture
        let mut b = AudioLink::new();
        b.set_frames(&times);
        let mut frames = Vec::new();
        let mut t = 20.0f32;
        while t < 29.0 {
            let c = std::time::Instant::now();
            let mut more = || c.elapsed().as_secs_f64() * 1000.0 < 2.0;
            if b.prepare(pcm, t, &mut more) {
                b.fill_ahead(pcm, &mut more);
                b.texture(pcm, t, None, secs, &[[0.0; 4]; 4], &mut tex);
            }
            frames.push((c.elapsed().as_secs_f64() * 1000.0, b.exact_at(t)));
            t += 1.0 / 60.0;
        }
        let catch: Vec<f64> = frames.iter().filter(|f| !f.1).map(|f| f.0).collect();
        let exact: Vec<f64> = frames.iter().filter(|f| f.1).map(|f| f.0).collect();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let max = |v: &[f64]| v.iter().cloned().fold(0.0, f64::max);
        println!("page loop after a seek: {} frames catching up: mean {:.3} ms max {:.3}; {} exact: mean {:.3} ms max {:.3}", catch.len(), mean(&catch), max(&catch), exact.len(), mean(&exact), max(&exact));
    }
}
