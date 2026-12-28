use super::{Segment, Sim, BURST_INDEX_BASE, SEGMENT_INDEX_STRIDE};
use crate::shape::BatchSlot;

/// The run's frames are unknown: rate emissions batch on this one.
pub(super) const NOMINAL_FRAME: f64 = 1.0 / 90.0;

impl Sim {
    /// Its place in the StartModules call that emitted it, for a BurstSpread shape.
    pub(super) fn batch_slot(&self, k: u64, birth: f64) -> Option<BatchSlot> {
        if !self.shape.as_ref()?.burst_spread() {
            return None;
        }
        if let Some(link) = &self.sub_emitter {
            let per_trigger = if self.emission_disabled {
                1
            } else {
                self.bursts.iter().map(|b| b.count).sum()
            };
            let index = match link.kind {
                1 => k % 256,
                2 => k % 4096,
                _ => return None,
            };
            return Some(BatchSlot {
                index,
                count: per_trigger,
            });
        }
        let local = k % SEGMENT_INDEX_STRIDE;
        let segment = self.segments().into_iter().find(|s| s.2 == k - local)?;
        let burst = local >= BURST_INDEX_BASE;
        if self.cap_binds {
            return self.scheduled_slot(segment, k, birth, burst);
        }
        if burst {
            self.burst_slot(local - BURST_INDEX_BASE)
        } else {
            let (from, to) = nominal_frame(segment, birth);
            let (k0, k1) = self.rate_grid(segment, from, to)?;
            Some(BatchSlot {
                index: (local as i64 - k0).max(0) as u64,
                count: (k1 - k0 + 1) as u64,
            })
        }
    }

    /// Bursts at one time emit together.
    fn burst_slot(&self, q: u64) -> Option<BatchSlot> {
        let s = q % self.burst_per_loop.max(1);
        let hit = self
            .bursts
            .iter()
            .find(|b| s >= b.slot && s < b.slot + b.count)?;
        let together = self.bursts.iter().filter(|b| b.time == hit.time);
        let first = together.clone().map(|b| b.slot).min()?;
        Some(BatchSlot {
            index: s - first,
            count: together.map(|b| b.count).sum(),
        })
    }

    /// Under the cap the schedule holds what each call really emitted.
    fn scheduled_slot(
        &self,
        segment: Segment,
        k: u64,
        birth: f64,
        burst: bool,
    ) -> Option<BatchSlot> {
        let schedule = self.schedule.as_ref()?;
        let (from, to) = if burst {
            (birth - 1e-9, birth + 1e-9)
        } else {
            nominal_frame(segment, birth)
        };
        let lo = schedule.births.partition_point(|&b| b < from);
        let hi = schedule.births.partition_point(|&b| b <= to);
        let i = schedule.indices[lo..hi].iter().position(|&x| x == k)?;
        Some(BatchSlot {
            index: i as u64,
            count: (hi - lo) as u64,
        })
    }
}

fn nominal_frame(segment: Segment, birth: f64) -> (f64, f64) {
    let from = segment.0 + ((birth - segment.0) / NOMINAL_FRAME).floor() * NOMINAL_FRAME;
    (from, from + NOMINAL_FRAME - 1e-9)
}
