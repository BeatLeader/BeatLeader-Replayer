//! Walls: ObstacleController.ManualUpdate / GetPosForTime in the game's float arithmetic.

use glam::{Mat4, Quat, Vec3, Vec4};

use crate::heck::noodle::FrameView;
use crate::level::movement::{
    Movement, AVOID_MARK_TIME_OFFSET, END_DISTANCE_OFFSET, MOVE_DURATION,
};
use crate::level::{obstacle_length, Level};
use crate::unity_math::{d, lerp3_unclamped, lerp_unclamped, st};

/// ObstacleController.Init builds the box at 0.98 × the width.
const INIT_WIDTH_MUL: f32 = 0.98;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObstacleState {
    pub obstacle: u32,
    pub position: Vec3,
    pub rotation: Quat,
    pub width: f32,
    pub height: f32,
    /// GetObstacleLength follows the NJS.
    pub length: f32,
    /// Init's 0.98 × width; the full width once an NJS change re-sized it (SetSizeAndOffset).
    pub render_width: f32,
    pub moving_in: bool,
    pub jump_elapsed: f32,
    /// The wall transform's full world matrix (Noodle parent and localScale included).
    pub world: Mat4,
    /// Noodle dissolve: the visible fraction.
    pub dissolve: f32,
    /// Chroma's color, HDR kept; None = the scheme's.
    pub chroma_color: Option<Vec4>,
    pub fake: bool,
    pub selected: bool,
}

impl Default for ObstacleState {
    fn default() -> ObstacleState {
        ObstacleState {
            obstacle: 0,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            width: 0.0,
            height: 0.0,
            length: 0.0,
            render_width: 0.0,
            moving_in: false,
            jump_elapsed: 0.0,
            world: Mat4::IDENTITY,
            dissolve: 1.0,
            chroma_color: None,
            fake: false,
            selected: false,
        }
    }
}

fn pulled_z(z: f32, num: f32, avoided_mark: f32, finish: f32) -> f32 {
    let u = st((d(num) - d(avoided_mark)) / (d(finish) - d(avoided_mark)));
    let u = st(d(u) * d(u) * d(u));
    st(d(z) - d(lerp_unclamped(0.0, END_DISTANCE_OFFSET, u)))
}

