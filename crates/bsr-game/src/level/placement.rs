use super::defs::ObjectOverrides;
use super::options::{JumpSetting, Mods, Options, VisualModifier};
use crate::heck::noodle::{ChromaObject, NoodleObject, ObjectMovement};
use crate::level::mapping_extensions::{self as mx, Me};
use crate::level::movement::{
    half_jump_duration_in_beats, note_jump_movement_speed, Movement, MovementModel, NjsEventTime,
    NoteJumpValue, MAX_HALF_JUMP_DISTANCE, MOVE_DURATION, OBSTACLE_TOP_POS_Y,
    OBSTACLE_VERTICAL_OFFSET, START_HALF_JUMP_BEATS, VERTICAL_OBSTACLE_POS_Y,
};
use crate::replay::ReplayTrack;
use crate::unity_math::{d, euler_deg, round_to_int, st, wrap360};
use bsr_format::bsor::Replay;
use bsr_format::{BpmTimeline, LoadedMap};
use glam::{Quat, Vec2, Vec3};

pub(super) fn movement_model(
    map: &LoadedMap,
    replay: &Replay,
    timeline: &BpmTimeline,
    options: &Options,
) -> MovementModel {
    let info = &map.info;
    let diff = &map.difficulty;
    let bpm = info.beats_per_minute;
    let njs = note_jump_movement_speed(&diff.difficulty, diff.note_jump_movement_speed);
    let offset = diff.note_jump_start_beat_offset;
    let mut events = Vec::with_capacity(map.beatmap.njs_events.len());
    let mut sorted = map.beatmap.njs_events.clone();
    sorted.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    let mut prev: Option<f32> = None;
    for e in &sorted {
        let delta = match prev {
            Some(p) if e.use_previous => p,
            _ => e.delta,
        };
        prev = Some(delta);
        events.push(NjsEventTime {
            time: timeline.beat_to_time(e.beat),
            relative_njs: delta,
            ease: e.ease,
        });
    }
    let dynamic = MovementModel::new(bpm, njs, NoteJumpValue::BeatOffset(offset), events.clone());
    let fixed = |jd: f32| {
        let hjd = st(d(jd) / (2.0 * d(njs)));
        MovementModel::new(bpm, njs, NoteJumpValue::JumpDuration(hjd), events.clone())
    };
    match options.jump {
        JumpSetting::Map => dynamic,
        JumpSetting::Distance(jd) => fixed(jd),
        // GetNoteJumpValues: a float sum
        JumpSetting::BeatOffset(player) => MovementModel::new(
            bpm,
            njs,
            NoteJumpValue::BeatOffset(st(d(offset) + d(player))),
            events.clone(),
        ),
        JumpSetting::Duration(hjd) => {
            MovementModel::new(bpm, njs, NoteJumpValue::JumpDuration(hjd), events.clone())
        }
        JumpSetting::Replay => {
            let jd = replay.info.jump_distance;
            if jd > 5.0 {
                fixed(jd)
            } else {
                dynamic
            }
        }
    }
}

/// BeatmapObjectSpawnMovementData.GetObstacleSpawnData, with Mapping Extensions' lanes
pub(super) fn obstacle_spawn(
    me: Me,
    line_index: i32,
    layer: i32,
    width: i32,
    height: i32,
    jump_offset_y: f32,
) -> (Vec3, f32, f32) {
    let mut x = mx::line_x(me, line_index);
    let mut y = st(d(mx::line_y(me, layer)) + d(OBSTACLE_VERTICAL_OFFSET));
    y = st(d(y) + d(jump_offset_y));
    y = y.max(VERTICAL_OBSTACLE_POS_Y);
    let h = st(height as f64 * 0.6f32 as f64).min(st(d(OBSTACLE_TOP_POS_Y) - d(y)));
    let w = st(d(mx::obstacle_width_lanes(me, width)) * 0.6f32 as f64);
    x = st(d(x) + (d(w) - 0.6f32 as f64) * 0.5);
    (Vec3::new(x, y, 0.0), w, mx::obstacle_height(me, height, h))
}

/// ObstacleController.Init's _length (the head z and the zero offset cancel, under 1 µm).
pub(crate) fn obstacle_length(mv: &Movement, duration: f32) -> f32 {
    let center = crate::level::movement::CENTER_Z;
    let mag =
        (st(d(st(d(center) - d(mv.half_jump_distance)))
            - d(st(d(center) + d(mv.half_jump_distance)))))
        .abs();
    let num = st(d(mag) / d(mv.jump_duration));
    st(d(num) * d(duration))
}

/// SpawnDataManager.Get2DNoteOffset x for a float lane.
pub(super) fn ne_x(line: f32) -> f32 {
    st((d(st(-1.5)) + d(line)) * 0.6f32 as f64)
}

/// SpawnDataManager.LineYPosForLineLayer for a float layer.
pub(super) fn ne_y(layer: f32) -> f32 {
    st(0.25f32 as f64 + d(layer) * 0.6f32 as f64)
}

/// SpawnDataManager.HighestJumpPosYForLineLayer: Noodle's linear fit for every object
pub(super) fn ne_highest(layer: f32, joy: f32) -> f32 {
    st(0.525f32 as f64 * d(layer) + 0.858_333f32 as f64 + d(joy))
}

