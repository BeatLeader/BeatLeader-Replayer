//! One Unity ParticleSystem (UnityPlayer.dll 1.44.1), seek-pure, in the system's local frame.

mod animated;
mod batch_slot;
mod build;
mod dump_anchor;
mod emission;
mod frame_steps;
mod game_anchor;
mod game_random;
mod interactions;
mod limit_velocity;
mod limited_path;
mod motion;
mod noise_path;
mod orbit_frames;
mod particle_init;
mod path_grid;
mod profile;
mod rotation_by_speed;
mod state;
mod step_schedule;
mod step_store;
mod stepped_path;
mod sub_emitter;
#[cfg(test)]
mod tests;

pub use animated::AnimatedProperty;
pub(crate) use build::sprite_rects;
pub use build::TextureSheet;
pub use dump_anchor::DumpParticle;
pub use game_random::{GameSequence, PrewarmPlan};
pub(crate) use orbit_frames::OrbitFrames;
pub use profile::SampledProfile;
pub use state::State;
pub(crate) use step_schedule::StepSchedule;
pub use stepped_path::set_path_frame;
pub(crate) use stepped_path::{path_frame, MAX_PARTICLE_DT};

use crate::collide::{CollisionParams, CollisionWorld, Plane};
use crate::curve::{MinMaxCurve, MinMaxGradient, OptimizedGradient, SpeedTables};
use crate::field::{ActingField, Externals};
use crate::rng::{GameStreams, IndexMap};
use crate::shape::Shape;
use crate::vecmath::{normalize, quat_conjugate, quat_rotate, Quaternion, Vector3};
use build::{
    BurstTime, ForceOverLifetime, InitialSettings, NoiseSettings, RotationOverLifetime,
    SizeOverLifetime, VelocityOverLifetime,
};
use emission::Schedule;
use particle_init::ParticleInit;
use std::rc::Rc;
use stepped_path::Orbital;

/// Unity's default Physics.gravity.
pub const GRAVITY: f64 = 9.81;

/// Time.fixedDeltaTime.
const PREWARM_FIXED_DT: f64 = 0.02;

pub const BURST_INDEX_BASE: u64 = 1 << 22;

/// A gate's play segments number their particles from multiples of this.
const SEGMENT_INDEX_STRIDE: u64 = 1 << 24;

/// The viewer's limits, not game rules: past them a system draws nothing.
pub const SCHEDULE_LIMIT: f64 = 2.0e6;

pub const WINDOW_LIMIT: f64 = 1.0e6;

