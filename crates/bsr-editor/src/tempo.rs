use crate::model::Bpm;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub beat: f64,
    pub time: f64,
    pub bpm: f64,
}

/// v3 BPM events: beat 0 starts at 0 s with the first event at beat 0 if there is one, else the info BPM.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    pub regions: Vec<Region>,
}

impl TempoMap {
    pub fn new<'a>(info_bpm: f64, events: impl IntoIterator<Item = &'a Bpm>) -> TempoMap {
        let base = if info_bpm > 0.0 && info_bpm.is_finite() {
            info_bpm
        } else {
            120.0
        };
        let mut regions = vec![Region {
            beat: 0.0,
            time: 0.0,
            bpm: base,
        }];
        let mut events: Vec<&Bpm> = events
            .into_iter()
            .filter(|e| e.m > 0.0 && e.m.is_finite() && e.b >= 0.0)
            .collect();
        events.sort_by(|a, b| a.b.total_cmp(&b.b));
        for e in events {
            let last = *regions.last().unwrap();
            if e.b <= last.beat {
                regions.last_mut().unwrap().bpm = e.m;
                continue;
            }
            regions.push(Region {
                beat: e.b,
                time: last.time + (e.b - last.beat) * 60.0 / last.bpm,
                bpm: e.m,
            });
        }
        TempoMap { regions }
    }

    fn by_beat(&self, beat: f64) -> &Region {
        let i = self.regions.partition_point(|r| r.beat <= beat);
        &self.regions[i.saturating_sub(1)]
    }

    fn by_time(&self, time: f64) -> &Region {
        let i = self.regions.partition_point(|r| r.time <= time);
        &self.regions[i.saturating_sub(1)]
    }

    pub fn time(&self, beat: f64) -> f64 {
        let r = self.by_beat(beat);
        r.time + (beat - r.beat) * 60.0 / r.bpm
    }

    pub fn beat(&self, time: f64) -> f64 {
        let r = self.by_time(time);
        r.beat + (time - r.time) * r.bpm / 60.0
    }

    pub fn bpm_at(&self, beat: f64) -> f64 {
        self.by_beat(beat).bpm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_convert_both_ways() {
        let events = [Bpm { b: 0.0, m: 120.0 }, Bpm { b: 8.0, m: 60.0 }];
        let map = TempoMap::new(100.0, &events);
        assert_eq!(map.time(8.0), 4.0);
        assert_eq!(map.time(9.0), 5.0);
        assert!((map.beat(5.5) - 9.5).abs() < 1e-9);
        assert_eq!(map.bpm_at(3.0), 120.0);
    }

    #[test]
    fn info_bpm_without_events() {
        let map = TempoMap::new(150.0, &[]);
        assert!((map.time(150.0) - 60.0).abs() < 1e-9);
    }
}
