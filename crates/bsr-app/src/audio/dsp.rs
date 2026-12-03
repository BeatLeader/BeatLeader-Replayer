//! The song voice's signal processing:
//!   - [`Kernel`]: a windowed-sinc interpolator (Blackman window, 12 zero crossings at full band) read at any
//!     fractional position, its cutoff lowered with the step when it decimates, so the song converts to the device
//!     rate at any speed without aliasing;
//!   - [`Wsola`]: waveform-similarity overlap-add time stretching (the pitch kept), as Chrome stretches an <audio>
//!     element's playbackRate with preservesPitch: 20 ms Hann windows at half overlap, the next window searched within
//!     ±15 ms of its nominal place for the best match with the previous window's natural continuation.
//!
//! `None` from a [`Source`] (past the decoded part) stalls the voice, as the page's streamed copy does.

pub trait Source {
    /// Frame `i` (left, right): 0 before the start and past the end of a complete song; None past the decoded part.
    fn frame(&self, i: i64) -> Option<[f32; 2]>;
}

const HALF_WIDTH: f64 = 12.0;
const TABLE_STEPS: usize = 512;

pub struct Kernel {
    /// sinc(u) * blackman(u / HALF_WIDTH) for u in [0, HALF_WIDTH], TABLE_STEPS per unit (+1 guard).
    table: Vec<f32>,
}

impl Default for Kernel {
    fn default() -> Kernel {
        Kernel::new()
    }
}

impl Kernel {
    pub fn new() -> Kernel {
        let n = HALF_WIDTH as usize * TABLE_STEPS + 2;
        let table = (0..n)
            .map(|k| {
                let u = k as f64 / TABLE_STEPS as f64;
                if u >= HALF_WIDTH {
                    return 0.0;
                }
                let sinc = if u == 0.0 {
                    1.0
                } else {
                    (std::f64::consts::PI * u).sin() / (std::f64::consts::PI * u)
                };
                // Blackman over [-HALF_WIDTH, HALF_WIDTH]
                let x = 0.5 + 0.5 * (u / HALF_WIDTH);
                let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * x).cos()
                    + 0.08 * (4.0 * std::f64::consts::PI * x).cos();
                (sinc * w) as f32
            })
            .collect();
        Kernel { table }
    }

    #[inline]
    fn weight(&self, u: f64) -> f32 {
        let a = u.abs() * TABLE_STEPS as f64;
        let i = a as usize;
        if i + 1 >= self.table.len() {
            return 0.0;
        }
        let f = (a - i as f64) as f32;
        self.table[i] + (self.table[i + 1] - self.table[i]) * f
    }

    /// The signal at fractional frame `pos`, band-limited for a read step of `step` frames per output frame. None
    /// when a frame it needs is not decoded yet.
    pub fn read(&self, src: &dyn Source, pos: f64, step: f64) -> Option<[f32; 2]> {
        let cutoff = (1.0f64).min(1.0 / step.max(1e-6)) * 0.97;
        let reach = (HALF_WIDTH / cutoff).ceil() as i64;
        let base = pos.floor() as i64;
        let (mut l, mut r) = (0f32, 0f32);
        for i in base - reach + 1..=base + reach {
            let w = self.weight(cutoff * (pos - i as f64)) * cutoff as f32;
            if w == 0.0 {
                continue;
            }
            let [a, b] = src.frame(i)?;
            l += a * w;
            r += b * w;
        }
        Some([l, r])
    }

    /// The frames past `pos` a read needs (the stall test before reading).
    pub fn reach(step: f64) -> i64 {
        let cutoff = (1.0f64).min(1.0 / step.max(1e-6)) * 0.97;
        (HALF_WIDTH / cutoff).ceil() as i64
    }
}

pub struct Wsola {
    window: usize,
    hop: usize,
    search: i64,
    hann: Vec<f32>,
    /// The tempo (input frames per output frame).
    pub rate: f64,
    /// The input frame of the first output frame.
    origin: f64,
    blocks: u64,
    /// The input start of the previous window.
    previous: Option<i64>,
    /// The overlap tail waiting for the next window.
    tail: Vec<[f32; 2]>,
    /// Finished output frames; `out_start` is the first one's index in the stretched stream.
    pub out: std::collections::VecDeque<[f32; 2]>,
    pub out_start: i64,
}

