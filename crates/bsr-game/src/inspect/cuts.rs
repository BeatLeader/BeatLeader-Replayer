use std::borrow::Cow;

use bsr_format::bsor::{NoteCutInfo, NoteEvent, NoteEventType, Replay};
use glam::{Mat4, Vec3};

use super::boxes::{has_modifier, BoxRules};
use super::geometry::{Blade, OrientedBox};
use crate::heck::noodle::AtTime;
use crate::heck::ProviderFrame;
use crate::level::time_rows::{GameplayType, CUT_ANY};
use crate::level::{Level, NoteDef, NoteSpawn};
use crate::objects::notes::{
    evaluate_spawned_note, evaluate_uncut_noodle_note, LookState, NotePhase, NoteState,
};
use crate::replay::{ReplayTrack, Tracked};

/// What a good cut the game counted is at odds with.
pub mod flags {
    /// The blade stayed away from the note's box.
    pub const OUTSIDE: u32 = 1;
    /// The swing went against the arrow.
    pub const DIRECTION: u32 = 2;
    /// The saber was slower than the game accepts.
    pub const SLOW: u32 = 4;
    /// The other hand's saber cut it.
    pub const SABER: u32 = 8;
    /// No blade near the cut lies in the plane the game cut with: nothing to measure it by.
    pub const UNMATCHED: u32 = 16;

    pub const FINDINGS: u32 = OUTSIDE | DIRECTION | SLOW | SABER;
}

/// Metres a good cut's blade may stay from the note's box, before what isn't known about the note
/// itself. The boxes are the game's own: on 330,000 good cuts of 330 honest replays none passed it.
const HITBOX_LIMIT: f32 = 0.02;
/// Noodle Extensions moves its notes in ways the game's recorded values can't confirm.
const NOODLE_HITBOX_LIMIT: f32 = 0.05;
/// The most an unknown place or turn of the note adds to the limit.
const MAX_ALLOWANCE: f32 = 0.3;
/// Degrees past the tolerance that are no rounding: the game's own verdicts turn within 0.05° of it.
const DIRECTION_ROUNDING: f32 = 0.5;
const DIRECTION_TOLERANCE: f32 = 60.0;
const STRICT_DIRECTION_TOLERANCE: f32 = 40.0;
/// NoteBasicCutInfoHelper's minimum saber speed.
const MIN_SPEED: f32 = 2.0;
/// A sweep across a longer gap in the recording says nothing about the blade's way.
const MAX_SWEEP_SECONDS: f32 = 0.1;
/// The blade the game cut with lies in the cut plane it recorded, to rounding. One further off is
/// another frame's: the recording may miss the frame of the cut.
const PLANE_LIMIT: f32 = 0.001;
/// Frames this much further off than the closest are only looked at when that one misses the note:
/// a recording may round its poses.
const PLANE_MATCH: f32 = 0.0001;
const PLANE_NEAR: f32 = 0.001;
/// Recorded note centres further than this from the level's.
const PLACE_LIMIT: f32 = 0.1;
/// Cubes a Pro Mode note leaves behind it, and the length of one.
const TRAILING_CUBES: usize = 4;
const PRO_CUBE: f32 = 0.5;
const NOTE_FRAMES_BEFORE: usize = 1;
const NOTE_FRAMES_AFTER: usize = 2;
/// Over a frame this long the game still tests the note where it stood on the frame before.
const HITCH_SECONDS: f32 = 0.04;
/// The share of the jump around its middle where a frame may lie on either half.
const HALF_JUMP_ROUNDING: f32 = 1e-4;
/// Cuts it takes to tell how a play's notes stood.
const SETTLE_CUTS: usize = 20;
const SETTLE_SAMPLE: usize = 240;
const HEIGHT_STEP: f32 = 0.005;
/// The share of the cuts that has to agree on a height.
const HEIGHT_AGREEMENT: f32 = 0.7;
/// Degrees between the simulated turn and the recorded one: exact below the first, unknown above
/// the second.
const TURN_EXACT: f32 = 0.1;
const TURN_KNOWN: f32 = 1.0;

