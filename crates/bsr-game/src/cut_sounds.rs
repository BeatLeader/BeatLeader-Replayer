//! NoteCutSoundEffectManager.HandleNoteWasSpawned: which notes get a cut sound, its clip set and volume multiplier.
//!
//! Once per spawned color note or chain head (bombs, chain links and Noodle fakes get none):
//! - a note less than 1 ms after the previous sound of its own colour gets none (one sound per stack or tower);
//! - a note within 1 ms of the previous sound of the other colour sets that sound's multiplier to 0.9 and takes 0.9;
//! - timeToPrevColorNote below the beat align offset picks the short clip set and 0.9, else the long set and 1;
//! - the sound starts 0.185 / pitch before the note (every clip has its hit 0.185 s in).
//!
//! The comparisons run in double (Mono). Call order: spawn order; with Heck active (Chroma or Noodle), its
//! NoteCutSoundDelayer calls 1 s before the note time, so note-time order. Not modelled: `_prevNoteXSoundEffect.enabled`,
//! the 64-effect cap and Heck's deferral at 64.

use bsr_format::beatmap::ColorType;

use crate::level::{Level, NoteDef, NoteResult};
use crate::replay::Tracked;
use crate::timerow::GameplayType;
use crate::umath::d;

/// NoteCutSoundEffectManager._audioSamplesBeatAlignOffset (+ sfxLatency 0 without the Microsoft Spatializer).
pub const BEAT_ALIGN_OFFSET: f32 = 0.185;
/// `time < prevTime + 0.001f`.
const SAME_TIME: f32 = 0.001;
/// kTwoNotesAtTheSameTimeVolumeMul / kDenseNotesVolumeMul.
pub const TWO_NOTES_MUL: f32 = 0.9;
pub const DENSE_MUL: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutSound {
    pub note: u32,
    pub time: f32,
    pub color: ColorType,
    /// The short clip set, else the long one.
    pub short: bool,
    /// The volume multiplier (0.9 or 1).
    pub mult: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundNote {
    pub time: f32,
    pub spawn_time: f32,
    pub color: ColorType,
    pub gameplay: GameplayType,
    pub fake: bool,
    pub time_to_prev_color_note: f32,
}

impl From<&NoteDef> for SoundNote {
    fn from(n: &NoteDef) -> SoundNote {
        SoundNote { time: n.time, spawn_time: n.spawn_time, color: n.color, gameplay: n.gameplay, fake: n.fake,
                    time_to_prev_color_note: n.time_to_prev_color_note }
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
pub fn cut_sounds_of(notes: &[SoundNote], heck: bool) -> Vec<CutSound> {
    let mut order: Vec<u32> = (0..notes.len() as u32).filter(|&i| supported(&notes[i as usize])).collect();
    if heck {
        order.sort_by(|&a, &b| notes[a as usize].time.total_cmp(&notes[b as usize].time).then(a.cmp(&b)));
    } else {
        order.sort_by(|&a, &b| notes[a as usize].spawn_time.total_cmp(&notes[b as usize].spawn_time).then(a.cmp(&b)));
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
            mult: if double { TWO_NOTES_MUL } else if short { DENSE_MUL } else { 1.0 },
        });
    }
    out
}

/// NoteCutSoundEffect._speedToVolumeCurve (keys (0, 0), (1.5, 0), (4, 1), (15, 1), flat tangents): 0 below 1.5 m/s, a
/// Hermite step to 1 at 4 m/s.
pub fn speed_to_volume(speed: f32) -> f32 {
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
/// How long before its note a sound's volume is reported (it starts at most 0.185 / 0.9 = 0.206 s before it).
const ENVELOPE_LEAD: f32 = 0.25;
/// Followed from the note's spawn (OnLateUpdate runs from there), at most this long before the note.
const FOLLOW_LEAD: f32 = 2.0;
/// How long after its note a sound without a delivered cut is followed (the long clips end 1.5 s after it).
const ENVELOPE_TAIL: f32 = 1.6;

/// SaberMovementData.bladeSpeed of `hand` at every replay frame: speed = |top - previous top| / dt (dt > 0.0001 s, at
/// most 100 m/s), then Lerp(bladeSpeed, speed, dt x (speed < bladeSpeed ? 2 : 24)).
pub fn blade_speeds(level: &Level, hand: Tracked) -> Vec<f32> {
    let track = &level.replay;
    let ts = if track.time_scale > 0.0 { track.time_scale } else { 1.0 };
    let mut tracks = crate::heck::TrackFrame::default();
    let mut out = Vec::with_capacity(track.times.len());
    let mut speed = 0.0f32;
    let mut prev: Option<(glam::Vec3, f32)> = None;
    for k in 0..track.times.len() {
        let (top, _) = crate::hit_scores::blade_of(level, k, hand, &mut tracks);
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

/// The before-cut volume of each sound per replay frame (NoteCutSoundEffect.OnLateUpdate before NoteWasCut), relative to
/// the good-cut volume 0.5, before the multiplier: target = speedToVolume(bladeSpeed) x (1 - clamp01(real time since the
/// note / 0.15)); the volume rises to the target at once and falls by Lerp(v, target, deltaTime x 4). Reported from
/// ENVELOPE_LEAD before the note to the frame a good or bad cut is delivered (exclusive), else to ENVELOPE_TAIL after
/// the note or until silent: (song time, volume) per sound, in `sounds`' order.
/// A map preview has no saber: a perfect cut's blade moves at [`crate::preview::SABER_SPEED`] (NoteCutInfo.saberSpeed is
/// the bladeSpeedForLogic OnLateUpdate reads); a passed-through note is silent.
pub fn before_cut_envelopes(level: &Level, sounds: &[CutSound]) -> Vec<Vec<(f32, f32)>> {
    let track = &level.replay;
    let ts = if track.time_scale > 0.0 { track.time_scale } else { 1.0 };
    let preview = level.options.preview;
    let speeds = if preview { [Vec::new(), Vec::new()] } else { [blade_speeds(level, Tracked::Left), blade_speeds(level, Tracked::Right)] };
    sounds
        .iter()
        .map(|c| {
            let n = &level.notes[c.note as usize];
            let speed = &speeds[slot(c.color)];
            let cut = matches!(n.result, NoteResult::Good | NoteResult::Bad) && n.cut_at.is_finite();
            let end = if cut { n.cut_at } else { n.time + ENVELOPE_TAIL * ts };
            let from = n.spawn_time.max(n.time - FOLLOW_LEAD * ts);
            let report = n.time - ENVELOPE_LEAD * ts;
            let mut k = track.lower_bound(from);
            let mut out = Vec::new();
            let mut v: Option<f32> = None;
            let mut prev_t = f32::NAN;
            while k < track.times.len() && track.times[k] < end {
                let t = track.times[k];
                let since = (t - n.time) / ts;
                let blade = if preview { if cut { crate::preview::SABER_SPEED } else { 0.0 } } else { speed[k] };
                let target = speed_to_volume(blade) * (1.0 - (since / MISSED_FADE).clamp(0.0, 1.0));
                let dt = if prev_t.is_nan() { 0.0 } else { (t - prev_t) / ts };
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
    use crate::timerow::{feed_order, process, RowItem, RowNote};

    /// Notes (time, colour 0 / 1 / bomb -1, line, layer) through the time-row processor (timeToPrevColorNote), spawned
    /// 1 s ahead.
    fn level(spec: &[(f32, i32, i32, i32)]) -> Vec<SoundNote> {
        let mut rows: Vec<RowNote> = spec
            .iter()
            .map(|&(t, c, x, y)| {
                let color = match c { 0 => ColorType::A, 1 => ColorType::B, _ => ColorType::None };
                RowNote::new(t, x, y, color, if c < 0 { 9 } else { 1 }, 0.0, c < 0)
            })
            .collect();
        let order = feed_order(&[(spec.iter().map(|s| s.0).collect(), (0..spec.len() as u32).map(RowItem::Note).collect())]);
        process(&mut rows, &mut [], &order);
        rows.iter()
            .map(|r| SoundNote { time: r.time, spawn_time: r.time - 1.0, color: r.color, gameplay: r.gameplay, fake: false,
                                 time_to_prev_color_note: r.time_to_prev_color_note })
            .collect()
    }

    fn summary(s: &[CutSound]) -> Vec<(u32, bool, f32)> {
        s.iter().map(|c| (c.note, c.short, c.mult)).collect()
    }

    #[test]
    fn stacks_and_towers_one_sound_per_colour() {
        // a red stack of 2 and a blue tower of 3, 1 s apart
        let n = level(&[(10.0, 0, 1, 0), (10.0, 0, 1, 1), (11.0, 1, 2, 0), (11.0, 1, 2, 1), (11.0, 1, 2, 2)]);
        assert_eq!(summary(&cut_sounds_of(&n, false)), vec![(0, false, 1.0), (2, false, 1.0)]);
    }

    #[test]
    fn doubles_both_at_0_9() {
        // red + blue at once; then red + blue stacks of 2 at once: one sound per colour, both 0.9
        let n = level(&[(10.0, 0, 1, 0), (10.0, 1, 2, 0), (12.0, 0, 1, 0), (12.0, 0, 1, 1), (12.0, 1, 2, 0), (12.0, 1, 2, 1)]);
        assert_eq!(summary(&cut_sounds_of(&n, false)), vec![(0, false, 0.9), (1, false, 0.9), (2, false, 0.9), (4, false, 0.9)]);
    }

    #[test]
    fn near_pairs() {
        // same colour 0.5 / 1 / 1.5 / 3 ms apart: within 1 ms (double precision: 1 ms is inside) one sound; 1.5 and 3 ms
        // two, the second dense (short clip, 0.9)
        let n = level(&[(43.0, 0, 0, 0), (43.0005, 0, 1, 1), (46.0, 0, 0, 0), (46.001, 0, 1, 1), (49.0, 0, 0, 0), (49.0015, 0, 1, 1),
                        (52.0, 0, 0, 0), (52.003, 0, 1, 1)]);
        assert_eq!(summary(&cut_sounds_of(&n, false)),
                   vec![(0, false, 1.0), (2, false, 1.0), (4, false, 1.0), (5, true, 0.9), (6, false, 1.0), (7, true, 0.9)]);
        // different colours: within 1 ms a double (both 0.9); 1.5 ms: two sounds, the second dense
        let n = level(&[(55.0, 0, 1, 0), (55.0005, 1, 2, 0), (58.0, 0, 1, 0), (58.001, 1, 2, 0), (61.0, 0, 1, 0), (61.0015, 1, 2, 0)]);
        assert_eq!(summary(&cut_sounds_of(&n, false)),
                   vec![(0, false, 0.9), (1, false, 0.9), (2, false, 0.9), (3, false, 0.9), (4, false, 1.0), (5, true, 0.9)]);
    }

    #[test]
    fn dense_stream_and_first_note() {
        // the first note: previous slice time -1 (long); a 1/8 s alternating stream: short, 0.9; 1/4 s: long, 1
        let n = level(&[(0.1, 0, 1, 0), (5.0, 0, 1, 0), (5.125, 1, 2, 0), (5.25, 0, 1, 0), (8.0, 0, 1, 0), (8.25, 0, 1, 0)]);
        assert_eq!(summary(&cut_sounds_of(&n, false)),
                   vec![(0, false, 1.0), (1, false, 1.0), (2, true, 0.9), (3, true, 0.9), (4, false, 1.0), (5, false, 1.0)]);
    }

    #[test]
    fn bombs_links_fakes_silent_and_order() {
        let mut n = level(&[(1.0, -1, 1, 0), (2.0, 0, 1, 0), (3.0, 0, 1, 0), (4.0, 0, 1, 0)]);
        n[2].fake = true;
        n[3].gameplay = GameplayType::BurstSliderElement;
        assert_eq!(summary(&cut_sounds_of(&n, false)), vec![(1, false, 1.0)]);
        // spawn order (base game) vs note-time order (Heck): a later note spawned first takes the earlier one's sound
        let mut n = level(&[(10.0, 0, 1, 0), (10.0005, 0, 2, 0)]);
        n[1].spawn_time = 5.0;
        assert_eq!(cut_sounds_of(&n, false).iter().map(|c| c.note).collect::<Vec<_>>(), vec![1]);
        assert_eq!(cut_sounds_of(&n, true).iter().map(|c| c.note).collect::<Vec<_>>(), vec![0]);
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