impl Wsola {
    pub fn new(song_rate: f64, rate: f64, origin: f64) -> Wsola {
        let window = ((song_rate * 0.020) as usize).max(64) & !1;
        let hop = window / 2;
        let hann = (0..window)
            .map(|i| {
                (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / window as f64).cos()) as f32
            })
            .collect();
        Wsola {
            window,
            hop,
            search: (song_rate * 0.015) as i64,
            hann,
            rate,
            origin,
            blocks: 0,
            previous: None,
            tail: vec![[0.0; 2]; window - hop],
            out: Default::default(),
            out_start: 0,
        }
    }

    /// The nominal input frame of stretched-stream frame `j`.
    pub fn nominal(&self, j: f64) -> f64 {
        self.origin + j * self.rate
    }

    fn mono(src: &dyn Source, i: i64) -> Option<f32> {
        src.frame(i).map(|[a, b]| a + b)
    }

    /// One more block of `hop` output frames. False: an input frame it needs is not decoded yet (try again later).
    pub fn step(&mut self, src: &dyn Source) -> bool {
        let w = self.window as i64;
        let nominal =
            (self.origin + (self.blocks as f64 * self.hop as f64) * self.rate).round() as i64;
        // the candidate window most like the previous window's natural continuation (mono correlation of every other
        // frame)
        let pick = match self.previous {
            None => nominal,
            Some(prev) => {
                let natural = prev + self.hop as i64;
                let (lo, hi) = (nominal - self.search, nominal + self.search);
                if src.frame(hi + w).is_none() || src.frame(natural + w).is_none() {
                    return false;
                }
                let target: Vec<f32> = (0..w)
                    .step_by(2)
                    .map(|k| Self::mono(src, natural + k).unwrap_or(0.0))
                    .collect();
                let region: Vec<f32> = (lo..hi + w)
                    .map(|i| Self::mono(src, i).unwrap_or(0.0))
                    .collect();
                let mut best = (f32::MIN, nominal);
                let mut c = 0usize;
                while c as i64 <= hi - lo {
                    let mut dot = 0f32;
                    let mut energy = 1e-9f32;
                    for (n, t) in target.iter().enumerate() {
                        let v = region[c + 2 * n];
                        dot += v * t;
                        energy += v * v;
                    }
                    let score = dot / energy.sqrt();
                    if score > best.0 {
                        best = (score, lo + c as i64);
                    }
                    c += 2;
                }
                best.1
            }
        };
        if src.frame(pick + w).is_none() {
            return false;
        }
        let overlap = self.window - self.hop;
        for k in 0..self.window {
            let [a, b] = src.frame(pick + k as i64).unwrap_or([0.0; 2]);
            let h = self.hann[k];
            let v = [a * h, b * h];
            if k < overlap {
                let t = self.tail[k];
                if k < self.hop {
                    self.out.push_back([t[0] + v[0], t[1] + v[1]]);
                }
                self.tail[k] = v;
            } else {
                self.tail[k - overlap] = v;
            }
        }
        self.previous = Some(pick);
        self.blocks += 1;
        true
    }

    /// Stretched-stream frame `j` (synthesizing blocks as needed); None while the input is not decoded that far.
    pub fn frame(&mut self, src: &dyn Source, j: i64) -> Option<[f32; 2]> {
        while j >= self.out_start + self.out.len() as i64 {
            if !self.step(src) {
                return None;
            }
        }
        // keep what a reader may still interpolate over
        while self.out.len() > 4096 && j - self.out_start > 2048 {
            self.out.pop_front();
            self.out_start += 1;
        }
        if j < self.out_start {
            return Some([0.0; 2]);
        }
        self.out.get((j - self.out_start) as usize).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tone {
        rate: f64,
        hz: f64,
        frames: i64,
    }

    impl Source for Tone {
        fn frame(&self, i: i64) -> Option<[f32; 2]> {
            if i >= self.frames {
                return None;
            }
            let v = if i < 0 {
                0.0
            } else {
                (2.0 * std::f64::consts::PI * self.hz * i as f64 / self.rate).sin() as f32
            };
            Some([v, v])
        }
    }

    /// Zero crossings per second (twice the frequency).
    fn crossings(v: &[f32], rate: f64) -> f64 {
        let n = v
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        n as f64 / (v.len() as f64 / rate)
    }

    #[test]
    fn resampled_keeps_the_tone() {
        let src = Tone {
            rate: 44100.0,
            hz: 1000.0,
            frames: 441000,
        };
        let k = Kernel::new();
        let step = 44100.0 / 48000.0;
        let out: Vec<f32> = (0..48000)
            .map(|n| k.read(&src, 1000.0 + n as f64 * step, step).unwrap()[0])
            .collect();
        let hz = crossings(&out, 48000.0) / 2.0;
        assert!((hz - 1000.0).abs() < 2.0, "{hz}");
        let peak = out.iter().fold(0f32, |a, b| a.max(b.abs()));
        assert!((peak - 1.0).abs() < 0.01, "{peak}");
        // at 2x speed the tone doubles (the pitch moves) and stays clean
        let step2 = 2.0 * step;
        let out2: Vec<f32> = (0..24000)
            .map(|n| k.read(&src, 1000.0 + n as f64 * step2, step2).unwrap()[0])
            .collect();
        assert!((crossings(&out2, 48000.0) / 2.0 - 2000.0).abs() < 4.0);
    }

    #[test]
    fn stretched_keeps_the_pitch() {
        let src = Tone {
            rate: 44100.0,
            hz: 440.0,
            frames: 441000,
        };
        for rate in [0.5, 1.5, 2.0] {
            let mut w = Wsola::new(44100.0, rate, 0.0);
            let out: Vec<f32> = (0..44100).map(|j| w.frame(&src, j).unwrap()[0]).collect();
            let hz = crossings(&out[4410..], 44100.0) / 2.0;
            assert!((hz - 440.0).abs() < 6.0, "rate {rate}: {hz} Hz");
        }
        // a stall: past the decoded part
        let short = Tone {
            rate: 44100.0,
            hz: 440.0,
            frames: 2000,
        };
        let mut w = Wsola::new(44100.0, 1.5, 0.0);
        assert!((0..4000).map(|j| w.frame(&short, j)).any(|f| f.is_none()));
    }
}
