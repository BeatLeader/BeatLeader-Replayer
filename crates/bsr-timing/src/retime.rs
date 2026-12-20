use crate::SongAnalysis;

// Beat divisions from coarse to fine (map-review study): the first whose nearest point is within
// min(25 ms, a third of its step) of the onset wins.
pub const LADDER: [u32; 12] = [1, 2, 4, 3, 8, 6, 16, 12, 32, 24, 5, 10];
const SEARCH_BEATS: f64 = 0.2;
const MAX_SNAP: f64 = 0.025;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retime {
    pub time: f64,
    // beats from `beat_origin`, a multiple of 1 / division
    pub beat: f64,
    pub division: u32,
    pub onset_time: f64,
    pub onset_strength: f32,
}

// `beat_origin`: the time of any beat of the grid around the note (e.g. its BPM region's start when that sits on a
// whole beat); `beat_len`: seconds per beat there.
pub fn snap_ladder_retime(
    analysis: &SongAnalysis,
    note_time: f64,
    beat_origin: f64,
    beat_len: f64,
    prev: Option<f64>,
    next: Option<f64>,
) -> Option<Retime> {
    if beat_len <= 0.0 {
        return None;
    }
    let mut lo = note_time - SEARCH_BEATS * beat_len;
    let mut hi = note_time + SEARCH_BEATS * beat_len;
    if let Some(p) = prev {
        lo = lo.max(p);
    }
    if let Some(n) = next {
        hi = hi.min(n);
    }
    let first = analysis.onsets.partition_point(|o| o.time <= lo);
    let onset = analysis.onsets[first..]
        .iter()
        .take_while(|o| o.time < hi)
        .max_by(|x, y| x.strength.total_cmp(&y.strength))?;
    let beat = (onset.time - beat_origin) / beat_len;
    for &division in &LADDER {
        let d = division as f64;
        let step = beat_len / d;
        let snapped = (beat * d).round() / d;
        let time = beat_origin + snapped * beat_len;
        if (time - onset.time).abs() <= MAX_SNAP.min(step / 3.0) {
            return Some(Retime {
                time,
                beat: snapped,
                division,
                onset_time: onset.time,
                onset_strength: onset.strength,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Band, Onset};

    fn with_onsets(list: &[(f64, f32)]) -> SongAnalysis {
        SongAnalysis {
            onsets: list
                .iter()
                .map(|&(time, strength)| Onset {
                    time,
                    strength,
                    band: Band::Mid,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn coarsest_division_wins() {
        // 120 BPM: beat 0.5 s; an onset 8 ms after beat 3 snaps to the whole beat
        let a = with_onsets(&[(1.508, 0.9), (1.45, 0.2)]);
        let r = snap_ladder_retime(&a, 1.45, 0.0, 0.5, None, None).unwrap();
        assert_eq!(r.division, 1);
        assert!((r.time - 1.5).abs() < 1e-9);
        assert_eq!(r.onset_time, 1.508);
    }

    #[test]
    fn triplet_beats_sixteenth() {
        // 2/3 of a beat at 120 BPM = 0.3333 s past the beat; 1/4 points are 83 ms away
        let a = with_onsets(&[(2.0 + 0.3335, 1.0)]);
        let r = snap_ladder_retime(&a, 2.3, 0.0, 0.5, None, None).unwrap();
        assert_eq!(r.division, 3);
        assert!((r.beat - (4.0 + 2.0 / 3.0)).abs() < 1e-9);
    }

    #[test]
    fn neighbours_bound_the_search() {
        let a = with_onsets(&[(1.0, 1.0), (1.0655, 0.4)]);
        let r = snap_ladder_retime(&a, 1.1, 0.0, 0.5, Some(1.02), None).unwrap();
        assert_eq!(r.onset_time, 1.0655);
        assert_eq!(r.division, 8);
    }

    #[test]
    fn nothing_qualifies() {
        assert!(snap_ladder_retime(&with_onsets(&[]), 1.0, 0.0, 0.5, None, None).is_none());
        // the only onset lies outside ±0.2 beat
        let a = with_onsets(&[(1.2, 1.0)]);
        assert!(snap_ladder_retime(&a, 1.0, 0.0, 0.5, None, None).is_none());
    }
}
