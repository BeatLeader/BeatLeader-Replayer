use std::collections::HashSet;

use super::record::{decode, HitKind, RECORD_LEN};
use crate::hsv::Gameplay;

/// A good cut as the Hit scores editor's bars count it: the final scores, `td` = |cut normal z|.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutSample {
    pub gameplay: Option<Gameplay>,
    pub total: f64,
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub td: f64,
}

/// The replay's good cuts and miss / bad-cut / bomb counts, gathered from windows of hit score records that may overlap
/// (each event counts once).
#[derive(Clone, Debug, Default)]
pub struct CutStats {
    pub cuts: Vec<CutSample>,
    pub misses: usize,
    pub bad: usize,
    pub bombs: usize,
    seen: HashSet<u64>,
}

impl CutStats {
    /// Player.hit_scores' records.
    pub fn add(&mut self, records: &[f64]) {
        for k in 0..records.len() / RECORD_LEN {
            let record = decode(records, k);
            if !self.seen.insert(record.event.to_bits()) {
                continue;
            }
            match record.kind {
                Some(HitKind::Good) => self.cuts.push(CutSample {
                    gameplay: record.gameplay,
                    total: record.before
                        + record.center
                        + record.after_final
                        + record.definition.fixed,
                    before: record.before,
                    center: record.center,
                    after: record.after_final,
                    td: record.cut_normal[2].abs(),
                }),
                Some(HitKind::Miss) => self.misses += 1,
                Some(HitKind::Bad) => self.bad += 1,
                Some(HitKind::Bomb) => self.bombs += 1,
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: f64, event: f64, before: f64, after_final: f64) -> Vec<f64> {
        let mut r = vec![0.0; RECORD_LEN];
        r[0] = kind;
        r[2] = event;
        r[12] = before;
        r[13] = 15.0;
        r[16] = after_final;
        r[24] = 5.0;
        r[27] = -0.25;
        r
    }

    #[test]
    fn counts_each_event_once() {
        let mut stats = CutStats::default();
        let window = [record(0.0, 1.0, 70.0, 30.0), record(2.0, 2.0, 0.0, 0.0)].concat();
        stats.add(&window);
        stats.add(
            &[
                window.clone(),
                record(1.0, 3.0, 0.0, 0.0),
                record(3.0, 4.0, 0.0, 0.0),
            ]
            .concat(),
        );
        assert_eq!(
            (stats.cuts.len(), stats.misses, stats.bad, stats.bombs),
            (1, 1, 1, 1)
        );
        let cut = stats.cuts[0];
        assert_eq!((cut.total, cut.after, cut.td), (120.0, 30.0, 0.25));
        assert_eq!(cut.gameplay, Some(Gameplay::Normal));
    }
}
