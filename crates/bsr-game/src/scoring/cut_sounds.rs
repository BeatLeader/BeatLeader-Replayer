//! NoteCutSoundEffectManager.HandleNoteWasSpawned: which notes get a cut sound

use bsr_format::beatmap::ColorType;

use crate::level::time_rows::GameplayType;
use crate::level::{Level, NoteDef, NoteResult};
use crate::replay::Tracked;
use crate::unity_math::d;

/// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset
pub(crate) const BEAT_ALIGN_OFFSET: f32 = 0.185;
const SAME_TIME: f32 = 0.001;
pub(crate) const TWO_NOTES_MUL: f32 = 0.9;
pub(crate) const DENSE_MUL: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutSound {
    pub note: u32,
    pub time: f32,
    pub color: ColorType,
    pub short: bool,
    pub mult: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SoundNote {
    pub time: f32,
    pub spawn_time: f32,
    pub color: ColorType,
    pub gameplay: GameplayType,
    pub fake: bool,
    pub time_to_prev_color_note: f32,
}

impl From<&NoteDef> for SoundNote {
    fn from(n: &NoteDef) -> SoundNote {
        SoundNote {
            time: n.time,
            spawn_time: n.spawn_time,
            color: n.color,
            gameplay: n.gameplay,
            fake: n.fake,
            time_to_prev_color_note: n.time_to_prev_color_note,
        }
    }
}

fn supported(n: &SoundNote) -> bool {
    !n.fake && n.color != ColorType::None && n.gameplay != GameplayType::BurstSliderElement
}

fn slot(c: ColorType) -> usize {
    if c == ColorType::A {
        0
    } else {
        1
    }
}

/// The level's cut sounds in the order the game creates them.
pub fn cut_sounds(level: &Level) -> Vec<CutSound> {
    let notes: Vec<SoundNote> = level.notes.iter().map(SoundNote::from).collect();
    cut_sounds_of(&notes, level.mods.noodle || level.mods.chroma)
}

/// [`cut_sounds`] over `notes`; `heck`: Heck's NoteCutSoundDelayer (note-time order).
pub(crate) fn cut_sounds_of(notes: &[SoundNote], heck: bool) -> Vec<CutSound> {
    let mut order: Vec<u32> = (0..notes.len() as u32)
        .filter(|&i| supported(&notes[i as usize]))
        .collect();
    if heck {
        order.sort_by(|&a, &b| {
            notes[a as usize]
                .time
                .total_cmp(&notes[b as usize].time)
                .then(a.cmp(&b))
        });
    } else {
        order.sort_by(|&a, &b| {
            notes[a as usize]
                .spawn_time
                .total_cmp(&notes[b as usize].spawn_time)
                .then(a.cmp(&b))
        });
    }
    let mut prev_time = [-1.0f32; 2];
    let mut prev_sound: [Option<usize>; 2] = [None, None];
    let mut out: Vec<CutSound> = Vec::new();
    for i in order {
        let n = &notes[i as usize];
        let c = slot(n.color);
        let near = |p: f32| d(n.time) < d(p) + d(SAME_TIME);
        if near(prev_time[c]) {
            continue;
        }
        let mut double = false;
        if near(prev_time[0]) || near(prev_time[1]) {
            if let Some(o) = prev_sound[1 - c] {
                out[o].mult = TWO_NOTES_MUL;
                double = true;
            }
        }
        let short = n.time_to_prev_color_note < BEAT_ALIGN_OFFSET;
        prev_time[c] = n.time;
        prev_sound[c] = Some(out.len());
        out.push(CutSound {
            note: i,
            time: n.time,
            color: n.color,
            short,
            mult: if double {
                TWO_NOTES_MUL
            } else if short {
                DENSE_MUL
            } else {
                1.0
            },
        });
    }
    out
}

/// NoteCutSoundEffect._speedToVolumeCurve (keys (0, 0), (1.5, 0), (4, 1), (15, 1), flat tangents).
pub(crate) fn speed_to_volume(speed: f32) -> f32 {
    if speed <= 1.5 {
        0.0
    } else if speed >= 4.0 {
        1.0
    } else {
        let s = (speed - 1.5) / 2.5;
        s * s * (3.0 - 2.0 * s)
    }
}

/// _noteMissedTimeOffset: the before-cut volume falls to 0 over this long after the note time.
const MISSED_FADE: f32 = 0.15;
const ENVELOPE_LEAD: f32 = 0.25;
/// Followed from the note's spawn (OnLateUpdate runs from there)
const FOLLOW_LEAD: f32 = 2.0;
const ENVELOPE_TAIL: f32 = 1.6;

/// SaberMovementData.bladeSpeed per replay frame: speed = |top - previous top| / dt
pub(crate) fn blade_speeds(level: &Level, hand: Tracked) -> Vec<f32> {
    let track = &level.replay;
    let ts = if track.time_scale > 0.0 {
        track.time_scale
    } else {
        1.0
    };
    let mut tracks = crate::heck::TrackFrame::default();
    let mut out = Vec::with_capacity(track.times.len());
    let mut speed = 0.0f32;
    let mut prev: Option<(glam::Vec3, f32)> = None;
    for k in 0..track.times.len() {
        let (top, _) = crate::scoring::hit_scores::blade_of(level, k, hand, &mut tracks);
        let time = track.times[k] / ts;
        if let Some((p, pt)) = prev {
            let dt = time - pt;
            if dt > 0.0001 {
                let raw = ((top - p) / dt).length().min(100.0);
                let rate = if raw < speed { 2.0 } else { 24.0 };
                speed += (raw - speed) * (dt * rate).clamp(0.0, 1.0);
            }
        }
        prev = Some((top, time));
        out.push(speed);
    }
    out
}

/// NoteCutSoundEffect.OnLateUpdate's before-cut volume per frame relative to 0.5
pub fn before_cut_envelopes(level: &Level, sounds: &[CutSound]) -> Vec<Vec<(f32, f32)>> {
    let track = &level.replay;
    let ts = if track.time_scale > 0.0 {
        track.time_scale
    } else {
        1.0
    };
    let preview = level.options.preview;
    let speeds = if preview {
        [Vec::new(), Vec::new()]
    } else {
        [
            blade_speeds(level, Tracked::Left),
            blade_speeds(level, Tracked::Right),
        ]
    };
    sounds
        .iter()
        .map(|c| {
            let n = &level.notes[c.note as usize];
            let speed = &speeds[slot(c.color)];
            let cut =
                matches!(n.result, NoteResult::Good | NoteResult::Bad) && n.cut_at.is_finite();
            let end = if cut {
                n.cut_at
            } else {
                n.time + ENVELOPE_TAIL * ts
            };
            let from = n.spawn_time.max(n.time - FOLLOW_LEAD * ts);
            let report = n.time - ENVELOPE_LEAD * ts;
            let mut k = track.lower_bound(from);
            let mut out = Vec::new();
            let mut v: Option<f32> = None;
            let mut prev_t = f32::NAN;
            while k < track.times.len() && track.times[k] < end {
                let t = track.times[k];
                let since = (t - n.time) / ts;
                let blade = if preview {
                    if cut {
                        crate::replay::preview::SABER_SPEED
                    } else {
                        0.0
                    }
                } else {
                    speed[k]
                };
                let target = speed_to_volume(blade) * (1.0 - (since / MISSED_FADE).clamp(0.0, 1.0));
                let dt = if prev_t.is_nan() {
                    0.0
                } else {
                    (t - prev_t) / ts
                };
                let next = match v {
                    None => target,
                    Some(v) if target < v => v + (target - v) * (dt * 4.0).clamp(0.0, 1.0),
                    Some(_) => target,
                };
                v = Some(next);
                if t >= report {
                    out.push((t, next));
                }
                prev_t = t;
                k += 1;
                if !cut && since > MISSED_FADE && next < 1e-3 {
                    break;
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::time_rows::{feed_order, process, RowItem, RowNote};

    fn level(spec: &[(f32, i32, i32, i32)]) -> Vec<SoundNote> {
        let mut rows: Vec<RowNote> = spec
            .iter()
            .map(|&(t, c, x, y)| {
                let color = match c {
                    0 => ColorType::A,
                    1 => ColorType::B,
                    _ => ColorType::None,
                };
                RowNote::new(t, x, y, color, if c < 0 { 9 } else { 1 }, 0.0, c < 0)
            })
            .collect();
        let order = feed_order(&[(
            spec.iter().map(|s| s.0).collect(),
            (0..spec.len() as u32).map(RowItem::Note).collect(),
        )]);
        process(&mut rows, &mut [], &order);
        rows.iter()
            .map(|r| SoundNote {
                time: r.time,
                spawn_time: r.time - 1.0,
                color: r.color,
                gameplay: r.gameplay,
                fake: false,
                time_to_prev_color_note: r.time_to_prev_color_note,
            })
            .collect()
    }

    fn summary(s: &[CutSound]) -> Vec<(u32, bool, f32)> {
        s.iter().map(|c| (c.note, c.short, c.mult)).collect()
    }

    #[test]
    fn stacks_and_towers_one_sound_per_colour() {
        let n = level(&[
            (10.0, 0, 1, 0),
            (10.0, 0, 1, 1),
            (11.0, 1, 2, 0),
            (11.0, 1, 2, 1),
            (11.0, 1, 2, 2),
        ]);
        assert_eq!(
            summary(&cut_sounds_of(&n, false)),
            vec![(0, false, 1.0), (2, false, 1.0)]
        );
    }

    #[test]
    fn doubles_both_at_0_9() {
        let n = level(&[
            (10.0, 0, 1, 0),
            (10.0, 1, 2, 0),
            (12.0, 0, 1, 0),
            (12.0, 0, 1, 1),
            (12.0, 1, 2, 0),
            (12.0, 1, 2, 1),
        ]);
        assert_eq!(
            summary(&cut_sounds_of(&n, false)),
            vec![
                (0, false, 0.9),
                (1, false, 0.9),
                (2, false, 0.9),
                (4, false, 0.9)
            ]
        );
    }

    #[test]
    fn near_pairs() {
        let n = level(&[
            (43.0, 0, 0, 0),
            (43.0005, 0, 1, 1),
            (46.0, 0, 0, 0),
            (46.001, 0, 1, 1),
            (49.0, 0, 0, 0),
            (49.0015, 0, 1, 1),
            (52.0, 0, 0, 0),
            (52.003, 0, 1, 1),
        ]);
        assert_eq!(
            summary(&cut_sounds_of(&n, false)),
            vec![
                (0, false, 1.0),
                (2, false, 1.0),
                (4, false, 1.0),
                (5, true, 0.9),
                (6, false, 1.0),
                (7, true, 0.9)
            ]
        );
        let n = level(&[
            (55.0, 0, 1, 0),
            (55.0005, 1, 2, 0),
            (58.0, 0, 1, 0),
            (58.001, 1, 2, 0),
            (61.0, 0, 1, 0),
            (61.0015, 1, 2, 0),
        ]);
        assert_eq!(
            summary(&cut_sounds_of(&n, false)),
            vec![
                (0, false, 0.9),
                (1, false, 0.9),
                (2, false, 0.9),
                (3, false, 0.9),
                (4, false, 1.0),
                (5, true, 0.9)
            ]
        );
    }

    #[test]
    fn dense_stream_and_first_note() {
        let n = level(&[
            (0.1, 0, 1, 0),
            (5.0, 0, 1, 0),
            (5.125, 1, 2, 0),
            (5.25, 0, 1, 0),
            (8.0, 0, 1, 0),
            (8.25, 0, 1, 0),
        ]);
        assert_eq!(
            summary(&cut_sounds_of(&n, false)),
            vec![
                (0, false, 1.0),
                (1, false, 1.0),
                (2, true, 0.9),
                (3, true, 0.9),
                (4, false, 1.0),
                (5, false, 1.0)
            ]
        );
    }

    #[test]
    fn bombs_links_fakes_silent_and_order() {
        let mut n = level(&[
            (1.0, -1, 1, 0),
            (2.0, 0, 1, 0),
            (3.0, 0, 1, 0),
            (4.0, 0, 1, 0),
        ]);
        n[2].fake = true;
        n[3].gameplay = GameplayType::BurstSliderElement;
        assert_eq!(summary(&cut_sounds_of(&n, false)), vec![(1, false, 1.0)]);
        // spawn order (base game) vs note-time order (Heck)
        let mut n = level(&[(10.0, 0, 1, 0), (10.0005, 0, 2, 0)]);
        n[1].spawn_time = 5.0;
        assert_eq!(
            cut_sounds_of(&n, false)
                .iter()
                .map(|c| c.note)
                .collect::<Vec<_>>(),
            vec![1]
        );
        assert_eq!(
            cut_sounds_of(&n, true)
                .iter()
                .map(|c| c.note)
                .collect::<Vec<_>>(),
            vec![0]
        );
    }

    #[test]
    fn speed_curve() {
        assert_eq!(speed_to_volume(0.0), 0.0);
        assert_eq!(speed_to_volume(1.5), 0.0);
        assert_eq!(speed_to_volume(2.75), 0.5);
        assert_eq!(speed_to_volume(4.0), 1.0);
        assert_eq!(speed_to_volume(50.0), 1.0);
    }
}
