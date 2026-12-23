mod marks;
mod track;

pub use marks::{MarkKind, Marks, MARK_STRIDE};
pub(crate) use track::track_objects;
pub use track::TrackLayout;

use crate::level::movement::{highest_jump_y, line_x, CENTER_Z, NOTE_Z_OFFSET};
use crate::level::time_rows::GameplayType;
use crate::unity_math::yaw_deg;
use crate::{FrameState, Level};
use bsr_format::beatmap::ColorType;
use glam::{Mat4, Quat, Vec3};

/// Where notes of the beat at `time` stand at that beat (NoteJump's num2 = 0.5).
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub beat: f32,
    /// Index x + 4 y.
    pub cells: [Vec3; 12],
    /// At the beat (90 / 360 levels).
    pub rotation: Quat,
    pub njs: f32,
    pub half_jump_duration: f32,
    /// At `time`.
    pub seconds_per_beat: f32,
}

pub fn grid(level: &Level, time: f32) -> Grid {
    let beat = level.timeline.time_to_beat(time);
    let mut best_t = f32::NEG_INFINITY;
    let mut degrees = 0;
    for n in &level.notes {
        if n.time <= time + 1e-4 && n.time >= best_t {
            best_t = n.time;
            degrees = n.rotation;
        }
    }
    let rotation = yaw_deg(degrees as f32);
    let joy = level.replay.jump_offset_y_at(time);
    let z = level.head_z(time) + CENTER_Z + NOTE_Z_OFFSET;
    let cells = std::array::from_fn(|i| {
        let (x, y) = ((i % 4) as i32, (i / 4) as i32);
        rotation * Vec3::new(line_x(x), highest_jump_y(y) + joy, z)
    });
    let movement = level.movement.at(time);
    let next = level.timeline.beat_to_time(beat + 1.0);
    Grid {
        beat,
        cells,
        rotation,
        njs: movement.njs,
        half_jump_duration: movement.half_jump_duration,
        seconds_per_beat: next - time,
    }
}

/// A drawn object with its map object's editor key.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneObject {
    /// A chain's links are keyed by its head.
    pub kind: MarkKind,
    pub beat: f32,
    pub x: i32,
    pub y: i32,
    /// Color, or a wall's width.
    pub a: f32,
    pub tail_beat: f32,
    pub world: Mat4,
    /// The local box the object fills.
    pub center: Vec3,
    pub half: Vec3,
    /// World points along an arc.
    pub points: Vec<Vec3>,
}

fn color(c: ColorType) -> f32 {
    match c {
        ColorType::A => 0.0,
        ColorType::B => 1.0,
        ColorType::None => -1.0,
    }
}

/// The note cube's half size, a bomb's radius.
const NOTE_HALF: f32 = 0.25;
const BOMB_HALF: f32 = 0.2;
const LINK_HALF: f32 = 0.125;

pub fn scene_objects(level: &Level, frame: &FrameState) -> Vec<SceneObject> {
    let mut out = Vec::with_capacity(frame.notes.len() + frame.obstacles.len() + frame.arcs.len());
    for s in &frame.notes {
        let Some(n) = level.notes.get(s.note as usize) else {
            continue;
        };
        let (kind, beat, x, y, a, half) = match n.gameplay {
            GameplayType::Bomb => (
                MarkKind::Bomb,
                n.beat,
                n.line_index,
                n.line_layer,
                0.0,
                BOMB_HALF,
            ),
            GameplayType::BurstSliderElement => {
                let Some(c) = n.chain.and_then(|c| level.chains.get(c as usize)) else {
                    continue;
                };
                (
                    MarkKind::Chain,
                    c.beat,
                    c.head_line_index,
                    c.head_line_layer,
                    color(c.color),
                    LINK_HALF,
                )
            }
            _ => (
                MarkKind::Note,
                n.beat,
                n.line_index,
                n.line_layer,
                color(n.color),
                NOTE_HALF,
            ),
        };
        out.push(SceneObject {
            kind,
            beat,
            x,
            y,
            a,
            tail_beat: 0.0,
            world: s.world,
            center: Vec3::ZERO,
            half: Vec3::splat(half),
            points: Vec::new(),
        });
    }
    for s in &frame.obstacles {
        let Some(o) = level.obstacles.get(s.obstacle as usize) else {
            continue;
        };
        out.push(SceneObject {
            kind: MarkKind::Wall,
            beat: o.beat,
            x: o.line_index,
            y: o.line_layer,
            a: o.width as f32,
            tail_beat: 0.0,
            world: s.world,
            center: Vec3::new(0.0, s.height * 0.5, s.length * 0.5),
            half: Vec3::new(s.width * 0.5, s.height * 0.5, s.length * 0.5),
            points: Vec::new(),
        });
    }
    for s in &frame.arcs {
        let Some(a) = level.arcs.get(s.arc as usize) else {
            continue;
        };
        out.push(SceneObject {
            kind: MarkKind::Arc,
            beat: a.beat,
            x: a.head_line_index,
            y: a.head_line_layer,
            a: color(a.color),
            tail_beat: a.tail_beat,
            world: s.world,
            center: Vec3::ZERO,
            half: Vec3::ZERO,
            points: crate::objects::arcs::drawn_curve(s, &a.path, ARC_SAMPLES),
        });
    }
    out
}

pub const ARC_SAMPLES: usize = 24;