pub(crate) fn evaluate_obstacle(
    level: &Level,
    index: u32,
    song_time: f32,
    out: &mut ObstacleState,
) -> bool {
    let o = &level.obstacles[index as usize];
    let mark_time = st(d(o.time) + d(o.duration) + d(AVOID_MARK_TIME_OFFSET));
    let now = level.movement.at(song_time);
    // ObstacleController refreshes its movement values until the avoided mark, then holds them
    let mv = if song_time < mark_time {
        now
    } else {
        level.movement.at(mark_time)
    };
    let jump_duration_now = now.jump_duration;
    let hjd = mv.half_jump_duration;
    let start_time_offset = st(d(o.time) - d(MOVE_DURATION) - d(hjd));
    let num = st(d(song_time) - d(start_time_offset));
    let finish = st(d(MOVE_DURATION) + d(mv.jump_duration) + d(o.duration));
    if num > finish {
        return false;
    }
    let avoided_mark = st(d(MOVE_DURATION) + d(hjd) + d(o.duration) + d(AVOID_MARK_TIME_OFFSET));
    let head_z = level.head_z(if num > avoided_mark && mark_time < song_time {
        mark_time
    } else {
        song_time
    });
    let offset = o.move_offset;
    let mid_z = st(d(head_z) + d(mv.move_end_z()));
    let end_z = st(d(head_z) + d(mv.jump_end_z()));
    let lane = if num < MOVE_DURATION {
        let start_z = st(d(head_z) + d(mv.move_start_z()));
        let a = Vec3::new(offset.x, offset.y, st(d(start_z) + d(offset.z)));
        let b = Vec3::new(offset.x, offset.y, st(d(mid_z) + d(offset.z)));
        lerp3_unclamped(a, b, st(d(num) / d(MOVE_DURATION)))
    } else {
        let t = st((d(num) - d(MOVE_DURATION)) / d(jump_duration_now));
        let mut z = lerp_unclamped(st(d(mid_z) + d(offset.z)), st(d(end_z) + d(offset.z)), t);
        if num > avoided_mark {
            z = pulled_z(z, num, avoided_mark, finish);
        }
        Vec3::new(offset.x, offset.y, z)
    };
    // GetObstacleLength with the current jumpDuration; SetSizeAndOffset
    let length_mv = Movement {
        jump_duration: jump_duration_now,
        ..mv
    };
    let length = obstacle_length(&length_mv, o.duration);
    let resized = (length - o.init_length).abs() > 1e-6;
    out.obstacle = index;
    out.position = o.world_rotation * lane;
    out.rotation = o.world_rotation;
    out.width = o.obstacle_width;
    out.height = o.obstacle_height;
    out.length = if resized { length } else { o.init_length };
    out.render_width = if resized {
        o.obstacle_width
    } else {
        st(d(o.obstacle_width) * d(INIT_WIDTH_MUL))
    };
    out.moving_in = num < MOVE_DURATION;
    out.jump_elapsed = st(d(num) - d(MOVE_DURATION));
    out.world = Mat4::from_rotation_translation(out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = o.overrides.color().filter(|_| level.mods.chroma);
    out.fake = o.fake;
    true
}

/// The map editor's track: the wall's front `shift` metres along the lane from the cut plane.
pub(crate) fn evaluate_track_obstacle(
    level: &Level,
    index: u32,
    song_time: f32,
    shift: f32,
    length: f32,
    out: &mut ObstacleState,
) {
    let o = &level.obstacles[index as usize];
    let offset = o.move_offset;
    let z = level.head_z(song_time) + crate::level::movement::CENTER_Z + offset.z + shift;
    out.obstacle = index;
    out.position = o.world_rotation * Vec3::new(offset.x, offset.y, z);
    out.rotation = o.world_rotation;
    out.width = o.obstacle_width;
    out.height = o.obstacle_height;
    out.length = length;
    out.render_width = st(d(o.obstacle_width) * d(INIT_WIDTH_MUL));
    out.moving_in = false;
    out.jump_elapsed = song_time - o.time;
    out.world = Mat4::from_rotation_translation(out.rotation, out.position);
    out.dissolve = 1.0;
    out.chroma_color = o.overrides.color().filter(|_| level.mods.chroma);
    out.fake = o.fake;
}

pub(crate) fn highlight(level: &Level, index: u32, out: &mut ObstacleState) {
    out.selected = level.view.obstacle_marked(index);
    if level.view.has_highlights() {
        let base = out
            .chroma_color
            .unwrap_or_else(|| Vec4::from_array(level.provider_inputs.colors[2]));
        if let Some(c) = level.view.obstacle_highlight(index, base) {
            out.chroma_color = Some(c);
        }
    }
}

/// [`evaluate_obstacle`] with the Noodlifier patches and Chroma's color.
pub(crate) fn evaluate_noodle_obstacle(
    level: &Level,
    index: u32,
    song_time: f32,
    frame: &crate::heck::TrackFrame,
    out: &mut ObstacleState,
) -> bool {
    let ob = &level.obstacles[index as usize];
    let (Some(o), Some(heck)) = (ob.overrides.noodle.as_deref(), level.heck.as_deref()) else {
        return evaluate_obstacle(level, index, song_time, out);
    };
    if !level.mods.noodle {
        if !evaluate_obstacle(level, index, song_time, out) {
            return false;
        }
        if level.mods.chroma && o.animated() {
            let view = FrameView { heck, frame };
            let mv = level.movement.at(song_time);
            let num = st(d(song_time) - (d(ob.time) - d(MOVE_DURATION) - d(mv.half_jump_duration)));
            let t = st((d(num) - d(MOVE_DURATION)) / (d(mv.jump_duration) + d(ob.duration)));
            out.chroma_color = crate::heck::noodle::color_offset(o, &view, t).or(out.chroma_color);
        }
        return true;
    }
    let view = FrameView { heck, frame };
    let mirror = level.mirrored;
    let (hjd, jd, half_dist, follows_head) = match o.movement {
        Some(m) => (
            m.half_jump_duration,
            m.jump_duration,
            m.half_jump_distance,
            false,
        ),
        None => {
            let mv = level.movement.at(song_time);
            (
                mv.half_jump_duration,
                mv.jump_duration,
                mv.half_jump_distance,
                true,
            )
        }
    };
    let duration = ob.duration;
    let start_time_offset = st(d(ob.time) - d(MOVE_DURATION) - d(hjd));
    let num_raw = st(d(song_time) - d(start_time_offset));
    let finish = st(d(MOVE_DURATION) + d(jd) + d(duration));
    let t_prop = crate::heck::noodle::time_property(o, &view);
    // ObstacleTimeAdjust: past the move phase a `time` value replaces the elapsed time
    let num = match t_prop {
        Some(t) if num_raw > MOVE_DURATION => {
            st(d(t) * (d(finish) - d(MOVE_DURATION)) + d(MOVE_DURATION))
        }
        _ => num_raw,
    };
    if num > finish {
        return false;
    }
    let normal_time =
        t_prop.unwrap_or_else(|| st((d(num_raw) - d(MOVE_DURATION)) / (d(jd) + d(duration))));
    let off = if o.animated() {
        crate::heck::noodle::object_offset(o, &view, normal_time, mirror)
    } else {
        Default::default()
    };
    let move_offset = ob.move_offset + off.position.unwrap_or(Vec3::ZERO);
    let avoided_mark = st(d(MOVE_DURATION) + d(hjd) + d(duration) + d(AVOID_MARK_TIME_OFFSET));
    let mark_time = st(d(ob.time) + d(duration) + d(AVOID_MARK_TIME_OFFSET));
    let head_z = if follows_head {
        level.head_z(if num > avoided_mark && mark_time < song_time {
            mark_time
        } else {
            song_time
        })
    } else {
        0.0
    };
    let c = crate::level::movement::CENTER_Z;
    let start_z = st(d(head_z)
        + d(st(d(c)
            + d(st(
                d(crate::level::movement::MOVE_DISTANCE) + d(half_dist)
            )))));
    let mid_z = st(d(head_z) + d(st(d(c) + d(half_dist))));
    let end_z = st(d(head_z) + d(st(d(c) - d(half_dist))));
    let start = Vec3::new(
        move_offset.x,
        move_offset.y,
        st(d(start_z) + d(move_offset.z)),
    );
    let mid = Vec3::new(
        move_offset.x,
        move_offset.y,
        st(d(mid_z) + d(move_offset.z)),
    );
    // DefinitePosForTime: at the clamped jump time, plus the lane offset
    let jump_time = st((d(num) - d(MOVE_DURATION)) / (d(jd) + d(duration))).clamp(0.0, 1.0);
    let lane = match crate::heck::noodle::definite_position(o, &view, jump_time, mirror) {
        Some(def) => {
            let definite = def + o.note_offset;
            if num < MOVE_DURATION {
                lerp3_unclamped(start, mid, st(d(num) / d(MOVE_DURATION))) + (definite - mid)
            } else {
                definite
            }
        }
        None => {
            if num < MOVE_DURATION {
                lerp3_unclamped(start, mid, st(d(num) / d(MOVE_DURATION)))
            } else {
                let t = st((d(num) - d(MOVE_DURATION)) / d(jd));
                let mut z = lerp_unclamped(mid.z, st(d(end_z) + d(move_offset.z)), t);
                if num > avoided_mark {
                    z = pulled_z(z, num, avoided_mark, finish);
                }
                Vec3::new(move_offset.x, move_offset.y, z)
            }
        }
    };
    let world = match off.rotation {
        Some(r) => o.init_world_rotation * r,
        None => o.init_world_rotation,
    };
    let local_rot = o.local_rotation.unwrap_or(Quat::IDENTITY);
    let rot = match (off.rotation, off.local_rotation) {
        (None, None) => o.init_world_rotation * local_rot,
        (_, lo) => world * local_rot * lo.unwrap_or(Quat::IDENTITY),
    };
    let scale = off.scale.map_or(o.scale, |sc| o.scale * sc);
    let local_m = Mat4::from_scale_rotation_translation(scale, rot, world * lane);
    let parent = crate::heck::noodle::object_parent(heck, &o.tracks, ob.spawn_time, song_time)
        .map(|a| crate::heck::noodle::parent_world(&view, a, mirror, 0));
    let m = parent.map_or(local_m, |p| p * local_m);
    let (wr, wp) = (
        crate::heck::noodle::matrix_rotation(&m),
        m.w_axis.truncate(),
    );
    // GetObstacleLength: a custom length stays
    let length = if o.size[2].is_some() {
        ob.init_length
    } else {
        let mag = st(d(mid_z) - d(end_z)).abs();
        st(d(st(d(mag) / d(jd))) * d(duration))
    };
    let resized = (length - ob.init_length).abs() > 1e-6;
    out.obstacle = index;
    out.position = wp;
    out.rotation = wr;
    out.width = ob.obstacle_width;
    out.height = ob.obstacle_height;
    out.length = if resized { length } else { ob.init_length };
    out.render_width = if resized {
        ob.obstacle_width
    } else {
        st(d(ob.obstacle_width) * d(INIT_WIDTH_MUL))
    };
    out.moving_in = num < MOVE_DURATION;
    out.jump_elapsed = st(d(num) - d(MOVE_DURATION));
    out.world = m;
    out.dissolve = off.dissolve.unwrap_or(1.0);
    out.chroma_color = None;
    if level.mods.chroma {
        out.chroma_color = crate::heck::noodle::color_offset(o, &view, normal_time)
            .or_else(|| ob.overrides.color());
    }
    out.fake = ob.fake;
    true
}
