//! When BeatLeader's replayer delivers a note event, and the clocks the cut effects age on.

use bsr_format::bsor::{NoteEvent, NoteEventType};

/// NoteCutCoreEffectsSpawner skips the effects of a cut delivered more than this after its note.
pub(crate) const LATE_CUT: f32 = 0.5;
/// The throttle is decided long before.
const LEVEL_SCAN_MAX: usize = 2000;

/// A pcref run's own, or the replay's recorded frames.
#[derive(Clone, Copy)]
pub struct Timeline<'a> {
    pub times: &'a [f32],
    /// FrameDetail deltaTimes (NaN: not recorded).
    pub dts: Option<&'a [f32]>,
    /// The harness's capture crossings, ascending.
    pub freezes: &'a [f32],
    pub run_clock: bool,
}

fn lower_bound(a: &[f32], t: f32) -> usize {
    a.partition_point(|&x| x < t)
}

fn index_of_frame(a: &[f32], t: f32) -> Option<usize> {
    let k = lower_bound(a, t);
    (k < a.len() && a[k] == t).then_some(k)
}

impl Timeline<'_> {
    pub fn is_freeze_crossing(&self, ft: f32) -> bool {
        self.freezes.iter().any(|&f| (f - ft).abs() < 1e-6)
    }

    /// (at, seen) of an event leaving BeatLeader's replayer queue at `t`.
    pub fn delivery(&self, t: f32) -> (f32, f32) {
        let f = self.times;
        if f.is_empty() {
            return (t, t);
        }
        let k = lower_bound(f, t);
        if k >= f.len() || (!self.run_clock && k == 0) {
            return (t, t);
        }
        let seen = f[k];
        let index = if k + 1 >= f.len() || self.is_freeze_crossing(f[k]) {
            k
        } else {
            k + 1
        };
        (f[index], seen)
    }

    /// Time.timeSinceLevelLoad
    pub(super) fn level_elapsed(&self, a: f32, b: f32, ts: f32) -> f32 {
        let plain = (b - a) / ts;
        let Some(dts) = self.dts else { return plain };
        let f = self.times;
        let (Some(i), Some(j)) = (index_of_frame(f, a), index_of_frame(f, b)) else {
            return plain;
        };
        if j < i || j - i > LEVEL_SCAN_MAX {
            return plain;
        }
        (i + 1..=j)
            .map(|k| {
                if dts[k].is_finite() {
                    dts[k]
                } else {
                    (f[k] - f[k - 1]) / ts
                }
            })
            .sum()
    }

    /// The real seconds a Time.deltaTime integrator saw; at a capture (`freeze`: the crossing
    /// frame's song time) the FrameDetail deltaTimes through the crossing frame.
    pub(super) fn real_elapsed(&self, f0: f32, t: f32, ts: f32, freeze: Option<f32>) -> f32 {
        let plain = (t - f0) / ts;
        let (Some(dts), Some(fz)) = (self.dts, freeze) else {
            return plain;
        };
        if (t - fz).abs() >= 1e-3 || f0 >= fz {
            return plain;
        }
        let f = self.times;
        let Some(end) = index_of_frame(f, fz).filter(|&e| e >= 1 && dts[e].is_finite()) else {
            return plain;
        };
        let excess = dts[end] - (f[end] - f[end - 1]) / ts;
        let Some(start) = index_of_frame(f, f0) else {
            return plain + excess;
        };
        let mut sum = 0.0;
        for k in start + 1..=end {
            if !dts[k].is_finite() {
                return plain + excess;
            }
            sum += dts[k];
        }
        sum
    }
}

/// The replay loader's rule (old replays carry bombs as ids ending in 9 / 99, or −1).
pub(crate) fn is_bomb(n: &NoteEvent) -> bool {
    matches!(n.event_type, NoteEventType::Bomb)
        || n.note_id == -1
        || (n.note_id > 0 && n.note_id < 100_000 && (n.note_id % 100 == 99 || n.note_id % 10 == 9))
}

/// NoteEvent.CutTime (spawnTime − timeDeviation for cuts) as a running maximum: the queue stops at
/// the first event not reached.
pub(crate) fn queue_times(notes: &[NoteEvent]) -> Vec<f32> {
    let mut run = f32::NEG_INFINITY;
    notes
        .iter()
        .map(|n| {
            let deviation = match (&n.event_type, &n.cut) {
                (NoteEventType::Good | NoteEventType::Bad, Some(c)) => c.time_deviation,
                _ => 0.0,
            };
            let cut = if n.spawn_time.is_finite() && deviation.is_finite() {
                n.spawn_time - deviation
            } else {
                n.event_time
            };
            run = run.max(cut);
            run
        })
        .collect()
}
