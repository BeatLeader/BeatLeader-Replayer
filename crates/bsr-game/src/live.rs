//! The live window: which objects exist at a song time, without scanning the map.
//!
//! Objects are ordered by spawn time; each has an upper bound of its life. During playback the set advances
//! incrementally (new spawns from a cursor, ended objects dropped); a seek (back, or forward by more than
//! [`REBUILD_GAP`]) rebuilds it from a chunked index: the objects spawned at or before `t` are a prefix, and per chunk of
//! [`CHUNK`] objects the latest end lets whole chunks be skipped.

/// Objects per chunk of the rebuild index.
const CHUNK: usize = 64;
/// A forward jump longer than this rebuilds instead of streaming every spawn in between.
const REBUILD_GAP: f32 = 2.0;

/// The spawn-ordered index of one object kind.
#[derive(Clone, Debug, Default)]
pub(crate) struct Schedule {
    /// Object index by spawn order.
    order: Vec<u32>,
    spawn: Vec<f32>,
    end: Vec<f32>,
    chunk_end: Vec<f32>,
}

impl Schedule {
    /// `spans`: (spawn time, end bound) per object index.
    pub(crate) fn new(spans: impl Iterator<Item = (f32, f32)>) -> Schedule {
        let spans: Vec<(f32, f32)> = spans.collect();
        let mut order: Vec<u32> = (0..spans.len() as u32).collect();
        order.sort_by(|&a, &b| spans[a as usize].0.total_cmp(&spans[b as usize].0).then(a.cmp(&b)));
        let spawn: Vec<f32> = order.iter().map(|&i| spans[i as usize].0).collect();
        let end: Vec<f32> = order.iter().map(|&i| spans[i as usize].1).collect();
        let chunk_end = end.chunks(CHUNK).map(|c| c.iter().copied().fold(f32::NEG_INFINITY, f32::max)).collect();
        Schedule { order, spawn, end, chunk_end }
    }

    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }
}

/// The live objects of one kind with per-object state `S` (kept while the object stays live).
#[derive(Clone, Debug)]
pub(crate) struct LiveSet<S> {
    /// (spawn-order position, state), ascending.
    pub(crate) entries: Vec<(u32, S)>,
    cursor: usize,
    last: f32,
    valid: bool,
}

impl<S: Default> Default for LiveSet<S> {
    fn default() -> LiveSet<S> {
        LiveSet { entries: Vec::new(), cursor: 0, last: 0.0, valid: false }
    }
}

impl<S: Default> LiveSet<S> {
    pub(crate) fn update(&mut self, sched: &Schedule, t: f32) {
        if !self.valid || t < self.last || t - self.last > REBUILD_GAP {
            self.rebuild(sched, t);
        } else {
            while self.cursor < sched.len() && sched.spawn[self.cursor] <= t {
                if sched.end[self.cursor] > t {
                    self.entries.push((self.cursor as u32, S::default()));
                }
                self.cursor += 1;
            }
            self.entries.retain(|e| sched.end[e.0 as usize] > t);
        }
        self.last = t;
        self.valid = true;
    }

    fn rebuild(&mut self, sched: &Schedule, t: f32) {
        self.entries.clear();
        let hi = sched.spawn.partition_point(|&s| s <= t);
        for (c, &chunk_end) in sched.chunk_end.iter().enumerate() {
            let lo = c * CHUNK;
            if lo >= hi {
                break;
            }
            if chunk_end <= t {
                continue;
            }
            for p in lo..(lo + CHUNK).min(hi) {
                if sched.end[p] > t {
                    self.entries.push((p as u32, S::default()));
                }
            }
        }
        self.cursor = hi;
    }

    #[inline]
    pub(crate) fn object(sched: &Schedule, entry: u32) -> u32 {
        sched.order[entry as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_equals_rebuild() {
        // 1000 objects, spawn i · 0.1, lives 1..4 s (one 60 s wall-like object).
        let spans: Vec<(f32, f32)> = (0..1000).map(|i| (i as f32 * 0.1, i as f32 * 0.1 + if i == 7 { 60.0 } else { 1.0 + (i % 4) as f32 })).collect();
        let sched = Schedule::new(spans.iter().copied());
        let mut inc: LiveSet<()> = LiveSet::default();
        let mut t = 0.0f32;
        while t < 100.0 {
            inc.update(&sched, t);
            let mut fresh: LiveSet<()> = LiveSet::default();
            fresh.update(&sched, t);
            let a: Vec<u32> = inc.entries.iter().map(|e| e.0).collect();
            let b: Vec<u32> = fresh.entries.iter().map(|e| e.0).collect();
            assert_eq!(a, b, "t {t}");
            let brute: Vec<u32> = (0..1000u32).filter(|&p| sched.spawn[p as usize] <= t && sched.end[p as usize] > t).collect();
            assert_eq!(a, brute, "t {t}");
            t += 0.0137;
        }
    }
}
