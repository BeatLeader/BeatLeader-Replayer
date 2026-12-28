//! Note cut debris: NoteCutCoreEffectsSpawner, NoteDebrisSpawner and NoteDebris

mod colliders;
mod contacts;
mod cuts;
mod physics;
mod run;
mod solver;
#[cfg(test)]
mod tests;

use bsr_format::beatmap::ColorType;
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::level::time_rows::GameplayType;
use crate::level::Level;
use crate::lights::FixedSteps;
use colliders::{players_place, StaticBox};
pub(crate) use cuts::{drawn_note, run_delivery};
use cuts::{run_shift, time_to_next_color_note};
use physics::Pair;
use run::Lifetime;

// NoteDebrisSpawner prefab values.
pub(crate) const ROTATION: f32 = 4.0;
pub(crate) const CUT_DIR_MULTIPLIER: f32 = 0.12;
pub(crate) const FROM_CENTER_SPEED: f32 = 4.0;
pub(crate) const MOVE_SPEED_MULTIPLIER: f32 = 0.5;
pub(crate) const MAX_CUT_POINT_CENTER_DISTANCE: f32 = 0.25;
/// NoteDebris._cutoutCurve: t².
pub(crate) const CUTOUT_CURVE: &[[f32; 4]] = &[[0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 2.0, 2.0]];
const MIN_LIFE: f32 = 0.2;
const MAX_LIFE: f32 = 2.0;
const LIFE_OFFSET: f32 = 0.05;
/// NoteCutCoreEffectsSpawner skips the effects of a note cut more than this after its time
const LATE_CUT: f32 = 0.5;
const GRAVITY: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const FIXED_DT: f32 = 0.02;
// The game's own rounded conversions.
const RAD_TO_DEG: f32 = 57.29578;
const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug)]
pub struct CutRecord {
    pub event: u32,
    pub note: u32,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub delivered_at: f32,
    pub song_time: f32,
    /// NoteCutInfo.allIsOK.
    pub all_ok: bool,
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
    pub saber_dir: Vec3,
    pub saber_speed: f32,
    pub saber_type: i32,
    pub note_pos: Vec3,
    pub note_rot: Quat,
    pub note_scale: Vec3,
    pub move_vec: Vec3,
    pub time_to_next_color_note: f32,
    pub chroma_color: Option<Vec4>,
    pub disable_debris: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebrisState {
    pub note: u32,
    /// SpawnDebris' debris0 (0, along -cutNormal) or debris1 (1).
    pub half: u8,
    pub gameplay: GameplayType,
    pub color: ColorType,
    pub chroma_color: Option<Vec4>,
    /// The NoteDebris transform's position (the Rigidbody's, at the half's centroid).
    pub position: Vec3,
    pub world: Mat4,
    pub cut_plane: Vec4,
    pub cutout: f32,
    pub cutout_offset: Vec3,
    /// SpawnDebris' world cut point and this half's world normal
    pub cut_point: Vec3,
    pub cut_normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    delivered_at: f32,
    seen: f32,
    event: u32,
}

/// A pcref run's own clock: its frames' song times, the capture crossings its harness froze at
#[derive(Clone, Debug, Default)]
pub struct RunClock {
    pub times: Vec<f32>,
    pub freezes: Vec<f32>,
    pub dts: Vec<f32>,
    /// The run's FixedUpdates: Unity's fixed grid runs on its own phase against the song time.
    pub fixed_steps: Option<FixedSteps>,
}

#[derive(Clone, Copy, Debug)]
enum Resolved {
    Pending,
    Skipped,
    /// No pair with Chroma's disableDebris.
    Cut(CutRecord, Option<Pair>),
}

#[derive(Clone, Debug, Default)]
pub struct NoteDebrisSpawner {
    candidates: Vec<Candidate>,
    resolved: Vec<Resolved>,
    /// Every candidate before it is resolved.
    resolved_through: usize,
    eager: bool,
    times: Vec<f32>,
    replay_clock: bool,
    freezes: Vec<f32>,
    shift: Vec<f32>,
    fixed_steps: Option<FixedSteps>,
    time_scale: f32,
    next_color_note_times: Vec<f32>,
    placed: (Option<f32>, u32),
    /// Every IRandom draw (a pcref harness's fixed random), else the stand-ins.
    fixed_random: Option<f32>,
    /// The environment's static colliders on the layers NoteDebris collides with.
    boxes: &'static [StaticBox],
}

impl NoteDebrisSpawner {
    /// Resolves every cut now.
    pub fn new(
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        clock: Option<RunClock>,
    ) -> NoteDebrisSpawner {
        NoteDebrisSpawner::lazy(level, notes, clock).resolve_all(level, notes)
    }

