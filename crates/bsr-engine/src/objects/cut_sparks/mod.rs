//! NoteCutParticlesEffect's and BombExplosionEffect's sparkles and DebrisPS on the effect frames.

use bsr_format::bsor::{NoteEvent, NoteEventType};
use bsr_game::level::time_rows::GameplayType;
use bsr_game::objects::debris::{CutRecord, NoteDebrisSpawner};
use bsr_particles::emitted::{Emit, EmittedSystem, Particle};
use glam::{EulerRot, Quat, Vec3};

use super::colors::ObjectColors;
use super::hidden;
use super::timeline::{is_bomb, queue_times, Timeline, LATE_CUT};
use bsr_game::objects::GAMEPLAY_CORE_OFFSET;

mod grid;
mod settings;
#[cfg(test)]
mod tests;

use grid::{emit_frame, Grid};
use settings::bomb_debris_settings;

/// NoteCutCoreEffectsSpawner's counts: (sparkles, explosion) per gameplay type.
const NORMAL_COUNTS: (u32, u32) = (150, 50);
const BURST_ELEMENT_COUNTS: (u32, u32) = (50, 20);
/// BombExplosionEffect._explosionParticlesCount
const BOMB_COUNT: u32 = 70;
/// BombExplosionEffect._debrisCount
const BOMB_DEBRIS_COUNT: u32 = 40;
/// DebrisPS's ShapeModule rotation (-30, 0, 0).
const BOMB_DEBRIS_SHAPE_PITCH_DEGREES: f32 = -30.0;
/// DebrisPS's seed: SetParticleSystemSeed (_useRandom) takes Environment.TickCount, a new one each
/// session; the viewer's is fixed.
const BOMB_DEBRIS_SEED: u32 = 0;
/// NoteCutParticlesEffect: the sparkles start this far behind the cut along the saber.
const SPARKLES_BACK: f32 = 0.2;
const SPARKLES_ROLL_DEGREES: f32 = 40.0;
const EFFECT_ALPHA: f32 = 0.5;
/// cut_sparkles.wgsl's packing.
pub(crate) const SPARKS_PER_INSTANCE: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparkSystem {
    /// NoteCutParticlesEffect._sparklesPS (local space)
    Direction,
    /// NoteCutParticlesEffect._explosionPS (local space)
    Explosion,
    /// BombExplosionEffect._explosionPS (world space)
    Bomb,
}

pub(crate) const SPARK_SYSTEMS: [SparkSystem; 3] = [
    SparkSystem::Direction,
    SparkSystem::Explosion,
    SparkSystem::Bomb,
];

/// The ParticleSystemRenderer's stretched billboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Stretch {
    pub size: f32,
    pub length_scale: f32,
    pub velocity_scale: f32,
}

impl SparkSystem {
    fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn stretch(self) -> Stretch {
        match self {
            SparkSystem::Direction => Stretch {
                size: 0.015,
                length_scale: 1.0,
                velocity_scale: 0.05,
            },
            SparkSystem::Explosion => Stretch {
                size: 0.015,
                length_scale: 3.0,
                velocity_scale: 0.05,
            },
            SparkSystem::Bomb => Stretch {
                size: 0.013,
                length_scale: 0.5,
                velocity_scale: 0.05,
            },
        }
    }

    /// Unity world of a simulation-space position: the note systems simulate in GameplayCore's
    /// space.
    pub(crate) fn world(self, position: [f32; 3]) -> Vec3 {
        match self {
            SparkSystem::Bomb => Vec3::from_array(position),
            _ => Vec3::from_array(position) + Vec3::from_array(GAMEPLAY_CORE_OFFSET),
        }
    }
}

/// A drawn DebrisPS mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DebrisPiece {
    /// Unity world.
    pub position: Vec3,
    /// World: the negated rotation3D in Unity's Euler order, whatever the View alignment.
    pub rotation: Quat,
    pub size: f32,
}

/// A drawn sparkle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spark {
    /// Unity world.
    pub position: Vec3,
    /// With the noise's.
    pub velocity: Vec3,
    /// The particle's Color32.
    pub color: [u8; 4],
    /// Its cut's [`hidden`] bit.
    pub hidden_bit: u32,
}