/// NoodleMovementDataProvider.InitObject
pub(super) fn object_movement(
    o: &NoodleObject,
    base: &MovementModel,
    map_offset: f32,
    spawn: f32,
) -> Option<ObjectMovement> {
    if o.njs.is_none() && o.spawn_offset.is_none() {
        return None;
    }
    let njs = o.njs.unwrap_or_else(|| base.njs_at(spawn));
    let offset = o.spawn_offset.unwrap_or(map_offset);
    let beats = half_jump_duration_in_beats(
        START_HALF_JUMP_BEATS,
        MAX_HALF_JUMP_DISTANCE,
        njs,
        base.one_beat_duration,
        offset,
    );
    let hjd = st(d(base.one_beat_duration) * d(beats));
    let jd = st(d(hjd) * 2.0);
    let dist = st(d(njs) * d(jd));
    Some(ObjectMovement {
        njs,
        half_jump_duration: hjd,
        jump_duration: jd,
        half_jump_distance: st(d(dist) * 0.5),
    })
}

/// SpawnDataManager.GetSpawnAheadTime: moveDuration + jumpDuration / 2.
pub(super) fn noodle_ahead(base: &MovementModel, obj: Option<ObjectMovement>, time: f32) -> f32 {
    let hjd = obj.map_or_else(
        || base.at(time).half_jump_duration,
        |m| m.half_jump_duration,
    );
    st(d(MOVE_DURATION) + d(hjd))
}

pub(super) fn noodle_filtered(track: &ReplayTrack, spawn: f32, end: f32) -> bool {
    let processed = if track.has_frames() {
        track.delivery_time(spawn)
    } else {
        spawn
    };
    !(processed < end)
}

/// A note's overrides with the NoteInitNoodlifier values Noodle derives at Init.
#[allow(clippy::too_many_arguments)]
pub(super) fn note_overrides(
    noodle: Option<NoodleObject>,
    chroma: Option<ChromaObject>,
    mods: Mods,
    obj_mv: Option<ObjectMovement>,
    world_rotation: Quat,
    move_offset: Vec3,
    jump_end: Vec3,
    gravity_base: f32,
) -> ObjectOverrides {
    let noodle = noodle.map(|mut o| {
        if mods.noodle {
            o.movement = obj_mv;
            o.init_world_rotation = world_rotation;
            // InternalNoteOffset: the jump end's x at the apex height
            o.note_offset = Vec3::new(jump_end.x, st(d(move_offset.y) + d(gravity_base)), 0.0);
        }
        Box::new(o)
    });
    ObjectOverrides {
        noodle,
        chroma: chroma.map(Box::new),
    }
}

/// DisappearingArrowControllerBase.CalculateMinMaxDistance; `head_z` at the spawn.
pub(super) fn disappear_distances(
    movement: &MovementModel,
    head_z: f32,
    visual: VisualModifier,
    spawn: f32,
    move_offset_z: f32,
) -> (f32, f32) {
    let mv = movement.at(spawn);
    let move_end_z = st(d(st(d(head_z) + d(mv.move_end_z()))) + d(move_offset_z));
    let ghost = visual == VisualModifier::Ghost;
    let max = st(d(move_end_z) * 0.8f32 as f64).min(if ghost { 10.0 } else { 14.0 });
    let min = st(d(move_end_z) * 0.5).min(if ghost { 4.0 } else { 8.0 });
    (min, max)
}

/// NoteJump.Init's (end, middle) rotations
pub(super) fn jump_rotations(
    note_time: f32,
    end_angle: f32,
    jump_end_offset: Vec3,
    random: bool,
) -> (Quat, Quat) {
    const RANDOM_ROTATIONS: [[f32; 3]; 10] = [
        [-0.954_387_1, -0.118_378_4, 0.274_101_9],
        [0.768_085_4, -0.088_055_21, 0.634_264_2],
        [-0.678_015_7, 0.306_681, -0.668_013_1],
        [0.125_501_4, 0.939_864_3, 0.317_654_6],
        [0.365_105, -0.366_497_4, -0.855_790_9],
        [-0.879_065_3, -0.062_447_48, -0.472_593_4],
        [0.018_863_05, -0.806_579_8, 0.590_824_1],
        [-0.145_543_5, 0.890_144_5, 0.431_809_9],
        [0.076_511_93, 0.947_472_5, -0.310_550_8],
        [0.130_698_3, -0.250_843_8, -0.959_163_9],
    ];
    let end = euler_deg(0.0, 0.0, end_angle);
    if !random {
        return (end, end);
    }
    let v = jump_end_offset;
    let key = round_to_int(st(d(note_time) * 10.0 + d(v.x) * 2.0 + d(v.y) * 2.0));
    let index = (key % 10).unsigned_abs() as usize;
    let r = RANDOM_ROTATIONS[index];
    // _endRotation.eulerAngles (0, 0, end mod 360) + random · 20
    let ez = wrap360(end_angle);
    let middle = euler_deg(
        st(d(r[0]) * 20.0),
        st(d(r[1]) * 20.0),
        st(d(ez) + d(r[2]) * 20.0),
    );
    (end, middle)
}

/// BurstSliderSpawner.BezierCurve: position and tangent.
pub(super) fn bezier2(p0: Vec2, p1: Vec2, p2: Vec2, t: f32) -> (Vec2, Vec2) {
    let num = 1.0 - t;
    let pos = num * num * p0 + 2.0 * num * t * p1 + t * t * p2;
    let tangent = 2.0 * (1.0 - t) * (p1 - p0) + 2.0 * t * (p2 - p1);
    (pos, tangent)
}
