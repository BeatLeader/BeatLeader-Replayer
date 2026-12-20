use crate::editor::TrackLayout;
use crate::level::movement::{CENTER_Z, NOTE_Z_OFFSET};
use crate::unity_math::yaw_deg;
use crate::Level;
use glam::Vec3;

/// The song view shader's uniform array.
pub const MAX_KNOTS: usize = 32;
/// Metres drawn behind the cut plane (the game's layout).
pub const BEHIND: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    pub time: f32,
    /// Unity z before the lane rotation.
    pub z: f32,
    /// Degrees (Unity yaw) of the song times after this knot, up to the next one.
    pub yaw: f32,
}

/// z linear between two knots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SongLayout {
    pub knots: Vec<Knot>,
}

impl SongLayout {
    pub fn window(&self) -> Option<(f32, f32)> {
        Some((self.knots.first()?.time, self.knots.last()?.time))
    }

    /// The knot whose span (its time, the next one's] holds `t`; the first for `t` at or before it.
    fn segment(&self, t: f32) -> Option<usize> {
        let (t0, t1) = self.window()?;
        if !(t0..=t1).contains(&t) || self.knots.len() < 2 {
            return None;
        }
        Some(
            self.knots
                .partition_point(|k| k.time < t)
                .saturating_sub(1)
                .min(self.knots.len() - 2),
        )
    }

    pub fn z_at(&self, t: f32) -> Option<f32> {
        let k = self.segment(t)?;
        let (a, b) = (self.knots[k], self.knots[k + 1]);
        let f = if b.time > a.time {
            (t - a.time) / (b.time - a.time)
        } else {
            0.0
        };
        Some(a.z + (b.z - a.z) * f)
    }

    pub fn yaw_at(&self, t: f32) -> Option<f32> {
        Some(self.knots[self.segment(t)?].yaw)
    }

    /// `x` across the lane, `y` up.
    pub fn position(&self, x: f32, y: f32, t: f32) -> Option<Vec3> {
        Some(yaw_deg(self.yaw_at(t)?) * Vec3::new(x, y, self.z_at(t)?))
    }
}

/// From the objects' own: one holds from just after the last object of the one before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rotations {
    /// (time, yaw): the yaw of the song times after `time`; the first one's time is -infinity.
    steps: Vec<(f32, i32)>,
}

impl Default for Rotations {
    fn default() -> Rotations {
        Rotations {
            steps: vec![(f32::NEG_INFINITY, 0)],
        }
    }
}

impl Rotations {
    pub fn new(level: &Level) -> Rotations {
        let mut objects: Vec<(f32, i32)> = level
            .notes
            .iter()
            .map(|n| (n.time, n.rotation))
            .chain(level.obstacles.iter().map(|o| (o.time, o.rotation)))
            .chain(level.arcs.iter().map(|a| (a.time, a.rotation)))
            .collect();
        objects.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some(&(first_time, first)) = objects.first() else {
            return Rotations::default();
        };
        let mut steps = vec![(f32::NEG_INFINITY, first)];
        let (mut current, mut last) = (first, first_time);
        for &(time, rotation) in &objects[1..] {
            if rotation == current {
                last = time;
            } else if time > last {
                steps.push((last, rotation));
                current = rotation;
                last = time;
            }
        }
        Rotations { steps }
    }

    /// Of an object at `t`.
    pub fn at(&self, t: f32) -> i32 {
        self.steps[self.steps.partition_point(|s| s.0 < t).max(1) - 1].1
    }

    /// Of the times just after `t`.
    pub fn after(&self, t: f32) -> i32 {
        self.steps[self.steps.partition_point(|s| s.0 <= t).max(1) - 1].1
    }

    fn changes(&self, from: f32, to: f32) -> impl Iterator<Item = f32> + '_ {
        self.steps[1..]
            .iter()
            .map(|s| s.0)
            .filter(move |&t| from <= t && t < to)
    }
}

/// The editor's `track`, else the game's jump: z = cut plane + NJS x (note time - now) (NoteJump).
pub fn layout(
    level: &Level,
    rotations: &Rotations,
    time: f32,
    track: Option<&TrackLayout>,
) -> SongLayout {
    layout_with_margin(level, rotations, time, track, 0.0, 0.0)
}

/// Like [`layout`], extending the visible window by `extra_behind_beats` into the past and
/// `extra_ahead_beats` into the future.
pub fn layout_with_margin(
    level: &Level,
    rotations: &Rotations,
    time: f32,
    track: Option<&TrackLayout>,
    extra_behind_beats: f32,
    extra_ahead_beats: f32,
) -> SongLayout {
    // the cut plane: where a note stands at its own time (CENTER_Z + its z offset, from the head's z)
    let base = level.head_z(time) + CENTER_Z + NOTE_Z_OFFSET;
    let timeline = &level.timeline;
    let mut times: Vec<f32>;
    let z: Box<dyn Fn(f32) -> f32 + '_> = match track {
        None => {
            let mv = level.movement.at(time);
            let njs = mv.njs.max(1e-3);
            let t0_base = time - BEHIND / njs;
            let t1_base = time + mv.half_jump_duration;
            let t0 = if extra_behind_beats > 0.0 {
                timeline.beat_to_time(timeline.time_to_beat(t0_base) - extra_behind_beats)
            } else {
                t0_base
            };
            let t1 = if extra_ahead_beats > 0.0 {
                timeline.beat_to_time(timeline.time_to_beat(t1_base) + extra_ahead_beats)
            } else {
                t1_base
            };
            times = vec![t0, t1];
            Box::new(move |t| base + njs * (t - time))
        }
        Some(track) => {
            let cursor = timeline.time_to_beat(time);
            let (t0, t1) = (
                timeline.beat_to_time(cursor - (track.behind + extra_behind_beats)),
                timeline.beat_to_time(cursor + (track.ahead + extra_ahead_beats)),
            );
            times = vec![t0, t1];
            times.extend(
                timeline
                    .regions
                    .iter()
                    .map(|r| r.start_time)
                    .filter(|&t| t0 < t && t < t1),
            );
            let m = track.beat_length;
            Box::new(move |t| base + (timeline.time_to_beat(t) - cursor) * m)
        }
    };
    let (t0, t1) = (times[0], times[1]);
    times.extend(rotations.changes(t0, t1).filter(|&t| t > t0));
    times.sort_by(f32::total_cmp);
    times.dedup();
    times.truncate(MAX_KNOTS);
    SongLayout {
        knots: times
            .iter()
            .map(|&t| Knot {
                time: t,
                z: z(t),
                yaw: rotations.after(t) as f32,
            })
            .collect(),
    }
}
