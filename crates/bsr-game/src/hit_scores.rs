//! The flying score texts and the bad-cut / miss effects of the replay's note events: what the game spawns for them and
//! what HitScoreVisualizer (github.com/ErisApps/HitScoreVisualizer, MIT, (c) 2020 Eris) reads from them, each effect's
//! spawn, place and scores at any song time (seek-pure). The page lays the texts out and animates them.
//!
//! - Good cuts: SpawnFlyingScoreNextFrame, so the effect appears the frame after the cut, at the cut point; its text
//!   follows the CutScoreBuffer until it finishes: the center score at once, the before-cut score as recorded, the
//!   after-cut score stepping with SaberSwingRatingCounter over the cutting saber's blade samples (one per replay frame)
//!   and ending at the recorded value when the counter finishes (0.4 s after the note plane was crossed, a rating of 1,
//!   or the blade turned more than 90 degrees).
//! - Bad cuts and bomb hits: in the cut frame unless noteData.time + 0.5 < songTime, at the cut point (BeatLeader gives
//!   bomb hits a zero cut point). Misses of color notes: the frame the note passes its missed marker, at the note's
//!   position with z 0 (the spawner's own).
//! - BeatLeader's replayer cuts a note in the frame it delivers the event, seeing the previous frame's song time and
//!   transforms; a FlyingObjectEffect counts real time from the frame after it was presented (`anim_start`).

use std::sync::Arc;

use bsr_format::beatmap::ColorType;
use bsr_format::bsor::{NoteEventType, Replay};
use glam::{Quat, Vec3};

use crate::level::Level;
use crate::movement::MISSED_TIME_OFFSET;
use crate::notes::{LookState, NoteState};
use crate::replay::Tracked;
use crate::scoring::score_definition;
use crate::timerow::GameplayType;
use crate::umath::angle3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Good,
    Bad,
    Miss,
    /// A bomb hit.
    Bomb,
}

impl HitKind {
    pub fn code(self) -> f32 {
        match self {
            HitKind::Good => 0.0,
            HitKind::Bad => 1.0,
            HitKind::Miss => 2.0,
            HitKind::Bomb => 3.0,
        }
    }
}

/// One effect, resolved.
#[derive(Clone, Debug)]
pub struct HitScore {
    /// Index into the replay track's events.
    pub event: u32,
    pub note: Option<u32>,
    pub kind: HitKind,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub note_time: f32,
    /// The event's frame (the delivered cut, or the missed marker's frame).
    pub at: f32,
    /// When it is presented, and when its animation clock starts.
    pub spawn: f32,
    pub anim_start: f32,
    /// ArrayPicker.TryGetNext's turn: the earlier effects of its HitScoreVisualizer picker (misses, bomb hits,
    /// wrong-direction and wrong-color bad cuts; late bad cuts take no turn).
    pub ordinal: u32,
    /// The JS player's miss text: the first frame the missed note is 2 m behind the player along its lane and its
    /// position there (infinity / zero when it never gets there).
    pub master_at: f32,
    pub master_position: Vec3,
    /// Where it spawns and NoteController.worldRotation.
    pub position: Vec3,
    pub world_rotation: Quat,
    /// The cut (good / bad cuts; HSV's %d and %t read them).
    pub cut_normal: Vec3,
    pub cut_point: Vec3,
    pub note_position: Vec3,
    pub saber_type_ok: bool,
    pub direction_ok: bool,
    pub speed_ok: bool,
    pub cut_too_soon: bool,
    /// [`crate::scoring::score_definition`]; zeros for bad cuts and misses.
    pub definition: [i32; 6],
    pub before: i32,
    pub center: i32,
    /// The after-cut score's (song time, value) steps, ascending; the last one is the finish (the recorded value).
    /// Empty when nothing rates after the cut.
    pub after_steps: Vec<(f32, i32)>,
    pub after_final: i32,
    /// When the CutScoreBuffer finished.
    pub finish: f32,
    /// noteData.time + 0.5 < songTime at the cut: the game spawns no bad-cut effect.
    pub late: bool,
}