/// How a play's notes turn on their way in. Mods change it, and the angle the game recorded with
/// every cut is in the note's own frame, so the cuts tell which one a play had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteTurn {
    /// The game's own: a random tilt at first, then towards the head.
    #[default]
    Head,
    /// The random tilt, never towards the head.
    Own,
    /// Upright in the cut direction all the way.
    Upright,
}

/// Where the cuts say the notes stood, when the recording's header or the unmodded game has them
/// elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NotePlacement {
    /// Metres on the jump's height at the beat.
    pub height_shift: f32,
    pub turn: NoteTurn,
    /// Degrees the simulated turn is off by on most cuts when none of the turns fits.
    pub turn_spread: f32,
    /// The game was older than 1.40, where the head's z only counts fully from the beat on.
    pub ramped_head: bool,
    /// Good cuts that would only miss with the turn the recorded angles ask for. Above 0 the angles
    /// are wrong, not the cuts, and the notes keep the game's own turn.
    pub contradicted: u32,
}

impl NotePlacement {
    fn apply(&self, note: &NoteDef) -> NoteDef {
        let mut note = note.clone();
        self.apply_spawn(&mut note.spawn);
        note
    }

    fn apply_spawn(&self, spawn: &mut NoteSpawn) {
        spawn.gravity_base += self.height_shift;
        spawn.ramped_head = self.ramped_head;
        if self.turn != NoteTurn::Head {
            spawn.rotate_towards_player = false;
        }
        if self.turn == NoteTurn::Upright {
            spawn.middle_rotation = spawn.end_rotation;
        }
    }
}

/// A level whose notes and arcs stand where the cuts say, and what it takes to undo that.
pub(crate) struct PlacedLevel {
    notes: Vec<NoteSpawn>,
    arcs: Vec<[f32; 2]>,
}

impl PlacedLevel {
    pub(crate) fn place(level: &mut Level, placement: &NotePlacement) -> PlacedLevel {
        let placed = PlacedLevel {
            notes: level.notes.iter().map(|note| note.spawn).collect(),
            arcs: level
                .arcs
                .iter()
                .map(|arc| [arc.head_gravity_base, arc.tail_gravity_base])
                .collect(),
        };
        for note in &mut level.notes {
            placement.apply_spawn(&mut note.spawn);
        }
        for arc in &mut level.arcs {
            arc.head_gravity_base += placement.height_shift;
            arc.tail_gravity_base += placement.height_shift;
        }
        placed
    }

