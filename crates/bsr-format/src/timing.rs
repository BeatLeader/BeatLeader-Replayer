//! The game's BpmTimeProcessor. v2/v3 BPM changes always get a seed region (0 s, beat 0, start BPM); a first change at
//! beat 0 replaces the start BPM. v4 audio data regions carry their own start times, and only a first region at beat 0
//! is seeded. Mono evaluates each float expression in double and rounds at the stores: regions are f32, the math f64.

use crate::beatmap::{Beatmap, MapVersion};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BpmRegion {
    pub start_time: f32,
    pub start_beat: f32,
    pub bpm: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BpmTimeline {
    pub start_bpm: f32,
    pub regions: Vec<BpmRegion>,
}

impl BpmTimeline {
    /// v4 difficulties use their audio data; v2/v3 their BPM events (the game's v2/v3 loaders never read audio data).
    pub fn new(beatmap: &Beatmap, info_bpm: f32) -> BpmTimeline {
        if beatmap.version != MapVersion::V4 {
            let changes: Vec<(f32, f32, f32)> = beatmap
                .bpm_events
                .iter()
                .map(|e| (e.beat, e.bpm, 0.0))
                .collect();
            return Self::build(info_bpm, &changes, false);
        }
        let Some(audio) = beatmap
            .audio_data
            .as_ref()
            .filter(|a| !a.regions.is_empty() && a.song_frequency > 0)
        else {
            return Self::build(info_bpm, &[], false);
        };
        let freq = audio.song_frequency as f64;
        let changes: Vec<(f32, f32, f32)> = audio
            .regions
            .iter()
            .map(|r| {
                let samples = (r.end_sample as f64 - r.start_sample as f64) / freq;
                let bpm = ((r.end_beat as f64 - r.start_beat as f64) / samples) * 60.0;
                (
                    r.start_beat,
                    bpm as f32,
                    (r.start_sample as f64 / freq) as f32,
                )
            })
            .collect();
        Self::build(info_bpm, &changes, true)
    }

    fn build(info_bpm: f32, changes: &[(f32, f32, f32)], known_starts: bool) -> BpmTimeline {
        let mut start_bpm = info_bpm;
        let mut regions: Vec<BpmRegion> = Vec::new();
        if let Some(&(first_beat, first_bpm, _)) = changes.first() {
            let first_at_zero = first_beat == 0.0;
            if first_at_zero {
                start_bpm = first_bpm;
            }
            if first_at_zero || !known_starts {
                regions.push(BpmRegion {
                    start_time: 0.0,
                    start_beat: 0.0,
                    bpm: start_bpm,
                });
            }
            for &(beat, bpm, start) in &changes[if first_at_zero { 1 } else { 0 }..] {
                let start_time = match regions.last() {
                    // a zero v4 start time counts as missing and is computed
                    Some(prev) if !known_starts || start == 0.0 => {
                        (prev.start_time as f64
                            + ((beat as f64 - prev.start_beat as f64) / prev.bpm as f64) * 60.0)
                            as f32
                    }
                    _ => start,
                };
                regions.push(BpmRegion {
                    start_time,
                    start_beat: beat,
                    bpm,
                });
            }
        }
        BpmTimeline { start_bpm, regions }
    }

    fn region(&self, past: impl Fn(&BpmRegion) -> bool) -> BpmRegion {
        let mut cur = BpmRegion {
            start_time: 0.0,
            start_beat: 0.0,
            bpm: self.start_bpm,
        };
        for (i, r) in self.regions.iter().enumerate() {
            if i > 0 && past(r) {
                break;
            }
            cur = *r;
        }
        cur
    }

    /// BpmTimeProcessor.ConvertBeatToTime.
    pub fn beat_to_time(&self, beat: f32) -> f32 {
        let r = self.region(|r| r.start_beat >= beat);
        (r.start_time as f64 + ((beat as f64 - r.start_beat as f64) / r.bpm as f64) * 60.0) as f32
    }

    pub fn time_to_beat(&self, time: f32) -> f32 {
        let r = self.region(|r| r.start_time > time);
        (r.start_beat as f64 + (time as f64 - r.start_time as f64) * r.bpm as f64 / 60.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_style_changes() {
        let t = BpmTimeline::build(120.0, &[(8.0, 60.0, 0.0)], false);
        assert_eq!(t.beat_to_time(4.0), 2.0);
        assert_eq!(t.beat_to_time(8.0), 4.0);
        assert_eq!(t.beat_to_time(10.0), 6.0);
        assert_eq!(t.time_to_beat(6.0), 10.0);
        // a first change at beat 0 replaces the start BPM
        let t = BpmTimeline::build(120.0, &[(0.0, 100.0, 0.0)], false);
        assert_eq!(t.beat_to_time(100.0), 60.0);
    }

    #[test]
    fn v4_regions() {
        let t = BpmTimeline::build(999.0, &[(0.0, 120.0, 0.0), (20.0, 60.0, 10.0)], true);
        assert_eq!(t.start_bpm, 120.0);
        assert_eq!(t.beat_to_time(10.0), 5.0);
        assert_eq!(t.beat_to_time(25.0), 15.0);
    }
}
