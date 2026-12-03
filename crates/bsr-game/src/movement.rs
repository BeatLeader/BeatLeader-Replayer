//! BeatmapObjectSpawnMovementData (lane geometry, spawn offsets) and VariableMovementDataProvider (jump duration and
//! distance, NJS events) as pure functions of the song time.
//!
//! The provider's ManualUpdate recomputes everything from the target NJS once per frame, so [`MovementModel::at`] is a
//! function of the song time (seek-pure). NoteJump reads it until its missed mark, ObstacleController until its avoided
//! mark, SliderMovement always: NJS events move objects after their spawn.

use glam::Vec3;

use crate::umath::{d, interpolate, st};

/// BeatmapObjectSpawnMovementData._centerPos.z.
pub const CENTER_Z: f32 = 0.65;
/// NoteMovement._zOffset: notes sit beyond the plane; walls and arcs don't add it.
pub const NOTE_Z_OFFSET: f32 = 0.25;
/// VariableMovementDataProvider.kMoveDuration: the floor movement before the jump.
pub const MOVE_DURATION: f32 = 0.5;
/// VariableMovementDataProvider.kMoveDistance: the floor movement starts this far beyond the jump start.
pub const MOVE_DISTANCE: f32 = 100.0;
/// VariableMovementDataProvider.kMinNoteJumpMovementSpeed.
pub const MIN_NJS: f32 = 0.01;
/// BeatmapObjectSpawnMovementData._startHalfJumpDurationInBeats.
pub const START_HALF_JUMP_BEATS: f32 = 4.0;
/// BeatmapObjectSpawnMovementData._maxHalfJumpDistance.
pub const MAX_HALF_JUMP_DISTANCE: f32 = 18.0;
/// NoteJump.kMissedTimeOffset: NoteJump stops refreshing its movement values at note time + 0.15 s.
pub const MISSED_TIME_OFFSET: f32 = 0.15;
/// ObstacleController.kAvoidMarkTimeOffset.
pub const AVOID_MARK_TIME_OFFSET: f32 = 0.15;
/// NoteJump / ObstacleController._endDistanceOffset: the pull-away behind the player after 3/4 of the jump (notes) /
/// the avoided mark (walls).
pub const END_DISTANCE_OFFSET: f32 = 500.0;
/// StaticBeatmapObjectSpawnMovementData.kNoteLinesDistance.
pub const NOTE_LINES_DISTANCE: f32 = 0.6;
/// BeatmapObjectSpawnMovementData._verticalObstaclePosY: walls never start lower.
pub const VERTICAL_OBSTACLE_POS_Y: f32 = 0.1;
/// BeatmapObjectSpawnMovementData._obstacleTopPosY: vanilla walls are capped here.
pub const OBSTACLE_TOP_POS_Y: f32 = 3.1;
/// StaticBeatmapObjectSpawnMovementData.kObstacleVerticalOffset.
pub const OBSTACLE_VERTICAL_OFFSET: f32 = -0.15;

/// GetNoteOffset x (two float stores).
#[inline]
pub fn line_x(line_index: i32) -> f32 {
    let num = st(-(4.0 - 1.0) * 0.5);
    st((d(num) + line_index as f64) * 0.6f32 as f64)
}

/// LineYPosForLineLayer.
#[inline]
pub fn line_y(layer: i32) -> f32 {
    st(0.25f32 as f64 + 0.6f32 as f64 * layer as f64)
}

/// HighestJumpPosYForLineLayerWithoutJumpOffset: every layer above 1 is Top.
#[inline]
pub fn highest_jump_y(layer: i32) -> f32 {
    match layer {
        0 => 0.85,
        1 => 1.4,
        _ => 1.9,
    }
}

/// GetGravityBase.
#[inline]
pub fn gravity_base(layer: i32, before_jump_layer: i32, jump_offset_y: f32) -> f32 {
    let highest = st(d(highest_jump_y(layer)) + d(jump_offset_y));
    st(d(highest) - d(line_y(before_jump_layer)))
}

/// GetNoteOffset (right vector +x, no z).
#[inline]
pub fn note_offset(line_index: i32, layer: i32) -> Vec3 {
    Vec3::new(line_x(line_index), line_y(layer), 0.0)
}

