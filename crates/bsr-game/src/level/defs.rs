use super::options::VisualModifier;
use crate::level::time_rows::{GameplayType, ScoringType};
use crate::objects::arcs::ArcPath;
use bsr_format::beatmap::ColorType;
use glam::{Quat, Vec2, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteResult {
    None,
    Good,
    Bad,
    Miss,
    Bomb,
}

/// Noodle Extensions' and Chroma's per-object data; None on maps that do not activate the mods.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectOverrides {
    pub noodle: Option<Box<crate::heck::noodle::NoodleObject>>,
    pub chroma: Option<Box<crate::heck::noodle::ChromaObject>>,
}

impl ObjectOverrides {
    pub fn tracks(&self) -> &[u32] {
        self.noodle.as_ref().map_or(&[], |n| n.tracks.as_slice())
    }

    /// The static Chroma color.
    pub fn color(&self) -> Option<glam::Vec4> {
        self.chroma.as_ref().and_then(|c| c.color)
    }
}

/// NoteSpawnData + what NoteMovement.Init / NoteJump.Init derive from it.
#[derive(Clone, Copy, Debug)]
pub struct NoteSpawn {
    pub jump_offset_y: f32,
    /// moveStartOffset = moveEndOffset (+ _zOffset): the floor movement and the jump start
    pub move_offset: Vec3,
    /// jumpEndOffset (+ _zOffset): the note's own lane.
    pub jump_end_offset: Vec3,
    pub gravity_base: f32,
    pub end_rotation: Quat,
    pub middle_rotation: Quat,
    pub y_avoidance: f32,
    pub world_rotation: Quat,
    pub inverse_world_rotation: Quat,
    pub rotate_towards_player: bool,
    /// MoveTowardsHead before game 1.40: the head's z counts more and more until the beat.
    pub ramped_head: bool,
    pub uniform_scale: f32,
    pub visual: VisualModifier,
    /// DisappearingArrowControllerBase min / max distance (DA, GN).
    pub disappear_min: f32,
    pub disappear_max: f32,
}

#[derive(Clone, Debug)]
pub struct NoteDef {
    pub gameplay: GameplayType,
    pub scoring: ScoringType,
    pub color: ColorType,
    pub cut_direction: i32,
    pub beat: f32,
    pub time: f32,
    pub line_index: i32,
    pub line_layer: i32,
    pub before_jump_layer: i32,
    pub flip_line_index: i32,
    pub flip_y_side: f32,
    pub angle_offset: f32,
    /// 90/360 lane rotation in degrees (game sign, Unity yaw).
    pub rotation: i32,
    pub fake: bool,
    pub chain: Option<u32>,
    pub slice_index: i32,
    pub spawn_time: f32,
    /// NoteData.timeToPrevColorNote (chain links: the slice fraction × half the chain's duration).
    pub time_to_prev_color_note: f32,
    pub spawn: NoteSpawn,
    pub replay_event: Option<u32>,
    pub result: NoteResult,
    /// The frame song time BeatLeader's replayer cuts it (good / bad cuts, bomb hits)
    pub cut_at: f32,
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

#[derive(Clone, Debug)]
pub struct ObstacleDef {
    pub beat: f32,
    pub time: f32,
    pub duration: f32,
    pub line_index: i32,
    pub line_layer: i32,
    pub width: i32,
    pub height: i32,
    pub rotation: i32,
    pub fake: bool,
    pub spawn_time: f32,
    pub jump_offset_y: f32,
    /// ObstacleSpawnData.moveOffset: x = the wall's centre, y = its bottom.
    pub move_offset: Vec3,
    /// Metres; negative sizes keep their sign, like the game's StretchableObstacle.
    pub obstacle_width: f32,
    pub obstacle_height: f32,
    /// ObstacleController.Init's _length (the movement at the spawn).
    pub init_length: f32,
    pub world_rotation: Quat,
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

pub(crate) const GRID_HALF_WIDTH: f32 = 1.2;

/// Noodle zeroes an `uninteractable` wall's bounds before storing them
pub(crate) fn wall_is_uninteractable(
    fake: bool,
    noodle: Option<&crate::heck::noodle::NoodleObject>,
) -> bool {
    fake || noodle.is_some_and(|n| n.uninteractable)
}

/// A wall that cannot touch a player standing in the grid
pub fn decorative_wall(
    fake: bool,
    noodle: Option<&crate::heck::noodle::NoodleObject>,
    centre_x: f32,
    width: f32,
) -> bool {
    if wall_is_uninteractable(fake, noodle) {
        return true;
    }
    let half = width.abs() * 0.5 * noodle.map_or(1.0, |n| n.scale.x.abs());
    const EPS: f32 = 1e-4;
    centre_x + half <= -GRID_HALF_WIDTH + EPS || centre_x - half >= GRID_HALF_WIDTH - EPS
}

/// An arc (SliderData.Type.Normal).
#[derive(Clone, Debug)]
pub struct ArcDef {
    pub color: ColorType,
    pub beat: f32,
    pub time: f32,
    pub tail_beat: f32,
    pub tail_time: f32,
    pub head_line_index: i32,
    pub head_line_layer: i32,
    pub head_cut_direction: i32,
    pub head_control_point_length_multiplier: f32,
    pub head_angle_offset: f32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    pub tail_cut_direction: i32,
    pub tail_control_point_length_multiplier: f32,
    pub tail_angle_offset: f32,
    pub mid_anchor_mode: i32,
    pub rotation: i32,
    pub tail_rotation: i32,
    pub has_head_note: bool,
    pub has_tail_note: bool,
    pub head_before_jump_layer: i32,
    pub tail_before_jump_layer: i32,
    pub head_note: Option<u32>,
    pub tail_note: Option<u32>,
    pub fake: bool,
    pub spawn_time: f32,
    pub jump_offset_y: f32,
    pub ne_head: Option<Vec2>,
    pub ne_tail: Option<Vec2>,
    pub head_gravity_base: f32,
    pub tail_gravity_base: f32,
    pub world_rotation: Quat,
    pub path: ArcPath,
    /// The `_Random` shift of the MistNoise streaks (a stable per-arc hash).
    pub random: f32,
    pub attract_from: f32,
    /// For SliderIntensityEffect's dip: (event time, missed or badly cut).
    pub head_result: Option<(f32, bool)>,
    pub end_bound: f32,
    pub overrides: ObjectOverrides,
}

#[derive(Clone, Debug)]
pub struct ChainDef {
    pub color: ColorType,
    pub beat: f32,
    pub time: f32,
    pub tail_beat: f32,
    pub tail_time: f32,
    pub slice_count: i32,
    pub squish_amount: f32,
    pub head_line_index: i32,
    pub head_line_layer: i32,
    pub tail_line_index: i32,
    pub tail_line_layer: i32,
    pub head_note: Option<u32>,
    pub links: Vec<u32>,
    pub rotation: i32,
    pub fake: bool,
    pub overrides: ObjectOverrides,
}
