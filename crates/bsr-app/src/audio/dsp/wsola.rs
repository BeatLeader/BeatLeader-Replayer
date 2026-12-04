//! Waveform-similarity overlap-add time stretching (the pitch kept), as Chrome stretches an <audio> element's
//! playbackRate with preservesPitch: 20 ms Hann windows at half overlap, the next window searched within ±15 ms of its
//! nominal place for the best match with the previous window's natural continuation.

use std::collections::VecDeque;

use super::Source;

const WINDOW_SECONDS: f64 = 0.020;
const MIN_WINDOW: usize = 64;
const SEARCH_SECONDS: f64 = 0.015;
/// Output frames kept, and how far behind the read they may be dropped (what a reader may still interpolate over).
const KEEP_FRAMES: usize = 4096;
const KEEP_BEHIND: i64 = 2048;

pub(in crate::audio) struct Wsola {
    window: usize,
    hop: usize,
    search: i64,
    hann: Vec<f32>,
    /// Input frames per output frame.
    tempo: f64,
    /// The input frame of the first output frame.
    origin: f64,
    blocks: u64,
    /// The input start of the previous window.
    previous: Option<i64>,
    /// The overlap tail waiting for the next window.
    tail: Vec<[f32; 2]>,
    /// Finished output frames; `out_start` is the first one's index in the stretched stream.
    out: VecDeque<[f32; 2]>,
    out_start: i64,
}

/// The stretched stream's frames synthesized so far (0 outside them).
pub(in crate::audio) struct StretchedOutput<'a>(&'a Wsola);

impl Source for StretchedOutput<'_> {
    fn frame(&self, i: i64) -> Option<[f32; 2]> {
        let wsola = self.0;
        if i < wsola.out_start {
            return Some([0.0; 2]);
        }
        wsola
            .out
            .get((i - wsola.out_start) as usize)
            .copied()
            .or(Some([0.0; 2]))
    }
}

impl Wsola {
    pub(in crate::audio) fn new(song_rate: f64, tempo: f64, origin: f64) -> Wsola {
        let window = ((song_rate * WINDOW_SECONDS) as usize).max(MIN_WINDOW) & !1;
        let hop = window / 2;
        let hann = (0..window)
            .map(|i| {
                (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / window as f64).cos()) as f32
            })
            .collect();
        Wsola {
            window,
            hop,
            search: (song_rate * SEARCH_SECONDS) as i64,
            hann,
            tempo,
            origin,
            blocks: 0,
            previous: None,
            tail: vec![[0.0; 2]; window - hop],
            out: VecDeque::new(),
            out_start: 0,
        }
    }

    /// The nominal input frame of stretched-stream frame `j`.
    pub(in crate::audio) fn nominal(&self, j: f64) -> f64 {
        self.origin + j * self.tempo
    }

    pub(in crate::audio) fn output(&self) -> StretchedOutput<'_> {
        StretchedOutput(self)
    }

    fn mono(source: &dyn Source, i: i64) -> Option<f32> {
        source.frame(i).map(|[a, b]| a + b)
    }

    /// The candidate window start most like the previous window's natural continuation (mono correlation of every
    /// other frame); None: an input frame it needs is not decoded yet.
    fn best_match(&self, source: &dyn Source, previous: i64, nominal: i64) -> Option<i64> {
        let w = self.window as i64;
        let natural = previous + self.hop as i64;
        let (lo, hi) = (nominal - self.search, nominal + self.search);
        if source.frame(hi + w).is_none() || source.frame(natural + w).is_none() {
            return None;
        }
        let target: Vec<f32> = (0..w)
            .step_by(2)
            .map(|k| Self::mono(source, natural + k).unwrap_or(0.0))
            .collect();
        let region: Vec<f32> = (lo..hi + w)
            .map(|i| Self::mono(source, i).unwrap_or(0.0))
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
        Some(best.1)
    }

    /// One more block of `hop` output frames. False: an input frame it needs is not decoded yet (try again later).
    fn step(&mut self, source: &dyn Source) -> bool {
        let w = self.window as i64;
        let nominal =
            (self.origin + (self.blocks as f64 * self.hop as f64) * self.tempo).round() as i64;
        let pick = match self.previous {
            None => nominal,
            Some(previous) => match self.best_match(source, previous, nominal) {
                Some(pick) => pick,
                None => return false,
            },
        };
        if source.frame(pick + w).is_none() {
            return false;
        }
        let overlap = self.window - self.hop;
        for k in 0..self.window {
            let [a, b] = source.frame(pick + k as i64).unwrap_or([0.0; 2]);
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
    pub(in crate::audio) fn frame(&mut self, source: &dyn Source, j: i64) -> Option<[f32; 2]> {
        while j >= self.out_start + self.out.len() as i64 {
            if !self.step(source) {
                return None;
            }
        }
        while self.out.len() > KEEP_FRAMES && j - self.out_start > KEEP_BEHIND {
            self.out.pop_front();
            self.out_start += 1;
        }
        if j < self.out_start {
            return Some([0.0; 2]);
        }
        self.out.get((j - self.out_start) as usize).copied()
    }
}