/// Color → Color32.
fn color32(c: [f32; 4]) -> [u8; 4] {
    c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8)
}

/// (LookRotation(cutNormal, saberDir) · Euler(0, 0, 40)) as columns: the sparkles' ShapeModule
/// rotation.
fn sparkles_rotation(cut_normal: Vec3, saber_dir: Vec3) -> [[f32; 3]; 3] {
    let z = cut_normal.try_normalize().unwrap_or(Vec3::Z);
    let x = saber_dir
        .cross(z)
        .try_normalize()
        .unwrap_or_else(|| z.any_orthonormal_vector());
    let y = z.cross(x);
    let (s, c) = SPARKLES_ROLL_DEGREES.to_radians().sin_cos();
    [
        (x * c + y * s).to_array(),
        (y * c - x * s).to_array(),
        z.to_array(),
    ]
}

pub struct CutSparks {
    systems: [EmittedSystem; 3],
    bomb_debris: EmittedSystem,
    /// The effect timeline's frames.
    times: Vec<f32>,
    grid: Grid,
    repeats: Vec<(usize, f32)>,
    time_scale: f32,
    run_clock: bool,
    freezes: Vec<f32>,
    /// The debris spawner's candidates emitted.
    notes_taken: usize,
    colors: ObjectColors,
    particles: Vec<Particle>,
}

impl CutSparks {
    /// `repeats`: the run's repeated frames, (the timeline frame they follow, Time.deltaTime).
    pub fn new(
        level: &bsr_game::Level,
        notes: &[NoteEvent],
        timeline: &Timeline<'_>,
        repeats: &[(usize, f32)],
        colors: ObjectColors,
    ) -> CutSparks {
        let time_scale = level.replay.time_scale.max(1e-3);
        let grid = Grid::new(timeline, repeats, time_scale);
        let mut sparks = CutSparks {
            systems: SPARK_SYSTEMS.map(|s| EmittedSystem::new(s.settings(), grid.dts.clone())),
            bomb_debris: EmittedSystem::new(
                bomb_debris_settings(BOMB_DEBRIS_SEED),
                grid.dts.clone(),
            ),
            times: timeline.times.to_vec(),
            grid,
            repeats: repeats.to_vec(),
            time_scale,
            run_clock: timeline.run_clock,
            freezes: timeline.freezes.to_vec(),
            notes_taken: 0,
            colors,
            particles: Vec::new(),
        };
        for e in bomb_emits(level, notes, timeline, &sparks.grid, 0) {
            sparks.push_bomb_emit(e);
        }
        sparks
    }

    /// SpawnExplosion: the debris, then the sparkles (ExplosionCore and its PrePassBloom are off).
    fn push_bomb_emit(&mut self, e: Emit) {
        let shape = Quat::from_rotation_x(BOMB_DEBRIS_SHAPE_PITCH_DEGREES.to_radians());
        self.bomb_debris.push_emit(Emit {
            count: BOMB_DEBRIS_COUNT,
            shape_rotation: Some([
                (shape * Vec3::X).to_array(),
                (shape * Vec3::Y).to_array(),
                (shape * Vec3::Z).to_array(),
            ]),
            ..e
        });
        self.systems[SparkSystem::Bomb.index()].push_emit(e);
    }

    /// The DebrisPS with another seed (a run's, from its dump: diagnostics).
    pub fn set_bomb_debris_seed(&mut self, seed: u32) {
        let mut system = EmittedSystem::new(bomb_debris_settings(seed), self.grid.dts.clone());
        for e in self.bomb_debris.emits() {
            system.push_emit(*e);
        }
        self.bomb_debris = system;
    }

    pub fn bomb_debris(&mut self) -> &mut EmittedSystem {
        &mut self.bomb_debris
    }