/// PlayerHeightToJumpOffsetYProvider.JumpOffsetYForPlayerHeight.
#[inline]
pub fn jump_offset_y_for_height(height: f32) -> f32 {
    st((d(height) - d(1.8)) * 0.5).clamp(-0.2, 0.6)
}

/// BeatmapDifficultyMethods.NoteJumpMovementSpeed: the map's NJS, or the difficulty default when it is not positive.
pub fn note_jump_movement_speed(difficulty: &str, njs: f32) -> f32 {
    if njs > 0.0 {
        return njs;
    }
    match difficulty {
        "Easy" | "Normal" | "Hard" => 10.0,
        "Expert" => 12.0,
        "ExpertPlus" => 16.0,
        _ => 5.0,
    }
}

/// CoreMathUtils.CalculateHalfJumpDurationInBeats: halve the start duration while its distance exceeds the max, add
/// the offset, at least a quarter beat.
pub fn half_jump_duration_in_beats(start: f32, max_distance: f32, njs: f32, one_beat: f32, offset: f32) -> f32 {
    let mut half = start;
    while d(njs) * d(one_beat) * d(half) > d(max_distance) - d(0.001) {
        half = st(d(half) / 2.0);
    }
    half = st(d(half) + d(offset));
    if half < 0.25 {
        half = 0.25;
    }
    half
}

/// NoteJumpValueType + its value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteJumpValue {
    BeatOffset(f32),
    /// A fixed half jump duration in seconds.
    JumpDuration(f32),
}

/// The provider's state for one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Movement {
    pub njs: f32,
    pub half_jump_duration: f32,
    pub jump_duration: f32,
    pub jump_distance: f32,
    pub half_jump_distance: f32,
    pub waiting_duration: f32,
}

impl Movement {
    /// `_moveStartPosition.z`.
    #[inline]
    pub fn move_start_z(&self) -> f32 {
        let dist = st(d(MOVE_DISTANCE) + d(self.half_jump_distance));
        st(d(CENTER_Z) + d(dist))
    }

    /// `_moveEndPosition.z` (the jump start).
    #[inline]
    pub fn move_end_z(&self) -> f32 {
        st(d(CENTER_Z) + d(self.half_jump_distance))
    }

    /// `_jumpEndPosition.z`.
    #[inline]
    pub fn jump_end_z(&self) -> f32 {
        st(d(CENTER_Z) - d(self.half_jump_distance))
    }

    /// CalculateCurrentNoteJumpGravity.
    #[inline]
    pub fn gravity(&self, gravity_base: f32) -> f32 {
        st(2.0 * d(gravity_base) / (d(self.half_jump_duration) * d(self.half_jump_duration)))
    }
}

/// A NoteJumpSpeedEventData in song time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NjsEventTime {
    pub time: f32,
    pub relative_njs: f32,
    /// Applies to the interpolation that ENDS at the event.
    pub ease: i32,
}

/// VariableMovementDataProvider after Init, evaluated at any song time.
#[derive(Clone, Debug)]
pub struct MovementModel {
    pub init_njs: f32,
    pub one_beat_duration: f32,
    pub value: NoteJumpValue,
    pub half_jump_duration_in_beats: f32,
    pub spawn_ahead_time: f32,
    /// Over the map's events (<= 0); stretches the spawn-ahead time.
    pub min_relative_njs: f32,
    /// Sorted by time.
    pub njs_events: Vec<NjsEventTime>,
    /// At the slowest NJS, for spawn windows.
    pub max_half_jump_duration: f32,
}