    pub(crate) fn restore(self, level: &mut Level) {
        for (note, spawn) in level.notes.iter_mut().zip(self.notes) {
            note.spawn = spawn;
        }
        for (arc, [head, tail]) in level.arcs.iter_mut().zip(self.arcs) {
            arc.head_gravity_base = head;
            arc.tail_gravity_base = tail;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutRules {
    pub boxes: BoxRules,
    /// Degrees either side of the arrow the game accepts.
    pub direction_tolerance: f32,
    pub hitbox_limit: f32,
    pub min_speed: f32,
}

impl CutRules {
    pub fn of(replay: &Replay, noodle: bool) -> CutRules {
        CutRules {
            boxes: BoxRules::of(&replay.info),
            direction_tolerance: if has_modifier(&replay.info.modifiers, "SA") {
                STRICT_DIRECTION_TOLERANCE
            } else {
                DIRECTION_TOLERANCE
            },
            hitbox_limit: if noodle {
                NOODLE_HITBOX_LIMIT
            } else {
                HITBOX_LIMIT
            },
            min_speed: MIN_SPEED,
        }
    }
}

/// The blade that cut a note, against the note's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BladeCheck {
    /// The song time of the frame it cut on.
    pub time: f32,
    pub previous: Blade,
    pub current: Blade,
    pub sweep: OrientedBox,
    /// The box it had to reach: the good-cut box, a bad cut's own.
    pub target: OrientedBox,
    /// Metres between the sweep and the box; 0 or less: it went through.
    pub gap: f32,
    /// How many times larger the box would have to be.
    pub scale: f32,
    pub on_blade: Vec3,
    pub on_box: Vec3,
    /// Metres between the blade and the cut plane the game recorded.
    pub plane_distance: f32,
    /// Metres between the note's centre and the one the game recorded.
    pub place_error: Option<f32>,
    /// Degrees between the note's turn and the one the game recorded the swing in.
    pub turn_error: Option<f32>,
    /// Metres the gap may reach: the plain limit and what an unknown place or turn could add.
    pub limit: f32,
    /// Degrees from the arrow, positive clockwise as the player sees it; None: any direction.
    pub direction: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutCheck {
    /// Index in the replay's note events.
    pub event: u32,
    pub note: Option<u32>,
    pub time: f32,
    pub kind: NoteEventType,
    /// 0 the left saber, 1 the right.
    pub hand: Option<usize>,
    pub cut: Option<NoteCutInfo>,
    /// The note's world matrix when it was cut, or at its own time when it wasn't.
    pub place: Option<Mat4>,
    pub blade: Option<BladeCheck>,
    pub flags: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CutReport {
    pub rules: CutRules,
    pub placement: NotePlacement,
    pub cuts: Vec<CutCheck>,
    /// Good cuts whose blade was measured against the box.
    pub measured: u32,
    /// The recording's sabers aren't the ones the game cut with (a recorder that keeps the hands).
    pub other_sabers: bool,
    /// The notes didn't move the way the level says (a map feature it doesn't know).
    pub other_places: bool,
}

/// The level must be in the game's own view (no jumps removed, no changed look).
pub fn check_cuts(level: &Level, replay: &Replay) -> CutReport {
    let rules = CutRules::of(replay, level.mods.noodle);
    let track = whole_track(level, replay);
    let placement = settle(level, &track, &rules, replay);
    let mut report = CutReport {
        rules,
        placement,
        cuts: Vec::with_capacity(replay.notes.len()),
        measured: 0,
        other_sabers: false,
        other_places: false,
    };
    let mut planed = 0;
    let mut placed = 0;
    let mut misplaced = 0;
    for (event, recorded) in replay.notes.iter().enumerate() {
        let check = check_event(level, &track, &rules, &placement, event, recorded);
        if let Some(error) = check.blade.and_then(|blade| blade.place_error) {
            placed += 1;
            misplaced += u32::from(error > PLACE_LIMIT);
        }
        planed += u32::from(check.kind == NoteEventType::Good && has_plane(&check));
        report.cuts.push(check);
    }
    let unmatched = report
        .cuts
        .iter()
        .filter(|c| c.flags & flags::UNMATCHED != 0)
        .count() as u32;
    report.other_sabers = unmatched >= 20 && unmatched * 2 > planed;
    report.other_places = misplaced >= 5 && misplaced * 20 > placed;
    for check in &mut report.cuts {
        judge(check, &rules, &placement, report.other_places);
        report.measured += u32::from(check.kind == NoteEventType::Good && check.blade.is_some());
    }
    report
}

/// The level's frames and those that repeat a song time: the game cut on any of them.
fn whole_track<'a>(level: &'a Level, replay: &Replay) -> Cow<'a, ReplayTrack> {
    if replay.repeated_frames.is_empty() {
        return Cow::Borrowed(&level.replay);
    }
    let frames = replay.frames.iter().chain(&replay.repeated_frames);
    Cow::Owned(ReplayTrack::new(&Replay {
        info: replay.info.clone(),
        frames: frames.cloned().collect(),
        ..Replay::default()
    }))
}

fn check_event(
    level: &Level,
    track: &ReplayTrack,
    rules: &CutRules,
    placement: &NotePlacement,
    event: usize,
    recorded: &NoteEvent,
) -> CutCheck {
    let mut check = CutCheck {
        event: event as u32,
        note: level.event_note(event),
        time: recorded.event_time,
        kind: recorded.event_type,
        hand: None,
        cut: recorded.cut,
        place: None,
        blade: None,
        flags: 0,
    };
    if let Some(note) = check.note {
        check_note(level, track, rules, placement, note, &mut check);
    }
    check
}

fn settle(level: &Level, track: &ReplayTrack, rules: &CutRules, replay: &Replay) -> NotePlacement {
    let mut placement = NotePlacement {
        ramped_head: level.replay.game_minor_version < 40,
        ..NotePlacement::default()
    };
    if level.heck.is_some() && level.mods.noodle {
        return placement;
    }
    let good: Vec<usize> = (0..replay.notes.len())
        .filter(|&event| {
            replay.notes[event].event_type == NoteEventType::Good
                && replay.notes[event]
                    .cut
                    .is_some_and(|cut| centres(&cut).is_some())
        })
        .collect();
    if good.len() < SETTLE_CUTS || level.replay.times.len() < 3 {
        return placement;
    }
    placement.height_shift = height_shift(level, &placement, replay, &good);

    let step = good.len().div_ceil(SETTLE_SAMPLE);
    let errors = |turn: NoteTurn| {
        let tried = NotePlacement { turn, ..placement };
        let mut errors: Vec<f32> = good
            .iter()
            .step_by(step)
            .filter_map(|&event| {
                check_event(level, track, rules, &tried, event, &replay.notes[event])
                    .blade?
                    .turn_error
            })
            .collect();
        errors.sort_by(f32::total_cmp);
        errors
    };
    let median = |errors: &[f32]| errors[errors.len() / 2];
    let mut best = errors(NoteTurn::Head);
    if best.len() < SETTLE_CUTS || median(&best) <= TURN_EXACT {
        return placement;
    }
    for turn in [NoteTurn::Own, NoteTurn::Upright] {
        let other = errors(turn);
        if other.len() >= SETTLE_CUTS && median(&other) < 0.5 * median(&best) {
            placement.turn = turn;
            best = other;
        }
    }
    if median(&best) > TURN_KNOWN {
        placement.turn_spread = best[(best.len() - 1) * 9 / 10];
    }
    if placement.turn != NoteTurn::Head {
        // Angles a tool wrote for notes that never turn would move the boxes off swings that went
        // right through them. A modified hitbox misses about as often with either turn.
        let own = NotePlacement {
            turn: NoteTurn::Head,
            turn_spread: 0.0,
            ..placement
        };
        let misses = |tried: &NotePlacement| {
            good.iter()
                .filter_map(|&event| {
                    check_event(level, track, rules, tried, event, &replay.notes[event]).blade
                })
                .filter(|blade| {
                    let error = blade.place_error.unwrap_or(0.0);
                    error <= PLACE_LIMIT && blade.gap > rules.hitbox_limit + error
                })
                .count() as u32
        };
        let (turned, kept) = (misses(&placement), misses(&own));
        if turned > 2 * kept {
            return NotePlacement {
                contradicted: turned - kept,
                ..own
            };
        }
    }
    placement
}

/// How much higher the notes stood than the recorded player height puts them, when the cuts agree.
/// The second round starts from the first one's height: with the notes far off, some cuts lie nearer
/// to the wrong side of their plane.
fn height_shift(level: &Level, placement: &NotePlacement, replay: &Replay, good: &[usize]) -> f32 {
    let mut found = 0.0;
    for _ in 0..2 {
        let tried = NotePlacement {
            height_shift: found,
            ..*placement
        };
        let shifts = height_errors(level, &tried, replay, good);
        if shifts.len() < SETTLE_CUTS {
            return 0.0;
        }
        let shift = shifts[shifts.len() / 2];
        let agreeing = shifts
            .iter()
            .filter(|other| (*other - shift).abs() <= 2.0 * HEIGHT_STEP)
            .count();
        found += shift;
        if agreeing as f32 >= HEIGHT_AGREEMENT * shifts.len() as f32 {
            return if found.abs() > HEIGHT_STEP {
                found
            } else {
                0.0
            };
        }
    }
    0.0
}

/// How far each cut's recorded centre is above the note, in jump height at the beat; ascending.
fn height_errors(
    level: &Level,
    placement: &NotePlacement,
    replay: &Replay,
    good: &[usize],
) -> Vec<f32> {
    let track = &level.replay;
    let mut errors: Vec<f32> = good
        .iter()
        .filter_map(|&event| {
            let recorded = &replay.notes[event];
            let index = level.event_note(event)?;
            let note = placement.apply(&level.notes[index as usize]);
            if note.gameplay == GameplayType::BurstSliderElement {
                return None;
            }
            let centres = centres(&recorded.cut?)?;
            let mut look = LookState::with_checkpoints();
            let last = track.times.len() - 1;
            let stamped = track.lower_bound(recorded.event_time).min(last);
            let (state, centre, _) = note_frames(track, stamped)
                .into_iter()
                .filter_map(|frame| {
                    let (time, mut state) = (track.times[frame], NoteState::default());
                    evaluate_spawned_note(level, &note, index, time, &mut look, &mut state)
                        .then(|| nearest_centre(state, centres))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2))?;
            let weight = 4.0 * state.jump_progress * (1.0 - state.jump_progress);
            (state.phase == NotePhase::Jump && weight > 0.5)
                .then(|| (centre.y - state.position.y) / weight)
        })
        .collect();
    errors.sort_by(f32::total_cmp);
    errors
}

fn nearest_centre(state: NoteState, centres: [Vec3; 2]) -> (NoteState, Vec3, f32) {
    let [a, b] = centres.map(|centre| (centre, centre.distance(state.position)));
    let (centre, error) = if a.1 <= b.1 { a } else { b };
    (state, centre, error)
}

/// Where the game had the note, on either side of the cut plane: cutDistanceToCenter along the cut
/// normal from cutPoint.
fn centres(cut: &NoteCutInfo) -> Option<[Vec3; 2]> {
    let normal = vec3(cut.cut_normal);
    (normal.length() > 0.5).then(|| {
        let normal = normal.normalize();
        [1.0, -1.0].map(|side| vec3(cut.cut_point) + normal * (side * cut.cut_distance_to_center))
    })
}

/// Recorders leave every value at zero for notes they saw no saber cut (stacked ones on some maps), and
/// broken files hold cut points far outside the world. Neither says how the note was cut.
fn recorded(cut: &NoteCutInfo) -> bool {
    (0.5..=1.5).contains(&vec3(cut.saber_dir).length())
        && cut.saber_speed.is_finite()
        && cut.saber_speed >= 0.0
        && vec3(cut.cut_point).abs().max_element() < 100.0
        && cut.cut_distance_to_center.abs() < 100.0
}

fn has_plane(check: &CutCheck) -> bool {
    check
        .cut
        .is_some_and(|cut| vec3(cut.cut_normal).length() > 0.5)
}

fn vec3(v: bsr_format::bsor::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn judge(check: &mut CutCheck, rules: &CutRules, placement: &NotePlacement, other_places: bool) {
    let (NoteEventType::Good, Some(cut)) = (check.kind, check.cut.filter(recorded)) else {
        return;
    };
    if let Some(blade) = check.blade.as_mut().filter(|_| !other_places) {
        if blade.gap > blade.limit {
            check.flags |= flags::OUTSIDE;
        }
        // The recorded angle is the game's own. The swing's says less, as the recording may lack the
        // frame before the cut, so it only counts where the recorded angles are known to be wrong.
        if blade.direction.is_some() && placement.contradicted == 0 {
            blade.direction = Some(cut.cut_dir_deviation);
        }
        if blade
            .direction
            .is_some_and(|angle| angle.abs() > rules.direction_tolerance + DIRECTION_ROUNDING)
        {
            check.flags |= flags::DIRECTION;
        }
    }
    if !(cut.speed_ok && cut.saber_speed >= rules.min_speed) {
        check.flags |= flags::SLOW;
    }
    if !cut.saber_type_ok {
        check.flags |= flags::SABER;
    }
}

fn check_note(
    level: &Level,
    track: &ReplayTrack,
    rules: &CutRules,
    placement: &NotePlacement,
    note: u32,
    check: &mut CutCheck,
) {
    if track.times.len() < 3 {
        return;
    }
    let def = placement.apply(&level.notes[note as usize]);
    let other_turn = other_turn(level, &def);
    let mut look = LookState::with_checkpoints();
    let providers = ProviderFrame::default();
    let noodle = level.heck.as_deref().filter(|_| level.mods.noodle);
    let mut place = |time: f32| {
        let mut state = NoteState::default();
        let there = match noodle {
            Some(heck) => {
                let view = AtTime {
                    heck,
                    t: time,
                    providers: &providers,
                };
                evaluate_uncut_noodle_note(level, note, time, &mut look, &view, &mut state)
            }
            None => evaluate_spawned_note(level, &def, note, time, &mut look, &mut state),
        };
        there.then_some(state)
    };
    let turned = |time: f32| {
        let mut state = NoteState::default();
        let mut look = LookState::with_checkpoints();
        evaluate_spawned_note(
            level,
            other_turn.as_ref().filter(|_| noodle.is_none())?,
            note,
            time,
            &mut look,
            &mut state,
        )
        .then_some(state)
    };
    let cut = check
        .cut
        .filter(|_| matches!(check.kind, NoteEventType::Good | NoteEventType::Bad));
    let Some(cut) = cut else {
        check.place = place(def.time).map(|state| state.world);
        return;
    };
    let hand = usize::from(cut.saber_type == 1);
    check.hand = Some(hand);
    let which = [Tracked::Left, Tracked::Right][hand];
    let stamped = track.lower_bound(check.time).min(track.times.len() - 1);

    let normal = vec3(cut.cut_normal);
    let plane = (normal.length() > 0.5).then(|| (normal.normalize(), vec3(cut.cut_point)));
    let mut sweeps: Vec<Sweep> = cut_frames(track, which, stamped)
        .into_iter()
        .filter_map(|frame| {
            let (before, previous, current) = moved_blades(track, which, frame)?;
            let distance =
                plane.map_or(0.0, |(normal, point)| current.plane_distance(normal, point));
            Some(Sweep {
                before,
                frame,
                previous,
                current,
                distance,
            })
        })
        .collect();
    let nearest = sweeps
        .iter()
        .map(|s| s.distance)
        .fold(f32::INFINITY, f32::min);
    if plane.is_some() && nearest.is_finite() {
        if nearest > PLANE_LIMIT && check.kind == NoteEventType::Good {
            check.flags |= flags::UNMATCHED;
        }
        sweeps.retain(|s| s.distance <= nearest + PLANE_NEAR);
        sweeps.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    }

    let target = if check.kind == NoteEventType::Good {
        rules
            .boxes
            .good(def.gameplay, def.cut_direction, link_reach(level, note))
    } else {
        rules.boxes.bad(def.gameplay)
    };
    let centres = centres(&cut);
    let mut place_error: Option<f32> = None;
    // The swing turns from frame to frame, so its angle is the one on the closest frame
    let mut swung: Option<Option<f32>> = None;
    for Sweep {
        before,
        frame,
        previous,
        current,
        distance,
    } in sweeps
    {
        let reached = check.blade.is_some_and(|best| best.gap <= 0.0);
        if plane.is_some() && distance > nearest + PLANE_MATCH && reached {
            break;
        }
        let middle = plane.map_or(previous.middle(), |(normal, point)| {
            let middle = previous.middle();
            middle - normal * normal.dot(middle - point)
        });
        let Some(sweep) = OrientedBox::of_cut(current, middle) else {
            continue;
        };
        let mut times = match centres {
            Some(centres) => note_frames(track, frame)
                .into_iter()
                .filter_map(|frame| {
                    let time = track.times[frame];
                    Some((time, nearest_centre(place(time)?, centres).2))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(time, error)| {
                    place_error = Some(place_error.map_or(error, |known| known.min(error)));
                    time
                })
                .into_iter()
                .collect(),
            None => vec![track.times[frame], track.times[frame.saturating_sub(1)]],
        };
        if track.times[frame] - track.times[before] > HITCH_SECONDS {
            times.push(track.times[before]);
        }
        let notes: Vec<(f32, NoteState)> = times
            .into_iter()
            .flat_map(|time| [place(time), turned(time)].map(|state| Some((time, state?))))
            .flatten()
            .collect();
        let trails = check.kind == NoteEventType::Good && rules.boxes.trails(def.gameplay);
        let boxes = notes.into_iter().flat_map(|(time, state)| {
            let placed = target.place(state.world);
            let trail = trails
                .then(|| trailing_cubes(track, &mut place, time, &state, &placed))
                .into_iter()
                .flatten();
            std::iter::once((state.world, placed))
                .chain(trail.map(|cube| (state.world, cube)))
                .collect::<Vec<_>>()
        });
        for (world, target) in boxes {
            let gap = sweep.gap(&target);
            let direction = *swung.get_or_insert_with(|| {
                direction(def.gameplay, def.cut_direction, &world, previous, current)
            });
            if check.blade.is_some_and(|best| best.gap <= gap) {
                continue;
            }
            let (on_blade, on_box) = sweep.closest_points(&target);
            check.place = Some(world);
            check.blade = Some(BladeCheck {
                time: track.times[frame],
                previous,
                current,
                sweep,
                target,
                gap,
                scale: sweep.scale_needed(&target),
                on_blade,
                on_box,
                plane_distance: distance,
                place_error: None,
                turn_error: turn_error(&world, current.tip - previous.tip, cut.cut_dir_deviation),
                limit: rules.hitbox_limit,
                direction,
            });
        }
    }
    if let (Some(blade), Some(world)) = (&mut check.blade, check.place) {
        blade.place_error = place_error;
        // turning the box about the note's centre moves none of its corners further than this
        let centre = blade.target.center.distance(world.w_axis.truncate());
        let [x, y, z] = blade.target.half;
        let reach = Vec3::new(x, y, z + centre).length();
        let turned = if placement.contradicted > 0 {
            0.0
        } else {
            blade
                .turn_error
                .unwrap_or(0.0)
                .max(placement.turn_spread)
                .min(90.0)
        };
        let allowance = place_error.unwrap_or(0.0) + reach * turned.to_radians().sin();
        // a chain link's box follows from the link before it, which no cut confirms: a few honest
        // cuts lie up to 11 cm off it
        blade.limit += if def.gameplay == GameplayType::BurstSliderElement {
            MAX_ALLOWANCE
        } else {
            allowance.min(MAX_ALLOWANCE)
        };
    }
    if check.flags & flags::UNMATCHED != 0 {
        check.blade = None;
    }
    if check.place.is_none() {
        check.place = place(check.time.min(def.time)).map(|state| state.world);
    }
}

/// How far a chain link's box reaches back towards the link before it.
pub fn link_reach(level: &Level, note: u32) -> f32 {
    let note = &level.notes[note as usize];
    if note.gameplay != GameplayType::BurstSliderElement {
        return 0.0;
    }
    level.movement.at(note.time).njs * note.time_to_prev_color_note.max(0.0)
}

/// Pro Mode's trailing cubes at a time: the game spreads them over the way the note came since the
/// last frame, past the length of one cube, so that a fast note leaves no gap between two frames.
fn trailing_cubes(
    track: &ReplayTrack,
    place: &mut impl FnMut(f32) -> Option<NoteState>,
    time: f32,
    note: &NoteState,
    target: &OrientedBox,
) -> Vec<OrientedBox> {
    let Some(before) = track.times.partition_point(|&t| t < time).checked_sub(1) else {
        return Vec::new();
    };
    let Some(earlier) = place(track.times[before]) else {
        return Vec::new();
    };
    let way = earlier.position.z - note.position.z - PRO_CUBE;
    if way < 0.0 {
        return Vec::new();
    }
    let [half, ..] = target.half;
    (1..=TRAILING_CUBES)
        .map(|cube| OrientedBox {
            center: note.position + Vec3::Z * (way * cube as f32 / TRAILING_CUBES as f32),
            axes: target.axes,
            half: [half; 3],
        })
        .collect()
}

/// The note with the turn it has when a frame on its beat falls on the other side of it: the game
/// turns it on every frame of the first half of its jump, and its own arithmetic decides on which half
/// such a frame lies.
fn other_turn(level: &Level, note: &NoteDef) -> Option<NoteDef> {
    let times = &level.replay.times;
    let near = level.movement.at(note.time).jump_duration * HALF_JUMP_ROUNDING;
    let first = times.partition_point(|&time| time < note.time - near);
    let on_beat = times
        .get(first)
        .copied()
        .filter(|&time| time <= note.time + near)?;
    let mut note = note.clone();
    note.time = if on_beat < note.time {
        on_beat
    } else {
        on_beat + 1e-5
    };
    Some(note)
}

struct Sweep {
    before: usize,
    frame: usize,
    previous: Blade,
    current: Blade,
    /// From the cut plane the game recorded.
    distance: f32,
}

/// Degrees between the note's turn and the one the game cut, by the swing's angle in the note's own
/// frame. A swing nearly along the note's depth says little about its turn and counts for less.
fn turn_error(note: &Mat4, tip: Vec3, recorded: f32) -> Option<f32> {
    if tip.length() < 1e-4 || !recorded.is_finite() || recorded == 0.0 || recorded.abs() == 90.0 {
        return None;
    }
    let axis = |a: glam::Vec4| a.truncate().normalize_or_zero().dot(tip.normalize());
    let (x, y) = (axis(note.x_axis), axis(note.y_axis));
    let difference = (y.atan2(x).to_degrees() + 90.0 - recorded + 540.0).rem_euclid(360.0) - 180.0;
    Some((difference * x.hypot(y)).abs())
}

/// The tip's way in the note's frame against its arrow, which points down (-y).
fn direction(
    gameplay: GameplayType,
    cut_direction: i32,
    note: &Mat4,
    previous: Blade,
    current: Blade,
) -> Option<f32> {
    if cut_direction == CUT_ANY || gameplay == GameplayType::BurstSliderElement {
        return None;
    }
    let tip = current.tip - previous.tip;
    if tip.length() < 1e-4 {
        return None;
    }
    let axis = |a: glam::Vec4| a.truncate().normalize_or_zero().dot(tip);
    let (x, y, z) = (axis(note.x_axis), axis(note.y_axis), axis(note.z_axis));
    if z.abs() > x.abs() * 10.0 && z.abs() > y.abs() * 10.0 {
        return Some(90.0);
    }
    Some((-x).atan2(-y).to_degrees())
}

fn blade(track: &ReplayTrack, which: Tracked, frame: usize) -> Option<Blade> {
    let pose = track.frame_pose(frame, which);
    let rotation = pose.rotation.normalize();
    (rotation.is_finite() && pose.position.is_finite()).then(|| Blade {
        hilt: pose.position,
        tip: pose.position + rotation * Vec3::Z,
    })
}

/// The blade on a frame and on the last one before it that it stood elsewhere on: some recorders
/// write each frame twice.
fn moved_blades(track: &ReplayTrack, which: Tracked, end: usize) -> Option<(usize, Blade, Blade)> {
    let pose = track.frame_pose(end, which);
    let mut before = end.checked_sub(1)?;
    while before > 0
        && track.frame_pose(before, which) == pose
        && track.times[end] - track.times[before] <= MAX_SWEEP_SECONDS
    {
        before -= 1;
    }
    let span = track.times[end] - track.times[before];
    if span > MAX_SWEEP_SECONDS || track.frame_pose(before, which) == pose {
        return None;
    }
    Some((
        before,
        blade(track, which, before)?,
        blade(track, which, end)?,
    ))
}

/// The frames the game may have cut on: the stamped one, those with its time (a stalled song clock)
/// and one pose either side.
fn cut_frames(track: &ReplayTrack, which: Tracked, stamped: usize) -> Vec<usize> {
    let times = &track.times;
    let mut frames = vec![stamped];
    let mut last = stamped;
    while last + 1 < times.len() && times[last + 1] == times[stamped] {
        last += 1;
        frames.push(last);
    }
    if let Some((before, ..)) = moved_blades(track, which, stamped) {
        frames.push(before);
    }
    let pose = track.frame_pose(last, which);
    let mut next = last + 1;
    while next < times.len()
        && track.frame_pose(next, which) == pose
        && times[next] - times[last] <= MAX_SWEEP_SECONDS
    {
        next += 1;
    }
    if next < times.len() {
        frames.push(next);
    }
    frames.retain(|&frame| frame >= 1);
    frames
}

/// Frames around the cut with song times of their own: some recorders stamp a frame with the time of
/// the one before, so the note the game cut is one frame further along.
fn note_frames(track: &ReplayTrack, frame: usize) -> Vec<usize> {
    let times = &track.times;
    let mut frames = vec![frame];
    let mut at = frame;
    for _ in 0..NOTE_FRAMES_BEFORE {
        let earlier = times.partition_point(|&t| t < times[at]);
        if earlier == 0 {
            break;
        }
        at = earlier - 1;
        frames.push(at);
    }
    let mut at = frame;
    for _ in 0..NOTE_FRAMES_AFTER {
        at = times.partition_point(|&t| t <= times[at]);
        if at >= times.len() {
            break;
        }
        frames.push(at);
    }
    frames
}