    fn timeline(&self) -> Timeline<'_> {
        Timeline {
            times: &self.times,
            dts: None,
            freezes: &self.freezes,
            run_clock: self.run_clock,
        }
    }

    /// The systems' frames' song times.
    pub fn frame_times(&self) -> &[f32] {
        &self.grid.times
    }

    /// The systems' frame of timeline frame `frame`.
    pub fn grid_frame(&self, frame: usize) -> Option<usize> {
        self.grid.of_frame.get(frame).copied()
    }

    /// The frame on show at `now` and the time since it in game seconds; a held song time shows
    /// its first frame (a capture's crossing, before the run resumed).
    pub(crate) fn frame_at(&self, now: f32) -> Option<(usize, f32)> {
        let k = self.times.partition_point(|&t| t <= now).checked_sub(1)?;
        Some((
            self.grid.of_frame[k],
            ((now - self.times[k]) / self.time_scale).max(0.0),
        ))
    }

    /// The note cuts delivered by systems frame `frame` into the note systems.
    pub fn take_cuts(
        &mut self,
        level: &bsr_game::Level,
        notes: &[NoteEvent],
        debris: &mut NoteDebrisSpawner,
        frame: usize,
    ) {
        let Some(&t) = self.grid.times.get(frame) else {
            return;
        };
        let n = debris.prepare_through(level, notes, t);
        for i in self.notes_taken..n {
            if let Some(cut) = debris.cut(i).filter(|c| c.all_ok).copied() {
                self.emit_cut(&cut);
            }
        }
        self.notes_taken = self.notes_taken.max(n);
    }

    fn emit_cut(&mut self, cut: &CutRecord) {
        let seen = cut.song_time;
        let (frame, after_update) =
            emit_frame(&self.timeline(), &self.grid, cut.delivered_at, seen);
        let (sparkles, explosion) = match cut.gameplay {
            GameplayType::BurstSliderElement => BURST_ELEMENT_COUNTS,
            _ => NORMAL_COUNTS,
        };
        // ColorForType, Chroma's NoteEffectsColorize: the note colorizer's color
        let base = cut
            .chroma_color
            .map_or_else(|| self.colors.for_type(cut.color as i32), |c| c.to_array());
        let color = color32([base[0], base[1], base[2], EFFECT_ALPHA]);
        let lifetime_multiplier = (cut.time_to_next_color_note + 0.1).clamp(0.5, 2.0);
        let tag = hidden::note_bit(cut.gameplay);
        let start = cut.cut_point - cut.saber_dir * SPARKLES_BACK;
        self.systems[SparkSystem::Direction.index()].push_emit(Emit {
            frame,
            after_update,
            position: start.to_array(),
            shape_rotation: Some(sparkles_rotation(cut.cut_normal, cut.saber_dir)),
            count: sparkles,
            color: Some(color),
            lifetime: Some([0.8 * lifetime_multiplier, 1.2 * lifetime_multiplier]),
            tag,
        });
        self.systems[SparkSystem::Explosion.index()].push_emit(Emit {
            frame,
            after_update,
            position: cut.cut_point.to_array(),
            shape_rotation: None,
            count: explosion,
            color: Some(color),
            lifetime: None,
            tag,
        });
    }

    /// The emits from scratch at the next frame (another color scheme).
    pub(crate) fn set_colors(&mut self, colors: ObjectColors) {
        if colors == self.colors {
            return;
        }
        self.colors = colors;
        for s in [SparkSystem::Direction, SparkSystem::Explosion] {
            self.systems[s.index()].remove_emits_from(0);
        }
        self.notes_taken = 0;
    }

    /// The effect timeline grew (the replay's frames stream in): the emits before its old last
    /// frame stand.
    pub(crate) fn frames_appended(
        &mut self,
        level: &bsr_game::Level,
        notes: &[NoteEvent],
        timeline: &Timeline<'_>,
        debris: &NoteDebrisSpawner,
    ) {
        let grid = Grid::new(timeline, &self.repeats, self.time_scale);
        let same = self
            .grid
            .times
            .iter()
            .zip(&grid.times)
            .take_while(|(a, b)| a.to_bits() == b.to_bits())
            .count();
        let keep = same.min(self.grid.times.len().saturating_sub(1));
        for s in self.systems.iter_mut().chain([&mut self.bomb_debris]) {
            s.remove_emits_from(keep);
            s.replace_frames(same, &grid.dts[same..]);
        }
        self.times = timeline.times.to_vec();
        self.grid = grid;
        self.run_clock = timeline.run_clock;
        self.freezes = timeline.freezes.to_vec();
        let stable = self
            .grid
            .times
            .get(keep)
            .map_or(usize::MAX, |&t| debris.delivered_before(t));
        self.notes_taken = self.notes_taken.min(stable);
        for e in bomb_emits(level, notes, timeline, &self.grid, keep) {
            self.push_bomb_emit(e);
        }
    }

    /// Every system's sparkles (none without `sparkles`) and the DebrisPS meshes at `now`. `aside`:
    /// for a second view at another time than the one being played.
    pub(crate) fn frame(
        &mut self,
        level: &bsr_game::Level,
        notes: &[NoteEvent],
        debris: &mut NoteDebrisSpawner,
        now: f32,
        sparkles: bool,
        aside: bool,
        out: &mut [Vec<Spark>; 3],
        pieces: &mut Vec<DebrisPiece>,
    ) {
        out.iter_mut().for_each(Vec::clear);
        pieces.clear();
        let Some((frame, partial)) = self.frame_at(now) else {
            return;
        };
        let particles_at = if aside {
            EmittedSystem::particles_aside
        } else {
            EmittedSystem::particles_at
        };
        particles_at(&mut self.bomb_debris, frame, partial, &mut self.particles);
        pieces.extend(self.particles.iter().map(|p| {
            let [x, y, z] = p.rotation;
            DebrisPiece {
                position: Vec3::from_array(p.position),
                rotation: Quat::from_euler(EulerRot::YXZ, -y, -x, -z),
                size: self.bomb_debris.size(p),
            }
        }));
        // turned on again, the systems catch up as after a seek
        if !sparkles {
            return;
        }
        self.take_cuts(level, notes, debris, frame);
        for s in SPARK_SYSTEMS {
            let system = &mut self.systems[s.index()];
            particles_at(system, frame, partial, &mut self.particles);
            let system = &self.systems[s.index()];
            let emits = system.emits();
            out[s.index()].extend(self.particles.iter().map(|p| Spark {
                position: s.world(p.position),
                velocity: Vec3::from_array(p.total_velocity()),
                color: system.color(p),
                hidden_bit: emits[p.emit as usize].tag,
            }));
        }
    }

    pub fn system(&mut self, s: SparkSystem) -> &mut EmittedSystem {
        &mut self.systems[s.index()]
    }
}

