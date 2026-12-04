//! The replay's cuts for the editor's histograms.

use std::collections::HashSet;
use std::sync::Arc;

use bsr_shell_hud::hit_scores::{self, HitKind};
use serde_json::json;

use super::{Cut, HsvStats};
use crate::app::App;

/// Seconds of hit score records read per step; steps per frame.
const WINDOW_SECONDS: f64 = 10.0;
const WINDOWS_PER_STEP: usize = 3;

#[derive(Default)]
pub(super) enum Gather {
    #[default]
    Idle,
    Running {
        serial: u32,
        t: f64,
        end: f64,
        stats: HsvStats,
        seen: HashSet<u64>,
    },
    Done {
        serial: u32,
        stats: Arc<HsvStats>,
    },
}

impl App {
    /// Three 10 s windows of hit score records a frame, once per load.
    pub(in crate::app) fn hsv_stats_step(&mut self) {
        let timeline = self
            .timeline
            .as_ref()
            .filter(|t| t.0 == self.serial)
            .and_then(|t| t.1.clone());
        let (Some(timeline), true) = (timeline, self.has_replay_session()) else {
            return;
        };
        let (Some(first), Some(last)) = (
            timeline.notes.first().map(|n| n[0]),
            timeline.notes.last().map(|n| n[0]),
        ) else {
            return;
        };
        let serial = self.serial;
        let fresh = match &self.hsv.gather {
            Gather::Idle => true,
            Gather::Running { serial: s, .. } | Gather::Done { serial: s, .. } => *s != serial,
        };
        if fresh {
            self.hsv.gather = Gather::Running {
                serial,
                t: first - 2.0,
                end: last + 3.0,
                stats: HsvStats::default(),
                seen: HashSet::new(),
            };
        }
        for _ in 0..WINDOWS_PER_STEP {
            let Gather::Running {
                t,
                end,
                stats,
                seen,
                ..
            } = &mut self.hsv.gather
            else {
                return;
            };
            let records: Vec<f64> = self
                .player
                .hit_scores((*t + WINDOW_SECONDS) as f32, WINDOW_SECONDS as f32)
                .into_iter()
                .map(f64::from)
                .collect();
            for k in 0..records.len() / hit_scores::RECORD_LEN {
                let record = hit_scores::decode(&records, k);
                if !seen.insert(record.event.to_bits()) {
                    continue;
                }
                match record.kind {
                    Some(HitKind::Good) => stats.cuts.push(Cut {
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
                    Some(HitKind::Miss) => stats.misses += 1,
                    Some(HitKind::Bad) => stats.bad += 1,
                    Some(HitKind::Bomb) => stats.bombs += 1,
                    None => {}
                }
            }
            *t += WINDOW_SECONDS;
            if *t > *end {
                let stats = Arc::new(std::mem::take(stats));
                self.event("hsvStats", json!({"cuts": stats.cuts.len(), "misses": stats.misses, "bad": stats.bad, "bombs": stats.bombs}));
                self.hsv.gather = Gather::Done { serial, stats };
                return;
            }
        }
    }
}
