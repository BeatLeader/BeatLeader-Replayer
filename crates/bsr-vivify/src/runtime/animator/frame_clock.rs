//! Mecanim adds each frame's step to a state's normalized time in f32 (inferred), so a state that
//! plays for minutes drifts from the song by the rounding of those adds. A synced Animator's step
//! is the frame's song step; a frame whose song time does not advance adds nothing.

use std::sync::Arc;

use super::simulate::{Playing, Segment};
use super::Plan;

/// Frames between stored sums.
const STRIDE: usize = 64;

/// A query time this close past a frame's time is that frame (callers pass f32 times).
const FRAME_SLACK: f64 = 1e-4;

/// An Animator's passes: the run's frame times from `first` on, shifted by `offset` into its own
/// time.
#[derive(Debug, Clone)]
pub struct Passes {
    times: Arc<[f32]>,
    first: usize,
    offset: f64,
}

impl Passes {
    pub fn new(times: Arc<[f32]>, first: usize, offset: f64) -> Self {
        let first = first.min(times.len());
        Self {
            times,
            first,
            offset,
        }
    }

    fn len(&self) -> usize {
        self.times.len() - self.first
    }

    fn at(&self, j: usize) -> f64 {
        self.times[self.first + j] as f64 + self.offset
    }

    /// How many passes are at or before `t`.
    fn up_to(&self, t: f64) -> usize {
        self.times[self.first..].partition_point(|&x| x as f64 + self.offset <= t)
    }
}

#[derive(Debug, Clone)]
pub(super) struct FrameClock {
    frames: Passes,
    /// Per layer, per segment: the current state's and the fading-out state's sums.
    layers: Vec<Vec<[Option<Sums>; 2]>>,
}

#[derive(Debug, Clone)]
struct Sums {
    first: usize,
    /// The drift the state brings into the segment.
    carried: f64,
    /// (f32 sum, exact sum) after frames `first`, `first + STRIDE`, ...
    stored: Vec<(f32, f64)>,
}

impl Plan {
    /// The Animator runs these passes: its states' normalized times then carry Mecanim's f32
    /// rounding.
    pub fn set_frames(&mut self, frames: Passes) {
        let layers = (0..self.layers.len())
            .map(|li| {
                let segs = &self.layers[li];
                let mut out: Vec<[Option<Sums>; 2]> = Vec::with_capacity(segs.len());
                for (k, seg) in segs.iter().enumerate() {
                    let end = segs.get(k + 1).map_or(f32::INFINITY, |s| s.t0);
                    let carried = |p: Playing| -> f64 {
                        let Some(prev) = k.checked_sub(1) else {
                            return 0.0;
                        };
                        let ps = &segs[prev];
                        let continued = Playing {
                            state: ps.cur.state,
                            nu: self.nu_at(li, ps.cur, ps.t0, seg.t0),
                        };
                        match &out[prev][0] {
                            Some(s) if continued == p => self.drift(li, s, ps.cur, &frames, seg.t0),
                            _ => 0.0,
                        }
                    };
                    let cur = self.sums(li, seg, seg.cur, carried(seg.cur), end, &frames);
                    let from = seg
                        .from
                        .filter(|_| seg.fade_len > 0.0)
                        .map(|f| self.sums(li, seg, f, carried(f), end, &frames));
                    out.push([Some(cur), from]);
                }
                out
            })
            .collect();
        self.clock = Some(FrameClock { frames, layers });
    }

    pub fn has_frames(&self) -> bool {
        self.clock.is_some()
    }

    fn step(&self, layer: usize, p: Playing, from: f64, to: f64) -> f64 {
        let (speed, track) = self.speeds[layer][p.state];
        let value = track.map_or(1.0, |k| self.tracks[k].value(to as f32) as f64);
        speed * value * (to - from) / self.lengths[layer][p.state]
    }

    fn sums(
        &self,
        layer: usize,
        seg: &Segment,
        p: Playing,
        carried: f64,
        end: f32,
        frames: &Passes,
    ) -> Sums {
        let first = frames.up_to(seg.t0 as f64);
        let (mut sum, mut exact) = ((p.nu + carried) as f32, p.nu + carried);
        let mut at = seg.t0 as f64;
        let mut stored = Vec::new();
        for j in first..frames.len() {
            let e = frames.at(j);
            if e > end as f64 {
                break;
            }
            if e > at {
                let d = self.step(layer, p, at, e);
                sum += d as f32;
                exact += d;
            }
            at = e;
            if (j - first).is_multiple_of(STRIDE) {
                stored.push((sum, exact));
            }
        }
        Sums {
            first,
            carried,
            stored,
        }
    }

    /// The drift at the last frame at or before `t`.
    fn drift(&self, layer: usize, s: &Sums, p: Playing, frames: &Passes, t: f32) -> f64 {
        let last = frames
            .up_to(t as f64 + FRAME_SLACK)
            .checked_sub(1)
            .filter(|&j| j >= s.first);
        let Some(j) = last else {
            return s.carried;
        };
        let i = ((j - s.first) / STRIDE).min(s.stored.len().saturating_sub(1));
        let Some(&(mut sum, mut exact)) = s.stored.get(i) else {
            return s.carried;
        };
        for m in s.first + i * STRIDE + 1..=j {
            let (from, to) = (frames.at(m - 1), frames.at(m));
            if to > from {
                let d = self.step(layer, p, from, to);
                sum += d as f32;
                exact += d;
            }
        }
        s.carried + sum as f64 - exact
    }

    /// `nu_at` with the frames' f32 rounding: `slot` 0 is the segment's state, 1 the one fading out.
    pub(super) fn nu_framed(&self, layer: usize, k: usize, slot: usize, p: Playing, t: f32) -> f64 {
        let seg = &self.layers[layer][k];
        let exact = self.nu_at(layer, p, seg.t0, t);
        match self
            .clock
            .as_ref()
            .and_then(|c| Some((c, c.layers[layer][k][slot].as_ref()?)))
        {
            Some((c, s)) => exact + self.drift(layer, s, p, &c.frames, t),
            None => exact,
        }
    }
}