impl HitScore {
    pub fn max_cut_score(&self) -> i32 {
        let d = &self.definition;
        d[0] + d[2] + d[4] + d[5]
    }

    /// The after-cut score at song time `t` (0 before the first step).
    pub fn after_at(&self, t: f32) -> i32 {
        if self.after_steps.is_empty() {
            return self.after_final;
        }
        let i = self.after_steps.partition_point(|s| s.0 <= t);
        i.checked_sub(1).map_or(0, |i| self.after_steps[i].1)
    }

    pub fn finished_at(&self, t: f32) -> bool {
        t >= self.finish
    }
}

/// A note event that has an effect, before it is resolved.
#[derive(Clone, Copy, Debug)]
struct Entry {
    event: u32,
    kind: HitKind,
    at: f32,
    ordinal: u32,
}

/// The replay's effects: entries by `at`, resolved on first use (kept once the frames they read are in).
#[derive(Clone, Debug, Default)]
pub struct HitScores {
    entries: Vec<Entry>,
    resolved: Vec<Option<Arc<HitScore>>>,
    /// Frames the entries were built with (a streamed replay rebuilds them when deliveries settle).
    built_frames: usize,
    built_complete: bool,
}

/// UnityEngine.Plane.
#[derive(Clone, Copy)]
struct Plane {
    normal: Vec3,
    distance: f32,
}

impl Plane {
    fn new(normal: Vec3, point: Vec3) -> Plane {
        let n = crate::umath::normalized(normal);
        Plane { normal: n, distance: -n.dot(point) }
    }

    fn distance_to(&self, p: Vec3) -> f32 {
        self.normal.dot(p) + self.distance
    }

    fn same_side(&self, a: Vec3, b: Vec3) -> bool {
        let (d1, d2) = (self.distance_to(a), self.distance_to(b));
        (d1 > 0.0 && d2 > 0.0) || (d1 <= 0.0 && d2 <= 0.0)
    }

    /// Plane.Raycast's enter: the distance along the normalized ray (0 when parallel; negative behind).
    fn raycast(&self, origin: Vec3, direction: Vec3) -> f32 {
        let dir = crate::umath::normalized(direction);
        let a = dir.dot(self.normal);
        let num = -origin.dot(self.normal) - self.distance;
        if a.abs() < 1e-6 {
            0.0
        } else {
            num / a
        }
    }
}

/// BladeMovementDataElement.
#[derive(Clone, Copy, Default)]
struct Blade {
    top: Vec3,
    bottom: Vec3,
    /// Real seconds.
    time: f32,
    normal: Vec3,
    angle: f32,
}

/// SaberMovementData.ComputePlaneNormal.
fn plane_normal(tp0: Vec3, bp0: Vec3, tp1: Vec3, bp1: Vec3) -> Vec3 {
    crate::umath::normalized((tp0 - bp0).cross((tp1 + bp1) * 0.5 - bp0))
}

fn deg(a: Vec3, b: Vec3) -> f32 {
    angle3(a, b) * 57.29578
}

/// SaberSwingRating.AfterCutStepRating.
fn after_step(angle: f32, normal_diff: f32) -> f32 {
    angle * (1.0 - ((normal_diff - 75.0) / 15.0).clamp(0.0, 1.0)) / 60.0
}

impl HitScores {
    pub fn new(level: &Level, replay: &Replay) -> HitScores {
        let mut h = HitScores::default();
        h.build(level, replay);
        h
    }