impl MovementModel {
    /// VariableMovementDataProvider.Init.
    pub fn new(bpm: f32, njs: f32, value: NoteJumpValue, mut njs_events: Vec<NjsEventTime>) -> MovementModel {
        njs_events.sort_by(|a, b| a.time.total_cmp(&b.time));
        // BeatmapObjectSpawnController.Start: the min over the events' relative NJS, starting at 0
        let min_relative = njs_events.iter().fold(0.0f32, |m, e| m.min(e.relative_njs));
        let one_beat = st(60.0 / d(bpm));
        let offset = match value {
            NoteJumpValue::BeatOffset(o) => o,
            NoteJumpValue::JumpDuration(_) => 0.0,
        };
        let hjd_beats = half_jump_duration_in_beats(START_HALF_JUMP_BEATS, MAX_HALF_JUMP_DISTANCE, njs, one_beat, offset);
        let mut model = MovementModel {
            init_njs: njs,
            one_beat_duration: one_beat,
            value,
            half_jump_duration_in_beats: hjd_beats,
            spawn_ahead_time: 0.0,
            min_relative_njs: min_relative,
            njs_events,
            max_half_jump_duration: 0.0,
        };
        // the slowest notes need the longest lead
        let num = (njs).min(st(d(njs) + d(min_relative)));
        model.spawn_ahead_time = match value {
            NoteJumpValue::BeatOffset(_) => {
                let lead = st(d(one_beat) * d(hjd_beats) / (d(num) / d(njs)));
                st(0.5 + d(lead))
            }
            NoteJumpValue::JumpDuration(hjd) => st(0.5 + d(hjd)),
        };
        model.max_half_jump_duration = model.movement_for_njs(st(d(njs) + d(min_relative)).max(MIN_NJS)).half_jump_duration;
        model
    }

    /// InterpolationData.GetValue of the interpolation the latest event at or before `time` set (toward the next
    /// event's value when that one eases); 0 before the first event.
    pub fn relative_njs(&self, time: f32) -> f32 {
        let events = &self.njs_events;
        let i = events.partition_point(|e| e.time <= time);
        if i == 0 {
            return 0.0;
        }
        let cur = events[i - 1];
        let (mut to_time, mut to_value, mut ease) = (cur.time, cur.relative_njs, crate::umath::ease::NONE);
        if let Some(next) = events.get(i) {
            if next.ease != crate::umath::ease::NONE {
                to_time = next.time;
                to_value = next.relative_njs;
                ease = next.ease;
            }
        }
        let from_value = cur.relative_njs;
        let from_time = cur.time;
        let duration = st(d(to_time) - d(from_time));
        if ease == crate::umath::ease::NONE {
            return if d(time) >= d(from_time) + d(duration) { to_value } else { from_value };
        }
        let t = if duration > 0.0 { st((d(time) - d(from_time)) / d(duration)).clamp(0.0, 1.0) } else { 1.0 };
        st(d(from_value) + (d(to_value) - d(from_value)) * d(interpolate(t, ease)))
    }

    #[inline]
    pub fn njs_at(&self, time: f32) -> f32 {
        if self.njs_events.is_empty() {
            return self.init_njs;
        }
        st(d(self.init_njs) + d(self.relative_njs(time))).max(MIN_NJS)
    }

    /// The provider after ManualUpdate(time).
    #[inline]
    pub fn at(&self, time: f32) -> Movement {
        self.movement_for_njs(self.njs_at(time))
    }