pub type Segment = (f64, f64, u64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SystemFrame {
    pub gravity_local: Vector3,
    pub rotation: Quaternion,
    pub position: Vector3,
    pub scale: Vector3,
}

impl SystemFrame {
    pub fn identity(gravity_local: Vector3) -> SystemFrame {
        SystemFrame {
            gravity_local,
            rotation: [0.0, 0.0, 0.0, 1.0],
            position: [0.0; 3],
            scale: [1.0; 3],
        }
    }

    fn point_to_world(&self, p: &Vector3) -> Vector3 {
        let mut v = [
            p[0] * self.scale[0],
            p[1] * self.scale[1],
            p[2] * self.scale[2],
        ];
        quat_rotate(&self.rotation, &mut v);
        [
            v[0] + self.position[0],
            v[1] + self.position[1],
            v[2] + self.position[2],
        ]
    }

    fn vector_to_frame(&self, w: &Vector3) -> Vector3 {
        let mut v = *w;
        quat_rotate(&quat_conjugate(&self.rotation), &mut v);
        std::array::from_fn(|a| {
            if self.scale[a] != 0.0 {
                v[a] / self.scale[a]
            } else {
                v[a]
            }
        })
    }

    pub fn point_to_frame(&self, w: &Vector3) -> Vector3 {
        self.vector_to_frame(&[
            w[0] - self.position[0],
            w[1] - self.position[1],
            w[2] - self.position[2],
        ])
    }

    /// worldToLocal.MultiplyVector, normalized, as WorldCollision turns the hit normals back.
    pub fn normal_to_frame(&self, w: &Vector3) -> Vector3 {
        let mut v = self.vector_to_frame(w);
        normalize(&mut v);
        v
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Alive {
    pub index: u64,
    pub birth: f64,
    pub age: f64,
    pub life: f64,
    pub parent: Option<(u64, f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct SubEmitterLink {
    pub kind: i64,
    pub probability: f64,
}

pub struct Sim {
    streams: Rc<GameStreams>,
    pub seed: u32,
    pub duration: f64,
    pub looping: bool,
    /// Animator times (exclusive, inclusive] of frames writing looping off.
    looping_off: Option<Vec<(f64, f64)>>,
    pub prewarm: bool,
    pub play_on_awake: bool,
    pub start_delay: f64,
    pub max_particles: usize,
    /// 0 Local, 1 World, 2 Custom.
    pub simulation_space: i64,
    /// 0 Hierarchy, 1 Local, 2 Shape.
    pub scaling_mode: i64,
    pub life_max: f64,
    pub prewarm_span: f64,
    pub tau_shift: f64,
    pub rate_const: f64,
    own_rate: f64,
    bursts: Vec<BurstTime>,
    pub burst_per_loop: u64,
    pub emits: bool,
    emission_disabled: bool,
    pub cap_binds: bool,
    slot_hold: f64,
    pub shape: Option<Shape>,
    initial: InitialSettings,
    gate: Option<Vec<Segment>>,
    rate_profile: Option<emission::RateProfile>,
    schedule: Option<Schedule>,
    schedule_until: f64,
    pub over_limit: Option<String>,
    pub sub_emitter: Option<SubEmitterLink>,
    pub death_sub_emitters: bool,
    orbital: Option<Orbital>,
    pub orbital_on: bool,
    noise_stepped: bool,
    noise_origin: Option<f64>,
    fast_noise_step: Option<f64>,
    pub externals: Option<Externals>,
    fields: Vec<ActingField>,
    field_ids: Vec<u64>,
    field_epoch: u64,
    field_step: f64,
    pub collision: Option<CollisionParams>,
    collision_world: Option<Rc<CollisionWorld>>,
    planes: Vec<Plane>,
    collider_ids: Vec<u64>,
    collider_epoch: u64,
    collision_frame: SystemFrame,
    pub emission_rotation: Option<[Vector3; 3]>,
    /// The transform's scale on the shape's positions (ParticleSystemScalingMode.Shape)
    emitter_scale: Vector3,
    velocity_over_lifetime: Option<VelocityOverLifetime>,
    speed_modifier: Option<(MinMaxCurve, Option<SpeedTables>)>,
    force_over_lifetime: Option<ForceOverLifetime>,
    pub force_profile: Option<SampledProfile>,
    pub force_origin: f64,
    pub(crate) orbit_frames: Option<OrbitFrames>,
    pub(crate) step_schedule: StepSchedule,
    animated: animated::Animated,
    rotation_over_lifetime: Option<RotationOverLifetime>,
    rotation_separate_axes: bool,
    rotation_curve_mode: bool,
    rotation_by_speed: Option<rotation_by_speed::RotationBySpeed>,
    pub rotation_3d: bool,
    size_over_lifetime: Option<SizeOverLifetime>,
    color_over_lifetime: Option<MinMaxGradient>,
    color_over_lifetime_bytes: Option<OptimizedGradient>,
    pub texture_sheet: Option<TextureSheet>,
    noise: Option<NoiseSettings>,
    limit_velocity: Option<limit_velocity::LimitVelocity>,
    pub limit_velocity_on: bool,
    gravity_modifier: Option<MinMaxCurve>,
    /// ParticleSystemLightWithId / EventEffect: every live and future particle's.
    pub start_color_override: Option<[u8; 4]>,
    pub game_sequence: Option<GameSequence>,
    pub fast_anchored: bool,
    burst_seed: Option<u32>,
    initial_block_len: i64,
    rate_over_distance_zero: bool,
    blocks_procedural: bool,
    gravity_curve: bool,
    /// In emission order: the frame walks the live particles in birth order.
    entries: Vec<ParticleInit>,
    entry_index: IndexMap<u32>,
    seen_births: (f64, f64),
}

impl Sim {
    /// ParticleSystem::DetermineSupportsProcedural.
    pub fn procedural_prewarm(&self) -> bool {
        self.simulation_space == 0
            && self.rate_over_distance_zero
            && !self.blocks_procedural
            && !self.gravity_curve
    }

    pub fn sub_emitter_kind(&self) -> Option<i64> {
        self.sub_emitter.as_ref().map(|s| s.kind)
    }

    /// The system time wraps to 0 at the prewarm's end.
    fn loop_time(&self, birth: f64) -> f64 {
        let t = birth - self.prewarm_span;
        let lt = t - (t / self.duration).floor() * self.duration;
        lt / self.duration
    }

    pub fn twin_key(&self) -> (u32, i64, u64, String, Option<u32>, bool, bool, [u64; 3]) {
        let g = self.game_sequence.as_ref();
        (
            g.map_or(0, |g| g.seed),
            g.map_or(0, |g| g.init_offset),
            self.tau_shift.to_bits(),
            g.map_or(String::new(), |g| {
                format!(
                    "{:?} {:?}",
                    g.jumps,
                    g.batch_table
                        .as_ref()
                        .map(|t| (t.first_index, &t.block_offset, &t.lane))
                )
            }),
            self.burst_seed,
            self.game_sequence.is_some(),
            self.fast_anchored,
            self.emitter_scale.map(f64::to_bits),
        )
    }

    pub fn set_emitter_scale(&mut self, scale: Vector3) {
        if scale != self.emitter_scale {
            self.emitter_scale = scale;
            self.clear_cache();
        }
    }

    fn clear_cache(&mut self) {
        self.entries.clear();
        self.entry_index.clear();
    }

    pub fn prune(&mut self, live: usize) {
        if self.entries.len() > 2 * live + 512 {
            let (lo, hi) = self.seen_births;
            self.entries.retain(|e| e.birth >= lo && e.birth <= hi);
            self.entry_index.clear();
            for (i, e) in self.entries.iter().enumerate() {
                self.entry_index.insert(e.index, i as u32);
            }
        }
        self.seen_births = (f64::INFINITY, f64::NEG_INFINITY);
    }
}