    fn build(&mut self, level: &Level, replay: &Replay) {
        let track = &level.replay;
        let mut entries = Vec::new();
        for (e, ev) in track.events.iter().enumerate() {
            let note = level.event_note(e);
            let gameplay = note.map(|n| level.notes[n as usize].gameplay);
            let bomb = ev.is_bomb || gameplay == Some(GameplayType::Bomb);
            let kind = match ev.event_type {
                NoteEventType::Good if !bomb => HitKind::Good,
                NoteEventType::Bad if bomb => HitKind::Bomb,
                NoteEventType::Bad => HitKind::Bad,
                NoteEventType::Bomb => HitKind::Bomb,
                NoteEventType::Miss if !bomb && note.is_some() => HitKind::Miss,
                _ => continue,
            };
            if kind == HitKind::Good && note.is_none() {
                continue;
            }
            let at = match kind {
                // the frame the note passes its missed marker (NoteJump: songTime >= time + 0.15)
                HitKind::Miss => {
                    let n = &level.notes[note.unwrap() as usize];
                    let k = track.lower_bound(n.time + MISSED_TIME_OFFSET);
                    track.times.get(k).copied().unwrap_or(n.time + MISSED_TIME_OFFSET)
                }
                _ => ev.delivered_at,
            };
            if !at.is_finite() {
                continue;
            }
            entries.push(Entry { event: e as u32, kind, at, ordinal: 0 });
        }
        entries.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.event.cmp(&b.event)));
        // the HSV pickers' turns: misses, bomb hits, bad cuts by the right saber (wrong direction), by the wrong one; a
        // bad cut the game skips takes no turn
        let mut turns = [0u32; 4];
        for en in &mut entries {
            let ev = &track.events[en.event as usize];
            let class = match en.kind {
                HitKind::Good => continue,
                HitKind::Miss => 0,
                HitKind::Bomb => 1,
                HitKind::Bad => {
                    let ok = replay.notes.get(ev.index as usize).and_then(|n| n.cut.as_ref()).is_some_and(|c| c.saber_type_ok);
                    if ok {
                        2
                    } else {
                        3
                    }
                }
            };
            if en.kind != HitKind::Miss {
                let note_time = level.event_note(en.event as usize).map_or(ev.spawn_time, |n| level.notes[n as usize].time);
                if note_time + 0.5 < track.frame_before(en.at) {
                    continue;
                }
            }
            en.ordinal = turns[class];
            turns[class] += 1;
        }
        self.resolved = vec![None; entries.len()];
        self.entries = entries;
        self.built_frames = track.times.len();
        self.built_complete = track.frames_complete();
    }

    /// Builds the entries again, keeping the resolved effects whose event keeps its frame and picker turn and that `keep`
    /// accepts.
    fn rebuild(&mut self, level: &Level, replay: &Replay, keep: impl Fn(&Entry, &HitScore) -> bool) {
        let old: std::collections::HashMap<u32, Arc<HitScore>> = self.entries.iter().zip(&self.resolved).filter_map(|(e, r)| r.clone().map(|r| (e.event, r))).collect();
        self.build(level, replay);
        for (i, e) in self.entries.iter().enumerate() {
            if let Some(r) = old.get(&e.event).filter(|r| r.at.to_bits() == e.at.to_bits() && r.ordinal == e.ordinal && keep(e, r)) {
                self.resolved[i] = Some(r.clone());
            }
        }
    }

    /// The replay got frames (a streamed one): deliveries and missed-marker frames may have moved; the resolved effects
    /// read frames that were in.
    pub fn frames_appended(&mut self, level: &Level, replay: &Replay) {
        let track = &level.replay;
        if track.times.len() != self.built_frames || track.frames_complete() != self.built_complete {
            self.rebuild(level, replay, |_, _| true);
        }
    }

    /// The level set up again with more of the replay's events (a live recording): the resolved effects kept where the
    /// same event keeps its kind, note, frame and picker turn (nothing an effect reads moves with a later event).
    pub fn level_replaced(&mut self, level: &Level, replay: &Replay) {
        self.rebuild(level, replay, |e, r| r.kind == e.kind && r.note == level.event_note(e.event as usize));
    }

    /// The effects whose event frame is in `[from, to]`, resolved, in event order.
    pub fn in_range(&mut self, level: &Level, replay: &Replay, from: f32, to: f32, out: &mut Vec<Arc<HitScore>>) {
        let lo = self.entries.partition_point(|e| e.at < from);
        let hi = self.entries.partition_point(|e| e.at <= to);
        for i in lo..hi {
            if let Some(r) = &self.resolved[i] {
                out.push(r.clone());
                continue;
            }
            let entry = self.entries[i];
            let Some(h) = resolve(level, replay, entry) else { continue };
            let h = Arc::new(h);
            // final once the frames past its counter's window are in
            let track = &level.replay;
            if track.frames_complete() || track.last_frame_time().is_some_and(|l| l > entry.at + 1.0) {
                self.resolved[i] = Some(h.clone());
            }
            out.push(h);
        }
    }

    /// Every effect (tests).
    pub fn all(&mut self, level: &Level, replay: &Replay) -> Vec<Arc<HitScore>> {
        let mut out = Vec::new();
        self.in_range(level, replay, f32::NEG_INFINITY, f32::INFINITY, &mut out);
        out
    }
}