    /// Resolves every cut of a lazy spawner now.
    pub fn resolve_all(
        mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
    ) -> NoteDebrisSpawner {
        self.eager = true;
        self.resolve(level, notes, 0..self.candidates.len());
        self
    }

    pub fn lazy(
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        clock: Option<RunClock>,
    ) -> NoteDebrisSpawner {
        let replay_clock = clock.is_none();
        let RunClock {
            times,
            freezes,
            dts,
            fixed_steps,
        } = clock.unwrap_or_default();
        let next_color_note_times = time_to_next_color_note(level);
        let time_scale = level.replay.time_scale.max(1e-3);
        let shift = run_shift(&times, &dts, time_scale);
        let mut spawner = NoteDebrisSpawner {
            time_scale,
            next_color_note_times,
            times,
            replay_clock,
            freezes,
            shift,
            fixed_steps,
            boxes: players_place(""),
            ..Default::default()
        };
        spawner.place(level, notes, None);
        spawner
    }

    /// The halves collide with environment `name`'s PlayersPlace (an environment's or its
    /// scene's name).
    pub fn with_environment(mut self, name: &str) -> NoteDebrisSpawner {
        self.set_environment(name);
        self
    }

    pub fn set_environment(&mut self, name: &str) {
        self.boxes = players_place(name);
    }

    /// Every IRandom draw `p` (a pcref harness's fixed random)
    pub fn with_fixed_random(mut self, p: Option<f32>) -> NoteDebrisSpawner {
        assert!(!self.eager, "with_fixed_random on a resolved spawner");
        self.fixed_random = p;
        self
    }

    pub fn append_frames(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent]) {
        let (last, reordered) = self.placed;
        let from = if reordered != level.replay.reordered_frames {
            None
        } else {
            last
        };
        let keep = self.place(level, notes, from);
        if self.eager {
            self.resolve(level, notes, keep..self.candidates.len());
        }
    }

    pub fn prepare(&mut self, level: &Level, notes: &[bsr_format::bsor::NoteEvent], now: f32) {
        let (lo, hi) = self.window(now);
        if self.resolved[lo..hi]
            .iter()
            .any(|r| matches!(r, Resolved::Pending))
        {
            self.resolve(level, notes, lo..hi);
        }
    }

    /// Resolves every cut delivered by `now`; the count of candidates that is, in delivery order
    /// ([`NoteDebrisSpawner::cut`]).
    pub fn prepare_through(
        &mut self,
        level: &Level,
        notes: &[bsr_format::bsor::NoteEvent],
        now: f32,
    ) -> usize {
        let hi = self.candidates.partition_point(|c| c.delivered_at <= now);
        if self.resolved_through < hi {
            self.resolve(level, notes, self.resolved_through..hi);
            self.resolved_through = hi;
        }
        hi
    }

    /// Candidate `i`'s cut, once resolved (None: skipped).
    pub fn cut(&self, i: usize) -> Option<&CutRecord> {
        match self.resolved.get(i)? {
            Resolved::Cut(c, _) => Some(c),
            _ => None,
        }
    }