    /// ManualUpdate's recomputation for a target NJS.
    pub fn movement_for_njs(&self, njs: f32) -> Movement {
        let (half_jump_duration, jump_duration) = match self.value {
            NoteJumpValue::BeatOffset(_) => {
                // a slower NJS stretches the jump in time; a faster one keeps the time and lengthens the distance
                let num = st(d(njs) / d(self.init_njs)).min(1.0);
                let hjd = st(d(self.one_beat_duration) * d(self.half_jump_duration_in_beats) / d(num));
                (hjd, st(d(hjd) * 2.0))
            }
            NoteJumpValue::JumpDuration(hjd) => (hjd, st(d(hjd) * 2.0)),
        };
        let jump_distance = st(d(njs) * d(jump_duration));
        Movement {
            njs,
            half_jump_duration,
            jump_duration,
            jump_distance,
            half_jump_distance: st(d(jump_distance) * 0.5),
            waiting_duration: st(d(self.spawn_ahead_time) - 0.5 - d(half_jump_duration)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lane_geometry() {
        // `(-1.5 + 0) * 0.6f` in double rounds to -0.90000004
        assert_eq!(line_x(0), -0.900_000_04);
        assert!((line_x(3) - 0.9).abs() < 1e-6);
        assert_eq!(line_x(1), -0.3);
        assert_eq!(line_y(0), 0.25);
        assert!((line_y(2) - 1.45).abs() < 1e-6);
        for l in 0..3 {
            let js = 0.6 * (l as f32 + 1.0) + 0.05 * (5.0 - l as f32 - if l > 1 { 1.0 } else { 0.0 });
            assert!((highest_jump_y(l) - js).abs() < 1e-6);
        }
        assert_eq!(jump_offset_y_for_height(1.8), 0.0);
        assert_eq!(jump_offset_y_for_height(3.0), 0.6);
        assert_eq!(jump_offset_y_for_height(1.0), -0.2);
    }

    #[test]
    fn half_jump_halving() {
        // 120 BPM, NJS 16: 16 · 0.5 · 4 = 32 > 18 -> 2 beats
        assert_eq!(half_jump_duration_in_beats(4.0, 18.0, 16.0, 0.5, 0.0), 2.0);
        // 9 · 0.5 · 4 = 18 > 17.999 -> 2 beats
        assert_eq!(half_jump_duration_in_beats(4.0, 18.0, 9.0, 0.5, 0.0), 2.0);
        // 17.8 < 17.999 -> 4 beats; offset -4 -> clamped to a quarter beat
        assert_eq!(half_jump_duration_in_beats(4.0, 18.0, 8.9, 0.5, 0.0), 4.0);
        assert_eq!(half_jump_duration_in_beats(4.0, 18.0, 8.9, 0.5, -4.0), 0.25);
    }

    #[test]
    fn dynamic_jump() {
        // 120 BPM, NJS 16, offset 0
        let m = MovementModel::new(120.0, 16.0, NoteJumpValue::BeatOffset(0.0), vec![]);
        let mv = m.at(10.0);
        assert_eq!(mv.half_jump_duration, 1.0);
        assert_eq!(mv.jump_duration, 2.0);
        assert_eq!(mv.jump_distance, 32.0);
        assert_eq!(mv.half_jump_distance, 16.0);
        assert_eq!(m.spawn_ahead_time, 1.5);
        assert_eq!(mv.waiting_duration, 0.0);
        assert_eq!(mv.move_end_z(), 16.65);
        assert_eq!(mv.jump_end_z(), st(0.65 - 16.0));
        assert_eq!(mv.move_start_z(), 116.65);
    }

    #[test]
    fn glassdesert_fixed_duration_matches_dump() {
        // values from a game dump
        let m = MovementModel::new(136.38, 17.0, NoteJumpValue::JumpDuration(0.879_907), vec![]);
        let mv = m.at(41.3);
        assert!((mv.jump_duration - 1.75981).abs() < 2e-5);
        assert!((mv.jump_distance - 29.91685).abs() < 2e-4);
        assert!((mv.half_jump_distance - 14.95842).abs() < 1e-4);
        assert!((mv.move_end_z() - 15.60842).abs() < 1e-4);
        assert!((mv.jump_end_z() + 14.30842).abs() < 1e-4);
        assert!((m.spawn_ahead_time - 1.37991).abs() < 2e-5);
        assert!((m.one_beat_duration - 0.43995).abs() < 1e-5);
    }

    #[test]
    fn njs_events() {
        // base 10 at 120 BPM (hjd 1 s); -5 at 2 s, linear back to 0 at 4 s
        let ev = vec![
            NjsEventTime { time: 2.0, relative_njs: -5.0, ease: -1 },
            NjsEventTime { time: 4.0, relative_njs: 0.0, ease: 0 },
        ];
        let m = MovementModel::new(120.0, 10.0, NoteJumpValue::BeatOffset(0.0), ev);
        assert_eq!(m.min_relative_njs, -5.0);
        assert_eq!(m.spawn_ahead_time, 2.5);
        assert_eq!(m.njs_at(1.0), 10.0);
        assert_eq!(m.njs_at(2.0), 5.0);
        assert_eq!(m.njs_at(3.0), 7.5);
        assert_eq!(m.njs_at(5.0), 10.0);
        // half the speed stretches the jump to 2 s and keeps the distance
        let mv = m.at(2.0);
        assert_eq!(mv.half_jump_duration, 2.0);
        assert_eq!(mv.jump_distance, 20.0);
        assert_eq!(mv.waiting_duration, 0.0);
        // at full speed the waiting duration absorbs the longer lead
        assert_eq!(m.at(0.0).waiting_duration, 1.0);
        assert_eq!(m.max_half_jump_duration, 2.0);
    }
}