/// BombExplosionEffect.SpawnExplosion at BeatLeader's zero cut point for every bomb cut delivered
/// from frame `from` on (Chroma's disableDebris skips it).
fn bomb_emits(
    level: &bsr_game::Level,
    notes: &[NoteEvent],
    timeline: &Timeline<'_>,
    grid: &Grid,
    from: usize,
) -> Vec<Emit> {
    let chroma = level.mods.chroma && level.heck.is_some();
    let mut out: Vec<Emit> = Vec::new();
    for (e, (n, &q)) in notes.iter().zip(&queue_times(notes)).enumerate() {
        if matches!(n.event_type, NoteEventType::Miss) || !is_bomb(n) {
            continue;
        }
        let (at, seen) = timeline.delivery(q);
        // noteData.time + 0.5f < songTime, in double
        if f64::from(n.spawn_time) + f64::from(LATE_CUT) < f64::from(seen) {
            continue;
        }
        let disabled = chroma
            && level
                .event_note(e)
                .and_then(|i| level.notes.get(i as usize))
                .is_some_and(|note| {
                    note.overrides
                        .chroma
                        .as_ref()
                        .is_some_and(|c| c.disable_debris)
                });
        if disabled {
            continue;
        }
        let (frame, after_update) = emit_frame(timeline, grid, at, seen);
        if frame < from || frame >= grid.times.len() {
            continue;
        }
        out.push(Emit {
            frame,
            after_update,
            position: [0.0; 3],
            shape_rotation: None,
            count: BOMB_COUNT,
            color: None,
            lifetime: None,
            tag: hidden::BOMBS,
        });
    }
    out.sort_by_key(|e| (e.frame, e.after_update));
    out
}