/// The first frame after `t` (t + 1/90 past the last frame).
fn next_frame(level: &Level, t: f32) -> f32 {
    let times = &level.replay.times;
    let k = times.partition_point(|&x| x <= t);
    times.get(k).copied().unwrap_or(t + 1.0 / 90.0)
}

/// The note's transform at song time `t`.
fn note_at(level: &Level, note: u32, t: f32) -> Option<NoteState> {
    let heck = level.heck.as_deref();
    let mut look = LookState::default();
    let mut state = NoteState::default();
    let drawn = match heck {
        Some(h) if level.mods.noodle => {
            let mut tracks = crate::heck::TrackFrame::default();
            h.evaluate(t, &level.replay, &level.provider_inputs, &mut tracks);
            crate::notes::evaluate_noodle_note(level, note, t, &mut look, &crate::noodle::FrameView { heck: h, frame: &tracks }, &mut state)
        }
        _ => crate::notes::evaluate_note(level, note, t, &mut look, &mut state),
    };
    drawn.then_some(state)
}

/// The blade sample of frame `k` of `hand` (Saber.ManualUpdate: bottom = the saber transform, top = local z 1; under
/// Noodle's player track the world blade).
pub(crate) fn blade_of(level: &Level, k: usize, hand: Tracked, tracks: &mut crate::heck::TrackFrame) -> (Vec3, Vec3) {
    let track = &level.replay;
    let t = track.times[k];
    let p = track.pose_at(t, hand).unwrap_or_default();
    let (mut bottom, mut top) = (p.position, p.position + p.rotation * Vec3::Z);
    if let Some(h) = level.heck.as_deref().filter(|h| !h.player[crate::heck::PLAYER_ROOT].is_empty()) {
        h.evaluate(t, track, &level.provider_inputs, tracks);
        if let Some(m) = crate::noodle::player_matrix(&crate::noodle::FrameView { heck: h, frame: tracks }, crate::heck::PLAYER_ROOT) {
            bottom = m.transform_point3(bottom);
            top = m.transform_point3(top);
        }
    }
    (top, bottom)
}