    /// The candidates delivered before `t`: they stay as they are when frames are appended after
    /// `t`.
    pub fn delivered_before(&self, t: f32) -> usize {
        self.candidates.partition_point(|c| c.delivered_at < t)
    }

    pub fn cuts(&self) -> impl Iterator<Item = &CutRecord> {
        self.resolved.iter().filter_map(|r| match r {
            Resolved::Cut(c, _) => Some(c),
            _ => None,
        })
    }

    /// Each half's NoteDebris.Init position for a resolved cut (diagnostics).
    pub fn init_positions(&self, note: u32) -> Option<[Vec3; 2]> {
        self.resolved.iter().find_map(|r| match r {
            Resolved::Cut(c, Some(p)) if c.note == note => Some(p.halves.map(|h| h.position)),
            _ => None,
        })
    }

    /// Each half's Init velocities (linear m/s, angular deg/s) for a resolved cut.
    pub fn init_velocities(&self, note: u32) -> Option<[(Vec3, Vec3); 2]> {
        self.resolved.iter().find_map(|r| match r {
            Resolved::Cut(c, Some(p)) if c.note == note => {
                Some(p.halves.map(|h| (h.velocity, h.angular_deg)))
            }
            _ => None,
        })
    }

    /// The cuts a frame's PhysX scene can hold: the ones alive and those they met.
    fn window(&self, now: f32) -> (usize, usize) {
        let window = 2.0 * (MAX_LIFE * self.time_scale + 0.5);
        let lo = self
            .candidates
            .partition_point(|c| c.delivered_at < now - window);
        let hi = self.candidates.partition_point(|c| c.delivered_at <= now);
        (lo, hi.max(lo))
    }

    pub fn frame(&self, now: f32, out: &mut Vec<DebrisState>) {
        self.frame_frozen(now, 0, 0.0, out);
    }

    /// `frame` after `frozen` more frames of real `dt` at the paused song time `now`
    pub fn frame_frozen(&self, now: f32, frozen: u32, dt: f32, out: &mut Vec<DebrisState>) {
        out.clear();
        let (lo, hi) = self.window(now);
        let cuts: Vec<(&CutRecord, &Pair, Lifetime)> = self.resolved[lo..hi]
            .iter()
            .filter_map(|resolved| match resolved {
                Resolved::Cut(cut, Some(pair)) => {
                    Some((cut, pair, self.lifetime(cut, pair, now, frozen, dt)))
                }
                _ => None,
            })
            .collect();
        // the halves share one PhysX scene: every cut still in it after the first Init of the
        // ones alive
        let Some(first_alive) = cuts
            .iter()
            .filter(|(_, pair, lifetime)| lifetime.alive(pair.life))
            .map(|(.., lifetime)| lifetime.born)
            .min()
        else {
            return;
        };
        let group: Vec<(&CutRecord, &Pair, Lifetime)> = cuts
            .into_iter()
            .filter(|(.., lifetime)| lifetime.last_step > first_alive)
            .collect();
        let drawn = self.simulate(&group, now, frozen, dt);
        for ((cut, pair, _), halves) in group.iter().zip(drawn) {
            for (index, (half, drawn)) in pair.halves.iter().zip(halves).enumerate() {
                let Some((body, cutout)) = drawn else {
                    continue;
                };
                let world =
                    Mat4::from_scale_rotation_translation(half.scale, body.rotation, body.position)
                        * Mat4::from_translation(half.mesh_offset);
                out.push(DebrisState {
                    note: cut.note,
                    half: index as u8,
                    gameplay: cut.gameplay,
                    color: cut.color,
                    chroma_color: cut.chroma_color,
                    position: body.position,
                    world,
                    cut_plane: half.cut_plane,
                    cutout,
                    cutout_offset: half.cutout_offset,
                    cut_point: cut.cut_point,
                    cut_normal: half.cut_normal,
                });
            }
        }
    }
}
