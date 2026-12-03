//! The frame timeline the frame-quantized effects run on, and the color boost timeline.
//!
//! The game delivers every event <= the frame's song time in BeatmapCallbacksUpdater.LateUpdate, so effects that start
//! when an event arrives (tween restarts, laser speed changes, per-frame `lastFrameDeltaSongTime` integration) depend on
//! the session's frames: the replay's recorded frames, or a pcref run's own.

use crate::umath::{d, st};

#[derive(Clone, Debug, Default)]
pub struct Clock {
    /// Ascending; empty (fewer than two) means every query falls back to the event time.
    frames: Vec<f32>,
}

impl Clock {
    pub fn new(mut frames: Vec<f32>) -> Clock {
        frames.retain(|t| t.is_finite());
        frames.sort_by(f32::total_cmp);
        if frames.len() < 2 {
            frames.clear();
        }
        Clock { frames }
    }

    pub fn frames(&self) -> &[f32] {
        &self.frames
    }

    /// First index whose frame time is >= t.
    #[inline]
    fn lower_bound(&self, t: f32) -> usize {
        self.frames.partition_point(|&f| f < t)
    }

    /// Last index whose frame time is <= t.
    #[inline]
    pub fn last_at_or_before(&self, t: f32) -> Option<usize> {
        self.frames.partition_point(|&f| f <= t).checked_sub(1)
    }

    /// The song time an event at `t` reaches the effects: the first frame at or past it; `t` itself before the first
    /// frame (the pre-start ManualUpdate), past the last, or without frames.
    pub fn delivery_time(&self, t: f32) -> f32 {
        let k = self.lower_bound(t);
        if k > 0 && k < self.frames.len() {
            self.frames[k]
        } else {
            t
        }
    }

    /// The song time Update sees in the frame that delivers an event at `t` (the previous frame's); `t` where
    /// delivery_time returns `t`.
    pub fn frame_before(&self, t: f32) -> f32 {
        let k = self.lower_bound(t);
        if k > 0 && k < self.frames.len() {
            self.frames[k - 1]
        } else {
            t
        }
    }

    /// A float an Update integrates per frame (`x += lastFrameDeltaSongTime * rate`), from `x` at frame time `t0` to
    /// `t`: the delta is a float, the sum stored as a float (Mono evaluates the statement in double). Between frames it
    /// moves on linearly; closed form when `t0` is not a frame.
    pub fn float_sum(&self, x: f32, rate: f32, t0: f32, t: f32) -> f64 {
        let f = &self.frames;
        let Some(k0) = self.last_at_or_before(t0).filter(|&k| f[k] == t0) else {
            return d(x) + d(rate) * (d(t) - d(t0));
        };
        let mut x = x;
        let mut k = k0 + 1;
        while k < f.len() && f[k] <= t {
            x = st(d(x) + d(st(d(f[k]) - d(f[k - 1]))) * d(rate));
            k += 1;
        }
        d(x) + d(rate) * (d(t) - d(f[k - 1]))
    }

    /// The per-frame values of [`Clock::float_sum`] from frame time `t0` through the last frame at or before `until`;
    /// returns `t0`'s frame index, None when `t0` is not a frame.
    pub fn float_series(&self, x0: f32, rate: f32, t0: f32, until: f32, out: &mut Vec<f32>) -> Option<usize> {
        out.clear();
        let f = &self.frames;
        let k0 = self.last_at_or_before(t0).filter(|&k| f[k] == t0)?;
        let end = self.last_at_or_before(until).unwrap_or(0).min(f.len() - 1).max(k0);
        let mut x = x0;
        out.push(x);
        for k in k0 + 1..=end {
            x = st(d(x) + d(st(d(f[k]) - d(f[k - 1]))) * d(rate));
            out.push(x);
        }
        Some(k0)
    }
}

/// Color boost over song time. The effects act on a change of state only (they compare with their current boost), so
/// `toggles` keeps the times the state changes.
#[derive(Clone, Debug, Default)]
pub struct BoostTimeline {
    /// (time, on), ascending, equal times in event order.
    events: Vec<(f32, bool)>,
    pub toggles: Vec<f32>,
}

impl BoostTimeline {
    pub fn new(mut events: Vec<(f32, bool)>) -> BoostTimeline {
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut toggles = Vec::new();
        let mut on = false;
        for &(t, b) in &events {
            if b != on {
                on = b;
                toggles.push(t);
            }
        }
        BoostTimeline { events, toggles }
    }

    /// The last boost event at or before `t`.
    pub fn active_at(&self, t: f32) -> bool {
        let n = self.events.partition_point(|e| e.0 <= t);
        n > 0 && self.events[n - 1].1
    }

    /// The latest boost change at or before `t`.
    pub fn last_toggle_at_or_before(&self, t: f32) -> Option<f32> {
        let n = self.toggles.partition_point(|&x| x <= t);
        n.checked_sub(1).map(|i| self.toggles[i])
    }

    /// How many boost changes fall in (after, up_to].
    pub fn toggles_in(&self, after: f32, up_to: f32) -> usize {
        if up_to <= after {
            return 0;
        }
        self.toggles.partition_point(|&x| x <= up_to) - self.toggles.partition_point(|&x| x <= after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_and_float_sum() {
        let c = Clock::new(vec![0.0, 0.1, 0.2, 0.3]);
        assert_eq!(c.delivery_time(0.15), 0.2);
        assert_eq!(c.delivery_time(0.2), 0.2);
        assert_eq!(c.delivery_time(-1.0), -1.0);
        assert_eq!(c.delivery_time(0.5), 0.5);
        assert_eq!(c.frame_before(0.15), 0.1);
        // 10/s from frame 0.1: frames 0.2 and 0.3 add their deltas, then linear.
        let x = c.float_sum(0.0, 10.0, 0.1, 0.35);
        assert!((x - 2.5).abs() < 1e-5, "{x}");
        // Not a frame: closed form.
        assert!((c.float_sum(1.0, 10.0, 0.15, 0.25) - 2.0).abs() < 1e-6);
        let mut s = Vec::new();
        assert_eq!(c.float_series(0.0, 10.0, 0.1, 0.25, &mut s), Some(1));
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn boost_toggles() {
        let b = BoostTimeline::new(vec![(1.0, true), (2.0, true), (3.0, false), (4.0, false)]);
        assert_eq!(b.toggles, vec![1.0, 3.0]);
        assert!(!b.active_at(0.5));
        assert!(b.active_at(2.5));
        assert!(!b.active_at(3.0));
        assert_eq!(b.toggles_in(0.5, 3.0), 2);
        assert_eq!(b.toggles_in(1.0, 3.0), 1);
    }
}