/// SaberSwingRatingCounter over the replay's frames from the cut frame `c` (Init's last added sample): the after-cut
/// rating after each processed sample (frame song time, rating) and the finish's frame, if seen. `rate_after` false:
/// the rating stays 1 and the counter finishes at the first sample after the plane was crossed.
pub fn after_cut_counter(level: &Level, c: usize, hand: Tracked, note_position: Vec3, note_rotation: Quat, rate_after: bool) -> (Vec<(f32, f32)>, Option<f32>) {
    let track = &level.replay;
    let ts = if track.time_scale > 0.0 { track.time_scale } else { 1.0 };
    let mut tracks = crate::heck::TrackFrame::default();
    let sample = |k: usize, prev: Option<&Blade>, tracks: &mut crate::heck::TrackFrame| {
        let (top, bottom) = blade_of(level, k, hand, tracks);
        let time = track.times[k] / ts;
        let (normal, angle) = match prev {
            Some(p) => (plane_normal(top, bottom, p.top, p.bottom), deg(p.top - p.bottom, top - bottom)),
            None => (Vec3::ZERO, 0.0),
        };
        Blade { top, bottom, time, normal, angle }
    };
    let mut steps = Vec::new();
    if c == 0 || c >= track.times.len() {
        return (steps, None);
    }
    let before = sample(c - 1, None, &mut tracks);
    let first = sample(c, Some(&before), &mut tracks);
    let cut_plane_normal = first.normal;
    let mut cut_time = first.time;
    let note_forward = note_rotation * Vec3::Z;
    let mut plane = Plane::new(note_rotation * Vec3::Y, note_position);
    let mut plane_cut = false;
    let mut after = if rate_after { 0.0f32 } else { 1.0 };
    let (mut prev, mut new) = (before, first);
    let mut k = c;
    loop {
        // ProcessNewData(new, prev, prevDataAreValid)
        if new.time - cut_time > 0.4 || (plane_cut && (!rate_after || after >= 1.0)) {
            return (steps, Some(track.times[k]));
        }
        if !plane_cut {
            plane = Plane::new(cut_plane_normal.cross(note_forward), note_position);
        }
        if !plane_cut && !plane.same_side(new.top, prev.top) {
            let enter = plane.raycast(prev.top, new.top - prev.top);
            let cut_top = prev.top + crate::umath::normalized(new.top - prev.top) * enter;
            let cut_bottom = (prev.bottom + new.bottom) * 0.5;
            let angle_diff = deg(cut_top - cut_bottom, new.top - new.bottom);
            cut_time = new.time;
            if rate_after {
                after = after_step(angle_diff, 0.0).min(1.0);
            }
            plane_cut = true;
        } else {
            let normal_diff = deg(new.normal, cut_plane_normal);
            if normal_diff > 90.0 {
                return (steps, Some(track.times[k]));
            }
            if rate_after {
                after = (after + after_step(new.angle, normal_diff)).min(1.0);
            }
        }
        steps.push((track.times[k], after));
        k += 1;
        if k >= track.times.len() {
            // frames end (or not in yet): no finish seen
            return (steps, None);
        }
        prev = new;
        new = sample(k, Some(&prev), &mut tracks);
    }
}

