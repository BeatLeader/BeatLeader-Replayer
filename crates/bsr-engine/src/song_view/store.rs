use std::ops::Range;

/// Phones.
const MAX_BYTES: u64 = 32 << 20;
/// Frames per texel of each coarser level (means: a far stretch reads one texel a pixel).
pub(super) const LEVEL_1: u32 = 8;
pub(super) const LEVEL_2: u32 = 64;

pub(super) struct Store {
    pub(super) bins: u32,
    /// Level 0's frames.
    pub(super) frames: u32,
    /// Stored frames per second.
    pub(super) rate: f32,
    /// A song too long for the texture keeps the peak of `merge` frames per stored frame.
    pub(super) merge: u32,
    pub(super) per_row: u32,
    /// [offset, count] of levels 1 and 2 after level 0's frames.
    pub(super) levels: [[u32; 2]; 2],
    pub(super) rows: u32,
    /// Row-padded: rows x per_row x bins.
    pub(super) data: Vec<u8>,
    /// Per level, kept apart: a chunk's levels lie far from it.
    dirty: [Option<Range<u32>>; 3],
    /// Coarser levels keep the peak instead of the mean (for waveforms).
    pool_max: bool,
}

impl Store {
    /// None when even a frame's bins do not fit a row.
    pub(super) fn new(bins: u32, frames: u32, rate: f32, max: u32) -> Option<Store> {
        if bins == 0 || bins > max || frames == 0 || rate <= 0.0 {
            return None;
        }
        let per_row = max / bins;
        let max_rows = (max as u64).min(MAX_BYTES / (per_row * bins) as u64);
        let capacity = per_row as u64 * max_rows;
        let total = |n0: u64| n0 + n0.div_ceil(LEVEL_1 as u64) + n0.div_ceil(LEVEL_2 as u64);
        let mut merge = 1u32;
        while total((frames as u64).div_ceil(merge as u64)) > capacity {
            merge += 1;
        }
        let n0 = frames.div_ceil(merge);
        let n1 = n0.div_ceil(LEVEL_1);
        let n2 = n0.div_ceil(LEVEL_2);
        let rows = (n0 + n1 + n2).div_ceil(per_row);
        Some(Store {
            bins,
            frames: n0,
            rate: rate / merge as f32,
            merge,
            per_row,
            levels: [[n0, n1], [n0 + n1, n2]],
            rows,
            data: vec![0; (rows * per_row * bins) as usize],
            dirty: [None, None, None],
            pool_max: false,
        })
    }

    /// Single-bin store whose coarser levels keep the peak rather than the mean.
    pub(super) fn new_peaks(frames: u32, rate: f32, max: u32) -> Option<Store> {
        let mut s = Self::new(1, frames, rate, max)?;
        s.pool_max = true;
        Some(s)
    }

    pub(super) fn width(&self) -> u32 {
        self.per_row * self.bins
    }

    fn mark(&mut self, level: usize, range: Range<u32>) {
        if range.is_empty() {
            return;
        }
        let d = &mut self.dirty[level];
        *d = Some(match d.take() {
            Some(d) => d.start.min(range.start)..d.end.max(range.end),
            None => range,
        });
    }

    pub(super) fn mark_all(&mut self) {
        let [[o1, n1], [o2, n2]] = self.levels;
        self.dirty = [Some(0..self.frames), Some(o1..o1 + n1), Some(o2..o2 + n2)];
    }

    /// Frames `first..`, frame-major, in the song's own frame rate.
    pub(super) fn write(&mut self, first: u32, data: &[u8]) {
        let bins = self.bins as usize;
        let count = (data.len() / bins) as u32;
        if count == 0 || first >= self.frames * self.merge {
            return;
        }
        let (from, mut to) = (first / self.merge, first / self.merge);
        for (k, frame) in data.chunks_exact(bins).enumerate() {
            let s = (first + k as u32) / self.merge;
            if s >= self.frames {
                break;
            }
            let at = s as usize * bins;
            let stored = &mut self.data[at..at + bins];
            if self.merge == 1 {
                stored.copy_from_slice(frame);
            } else {
                stored
                    .iter_mut()
                    .zip(frame)
                    .for_each(|(a, &b)| *a = (*a).max(b));
            }
            to = s + 1;
        }
        self.mark(0, from..to);
        // the coarser levels over the frames written
        for (level, scale, [offset, count]) in
            [(1, LEVEL_1, self.levels[0]), (2, LEVEL_2, self.levels[1])]
        {
            let (a, b) = (from / scale, to.div_ceil(scale).min(count));
            for j in a..b {
                let frames = (j * scale..((j + 1) * scale).min(self.frames)).map(|f| f as usize);
                let n = frames.len() as u32;
                let at = (offset + j) as usize * bins;
                for bin in 0..bins {
                    if self.pool_max {
                        self.data[at + bin] = frames
                            .clone()
                            .map(|f| self.data[f * bins + bin])
                            .max()
                            .unwrap_or(0);
                    } else {
                        let sum: u32 = frames
                            .clone()
                            .map(|f| self.data[f * bins + bin] as u32)
                            .sum();
                        self.data[at + bin] = ((sum + n / 2) / n.max(1)) as u8;
                    }
                }
            }
            self.mark(level, offset + a..offset + b);
        }
    }

    /// Cleared.
    pub(super) fn take_dirty_rows(&mut self) -> Vec<Range<u32>> {
        let (per_row, rows) = (self.per_row, self.rows);
        let mut out: Vec<Range<u32>> = self
            .dirty
            .iter_mut()
            .filter_map(|d| d.take())
            .map(|d| d.start / per_row..d.end.div_ceil(per_row).min(rows))
            .filter(|r| !r.is_empty())
            .collect();
        out.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<u32>> = Vec::with_capacity(out.len());
        for r in out {
            match merged.last_mut() {
                Some(m) if r.start <= m.end => m.end = m.end.max(r.end),
                _ => merged.push(r),
            }
        }
        merged
    }
}