fn resolve(level: &Level, replay: &Replay, entry: Entry) -> Option<HitScore> {
    let track = &level.replay;
    let ev = &track.events[entry.event as usize];
    let note = level.event_note(entry.event as usize);
    let n = note.map(|i| &level.notes[i as usize]);
    let gameplay = n.map_or(GameplayType::Bomb, |n| n.gameplay);
    let color = n.map_or(ColorType::None, |n| n.color);
    let note_time = n.map_or(ev.spawn_time, |n| n.time);
    let world_rotation = n.map_or(Quat::IDENTITY, |n| n.spawn.world_rotation);
    let cut = replay.notes.get(ev.index as usize).and_then(|x| x.cut.as_ref()).filter(|_| matches!(ev.event_type, NoteEventType::Good | NoteEventType::Bad));
    let v = |b: bsr_format::bsor::Vec3| Vec3::new(b.x, b.y, b.z);
    // the cut sees the previous frame's song time and transforms
    let seen = track.frame_before(entry.at);
    let state = note.and_then(|i| note_at(level, i, if entry.kind == HitKind::Miss { entry.at } else { seen }));
    let mut h = HitScore {
        event: entry.event,
        note,
        kind: entry.kind,
        gameplay,
        color,
        note_time,
        at: entry.at,
        spawn: entry.at,
        anim_start: next_frame(level, entry.at),
        ordinal: entry.ordinal,
        master_at: f32::INFINITY,
        master_position: Vec3::ZERO,
        position: Vec3::ZERO,
        world_rotation,
        cut_normal: cut.map_or(Vec3::ZERO, |c| v(c.cut_normal)),
        cut_point: cut.map_or(Vec3::ZERO, |c| v(c.cut_point)),
        note_position: state.map_or(Vec3::ZERO, |s| s.position),
        saber_type_ok: cut.is_some_and(|c| c.saber_type_ok),
        direction_ok: cut.is_some_and(|c| c.direction_ok),
        speed_ok: cut.is_some_and(|c| c.speed_ok),
        cut_too_soon: cut.is_some_and(|c| c.was_cut_too_soon),
        definition: [0; 6],
        before: 0,
        center: 0,
        after_steps: Vec::new(),
        after_final: 0,
        finish: entry.at,
        late: note_time + 0.5 < seen,
    };
    match entry.kind {
        HitKind::Miss => {
            // MissedNoteEffectSpawner: the note's position, z = the spawner's (0), in the note's lane space
            let p = state.map(|s| s.position)?;
            let local = world_rotation.inverse() * p;
            h.position = world_rotation * Vec3::new(local.x, local.y, 0.0);
            // the JS player's miss text: the first frame the note is 2 m behind the player along its lane (within 2 s)
            let times = &track.times;
            let mut k = track.lower_bound(note_time);
            while k < times.len() && times[k] < note_time + 2.0 {
                match note.and_then(|i| note_at(level, i, times[k])) {
                    Some(s) if (world_rotation.inverse() * s.position).z <= -2.0 => {
                        h.master_at = times[k];
                        h.master_position = s.position;
                        break;
                    }
                    Some(_) => k += 1,
                    None => break,
                }
            }
        }
        HitKind::Bad | HitKind::Bomb => {
            h.position = h.cut_point;
        }
        HitKind::Good => {
            let scoring = level.event_scoring(entry.event as usize).unwrap_or(n?.scoring);
            let def = score_definition(scoring)?;
            let c = cut?;
            h.definition = def;
            h.position = h.cut_point;
            // SpawnFlyingScoreNextFrame: presented the frame after the cut, animated from the frame after that
            h.spawn = next_frame(level, entry.at);
            h.anim_start = next_frame(level, h.spawn);
            let ([before, after_final, center], _) = crate::scoring::cut_score(&def, c.before_cut_rating, c.after_cut_rating, c.cut_distance_to_center);
            h.before = before;
            h.center = center;
            h.after_final = after_final;
            // CutScoreBuffer.Init: a rating only where min != max
            let rate_before = def[2] > 0 && def[1] != def[2];
            let rate_after = def[4] > 0 && def[3] != def[4];
            if rate_before || rate_after {
                let hand = if c.saber_type == 0 { Tracked::Left } else { Tracked::Right };
                let cut_frame = track.frame_index(seen);
                let (note_pos, note_rot) = state.map_or((h.cut_point, world_rotation), |s| (s.position, s.rotation));
                let (ratings, finish) = after_cut_counter(level, cut_frame, hand, note_pos, note_rot, rate_after);
                let score = |r: f32| crate::umath::round_to_int(def[3] as f32 + (def[4] - def[3]) as f32 * r);
                let mut steps: Vec<(f32, i32)> = Vec::with_capacity(ratings.len() + 1);
                for (t, r) in ratings {
                    let s = if rate_after { score(r) } else { after_final };
                    if steps.last().is_none_or(|l| l.1 != s) {
                        steps.push((t, s));
                    }
                }
                // the counter finishes where the simulation did (else 0.4 s after the cut), at the recorded rating
                let end = finish.unwrap_or(entry.at + 0.4 * track.time_scale.max(1e-3));
                steps.retain(|s| s.0 < end);
                steps.push((end, after_final));
                h.finish = end;
                h.after_steps = steps;
            } else {
                h.finish = seen;
            }
        }
    }
    Some(h)
}
