//! One Unity ParticleSystem, seek-pure: every particle is a pure function of the system clock. Particle k's emission
//! time, its random draws (the game's own streams where identified: rate-emitted systems, fixed-seed bursts; else a hash
//! of the system seed, k and a per-quantity channel) and the closed-form / tabulated integrals of the over-lifetime
//! modules give its state at any time.
//!
//! Emission (UnityPlayer.dll 1.44.1): rate emission is ONE continuous accumulator across loop boundaries, emission k at
//! start + (k + 1)/rate. Prewarm pre-simulates maxLifetime seconds before the Play (`prewarm_span`: the clock's zero is
//! the prewarm's end, the system time tau starts at its beginning). Bursts fire at their loop time every loop. A full
//! system (maxParticles) skips an instant and a particle dying at the same instant frees its slot first; during a
//! prewarm no slot frees. The cap is resolved once into a birth schedule when rate·maxLifetime can exceed maxParticles,
//! otherwise births are enumerated analytically.
//!
//! Coordinates: Unity space, in the system's LOCAL frame (the caller applies the system transform, World simulation
//! space included). Euler rotations in Unity's order (Z, X, Y).

use crate::collide::{self, CollisionParams, CollisionWorld, Plane, Sweep};
use crate::curve::{fr, integral_at, mmc, mmc_is_curve, mmc_is_zero, mmc_max_abs, mmg, product_integral_at, product_tables, speed_integrals, Integrals, Mmc, Mmg, OptGradient, SpeedTables};
use crate::field::{ActingField, Externals};
use crate::noise::{self, NoiseParams};
use crate::rng::{ch, game_hash, rnd, GameStreams, IndexMap, GAME_HASH_FLIP, GAME_HASH_NOISE_POSITION, GAME_HASH_NOISE_ROTATION, GAME_HASH_NOISE_STRENGTH, GAME_HASH_ROTATION, GAME_HASH_SPEED_MODIFIER, GAME_HASH_START_SPEED, GAME_HASH_UV_FRAME, GAME_HASH_UV_ROW, GAME_HASH_UV_START, GAME_HASH_VELOCITY, GAME_SEQ_MAX};
use crate::shape::{self, Shape};
use crate::vecmath::{quat_conj, quat_from_euler_deg, quat_rotate, Q, V3};
use serde_json::Value;
use std::rc::Rc;

/// Physics.gravity magnitude (Unity's default).
pub const GRAVITY: f64 = 9.81;
/// Time.fixedDeltaTime: Update's step for a prewarm.
const PREWARM_FIXED_DT: f64 = 0.02;
/// Burst particles are indexed above the rate grid.
pub const BURST_K: u64 = 1 << 22;
/// The viewer's safety limits (not game rules): the emissions one cap-resolved schedule may list and one frame's live
/// window may list. A system past either draws nothing from then on, its [`Sim::over_limit`] says why.
pub const SCHEDULE_LIMIT: f64 = 2.0e6;
pub const WINDOW_LIMIT: f64 = 1.0e6;
/// game_anchor_frames: references that must prove the anchor inside the recorded span.
const ANCHOR_MIN_PROOF: usize = 4;
const PHASE_MAX_US: i64 = 150;
const PHASE_STEP_US: i64 = 2;
const PHASE_MAX: f64 = PHASE_MAX_US as f64 * 1e-6;
/// The noise drift's integration grid (noise_at), fine for strong fields; the drift holds after 600 s.
const NOISE_STEP: f64 = 0.1;
const NOISE_STEP_FINE: f64 = 0.02;
const NOISE_MAX_STEPS: usize = 6000;

fn mm(v: &Value) -> Option<Mmc> {
    Mmc::parse(v)
}

fn two_constants(c: Option<&Mmc>) -> bool {
    c.is_some_and(|c| c.m == 3 && c.s != c.n)
}

#[derive(Clone, Debug)]
struct BurstTime {
    t: f64,
    n: u64,
    p: f64,
    slot: u64,
}

/// A segment of emission [start, end) in system time, the index base of its particles.
pub type Seg = (f64, f64, u64);

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub n: usize,
    k: Vec<u64>,
    lane: Vec<u32>,
    base: Vec<i64>,
    pub procedural: bool,
    shape_lane: Vec<u32>,
    shape_block: Vec<i64>,
    k_end: u64,
    draws_end: i64,
    shape_end: i64,
}

#[derive(Clone, Debug)]
struct FrameTable {
    k0: i64,
    off: Vec<i32>,
    lane: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Game {
    pub seed: u32,
    init_offset: i64,
    pub plan: Plan,
    /// (emission index, extra block offset for emissions at or before it): the anchor saw the stream lag the grid.
    pub jumps: Option<Vec<(i64, i64)>>,
    table: Option<FrameTable>,
}

/// Comparison-only: a listed particle of a pcref freeze dump: age and start lifetime (system seconds), its
/// Particle.randomSeed when dumped, its size and 3D rotation (degrees, x / y / z; z the 2D roll).
#[derive(Clone, Copy, Debug, Default)]
pub struct DumpParticle {
    pub age: f64,
    pub life: f64,
    pub rs: Option<u32>,
    pub size: Option<f64>,
    pub rot3: Option<V3>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Loc {
    seed: u32,
    base: i64,
    rs: i64,
    life: i64,
    shape_seed: u32,
    shape_block: i64,
}

struct Schedule {
    birth: Vec<f64>,
    /// the lives stored rounded to float
    life: Vec<f32>,
    k: Vec<u64>,
}

#[derive(Default)]
struct NoiseTab {
    n: usize,
    v: Vec<f32>,
    /// The orbit table's layout: 3 (the offset) or 6 floats per step (+ the force fields' velocity), and the acting
    /// fields' epoch it was stepped with.
    stride: usize,
    epoch: u64,
    /// Collisions: the age a hit killed the particle at (the table stops there), the hits it was alive for (age,
    /// position and total velocity after the response), and a lower bound of the world's distance from the next step's
    /// start (no sweep while the step cannot reach it; 0 unknown).
    kill: Option<f64>,
    hits: Vec<(f64, V3, V3)>,
    clear: f64,
}

/// A particle's emission-time values (fixed for its life) and its over-lifetime draws.
struct Entry {
    birth: f64,
    pos: V3,
    dir: V3,
    speed: f64,
    size: V3,
    rot0: f64,
    rot_x: f64,
    rot_y: f64,
    /// the start color as the particle stores it (Color32)
    col: [u8; 4],
    r_vol: V3,
    r_sm: f64,
    r_rot: f64,
    rot_sign: f64,
    r_uv_frame: f64,
    r_uv_start: f64,
    r_uv_row: f64,
    rs: u32,
    /// the hash stand-ins of the force / gravity draws use the particle index
    k: u64,
    /// the noise drift's and the orbit's prefix tables (noise_at / orbit_at)
    noise: NoiseTab,
    orbit: NoiseTab,
}

/// One particle at an age (system-local frame; `rot` the 2D roll and `rot3` the 3D rotation in radians, `color` start
/// color × color over lifetime, `frame` the texture-sheet frame or -1, `dir` the emission direction).
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub pos: V3,
    pub dir: V3,
    pub vel: V3,
    pub size: V3,
    pub rot: f64,
    pub rot3: V3,
    pub has_3d: bool,
    pub color: [f64; 4],
    /// the drawn Color32 (color = these / 255)
    pub color8: [u8; 4],
    pub frame: i64,
    /// the fraction from `frame` toward the next one (the AnimBlend vertex stream)
    pub frame_blend: f64,
    /// the particle's own 8-bit start color and color-over-lifetime bytes (a twin re-shades them: shade())
    pub start8: [u8; 4],
    pub ol: Option<[i32; 4]>,
}

/// The simulation frame: Physics.gravity in the system's local frame and the system's world transform (a state's
/// position p is at sys_pos + sys_rot (sys_scale p) in the world).
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub gravity_local: V3,
    pub sys_rot: Q,
    pub sys_pos: V3,
    pub sys_scale: V3,
}

impl Ctx {
    pub fn identity(gravity_local: V3) -> Ctx {
        Ctx { gravity_local, sys_rot: [0.0, 0.0, 0.0, 1.0], sys_pos: [0.0; 3], sys_scale: [1.0; 3] }
    }

    fn to_world(&self, p: &V3) -> V3 {
        let mut v = [p[0] * self.sys_scale[0], p[1] * self.sys_scale[1], p[2] * self.sys_scale[2]];
        quat_rotate(&self.sys_rot, &mut v);
        [v[0] + self.sys_pos[0], v[1] + self.sys_pos[1], v[2] + self.sys_pos[2]]
    }

    /// A world vector in the frame's coordinates (the scale's zero axes kept).
    fn vector_to_frame(&self, w: &V3) -> V3 {
        let mut v = *w;
        quat_rotate(&quat_conj(&self.sys_rot), &mut v);
        std::array::from_fn(|a| if self.sys_scale[a] != 0.0 { v[a] / self.sys_scale[a] } else { v[a] })
    }

    pub fn point_to_frame(&self, w: &V3) -> V3 {
        self.vector_to_frame(&[w[0] - self.sys_pos[0], w[1] - self.sys_pos[1], w[2] - self.sys_pos[2]])
    }

    /// worldToLocal.MultiplyVector, normalized (as WorldCollision turns the hit normals back).
    pub fn normal_to_frame(&self, w: &V3) -> V3 {
        let mut v = self.vector_to_frame(w);
        crate::vecmath::norm3(&mut v);
        v
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Alive {
    pub k: u64,
    pub birth: f64,
    pub age: f64,
    pub life: f64,
    /// a sub-emitter child's parent: (index, birth, life)
    pub parent: Option<(u64, f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct SubLink {
    /// 0 Birth, 1 Collision, 2 Death, ...
    pub kind: i64,
    pub prob: f64,
}

struct Vol {
    c: [Option<Mmc>; 3],
    world: bool,
    ints: [Option<Integrals>; 3],
    sm_tabs: [Option<[Vec<f32>; 4]>; 3],
}

struct Force {
    c: [Option<Mmc>; 3],
    world: bool,
    ints: [Option<Integrals>; 3],
}

/// An Animator-driven constant-mode ForceModule: the force every particle feels follows the controlling clock, whatever
/// its age. `f[i]` = the force at `i * step` seconds, linear in between (the ends held outside), with the prefix
/// integrals `a[i]` = ∫0^ti F and `b[i]` = ∫0^ti s·F(s) ds: a particle born at tb has, at t, the velocity A(t) - A(tb)
/// and the displacement t (A(t) - A(tb)) - (B(t) - B(tb)).
pub struct ForceProfile {
    step: f64,
    f: Vec<[f64; 3]>,
    a: Vec<[f64; 3]>,
    b: Vec<[f64; 3]>,
}

impl ForceProfile {
    pub fn new(step: f64, f: Vec<[f64; 3]>) -> Option<ForceProfile> {
        if f.is_empty() || step <= 0.0 {
            return None;
        }
        let (mut a, mut b) = (vec![[0.0; 3]; f.len()], vec![[0.0; 3]; f.len()]);
        for i in 1..f.len() {
            let t0 = (i - 1) as f64 * step;
            for c in 0..3 {
                let (seg_a, seg_b) = Self::segment(t0, step, f[i - 1][c], f[i][c], step);
                a[i][c] = a[i - 1][c] + seg_a;
                b[i][c] = b[i - 1][c] + seg_b;
            }
        }
        Some(ForceProfile { step, f, a, b })
    }

    /// ∫ F and ∫ s·F over [t0, t0 + u] of a segment from t0 (length h) whose force runs linearly from f0 to f1.
    fn segment(t0: f64, h: f64, f0: f64, f1: f64, u: f64) -> (f64, f64) {
        let df = (f1 - f0) / h;
        let ia = f0 * u + 0.5 * df * u * u;
        let ib = t0 * ia + 0.5 * f0 * u * u + df * u * u * u / 3.0;
        (ia, ib)
    }

    /// (A(t), B(t)) per axis.
    fn at(&self, t: f64) -> ([f64; 3], [f64; 3]) {
        let n = self.f.len();
        let end = (n - 1) as f64 * self.step;
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        for c in 0..3 {
            (a[c], b[c]) = if t <= 0.0 {
                let f0 = self.f[0][c];
                (f0 * t, 0.5 * f0 * t * t)
            } else if t >= end {
                let (u, fl) = (t - end, self.f[n - 1][c]);
                (self.a[n - 1][c] + fl * u, self.b[n - 1][c] + fl * (end * u + 0.5 * u * u))
            } else {
                let i = ((t / self.step) as usize).min(n - 2);
                let t0 = i as f64 * self.step;
                let (sa, sb) = Self::segment(t0, self.step, self.f[i][c], self.f[i + 1][c], t - t0);
                (self.a[i][c] + sa, self.b[i][c] + sb)
            };
        }
        (a, b)
    }

    /// The (displacement, velocity) the force gives a particle born at clock time `tb` by `tb + age`.
    pub fn effect(&self, tb: f64, age: f64) -> (V3, V3) {
        let t = tb + age;
        let ((a1, b1), (a0, b0)) = (self.at(t), self.at(tb));
        let mut d = [0.0; 3];
        let mut v = [0.0; 3];
        for c in 0..3 {
            v[c] = a1[c] - a0[c];
            d[c] = t * v[c] - (b1[c] - b0[c]);
        }
        (d, v)
    }
}

/// VelocityModule's orbital velocity (radians per second about x, y, z, around `offset` in the system's frame) and
/// radial velocity (away from that center).
struct Orbital {
    w: [Option<Mmc>; 3],
    offset: [Option<Mmc>; 3],
    radial: Option<Mmc>,
    /// none of them a curve: one value per particle for its whole life
    fixed: bool,
    /// the integration step in the system's clock ([`orbit_step`])
    step: f64,
}

/// The game integrates the orbital path per frame: 90 Hz.
const ORBIT_FRAME: f64 = 1.0 / 90.0;
/// TimeManager.maximumParticleDeltaTime in BS 1.44.1 (0.3, not Unity's default 0.03).
const MAX_PARTICLE_DT: f64 = 0.3;
const ORBIT_MAX_STEPS: usize = 8192;

/// Comparison-only: the stepped paths' frame in place of [`ORBIT_FRAME`] (f64 bits; 0: unset), a capture run's frame
/// step (bsr-shot).
static PATH_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Comparison-only: sets the stepped paths' frame (seconds; None: 90 Hz) for systems built after it.
pub fn set_path_frame(dt: Option<f64>) {
    PATH_FRAME.store(dt.filter(|d| *d > 1e-4).map_or(0, f64::to_bits), std::sync::atomic::Ordering::Relaxed);
}

fn path_frame() -> f64 {
    match PATH_FRAME.load(std::sync::atomic::Ordering::Relaxed) {
        0 => ORBIT_FRAME,
        b => f64::from_bits(b),
    }
}

/// The orbital integration step in the system's clock: a frame times the system's simulationSpeed, split into equal
/// sub-steps of at most [`MAX_PARTICLE_DT`] (ParticleSystem::Update1b: dt / ceil(dt / maximumParticleDeltaTime)).
fn orbit_step(speed: f64) -> f64 {
    let dt = path_frame() * speed;
    if !(dt > 1e-6) {
        return path_frame();
    }
    if dt > MAX_PARTICLE_DT {
        dt / (dt / MAX_PARTICLE_DT).ceil()
    } else {
        dt
    }
}

/// One orbital step's turn as UpdateOrbitalAndRadialTpl applies it: the angles `w h` (radians about x, y, z) composed as
/// Euler angles (ZXY order), not a rotation about the vector w; None without a turn.
fn orbit_turn(wh: &V3) -> Option<Q> {
    (wh.iter().any(|a| a.abs() > 1e-15)).then(|| quat_from_euler_deg([wh[0].to_degrees(), wh[1].to_degrees(), wh[2].to_degrees()]))
}

/// The rotation vector (axis x angle) of a unit quaternion and its angle.
fn rotation_vector(q: &Q) -> (V3, f64) {
    let s = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    if s < 1e-300 {
        return ([0.0; 3], 0.0);
    }
    let ang = 2.0 * s.atan2(q[3]);
    ([q[0] / s * ang, q[1] / s * ang, q[2] / s * ang], ang)
}

struct RotOl {
    c: Option<Mmc>,
    i: Option<Integrals>,
    x: Option<Mmc>,
    y: Option<Mmc>,
    ix: Option<Integrals>,
    iy: Option<Integrals>,
}

struct SizeOl {
    curve: Option<Mmc>,
    y: Option<Mmc>,
    z: Option<Mmc>,
    separate: bool,
}

#[derive(Clone, Debug)]
pub struct Uv {
    pub tiles_x: i64,
    pub tiles_y: i64,
    animation_type: i64,
    start_frame: Option<Mmc>,
    frame_over_time: Option<Mmc>,
    time_mode: i64,
    fps: f64,
    cycles: f64,
    row_mode: i64,
    row_index: i64,
}

struct Noise {
    params: NoiseParams,
    strength: Option<Mmc>,
    strength_y: Option<Mmc>,
    strength_z: Option<Mmc>,
    separate: bool,
    damping: bool,
    scroll: Option<Mmc>,
    position: Option<Mmc>,
    rotation: Option<Mmc>,
}

struct Initial {
    start_lifetime: Option<Mmc>,
    start_speed: Option<Mmc>,
    start_color: Option<Mmg>,
    start_size: Option<Mmc>,
    start_size_y: Option<Mmc>,
    start_size_z: Option<Mmc>,
    start_rotation: Option<Mmc>,
    start_rotation_x: Option<Mmc>,
    start_rotation_y: Option<Mmc>,
    flip: f64,
    size_3d: bool,
    rotation_3d: bool,
}

/// One ParticleSystem (from the exporter's extras.psys).
pub struct Sim {
    streams: Rc<GameStreams>,
    pub seed: u32,
    pub duration: f64,
    pub looping: bool,
    pub prewarm: bool,
    pub play_on_awake: bool,
    pub start_delay: f64,
    pub max_particles: usize,
    /// 0 Local, 1 World, 2 Custom.
    pub space: i64,
    /// 0 Hierarchy, 1 Local, 2 Shape.
    pub scaling: i64,
    pub life_max: f64,
    pub prewarm_span: f64,
    /// The system time the dumped particles prove (game_anchor), minus the caller's clock.
    pub tau_shift: f64,
    pub rate_const: f64,
    bursts: Vec<BurstTime>,
    pub burst_per_loop: u64,
    pub emits: bool,
    emission_disabled: bool,
    pub cap_binds: bool,
    pub shape: Option<Shape>,
    init: Initial,
    gate: Option<Vec<Seg>>,
    schedule: Option<Schedule>,
    schedule_until: f64,
    /// Set when the emission would exceed the viewer's limits: the system draws nothing from then on (the reason, for
    /// the caller's log).
    pub over_limit: Option<String>,
    pub sub: Option<SubLink>,
    /// Death sub-emitters emit (opt-in: Vivify prefabs).
    pub death_subs: bool,
    /// Orbital / radial velocity (applied when `orbital_on`, opt-in: Vivify prefabs).
    orbital: Option<Orbital>,
    pub orbital_on: bool,
    /// [`Sim::set_noise_stepped`]; the scroll counts from `noise_origin`.
    noise_stepped: bool,
    noise_origin: Option<f64>,
    /// An enabled ExternalForcesModule and the force fields acting this frame ([`Sim::set_fields`]); a change of the set
    /// bumps the epoch, which restarts the particles' step tables. `field_step`: the step of a table without an orbit.
    pub externals: Option<Externals>,
    fields: Vec<ActingField>,
    field_ids: Vec<u64>,
    field_epoch: u64,
    field_step: f64,
    /// An enabled CollisionModule; the frame's world (World type) or planes in the state frame (Planes type), their
    /// set's epoch (as the fields'); the frame the kill tests of `alive` / `born_since` step in.
    pub collision: Option<CollisionParams>,
    world: Option<Rc<CollisionWorld>>,
    planes: Vec<Plane>,
    coll_ids: Vec<u64>,
    coll_epoch: u64,
    coll_ctx: Ctx,
    /// A sub-emitter child's emission frame for the particle the next state() creates (columns in the state frame).
    pub emit_rot: Option<[V3; 3]>,
    vol: Option<Vol>,
    speed_mod: Option<(Mmc, Option<SpeedTables>)>,
    force: Option<Force>,
    /// An Animator-driven ForceModule, in place of its constants.
    pub force_profile: Option<ForceProfile>,
    /// The controlling clock's time at this system's clock zero (its activation).
    pub force_origin: f64,
    rot_ol: Option<RotOl>,
    rot_separate: bool,
    rot_curve_mode: bool,
    pub rot_3d: bool,
    size_ol: Option<SizeOl>,
    col_ol: Option<Mmg>,
    col_ol8: Option<OptGradient>,
    pub uv: Option<Uv>,
    noise: Option<Noise>,
    gravity: Option<Mmc>,
    /// The 8-bit start color override of every live and future particle (ParticleSystemLightWithId /
    /// ParticleSystemEventEffect).
    pub driven: Option<[u8; 4]>,
    pub game: Option<Game>,
    /// A rate over 30/s anchored on the run's frames (game_anchor_frames).
    pub fast_anchored: bool,
    /// A fixed-seed burst's seed (set_game_burst).
    burst: Option<u32>,
    block_len: i64,
    rate_over_distance_zero: bool,
    blocks_procedural: bool,
    gravity_curve: bool,
    /// The particles' emission-time values in emission order (the frame walks the live particles in birth order, so the
    /// reads stay sequential), indexed by particle index.
    entries: Vec<Entry>,
    index: IndexMap<u32>,
    /// the births the current frame's states read (prune keeps the cache entries inside)
    seen: (f64, f64),
}

impl Sim {
    pub fn new(tag: &Value, seed: u32, streams: Rc<GameStreams>) -> Sim {
        let m = &tag["modules"];
        let i = &m["InitialModule"];
        let duration = tag["lengthInSec"].as_f64().filter(|&d| d != 0.0).unwrap_or(5.0).max(1e-3);
        let looping = tag["looping"].as_bool() != Some(false);
        let prewarm = tag["prewarm"].as_bool().unwrap_or(false) && looping;
        let max_particles = i["maxNumParticles"].as_f64().map_or(1000.0, |v| v.max(0.0)) as usize;
        let init = Initial {
            start_lifetime: mm(&i["startLifetime"]),
            start_speed: mm(&i["startSpeed"]),
            start_color: Mmg::parse(&i["startColor"]),
            start_size: mm(&i["startSize"]),
            start_size_y: mm(&i["startSizeY"]),
            start_size_z: mm(&i["startSizeZ"]),
            start_rotation: mm(&i["startRotation"]),
            start_rotation_x: mm(&i["startRotationX"]),
            start_rotation_y: mm(&i["startRotationY"]),
            flip: i["randomizeRotationDirection"].as_f64().unwrap_or(0.0),
            size_3d: i["size3D"].as_bool().unwrap_or(false),
            rotation_3d: i["rotation3D"].as_bool().unwrap_or(false),
        };
        let e = &m["EmissionModule"];
        let has_e = e.is_object();
        let rate = mm(&e["rateOverTime"]);
        let life_max = mmc_max_abs(init.start_lifetime.as_ref());
        let r = match &rate {
            Some(rc) if rc.m == 0 => rc.s,
            Some(rc) if mmc_is_curve(Some(rc)) => mmc(Some(rc), 0.5, 0.5),
            Some(rc) => mmc(Some(rc), 0.0, 0.5),
            None => 0.0,
        };
        let rate_const = if r.is_nan() { 0.0 } else { r.max(0.0) };
        let mut bursts = Vec::new();
        for b in e["m_Bursts"].as_array().into_iter().flatten() {
            let cycles = b["cycleCount"].as_i64().unwrap_or(1);
            let interval = b["repeatInterval"].as_f64().filter(|&x| x != 0.0).unwrap_or(0.01).max(0.001);
            let count = (mmc(mm(&b["countCurve"]).as_ref(), 0.0, 0.5) + 0.5).floor();
            let t0 = b["time"].as_f64().unwrap_or(0.0);
            let mut c = 0;
            while c < cycles.max(1) && t0 + c as f64 * interval < duration + 1e-9 {
                bursts.push(BurstTime { t: t0 + c as f64 * interval, n: count.max(0.0) as u64, p: b["probability"].as_f64().unwrap_or(1.0), slot: 0 });
                c += 1;
            }
        }
        bursts.sort_by(|a, b| a.t.total_cmp(&b.t));
        let mut burst_per_loop = 0;
        for b in &mut bursts {
            b.slot = burst_per_loop;
            burst_per_loop += b.n;
        }
        let emits = rate_const > 0.0 || burst_per_loop > 0;
        let cap_binds = emits && (rate_const * life_max + burst_per_loop as f64 > max_particles as f64 || life_max > duration * 50.0);
        let vm = &m["VelocityModule"];
        let mut vol = vm.is_object().then(|| {
            let c = [mm(&vm["x"]), mm(&vm["y"]), mm(&vm["z"])];
            let ints = [Integrals::new(c[0].as_ref()), Integrals::new(c[1].as_ref()), Integrals::new(c[2].as_ref())];
            Vol { c, world: vm["inWorldSpace"].as_bool().unwrap_or(false), ints, sm_tabs: [None, None, None] }
        });
        if vol.as_ref().is_some_and(|v| v.c.iter().all(|c| mmc_is_zero(c.as_ref()))) {
            vol = None;
        }
        // VelocityModule::Update orbits about the offset in the system's frame (inWorldSpace applies to the linear
        // velocity only). Here a World-space particle's path is in its system's frame at its birth: exact while the
        // system does not move. A Custom-space system keeps no orbit (its custom frame is not modelled).
        let orbit_space = matches!(tag["moveWithTransform"].as_i64().unwrap_or(0), 0 | 1);
        let orbital = Some(Orbital {
            w: [mm(&vm["orbitalX"]), mm(&vm["orbitalY"]), mm(&vm["orbitalZ"])],
            offset: [mm(&vm["orbitalOffsetX"]), mm(&vm["orbitalOffsetY"]), mm(&vm["orbitalOffsetZ"])],
            radial: mm(&vm["radial"]),
            fixed: false,
            step: orbit_step(tag["simulationSpeed"].as_f64().unwrap_or(1.0)),
        })
        .map(|mut o| {
            o.fixed = o.w.iter().chain(o.offset.iter()).chain(std::iter::once(&o.radial)).all(|c| !mmc_is_curve(c.as_ref()));
            o
        })
        .filter(|o| orbit_space && vm.is_object() && vm["enabled"].as_bool() != Some(false) && (o.w.iter().any(|c| !mmc_is_zero(c.as_ref())) || !mmc_is_zero(o.radial.as_ref())));
        // the speed modifier scales the whole velocity, independent of the VOL axes
        let speed_mod = mm(&vm["speedModifier"]).filter(|c| !(c.m == 0 && c.s == 1.0)).map(|c| {
            let t = SpeedTables::new(Some(&c));
            (c, t)
        });
        // the vol × speed-modifier product tables of the curve-mode axes
        if let (Some(v), Some((sm, _))) = (vol.as_mut(), speed_mod.as_ref()) {
            for a in 0..3 {
                if let Some(c) = v.c[a].as_ref().filter(|c| mmc_is_curve(Some(c))) {
                    v.sm_tabs[a] = Some(product_tables(c, sm));
                }
            }
        }
        let fm = &m["ForceModule"];
        let force = fm.is_object().then(|| {
            let c = [mm(&fm["x"]), mm(&fm["y"]), mm(&fm["z"])];
            let ints = [Integrals::new(c[0].as_ref()), Integrals::new(c[1].as_ref()), Integrals::new(c[2].as_ref())];
            Force { c, world: fm["inWorldSpace"].as_bool().unwrap_or(false), ints }
        });
        let rm = &m["RotationModule"];
        let rot_separate = rm["separateAxes"].as_bool().unwrap_or(false);
        // separateAxes: angular velocity about x, y (RM.x / RM.y) and z (RM.curve): the particles rotate in 3D even with
        // startRotation3D off
        let rot_ol = rm.is_object().then(|| {
            let c = mm(&rm["curve"]);
            let x = if rot_separate { mm(&rm["x"]) } else { None };
            let y = if rot_separate { mm(&rm["y"]) } else { None };
            RotOl { i: Integrals::new(c.as_ref()), ix: Integrals::new(x.as_ref()), iy: Integrals::new(y.as_ref()), c, x, y }
        });
        let rot_curve_mode = rm.is_object() && mmc_is_curve(mm(&rm["curve"]).as_ref());
        let rot_3d = init.rotation_3d || (rm.is_object() && rot_separate);
        let sm = &m["SizeModule"];
        let size_ol = sm.is_object().then(|| SizeOl { curve: mm(&sm["curve"]), y: mm(&sm["y"]), z: mm(&sm["z"]), separate: sm["separateAxes"].as_bool().unwrap_or(false) });
        let col_ol = Mmg::parse(&m["ColorModule"]["gradient"]);
        let col_ol8 = col_ol.as_ref().filter(|g| g.m == 1).and_then(|g| g.g.as_ref()).filter(|g| g.mode == 0).map(OptGradient::new);
        let um = &m["UVModule"];
        let uv = um.is_object().then(|| Uv {
            tiles_x: um["tilesX"].as_i64().unwrap_or(1),
            tiles_y: um["tilesY"].as_i64().unwrap_or(1),
            animation_type: um["animationType"].as_i64().unwrap_or(0),
            start_frame: mm(&um["startFrame"]),
            frame_over_time: mm(&um["frameOverTime"]),
            time_mode: um["timeMode"].as_i64().unwrap_or(0),
            fps: um["fps"].as_f64().filter(|&x| x != 0.0).unwrap_or(30.0),
            cycles: um["cycles"].as_f64().filter(|&x| x != 0.0).unwrap_or(1.0),
            row_mode: um["rowMode"].as_i64().unwrap_or(0),
            row_index: um["rowIndex"].as_i64().unwrap_or(0),
        });
        let nm = &m["NoiseModule"];
        let noise = (nm.is_object() && {
            let p = mm(&nm["positionAmount"]);
            let r = mm(&nm["rotationAmount"]);
            (p.is_some() && !mmc_is_zero(p.as_ref())) || (r.is_some() && !mmc_is_zero(r.as_ref()))
        })
        .then(|| Noise {
            params: NoiseParams {
                frequency: nm["frequency"].as_f64().unwrap_or(0.5),
                octaves: nm["octaves"].as_i64().unwrap_or(1),
                octave_multiplier: nm["octaveMultiplier"].as_f64().unwrap_or(0.5),
                octave_scale: nm["octaveScale"].as_f64().unwrap_or(2.0),
                quality: nm["quality"].as_i64().unwrap_or(2),
            },
            strength: mm(&nm["strength"]),
            strength_y: mm(&nm["strengthY"]),
            strength_z: mm(&nm["strengthZ"]),
            separate: nm["separateAxes"].as_bool().unwrap_or(false),
            damping: nm["damping"].as_bool().unwrap_or(false),
            scroll: mm(&nm["scrollSpeed"]),
            position: mm(&nm["positionAmount"]),
            rotation: mm(&nm["rotationAmount"]),
        });
        let gravity = mm(&i["gravityModifier"]).filter(|g| !mmc_is_zero(Some(g)));
        let gravity_curve = i["gravityModifier"]["m"].as_i64().unwrap_or(0) != 0;
        let block_len = 5 + if init.size_3d { 2 } else { 0 } + if init.rotation_3d { 2 } else { 0 };
        let on = |k: &str| m[k].is_object() && m[k]["enabled"].as_bool() != Some(false);
        // DetermineSupportsProcedural's module part
        let mut blocks_procedural = on("ClampVelocityModule") || on("ExternalForcesModule") || on("NoiseModule") || on("RotationBySpeedModule") || on("CollisionModule") || on("TriggerModule") || on("SubModule");
        if on("VelocityModule") {
            for k in ["orbitalX", "orbitalY", "orbitalZ", "radial"] {
                if let Some(c) = mm(&vm[k]) {
                    if !mmc_is_zero(Some(&c)) {
                        blocks_procedural = true;
                    }
                }
            }
        }
        let rod = if has_e { mm(&e["rateOverDistance"]).unwrap_or(Mmc::constant(0.0)) } else { Mmc::constant(0.0) };
        Sim {
            streams,
            seed,
            duration,
            looping,
            prewarm,
            play_on_awake: tag["playOnAwake"].as_bool() != Some(false),
            start_delay: mmc(mm(&tag["startDelay"]).as_ref(), 0.0, 0.5),
            max_particles,
            space: tag["moveWithTransform"].as_i64().unwrap_or(0),
            scaling: tag["scalingMode"].as_i64().unwrap_or(1),
            life_max,
            prewarm_span: if prewarm { life_max } else { 0.0 },
            tau_shift: 0.0,
            rate_const,
            bursts,
            burst_per_loop,
            emits,
            // the exporter leaves a disabled module out
            emission_disabled: !has_e || e["enabled"].as_bool() == Some(false),
            cap_binds,
            shape: Shape::parse(&m["ShapeModule"]),
            init,
            gate: None,
            schedule: None,
            schedule_until: -1.0,
            over_limit: None,
            sub: None,
            death_subs: false,
            orbital,
            orbital_on: false,
            noise_stepped: false,
            noise_origin: None,
            externals: Externals::parse(&m["ExternalForcesModule"]),
            fields: Vec::new(),
            field_ids: Vec::new(),
            field_epoch: 0,
            field_step: orbit_step(tag["simulationSpeed"].as_f64().unwrap_or(1.0)),
            collision: CollisionParams::parse(&m["CollisionModule"]),
            world: None,
            planes: Vec::new(),
            coll_ids: Vec::new(),
            coll_epoch: 0,
            coll_ctx: Ctx::identity([0.0, -GRAVITY, 0.0]),
            emit_rot: None,
            vol,
            speed_mod,
            force,
            force_profile: None,
            force_origin: 0.0,
            rot_ol,
            rot_separate: rm.is_object() && rot_separate,
            rot_curve_mode,
            rot_3d,
            size_ol,
            col_ol,
            col_ol8,
            uv,
            noise,
            gravity,
            driven: None,
            game: None,
            fast_anchored: false,
            burst: None,
            block_len,
            rate_over_distance_zero: mmc_is_zero(Some(&rod)),
            blocks_procedural,
            gravity_curve,
            entries: Vec::new(),
            index: IndexMap::default(),
            seen: (f64::INFINITY, f64::NEG_INFINITY),
        }
    }

    /// Whether the game's sequence applies: rate-emitted systems, no bursts, no gate, not a sub-emitter, whose every
    /// emission is its own batch or whose batches are known. With Beat Saber's maximumParticleDeltaTime of 0.3 s a frame
    /// is ONE step: one EmitOverTime (n = trunc(left + rate·dt), float) and one InitialModule batch (one block of the
    /// 4-lane streams per 4 particles). A rate ≤ 30/s emits one per frame at ≥ 30 fps (a slower frame = the anchor's
    /// jumps); a faster one batches on the frames' timing, known only with the run's frames and a dump (fast_anchored).
    pub fn game_eligible(&self) -> bool {
        self.rate_const > 0.0 && (self.rate_const <= 30.0 || self.fast_anchored) && self.bursts.is_empty() && self.gate.is_none() && self.sub.is_none()
    }

    /// A rate over 30/s that is otherwise eligible: game_anchor_frames decides. A binding cap's births are not on the grid.
    pub fn fast_candidate(&self) -> bool {
        self.rate_const > 30.0 && !self.cap_binds && self.bursts.is_empty() && self.gate.is_none() && self.sub.is_none()
    }

    /// Draw the identified quantities from the game's sequence: `seed` = the system's randomSeed, `init_offset` = how many
    /// InitialModule blocks the stream is ahead of the emission model. None: the hash.
    pub fn set_game_random(&mut self, opts: Option<(u32, i64)>) {
        self.game = match opts {
            Some((seed, init_offset)) if self.game_eligible() => {
                let plan = self.game_plan(seed);
                Some(Game { seed, init_offset, plan, jumps: None, table: None })
            }
            _ => None,
        };
        self.tau_shift = 0.0;
        self.clear_cache();
        if self.cap_binds {
            // the cap's births depend on the prewarm and on the lifetimes (the sequence's now)
            self.schedule = None;
            self.schedule_until = -1.0;
        }
    }

    /// Whether Play's prewarm runs procedurally (ParticleSystem::DetermineSupportsProcedural: Local simulation, no rate
    /// over distance, none of the blocking modules, constant gravity modifier).
    pub fn procedural_prewarm(&self) -> bool {
        self.space == 0 && self.rate_over_distance_zero && !self.blocks_procedural && !self.gravity_curve
    }

    /// The force fields acting this frame, with ids naming them across frames. A changed set restarts the particles' step
    /// tables (lazily); a field that only moves does not: a table's steps take the fields' poses when they are first
    /// asked for (during play the frame's).
    pub fn set_fields(&mut self, fields: Vec<ActingField>, ids: Vec<u64>) {
        if ids != self.field_ids {
            self.field_epoch += 1;
            self.field_ids = ids;
        }
        self.fields = fields;
    }

    pub fn has_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    /// The NoiseModule as the game steps it (opt-in: Vivify prefabs). NoiseModule::Update adds scrollSpeed x dt to the
    /// scroll in every step that updates the modules, and no module updates in a step that starts without particles: the
    /// scroll counts from the end of the step the first particle is emitted in. The field is sampled at the particle's
    /// position after every module's motion of the steps before: in a stepped path (orbit / fields / collisions) it is
    /// integrated with the path ([`Sim::noise_step`]) instead of in its own table.
    pub fn set_noise_stepped(&mut self, on: bool) {
        self.noise_stepped = on && self.noise.is_some();
        self.noise_origin = self.noise_stepped.then(|| self.noise_scroll_origin());
        self.clear_cache();
    }

    fn noise_in_path(&self) -> bool {
        self.noise_stepped && ((self.orbital_on && self.orbital.is_some()) || self.has_fields() || self.collides())
    }

    /// The system time the noise scroll counts from: the end of the step the first particle is emitted in. A prewarm
    /// steps as Update1Incremental does: min(duration, 1) s while more than 10 s remain (kept while more than 5 s do),
    /// min(duration, 0.2) s from more than 5 s, then Time.fixedDeltaTime; after it the frames (unknown here: the
    /// emission time itself).
    fn noise_scroll_origin(&self) -> f64 {
        let first = self.bursts.iter().map(|b| b.t).fold(if self.rate_const > 0.0 { 1.0 / self.rate_const } else { f64::INFINITY }, f64::min) + self.start_delay;
        if !(self.prewarm && self.prewarm_span > 0.0) || !first.is_finite() {
            return if first.is_finite() { first } else { 0.0 };
        }
        let (mut tm, mut rem, mut step) = (0.0, self.prewarm_span, PREWARM_FIXED_DT);
        while rem > 1e-6 {
            if rem > 10.0 {
                if !(step > 1.0) {
                    step = self.duration.min(1.0);
                }
            } else if rem > 5.0 {
                if !(step > 0.2) {
                    step = self.duration.min(0.2);
                }
            } else {
                step = rem.min(PREWARM_FIXED_DT);
            }
            tm += step;
            rem -= step;
            if tm >= first - 1e-9 {
                return tm;
            }
        }
        first
    }

    /// One step's noise displacement of particle `e` at `p` (the step's start position) from age `a0` over `h`, x the
    /// speed modifier `smv`.
    fn noise_step(&self, e: &Entry, p: &V3, a0: f64, h: f64, life: f64, smv: f64) -> V3 {
        let Some(n) = self.noise.as_ref() else { return [0.0; 3] };
        let damp = if n.damping { 1.0 / n.params.frequency.max(1e-6) } else { 1.0 };
        let sys_seed = self.burst.or(self.game.as_ref().map(|g| g.seed)).unwrap_or(self.seed);
        let o = [0, 1, 2].map(|i| 100.0 * game_hash(sys_seed, 0, i));
        let rs = e.rs;
        let pos_amt = if n.position.is_some() { mmc(n.position.as_ref(), 0.0, game_hash(rs, GAME_HASH_NOISE_POSITION, 0)) } else { 0.0 };
        let scroll = if n.scroll.is_some() { mmc(n.scroll.as_ref(), 0.0, 1.0) } else { 0.0 };
        let st = (e.birth + a0 - self.noise_origin.unwrap_or(0.0)).max(0.0);
        let nf = noise::field(&n.params, p[0] + o[0], p[1] + o[1], p[2] + o[2], st * scroll);
        let xm = if life > 0.0 { (a0 / life).min(1.0) } else { 0.0 };
        let sx = mmc(n.strength.as_ref(), xm, game_hash(rs, GAME_HASH_NOISE_STRENGTH, 0));
        let sy = if n.separate { mmc(n.strength_y.as_ref(), xm, game_hash(rs, GAME_HASH_NOISE_STRENGTH, 1)) } else { sx };
        let sz = if n.separate { mmc(n.strength_z.as_ref(), xm, game_hash(rs, GAME_HASH_NOISE_STRENGTH, 2)) } else { sx };
        let k = pos_amt * smv * h * damp;
        [nf[0] * sx * k, nf[1] * sy * k, nf[2] * sz * k]
    }

    /// The step of the particles' stepped path ([`Sim::orbit_at`]'s table), None for a closed-form path.
    pub fn path_step(&self) -> Option<f64> {
        match &self.orbital {
            Some(o) if self.orbital_on => Some(o.step),
            _ if self.has_fields() || self.collides() => Some(self.field_step),
            _ => None,
        }
    }

    /// The frame's collision world for a World-type CollisionModule. A changed set of colliders restarts the particles'
    /// step tables, a moving collider does not (as a moving field).
    pub fn set_collision_world(&mut self, world: Option<Rc<CollisionWorld>>) {
        if !self.collision.as_ref().is_some_and(|c| c.world) {
            return;
        }
        let ids = world.as_ref().map(|w| w.ids.clone()).unwrap_or_default();
        if ids != self.coll_ids {
            self.coll_epoch += 1;
            self.coll_ids = ids;
        }
        self.world = world.filter(|w| !w.is_empty());
    }

    /// A Planes-type CollisionModule's planes this frame, in the state frame.
    pub fn set_planes(&mut self, planes: Vec<Plane>, ids: Vec<u64>) {
        if self.collision.as_ref().is_none_or(|c| c.world) {
            return;
        }
        if ids != self.coll_ids {
            self.coll_epoch += 1;
            self.coll_ids = ids;
        }
        self.planes = planes;
    }

    /// The frame `alive` / `born_since` step the particles' collisions in (the one the states are drawn in).
    pub fn set_collision_frame(&mut self, ctx: Ctx) {
        self.coll_ctx = ctx;
    }

    /// An enabled 3D CollisionModule with a world or planes to hit.
    pub fn collides(&self) -> bool {
        self.collision.as_ref().is_some_and(|c| c.mode == 0 && if c.world { self.world.is_some() } else { !self.planes.is_empty() })
    }

    pub fn sub_kind(&self) -> Option<i64> {
        self.sub.as_ref().map(|s| s.kind)
    }

    /// Where the prewarm leaves the streams, with the game's float32 accumulators (Update1Incremental: steps of
    /// Time.fixedDeltaTime, 0.2 s while over 5 s remain). Emissions go into records (StartParticlesProcedural: one record
    /// per step, capped by ALL the records' counts: no slot frees during the prewarm). InitialModule::GenerateProcedural
    /// then walks the records once: per 4 particles a lifetime draw first; a group entirely dead by then takes nothing
    /// else, a live one draws randomSeed, size, rotation, color (lifetime and randomSeed swapped against Start).
    /// UpdateProcedural finally starts the shapes of all of them in ONE batch (lane i % 4, block i >> 2): the later
    /// emissions' "shape lag" of groups − ceil(particles / 4). Without procedural support the steps start their
    /// particles like any later emission: nothing to plan. After the prewarm every emission takes one block of each
    /// stream.
    fn game_plan(&self, seed: u32) -> Plan {
        let b = self.block_len;
        let mut p = Plan::default();
        if !self.prewarm || !(self.rate_const > 0.0) || !self.procedural_prewarm() {
            return p;
        }
        p.procedural = true;
        let rate = fr(self.rate_const);
        let dur = fr(self.duration);
        let fd = PREWARM_FIXED_DT;
        let mut tm = fr(-self.life_max);
        if tm < 0.0 {
            tm = fr(tm + fr(-tm / dur).ceil() * dur);
        }
        tm = fr(tm % dur);
        let mut acc = fr(self.life_max);
        let mut step = fd;
        let mut left = 0.0;
        let mut k_count: u64 = 0;
        let mut total: usize = 0;
        struct Rec {
            k: u64,
            n: usize,
            alive: f64,
            left: f64,
            sp: f64,
        }
        let mut recs: Vec<Rec> = Vec::new();
        while acc >= step {
            let s0 = acc.min(fd);
            if acc > 10.0 {
                step = if step > 1.0 { step } else { dur.min(1.0) };
            } else if acc > 5.0 {
                step = if step > 0.2 { step } else { dur.min(fr(0.2)) };
            } else {
                step = s0;
            }
            let mut from = tm.min(dur);
            if !(dur > step) {
                from = fr(from + 1e-6);
            }
            let mut t2 = fr(step + tm);
            while t2 >= dur {
                t2 = fr(t2 - dur);
            }
            tm = t2;
            for r in &mut recs {
                r.alive = fr(r.alive + step);
            }
            let cont = if from > tm { fr(fr(rate * tm) + fr(rate * fr(dur - from))) } else { fr(rate * fr(tm - from)) };
            let x = fr(cont + left);
            let ni = x.trunc();
            left = fr(x - ni);
            let inv = if cont >= 1e-4 { fr(1.0 / cont) } else { 1.0 };
            if ni > 0.0 {
                let ni = ni as usize;
                let room = (total + ni).min(self.max_particles) - total;
                if room > 0 {
                    recs.push(Rec { k: k_count, n: room, alive: 0.0, left, sp: fr(step * inv) });
                    total += room;
                }
                k_count += ni as u64;
            }
            acc = fr(acc - step);
        }
        p.k_end = k_count;
        let mut draws: i64 = 0;
        let mut shapes: i64 = 0;
        for r in &recs {
            let mut i = 0;
            while i < r.n {
                let mut dead = true;
                let mut j = 0;
                while dead && j < 4 {
                    let u = self.streams.draw(seed.wrapping_add(367 * j as u32), draws);
                    let life = mmc(self.init.start_lifetime.as_ref(), 0.0, if u < 0.0 { 0.5 } else { u });
                    let offs = if i + j < r.n { fr(fr((i + j) as f64 + r.left) * r.sp) } else { 0.0 };
                    dead = life - r.alive - offs <= 0.0;
                    j += 1;
                }
                if dead {
                    draws += 1;
                    i += 4;
                    continue;
                }
                let mut j = 0;
                while j < 4 && i + j < r.n {
                    p.k.push(r.k + (i + j) as u64);
                    p.lane.push(j as u32);
                    p.base.push(draws);
                    let q = shapes + j as i64;
                    p.shape_lane.push((q & 3) as u32);
                    p.shape_block.push(q >> 2);
                    j += 1;
                }
                shapes += (r.n - i).min(4) as i64;
                draws += b;
                i += 4;
            }
        }
        p.n = p.k.len();
        p.draws_end = draws;
        p.shape_end = (shapes + 3) >> 2;
        p
    }

    /// The schedule index of emission k (binary search), None when not accepted.
    fn schedule_index(&self, k: u64) -> Option<usize> {
        let s = self.schedule.as_ref()?;
        let i = s.k.partition_point(|&x| x < k);
        (i < s.k.len() && s.k[i] == k).then_some(i)
    }

    /// This particle's place in the game's streams (lane seeds, the draw index of its block's lifetime and randomSeed, its
    /// shape lane + block), or None when unknown. `idx` = the accepted emission index (the schedule's when the cap
    /// resolves the births, else k).
    fn game_loc(&self, k: u64, idx: Option<usize>) -> Option<Loc> {
        if let Some(q) = self.burst_index(k) {
            let seed = self.burst.unwrap().wrapping_add(367 * (q & 3) as u32);
            let base = self.block_len * (q >> 2) as i64;
            return Some(Loc { seed, shape_seed: seed, base, rs: base, life: base + 1, shape_block: (q >> 2) as i64 });
        }
        let g = self.game.as_ref()?;
        let i = match idx {
            Some(i) => i as i64,
            None if self.cap_binds => self.schedule_index(k)? as i64,
            None => k as i64,
        };
        let p = &g.plan;
        let b = self.block_len;
        let mut off = g.init_offset;
        if let Some(jumps) = &g.jumps {
            // the anchor saw the stream lag the emission grid further back (game_anchor)
            for &(ji, jo) in jumps {
                if i <= ji {
                    off += jo;
                }
            }
        }
        let loc = if (i as usize) < p.n && i >= 0 {
            let iu = i as usize;
            let base = p.base[iu] + off * b;
            Loc { seed: g.seed.wrapping_add(367 * p.lane[iu]), shape_seed: g.seed.wrapping_add(367 * p.shape_lane[iu]), base, rs: base + 1, life: base, shape_block: p.shape_block[iu] + off }
        } else {
            let mut seed = g.seed;
            if let Some(t) = &g.table {
                // the block and lane of the emission's frame batch (older than the table: its last offset)
                let q = i - t.k0;
                let qi = q.clamp(0, t.off.len() as i64 - 1) as usize;
                off += t.off[qi] as i64;
                if q >= 0 && (q as usize) < t.lane.len() && t.lane[q as usize] != 0 {
                    seed = seed.wrapping_add(367 * t.lane[q as usize] as u32);
                }
            }
            let base = p.draws_end + (i - p.n as i64 + off) * b;
            Loc { seed, shape_seed: seed, base, rs: base, life: base + 1, shape_block: p.shape_end + i - p.n as i64 + off }
        };
        (loc.base >= 0).then_some(loc)
    }

    fn rot_check_ok(&self) -> bool {
        two_constants(self.init.start_rotation.as_ref()) && self.noise.is_none() && !(self.rot_separate || self.rot_curve_mode)
    }

    /// Whether the block's draws are visible in a dumped particle at all (game_check).
    pub fn game_checkable(&self) -> bool {
        two_constants(self.init.start_size.as_ref()) || two_constants(self.init.start_lifetime.as_ref()) || self.rot_check_ok()
    }

    /// Whether a dumped particle [age, life, size, rotDeg] is the draws of the block at `base` on the lane of `seed`.
    fn game_check(&self, seed: u32, base: i64, p: &[f64; 4]) -> bool {
        let b = self.block_len;
        let i_rot = self.block_len - 2 - if self.init.rotation_3d { 2 } else { 0 };
        if base < 0 || base + b >= GAME_SEQ_MAX as i64 {
            return false;
        }
        let g = &self.streams;
        if two_constants(self.init.start_size.as_ref()) && self.size_ol.is_none() && (mmc(self.init.start_size.as_ref(), 0.0, g.draw(seed, base + 2)) - p[2]).abs() > 1e-4 * p[2].abs().max(1.0) {
            return false;
        }
        if two_constants(self.init.start_lifetime.as_ref()) && (mmc(self.init.start_lifetime.as_ref(), 0.0, g.draw(seed, base + 1)) - p[1]).abs() > 2e-4 * p[1].max(1.0) {
            return false;
        }
        if self.rot_check_ok() {
            let rs = g.raw(seed, base).unwrap_or(u32::MAX);
            let w = self.rot_ol.as_ref().map_or(0.0, |r| mmc(r.c.as_ref(), 0.0, game_hash(rs, GAME_HASH_ROTATION, 0)));
            let r = ((mmc(self.init.start_rotation.as_ref(), 0.0, g.draw(seed, base + i_rot)) + w * p[0]) * 180.0) / std::f64::consts::PI;
            if (((((r - p[3]) % 360.0) + 540.0) % 360.0) - 180.0).abs() > 0.02 {
                return false;
            }
        }
        true
    }

    fn birth_of_index(&mut self, i: usize) -> f64 {
        if self.cap_binds {
            self.ensure_schedule(((i + 16) as f64 / self.rate_const) * 4.0 + 60.0);
            let s = self.schedule.as_ref().unwrap();
            return if i < s.birth.len() { s.birth[i] } else { f64::NAN };
        }
        (i + 1) as f64 / self.rate_const
    }

    /// The emission born closest to t − age.
    fn index_at(&mut self, t: f64, age: f64) -> i64 {
        if self.cap_binds {
            self.ensure_schedule(t + 60.0);
            let s = self.schedule.as_ref().unwrap();
            let mut best = -1;
            let mut bd = f64::INFINITY;
            for (i, &b) in s.birth.iter().enumerate() {
                let d = (b - (t - age)).abs();
                if d < bd {
                    bd = d;
                    best = i as i64;
                }
            }
            return best;
        }
        ((t - age) * self.rate_const + 0.5).floor() as i64 - 1
    }

    /// Anchors the game sequence on dumped particles [age, life, size, rotDeg] (youngest first) at the system time `tau`:
    /// the emission whose draws give a particle's start size / lifetime / rotation is its stream position, so its birth
    /// + age is the true system time (tau_shift). The other references must then be the emissions of their ages, except
    /// that the stream may have advanced less than the grid behind a young one (a frame hitch batches several emissions on
    /// one block's lanes; a tie of maxParticles = rate·lifetime can reject one emission by float rounding): `jumps`.
    /// `win`: how many emissions from the expected one are searched. Returns the anchoring emission.
    pub fn game_anchor(&mut self, parts: &[[f64; 4]], tau: f64, win: i64) -> Option<i64> {
        let g = self.game.as_ref()?;
        if parts.is_empty() || !self.game_checkable() {
            return None;
        }
        let seed = g.seed;
        let (pn, draws_end) = (g.plan.n as i64, g.plan.draws_end);
        let b = self.block_len;
        let base_of = |i: i64| draws_end + (i - pn) * b;
        let expected = pn.max((tau * self.rate_const).floor() as i64 - 1);
        const MAX_JUMP: i64 = 8;
        for r0 in 0..parts.len().min(4) {
            let p0 = parts[r0];
            for d in 0..=win {
                for sgn in if d == 0 { &[1i64][..] } else { &[1, -1][..] } {
                    let i = expected + sgn * d;
                    if i < pn || !self.game_check(seed, base_of(i), &p0) {
                        continue;
                    }
                    let t = self.birth_of_index(i as usize) + p0[0];
                    if !t.is_finite() {
                        continue;
                    }
                    // walk the older ones
                    let (mut off, mut last_i, mut tested, mut matched) = (0i64, i, 0usize, 0usize);
                    let mut jumps = Vec::new();
                    for pj in &parts[r0 + 1..] {
                        let ij = self.index_at(t, pj[0]);
                        if ij < pn {
                            continue;
                        }
                        tested += 1;
                        let mut o = off;
                        while o <= off + MAX_JUMP && !self.game_check(seed, base_of(ij + o), pj) {
                            o += 1;
                        }
                        if o <= off + MAX_JUMP {
                            matched += 1;
                            if o != off {
                                jumps.push(((last_i + ij) >> 1, o - off));
                                off = o;
                            }
                            last_i = ij;
                        }
                    }
                    if (matched as f64) < (0.7 * tested as f64).ceil() {
                        continue;
                    }
                    self.game.as_mut().unwrap().jumps = (!jumps.is_empty()).then_some(jumps);
                    self.tau_shift = t - tau;
                    self.clear_cache();
                    return Some(i);
                }
            }
        }
        None
    }

    /// game_anchor for a rate over 30/s, on the run's frames. One batch per frame: an emission lies on the rate's grid and
    /// belongs to the frame whose age interval holds it (`ages[j]` = the age of the end of the j-th frame back, ascending).
    /// A batch of n takes lanes q % 4 of ceil(n / 4) blocks (AddNewParticles starts a batch at lane 0; StartModules gives
    /// particle q the time (q + left)/cont, so q = 0 is the batch's YOUNGEST); going older the stream falls by that many
    /// blocks per non-empty frame. Younger than `proof_age` the frames carry their recorded Time.deltaTime and the model
    /// is exact: EVERY reference there must be at its predicted lane and block, at least ANCHOR_MIN_PROOF in all. Older
    /// frames only have the song step: a reference there may need a block correction. The grid's phase against the
    /// frames is swept ±150 us, the plateau's middle kept.
    pub fn game_anchor_frames(&mut self, parts: &[[f64; 4]], tau: f64, win: i64, ages: &[f64], proof_age: f64) -> Option<i64> {
        let g = self.game.as_ref()?;
        if parts.is_empty() || !self.game_checkable() || ages.is_empty() {
            return None;
        }
        let r = self.rate_const;
        let (gseed, pn, draws_end) = (g.seed, g.plan.n as i64, g.plan.draws_end);
        let a0 = parts[0][0];
        let seed_of = |lane: u8| gseed.wrapping_add(367 * lane as u32);
        let bl = self.block_len;
        let base_of = |b: i64| draws_end + (b - pn) * bl;
        // where the youngest reference can be, per lane
        let expected = pn.max((tau * r).floor() as i64 - 1);
        let mut cands: [Vec<i64>; 4] = Default::default();
        for lane in 0..4u8 {
            let seed = seed_of(lane);
            for d in 0..=win {
                for sgn in if d == 0 { &[1i64][..] } else { &[1, -1][..] } {
                    let b = expected + sgn * d;
                    if b >= pn && self.game_check(seed, base_of(b), &parts[0]) {
                        cands[lane as usize].push(b);
                    }
                }
            }
        }
        // the emissions alive, youngest first: rel = the grid distance from the youngest reference (older positive)
        let rel_min = -((a0 + PHASE_MAX) * r).floor() as i64;
        let rel_max = ((self.life_max - a0) * r).ceil() as i64 + 1;
        let count = (rel_max - rel_min + 1).max(0) as usize;
        let refx = (-rel_min) as usize;
        let mut block_at = vec![0i32; count];
        let mut lane_at = vec![0u8; count];
        let rel_of = |p: &[f64; 4]| ((p[0] - a0) * r + 0.5).floor() as i64 - rel_min;
        let lay_out = |phase: f64, block_at: &mut [i32], lane_at: &mut [u8]| {
            let mut top: i32 = 0;
            let mut f = 0usize;
            let age_of = |x: usize| a0 + phase + (x as i64 + rel_min) as f64 / r;
            let mut rr = 0usize;
            while rr < count && age_of(rr) < 0.0 {
                block_at[rr] = 0;
                lane_at[rr] = 0;
                rr += 1;
            }
            while rr < count {
                while f + 1 < ages.len() && ages[f + 1] <= age_of(rr) {
                    f += 1;
                }
                let mut n = 1;
                while rr + n < count && (f + 1 >= ages.len() || age_of(rr + n) < ages[f + 1]) {
                    n += 1;
                }
                let blocks = ((n + 3) >> 2) as i32;
                for q in 0..n {
                    block_at[rr + q] = top - (blocks - 1) + (q >> 2) as i32;
                    lane_at[rr + q] = (q & 3) as u8;
                }
                top -= blocks;
                rr += n;
            }
        };
        if refx >= count {
            return None;
        }
        // every phase that keeps all the references inside the recorded span on their places, the most older ones too
        let mut sweep: Vec<(i64, i64, i64)> = Vec::new();
        let mut ph = -PHASE_MAX_US;
        while ph <= PHASE_MAX_US {
            lay_out(ph as f64 * 1e-6, &mut block_at, &mut lane_at);
            let (mut bi, mut bo) = (-1i64, -1i64);
            for &i in &cands[lane_at[refx] as usize] {
                let mut proven = if a0 < proof_age { 1 } else { 0 };
                let mut bad = proven == 0;
                let mut older = 0;
                for pj in &parts[1..] {
                    if bad {
                        break;
                    }
                    let x = rel_of(pj);
                    if x < 0 || x as usize >= count {
                        continue;
                    }
                    let x = x as usize;
                    let hit = self.game_check(seed_of(lane_at[x]), base_of(i + (block_at[x] - block_at[refx]) as i64), pj);
                    if pj[0] < proof_age {
                        proven += 1;
                        bad = !hit;
                    } else if hit {
                        older += 1;
                    }
                }
                if !bad && proven >= ANCHOR_MIN_PROOF && older > bo {
                    bi = i;
                    bo = older;
                }
            }
            sweep.push((ph, bi, bo));
            ph += PHASE_STEP_US;
        }
        let best_older = sweep.iter().map(|e| e.2).max().unwrap_or(-1);
        if best_older < 0 {
            return None;
        }
        // the longest run of neighbouring phases with that score: its middle
        let (mut best_i, mut from, mut to) = (-1i64, 0i64, -1i64);
        let mut a = 0;
        while a < sweep.len() {
            if sweep[a].2 != best_older {
                a += 1;
                continue;
            }
            let mut b = a;
            while b + 1 < sweep.len() && sweep[b + 1].2 == best_older && sweep[b + 1].1 == sweep[a].1 {
                b += 1;
            }
            if (b - a) as f64 > (to - from) as f64 / PHASE_STEP_US as f64 {
                best_i = sweep[a].1;
                from = sweep[a].0;
                to = sweep[b].0;
            }
            a = b + 1;
        }
        let phase = ((from + to) as f64 / 2.0) * 1e-6;
        lay_out(phase, &mut block_at, &mut lane_at);
        // older than the recorded span a frame only has its song step: a reference may need a block correction from there
        let i = best_i;
        let mut fix = 0i64;
        let mut fixes: Vec<(usize, i64)> = Vec::new();
        for pj in parts {
            let x = rel_of(pj);
            if x < 0 || x as usize >= count {
                continue;
            }
            let x = x as usize;
            let seed = seed_of(lane_at[x]);
            let b = i + (block_at[x] - block_at[refx]) as i64 + fix;
            if self.game_check(seed, base_of(b), pj) {
                continue;
            }
            for o in 1..=8 {
                let hit = if self.game_check(seed, base_of(b + o), pj) {
                    o
                } else if self.game_check(seed, base_of(b - o), pj) {
                    -o
                } else {
                    0
                };
                if hit != 0 {
                    fix += hit;
                    fixes.push((x, fix));
                    break;
                }
            }
        }
        // labels: k = i − rel on the rate's grid, like game_anchor's emissions
        let mut off = vec![0i32; count];
        let mut lane = vec![0u8; count];
        let (mut fq, mut cur) = (0usize, 0i64);
        for x in 0..count {
            while fq < fixes.len() && fixes[fq].0 <= x {
                cur = fixes[fq].1;
                fq += 1;
            }
            let q = count - 1 - x; // k0 = i - rel_max
            off[q] = (block_at[x] - block_at[refx]) as i32 + cur as i32 + (x as i64 + rel_min) as i32;
            lane[q] = lane_at[x];
        }
        let gm = self.game.as_mut().unwrap();
        gm.table = Some(FrameTable { k0: i - rel_max, off, lane });
        gm.jumps = None;
        self.tau_shift = (i + 1) as f64 / r + a0 - tau;
        self.clear_cache();
        Some(i)
    }

    /// Comparison-only (bsr-shot's pcref renders of Vivify prefabs): the game's random sequence from a freeze dump (`seed`
    /// the dumped randomSeed, `tau` this system's time at the dump). A listed particle's InitialModule block is the one
    /// whose first draw is its Particle.randomSeed, or without it the one whose draws give its start lifetime, size and
    /// rotation ([`Sim::dump_check`]: the youngest searched over every block, each older one from the younger one's
    /// offset on, the youngest's candidate whose chain finds the most kept); its emission is the rate grid's at its age.
    /// game_loc's table of (block - emission, lane) then spans the found ones (an emission between two takes the younger
    /// one's: the stream only falls behind the grid going older), and the youngest's age phases the grid (`tau_shift`).
    /// Rate emission of at most 30/s only, without bursts, a gate, a binding cap, a procedural prewarm or a parent.
    /// Returns a summary, or why the draws stay hashed (then nothing is kept).
    pub fn anchor_dump(&mut self, seed: u32, tau: f64, parts: &[DumpParticle]) -> Result<String, String> {
        let r = self.rate_const;
        if !(r > 0.0 && r <= 30.0) {
            return Err(format!("rate {r}/s: not one emission per frame"));
        }
        if !self.bursts.is_empty() || self.gate.is_some() || self.sub.is_some() || self.cap_binds || (self.prewarm && self.procedural_prewarm()) {
            return Err("bursts, a gate, a parent, a binding cap or a procedural prewarm: not modelled".into());
        }
        let mut ps: Vec<DumpParticle> = parts.iter().copied().filter(|p| p.age.is_finite()).collect();
        ps.sort_by(|x, y| x.age.total_cmp(&y.age));
        if ps.is_empty() {
            return Err("no listed particles".into());
        }
        if !ps.iter().any(|p| p.rs.is_some() || self.dump_checkable(p)) {
            return Err("the dump shows none of the draws (no randomSeed, constant lifetime / size / rotation)".into());
        }
        self.game = Some(Game { seed, init_offset: 0, plan: Plan::default(), jumps: None, table: None });
        self.tau_shift = 0.0;
        let b = self.block_len;
        let max_blk = (((tau - self.start_delay) * r).ceil() as i64 + 256).clamp(0, GAME_SEQ_MAX as i64 / b - 1);
        // the blocks by their first draw (Particle.randomSeed), every lane
        let mut by_rs: std::collections::HashMap<u32, (u8, i64)> = std::collections::HashMap::new();
        if ps.iter().any(|p| p.rs.is_some()) {
            for lane in 0..4u8 {
                let ls = seed.wrapping_add(367 * lane as u32);
                for blk in 0..=max_blk {
                    if let Some(v) = self.streams.raw(ls, blk * b) {
                        by_rs.entry(v).or_insert((lane, blk));
                    }
                }
            }
        }
        // the youngest found's candidates when it shows only draws: each chain tried, the one finding the most kept
        let k_of = |age: f64| ((tau - self.start_delay - age) * r).round() as i64 - 1;
        let firsts: Vec<Option<i64>> = match ps.iter().position(|p| k_of(p.age) >= 0) {
            Some(j) if ps[j].rs.is_none() => {
                let k = k_of(ps[j].age);
                let c: Vec<Option<i64>> = (0..=max_blk).filter(|&blk| self.dump_check(k, 0, blk, &ps[j]).is_some()).map(Some).collect();
                if c.is_empty() {
                    vec![None]
                } else {
                    c
                }
            }
            _ => vec![None],
        };
        let mut best: Option<(Vec<(i64, u8, i64, f64)>, usize, usize)> = None;
        for first in firsts {
            let (found, by_seed, lost) = self.dump_chain(tau, &ps, &by_rs, max_blk, first);
            if best.as_ref().is_none_or(|bb| found.len() > bb.0.len()) {
                best = Some((found, by_seed, lost));
            }
        }
        let (mut found, by_seed, lost) = best.unwrap_or_default();
        if found.is_empty() {
            self.game = None;
            self.clear_cache();
            return Err(format!("no listed particle's block found ({} listed)", ps.len()));
        }
        // the youngest found's grid phase: its birth on the game's clock
        let (ky, ay) = found.iter().min_by(|x, y| x.3.total_cmp(&y.3)).map(|f| (f.0, f.3)).unwrap();
        let shift = self.start_delay + (ky + 1) as f64 / r + ay - tau;
        let resid = found.iter().map(|f| ((tau + shift - self.start_delay - f.3) * r - (f.0 + 1) as f64).abs() / r).fold(0.0, f64::max);
        // the found ones must sit on the rate's grid (a random or animated rate emits off it: our births are not the
        // game's), and draws alone must agree on a few (a lifetime of two constants matches by chance now and then)
        if resid > 0.002 || (by_seed == 0 && found.len() < 4) {
            let n = found.len();
            self.game = None;
            self.tau_shift = 0.0;
            self.clear_cache();
            return Err(format!("{n} of {} listed found, ages {:.1} ms off the rate grid: not anchored", ps.len(), resid * 1000.0));
        }
        found.sort_by_key(|f| f.0);
        let (k0, k1) = (found[0].0, found[found.len() - 1].0);
        let n = (k1 - k0 + 1) as usize;
        let at: std::collections::HashMap<i64, (u8, i64)> = found.iter().map(|f| (f.0, (f.1, f.2))).collect();
        let (mut off, mut lane) = (vec![0i32; n], vec![0u8; n]);
        let mut cur = (found[found.len() - 1].2 - k1) as i32;
        for q in (0..n).rev() {
            let k = k0 + q as i64;
            if let Some(&(l, blk)) = at.get(&k) {
                cur = (blk - k) as i32;
                lane[q] = l;
            }
            off[q] = cur;
        }
        let (omin, omax) = (off.iter().min().copied().unwrap_or(0), off.iter().max().copied().unwrap_or(0));
        let lanes = lane.iter().filter(|&&l| l != 0).count();
        let g = self.game.as_mut().unwrap();
        g.table = Some(FrameTable { k0, off, lane });
        self.tau_shift = shift;
        self.clear_cache();
        Ok(format!(
            "game sequence seed {seed}: {} of {} listed found ({by_seed} by randomSeed, {} by draws, {lost} not), emissions {k0}..{k1}, block - emission {omin}..{omax}, {lanes} on lanes 1-3, time shift {shift:+.4} s (grid residual {:.2} ms)",
            found.len(),
            ps.len(),
            found.len() - by_seed,
            resid * 1000.0
        ))
    }

    /// anchor_dump's walk over the listed particles (youngest first): (emission, lane, block, age) of each found, how many
    /// by randomSeed, how many not found. `first`: the youngest's block when it shows only draws.
    fn dump_chain(&mut self, tau: f64, ps: &[DumpParticle], by_rs: &std::collections::HashMap<u32, (u8, i64)>, max_blk: i64, first: Option<i64>) -> (Vec<(i64, u8, i64, f64)>, usize, usize) {
        let r = self.rate_const;
        let (mut found, mut by_seed, mut lost): (Vec<(i64, u8, i64, f64)>, usize, usize) = (Vec::new(), 0, 0);
        let mut off_prev: Option<i64> = None;
        for p in ps {
            let k = ((tau - self.start_delay - p.age) * r).round() as i64 - 1;
            if k < 0 || found.iter().any(|f| f.0 == k) {
                lost += 1;
                continue;
            }
            let hit = match p.rs {
                Some(rs) => by_rs.get(&rs).copied().inspect(|_| by_seed += 1),
                None => {
                    let cands: Vec<i64> = match (off_prev, first) {
                        (None, Some(f)) => vec![f],
                        (None, None) => (0..=max_blk).collect(),
                        (Some(o), _) => (-2..=8).map(|d| k + o + d).filter(|&x| (0..=max_blk).contains(&x)).collect(),
                    };
                    let mut best: Option<(f64, i64)> = None;
                    for blk in cands {
                        if let Some(err) = self.dump_check(k, 0, blk, p) {
                            if best.is_none_or(|bb| err < bb.0) {
                                best = Some((err, blk));
                            }
                        }
                    }
                    best.map(|(_, blk)| (0u8, blk))
                }
            };
            match hit {
                Some((l, blk)) => {
                    off_prev = Some(blk - k);
                    found.push((k, l, blk, p.age));
                }
                None => lost += 1,
            }
        }
        (found, by_seed, lost)
    }

    /// Whether a listed particle's dumped values show any of the stream's draws (a random start lifetime, a random start
    /// size without a random size curve, a random start rotation or rotation rate without the noise's turn).
    fn dump_checkable(&self, p: &DumpParticle) -> bool {
        two_constants(self.init.start_lifetime.as_ref()) || (p.size.is_some() && self.dump_size_random()) || (p.rot3.is_some() && self.dump_rot_random())
    }

    fn dump_size_random(&self) -> bool {
        two_constants(self.init.start_size.as_ref()) && self.size_ol.as_ref().is_none_or(|s| [&s.curve, &s.y, &s.z].iter().all(|c| c.as_ref().is_none_or(|c| c.m != 3)))
    }

    fn dump_rot_random(&self) -> bool {
        let noise_turn = self.noise.as_ref().is_some_and(|n| n.rotation.is_some() && !mmc_is_zero(n.rotation.as_ref()));
        let start = [&self.init.start_rotation, &self.init.start_rotation_x, &self.init.start_rotation_y].iter().any(|c| two_constants(c.as_ref()));
        let rate = self.rot_ol.as_ref().is_some_and(|ro| [&ro.c, &ro.x, &ro.y].iter().any(|c| two_constants(c.as_ref())));
        !noise_turn && (start || rate)
    }

    /// Whether block `blk` on `lane` holds particle `p`'s draws when it is emission `k` (the dump's rounding as the
    /// tolerance): Some(the largest relative error) on a match.
    fn dump_check(&mut self, k: i64, lane: u8, blk: i64, p: &DumpParticle) -> Option<f64> {
        self.game.as_mut()?.table = Some(FrameTable { k0: k, off: vec![(blk - k) as i32], lane: vec![lane] });
        self.clear_cache();
        let ku = k as u64;
        let birth = self.start_delay + (k + 1) as f64 / self.rate_const;
        let life = self.life_of(ku, birth, None);
        let mut err: f64 = 0.0;
        if two_constants(self.init.start_lifetime.as_ref()) {
            let e = (life - p.life).abs() / p.life.abs().max(1.0);
            if e > 2e-4 {
                return None;
            }
            err = err.max(e);
        }
        let lt = self.loop_t(birth);
        let ei = self.init_of(ku, birth, lt);
        let x = if life > 0.0 { (p.age / life).min(1.0) } else { 0.0 };
        if let (Some(s), true) = (p.size, self.dump_size_random()) {
            let ours = self.size_at(&self.entries[ei], x)[0];
            let e = (ours - s).abs();
            if e > 1e-4 + 1e-4 * s.abs() {
                return None;
            }
            err = err.max(e / s.abs().max(1e-3));
        }
        if let (Some(r3), true) = (p.rot3, self.dump_rot_random()) {
            let ours = self.dump_rot_deg(&self.entries[ei], x, life);
            for a in if self.rot_3d { 0..3 } else { 2..3 } {
                let d = (((ours[a] - r3[a]) % 360.0) + 540.0) % 360.0 - 180.0;
                if d.abs() > 0.03 {
                    return None;
                }
                err = err.max(d.abs() / 360.0);
            }
        }
        Some(err)
    }

    /// A particle's rotation at normalized age `x` in degrees (x, y, z), without the noise's turn (dump_check's systems
    /// have none).
    fn dump_rot_deg(&self, e: &Entry, x: f64, life: f64) -> V3 {
        let (mut rot, mut rot_x, mut rot_y) = (e.rot0, e.rot_x, e.rot_y);
        if let Some(ro) = &self.rot_ol {
            let (r, sgn) = (e.r_rot, e.rot_sign);
            rot += sgn * integral_at(ro.c.as_ref(), ro.i.as_ref(), x, r, 1) * life;
            if ro.x.is_some() {
                rot_x += sgn * integral_at(ro.x.as_ref(), ro.ix.as_ref(), x, r, 1) * life;
            }
            if ro.y.is_some() {
                rot_y += sgn * integral_at(ro.y.as_ref(), ro.iy.as_ref(), x, r, 1) * life;
            }
        }
        [rot_x.to_degrees(), rot_y.to_degrees(), rot.to_degrees()]
    }

    /// Whether a burst's game draws apply: a non-looping system whose whole emission is ONE burst (one emission batch).
    pub fn game_burst_eligible(&self) -> bool {
        !self.looping && !(self.rate_const > 0.0) && self.bursts.len() == 1 && self.gate.is_none() && self.sub.is_none()
    }

    /// A fixed-seed burst's game draws: burst particle q takes lane q % 4 (seed + 367·lane), block q >> 2 of both streams
    /// (the burst is the system's first emission, so the shapes are in step).
    pub fn set_game_burst(&mut self, seed: Option<u32>) -> bool {
        let ok = seed.is_some() && self.game_burst_eligible();
        self.burst = if ok { seed } else { None };
        self.clear_cache();
        ok
    }

    /// Burst index q of particle k = BURST_K + q under set_game_burst.
    fn burst_index(&self, k: u64) -> Option<u64> {
        self.burst?;
        let q = k.checked_sub(BURST_K)?;
        (q < self.bursts[0].n).then_some(q)
    }

    /// Loop-normalized emission time of a particle born at system time `birth` (the system time wraps to 0 at the
    /// prewarm's end).
    fn loop_t(&self, birth: f64) -> f64 {
        let t = birth - self.prewarm_span;
        let lt = t - (t / self.duration).floor() * self.duration;
        lt / self.duration
    }

    /// Emission instants of one play segment inside [from, to]: the rate grid start + (k + 1)/rate (ONE accumulator from
    /// the segment start, across loop boundaries) plus every loop's bursts. A non-looping system emits during its first
    /// duration only. k = base + the rate index, bursts above BURST_K. `burst_cap`: at most this many particles of one
    /// burst instant (the cap-resolved schedule passes maxParticles: the cap rejects the rest anyway).
    fn births(&self, seg: Seg, from: f64, to: f64, burst_cap: u64, mut cb: impl FnMut(u64, f64)) {
        if let Some((k0, k1)) = self.rate_grid(seg, from, to) {
            for k in k0..=k1 {
                cb(seg.2 + k as u64, seg.0 + (k + 1) as f64 / self.rate_const);
            }
        }
        self.burst_births(seg, from, to, burst_cap, cb);
    }

    /// [`Sim::births`]' window of one segment: [a, b], None when empty.
    fn birth_window(&self, seg: Seg, from: f64, to: f64) -> Option<(f64, f64)> {
        let s1 = if self.looping { seg.1 } else { seg.1.min(seg.0 + self.duration) };
        let (a, b) = (from.max(seg.0), to.min(s1 - 1e-9));
        (a <= b).then_some((a, b))
    }

    /// The rate grid's indices k0..=k1 (before the segment base) inside [from, to].
    fn rate_grid(&self, seg: Seg, from: f64, to: f64) -> Option<(i64, i64)> {
        let (a, b) = self.birth_window(seg, from, to)?;
        let r = self.rate_const;
        if r <= 0.0 {
            return None;
        }
        let k0 = ((a - seg.0) * r - 1.0 - 1e-7).ceil().max(0.0) as i64;
        let k1 = ((b - seg.0) * r - 1.0 + 1e-7).floor() as i64;
        (k0 <= k1).then_some((k0, k1))
    }

    /// [`Sim::births`]' burst emissions.
    fn burst_births(&self, seg: Seg, from: f64, to: f64, burst_cap: u64, mut cb: impl FnMut(u64, f64)) {
        let s0 = seg.0;
        let Some((a, b)) = self.birth_window(seg, from, to) else { return };
        if !self.bursts.is_empty() {
            let d = self.duration;
            let l0 = (((a - s0) / d).floor() - 1.0).max(0.0) as i64;
            let l1 = if self.looping { ((b - s0) / d).floor() as i64 } else { 0 };
            for l in l0..=l1 {
                for e in &self.bursts {
                    let t = s0 + l as f64 * d + e.t;
                    if t < a || t > b {
                        continue;
                    }
                    let mut taken = 0u64;
                    for q in 0..e.n {
                        if taken >= burst_cap {
                            break;
                        }
                        let k = seg.2 + BURST_K + l as u64 * self.burst_per_loop + e.slot + q;
                        if e.p < 1.0 && rnd(self.seed, k, ch::BURST) >= e.p {
                            continue;
                        }
                        cb(k, t);
                        taken += 1;
                    }
                }
            }
        }
    }

    /// An upper bound of the emissions [`Sim::births`] lists for `seg` over [from, to] (the viewer's limits).
    fn births_bound(&self, seg: Seg, from: f64, to: f64, burst_cap: u64) -> f64 {
        let s0 = seg.0;
        let s1 = if self.looping { seg.1 } else { seg.1.min(s0 + self.duration) };
        let (a, b) = (from.max(s0), to.min(s1));
        if !(b >= a) {
            return 0.0;
        }
        let loops = if self.bursts.is_empty() {
            0.0
        } else if self.looping {
            (b - a) / self.duration + 2.0
        } else {
            1.0
        };
        let per_loop: u64 = self.bursts.iter().map(|e| e.n.min(burst_cap)).sum();
        self.rate_const * (b - a) + 1.0 + loops * per_loop as f64
    }

    /// [`Sim::births_bound`] of the bursts alone.
    fn burst_bound(&self, seg: Seg, from: f64, to: f64, burst_cap: u64) -> f64 {
        self.births_bound(seg, from, to, burst_cap) - self.births_bound(seg, from, to, 0)
    }

    /// Marks the system over a viewer limit (once): it draws nothing from then on.
    fn exceed(&mut self, what: &str, n: f64, limit: f64) {
        if self.over_limit.is_none() {
            self.over_limit = Some(format!("{what}: {n:.0} emissions past the viewer's limit {limit:.0} (rate {}/s, bursts {} per {} s loop, maxParticles {}, lifetime up to {} s)", self.rate_const, self.burst_per_loop, self.duration, self.max_particles, self.life_max));
        }
    }

    /// Every particle alive at system time `tau` (sub-emitter children: alive_sub).
    pub fn alive(&mut self, tau: f64, out: &mut Vec<Alive>) {
        self.alive_until(tau, 0.0, out);
    }

    /// [`Sim::alive`], plus the particles dead for less than `grace` seconds (their `age` past `life`): the trails a
    /// TrailModule with dieWithParticles off keeps.
    pub fn alive_until(&mut self, tau: f64, grace: f64, out: &mut Vec<Alive>) {
        if !self.emits || tau < self.start_delay || self.over_limit.is_some() {
            return;
        }
        if self.cap_binds {
            self.ensure_schedule(tau);
            if self.over_limit.is_some() {
                return;
            }
            let s = self.schedule.as_ref().unwrap();
            // births in [tau − lifeMax − grace, tau]
            let from = tau - self.life_max - grace - 1e-6;
            let lo = s.birth.partition_point(|&b| b < from);
            let first = out.len();
            for i in lo..s.birth.len() {
                if s.birth[i] > tau {
                    break;
                }
                let age = tau - s.birth[i];
                let life = s.life[i] as f64;
                if age < life + grace {
                    out.push(Alive { k: s.k[i], birth: s.birth[i], age, life, parent: None });
                }
            }
            self.drop_killed(out, first);
            return;
        }
        let segs = self.segments();
        let from = tau - self.life_max - grace - 1e-6;
        let n: f64 = segs.iter().map(|&s| self.births_bound(s, from, tau, u64::MAX)).sum();
        if n > WINDOW_LIMIT {
            self.exceed("live window", n, WINDOW_LIMIT);
            return;
        }
        let first = out.len();
        for seg in segs {
            self.births(seg, from, tau, u64::MAX, |k, birth| {
                let life = self.life_of(k, birth, None);
                let age = tau - birth;
                if age < life + grace {
                    out.push(Alive { k, birth, age, life, parent: None });
                }
            });
        }
        self.drop_killed(out, first);
    }

    /// Removes from `out[first..]` the particles a collision has killed by their age (gone at the end of the hit's frame;
    /// `life` stays the start lifetime the curves run over).
    fn drop_killed(&mut self, out: &mut Vec<Alive>, first: usize) {
        if !self.collides() {
            return;
        }
        let mut w = first;
        for r in first..out.len() {
            let a = out[r];
            if a.age < self.kill_age(a.k, a.birth, a.age, a.life) {
                out[w] = a;
                w += 1;
            }
        }
        out.truncate(w);
    }

    /// The age a collision kills particle `k` at, its step table filled up to `age` (in [`Sim::set_collision_frame`]'s
    /// frame); infinite while none has.
    pub fn kill_age(&mut self, k: u64, birth: f64, age: f64, life: f64) -> f64 {
        if !self.collides() {
            return f64::INFINITY;
        }
        let ctx = self.coll_ctx;
        let (ei, ..) = self.path(k, birth, age.clamp(0.0, life.max(0.0)), life, &ctx);
        self.entries[ei].orbit.kill.unwrap_or(f64::INFINITY)
    }

    /// The collisions particle `k` was alive for up to `age`: (age, position and total velocity after the response, in
    /// the state frame).
    pub fn collision_hits(&mut self, k: u64, birth: f64, age: f64, life: f64, out: &mut Vec<(f64, V3, V3)>) {
        if !self.collides() {
            return;
        }
        let ctx = self.coll_ctx;
        let (ei, ..) = self.path(k, birth, age.clamp(0.0, life.max(0.0)), life, &ctx);
        out.extend(self.entries[ei].orbit.hits.iter().filter(|h| h.0 <= age + 1e-9).copied());
    }

    /// Emission segments up to now (playOnAwake from the system start, or the gate).
    fn segments(&self) -> Vec<Seg> {
        if let Some(g) = &self.gate {
            return g.clone();
        }
        if !self.play_on_awake {
            return Vec::new();
        }
        vec![(self.start_delay, f64::INFINITY, 0)]
    }

    fn life_of(&self, k: u64, birth: f64, idx: Option<usize>) -> f64 {
        let loc = if self.burst.is_some() || self.game.is_some() { self.game_loc(k, idx) } else { None };
        let u = loc.map_or(-1.0, |l| self.streams.draw(l.seed, l.life));
        mmc(self.init.start_lifetime.as_ref(), self.loop_t(birth), if u >= 0.0 { u } else { rnd(self.seed, k, ch::LIFE) })
    }

    /// The cap-resolved birth schedule (event simulation with a death heap) up to system time `tau`.
    fn ensure_schedule(&mut self, tau: f64) {
        if self.schedule.is_some() && tau <= self.schedule_until {
            return;
        }
        let until = (tau + 60.0).max(self.schedule_until * 2.0).max(600.0);
        let mut birth: Vec<f64> = Vec::new();
        let mut life: Vec<f32> = Vec::new();
        let mut ks: Vec<u64> = Vec::new();
        // death times
        let mut heap: std::collections::BinaryHeap<std::cmp::Reverse<OrdF64>> = std::collections::BinaryHeap::new();
        // the prewarm's accepted emissions come first: no slot frees until it ends (game_plan)
        let plan = self.game.as_ref().map(|g| g.plan.clone());
        if let Some(p) = &plan {
            for i in 0..p.n {
                let t = self.start_delay + (p.k[i] + 1) as f64 / self.rate_const;
                let lf = self.life_of(p.k[i], t, Some(i));
                heap.push(std::cmp::Reverse(OrdF64(t + lf)));
                birth.push(t);
                life.push(lf as f32);
                ks.push(p.k[i]);
            }
        }
        let cap = self.max_particles as u64;
        for seg in self.segments() {
            let mut inst: Vec<(f64, u64)> = Vec::new();
            let from = match &plan {
                Some(p) => self.start_delay + p.k_end as f64 / self.rate_const,
                None => seg.0,
            };
            let n = self.burst_bound(seg, from, until, cap);
            if n > SCHEDULE_LIMIT {
                self.exceed("emission schedule", n, SCHEDULE_LIMIT);
                self.schedule = Some(Schedule { birth: Vec::new(), life: Vec::new(), k: Vec::new() });
                self.schedule_until = f64::INFINITY;
                return;
            }
            self.burst_births(seg, from, until, cap, |k, t| {
                if plan.as_ref().is_none_or(|p| k >= p.k_end) {
                    inst.push((t, k));
                }
            });
            inst.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            // the rate grid merged in by (time, k), walked lazily: while the cap is full every emission before the
            // earliest death is rejected (rejections draw nothing), so the walk jumps there
            let r = self.rate_const;
            let (mut rk, rk1) = self.rate_grid(seg, from, until).unwrap_or((0, -1));
            let mut bi = 0;
            loop {
                let rate = (rk <= rk1).then(|| (seg.0 + (rk + 1) as f64 / r, seg.2 + rk as u64));
                let (t, k, from_rate) = match (rate, inst.get(bi)) {
                    (Some(a), Some(&b)) if a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).is_le() => (a.0, a.1, true),
                    (_, Some(&b)) => (b.0, b.1, false),
                    (Some(a), None) => (a.0, a.1, true),
                    (None, None) => break,
                };
                if from_rate {
                    rk += 1;
                } else {
                    bi += 1;
                }
                if from_rate && plan.as_ref().is_some_and(|p| k < p.k_end) {
                    continue;
                }
                // a particle dying at this instant frees its slot first
                while heap.peek().is_some_and(|d| d.0 .0 <= t + 1e-9) {
                    heap.pop();
                }
                if heap.len() >= self.max_particles {
                    let Some(d) = heap.peek().map(|d| d.0 .0) else { break };
                    if d > until {
                        break;
                    }
                    rk = rk.max(((d - 1e-9 - seg.0) * r - 2.0).floor() as i64);
                    while inst.get(bi).is_some_and(|b| b.0 + 1e-9 < d) {
                        bi += 1;
                    }
                    continue;
                }
                let lf = self.life_of(k, t, Some(birth.len()));
                heap.push(std::cmp::Reverse(OrdF64(t + lf)));
                birth.push(t);
                life.push(lf as f32);
                ks.push(k);
                if birth.len() as f64 > SCHEDULE_LIMIT {
                    self.exceed("emission schedule", birth.len() as f64, SCHEDULE_LIMIT);
                    self.schedule = Some(Schedule { birth: Vec::new(), life: Vec::new(), k: Vec::new() });
                    self.schedule_until = f64::INFINITY;
                    return;
                }
            }
        }
        self.schedule = Some(Schedule { birth, life, k: ks });
        self.schedule_until = until;
    }

    /// ParticleSystemContinuousEventEffect: Play() restarts a stopped system's emission, Stop(StopEmitting) ends it; live
    /// particles finish their lives. `events` = [(systemTime, play)] sorted; before the first one the system plays from
    /// its start (playOnAwake).
    pub fn set_gate(&mut self, events: &[(f64, bool)]) {
        let mut segs = Vec::new();
        let mut playing = self.play_on_awake;
        let mut start = self.start_delay;
        let mut k_base = 0u64;
        const K_STRIDE: u64 = 1 << 24;
        for &(t, play) in events {
            if play && !playing {
                playing = true;
                start = t;
            } else if !play && playing {
                playing = false;
                if t > start {
                    segs.push((start, t, k_base));
                    k_base += K_STRIDE;
                }
            }
        }
        if playing {
            segs.push((start, f64::INFINITY, k_base));
        }
        self.gate = Some(segs);
        self.schedule = None;
        self.schedule_until = -1.0;
        self.clear_cache();
    }

    /// Makes this a sub-emitter child (the parent's SubModule entry).
    pub fn attach_to_parent(&mut self, entry: &Value) {
        self.sub = Some(SubLink { kind: entry["type"].as_i64().unwrap_or(0), prob: entry["emitProbability"].as_f64().unwrap_or(1.0) });
    }

    /// A sub-emitter child's live particles at the parent's system time `tau`, from the parent's births (`parent_born`:
    /// (k, birth, life, death age) of every parent particle born in [tau − parent lifeMax − own lifeMax, tau]). A child
    /// whose EmissionModule is disabled still gets exactly one particle at each parent's birth. Collision children:
    /// [`Sim::alive_collision`]; trigger / manual sub-emitters have no event source; a child whose module is enabled with
    /// nothing to emit stays empty.
    pub fn alive_sub(&self, tau: f64, parent_born: &[(u64, f64, f64, f64)], out: &mut Vec<Alive>) {
        let Some(sp) = &self.sub else { return };
        if sp.kind == 2 && self.death_subs {
            self.alive_death(tau, parent_born, out);
            return;
        }
        if sp.kind != 0 || (!self.emits && !self.emission_disabled) {
            return;
        }
        let life_max = self.life_max;
        for &(pk, p_birth, p_life, p_death) in parent_born {
            if sp.prob < 1.0 && rnd(self.seed, pk, ch::SUB) >= sp.prob {
                continue;
            }
            if self.emission_disabled {
                let k = pk * 4096;
                let life = self.life_of(k, 0.0, None);
                let age = tau - p_birth;
                if age < life {
                    out.push(Alive { k, birth: p_birth, age, life, parent: Some((pk, p_birth, p_life)) });
                }
                continue;
            }
            // the child emits while its parent lives (until a collision kills it), its clock starting at the parent's birth
            let seg = (p_birth, p_birth + p_death, pk * 4096);
            if self.births_bound(seg, tau - life_max - 1e-6, tau, u64::MAX) > WINDOW_LIMIT {
                continue;
            }
            self.births(seg, tau - life_max - 1e-6, tau, u64::MAX, |k, birth| {
                let life = self.life_of(k, birth - p_birth, None);
                let age = tau - birth;
                if age < life {
                    out.push(Alive { k, birth, age, life, parent: Some((pk, p_birth, p_life)) });
                }
            });
        }
    }

    /// A Death sub-emitter child: when a parent particle dies the child emits its bursts once (a triggered sub-emitter
    /// emits its bursts, not its rate) at the parent's last position, born at the parent's death (in the parent's clock).
    pub fn alive_death(&self, tau: f64, parent_born: &[(u64, f64, f64, f64)], out: &mut Vec<Alive>) {
        let per_death: u64 = if self.emission_disabled { 1 } else { self.bursts.iter().map(|e| e.n).sum() };
        if self.sub.is_none() || per_death == 0 || per_death as f64 * parent_born.len() as f64 > WINDOW_LIMIT {
            return;
        }
        for &(pk, p_birth, p_life, p_death) in parent_born {
            self.emit_triggered(tau, pk, p_birth, p_life, p_birth + p_death, pk * 4096, out);
        }
    }

    /// A Collision sub-emitter child: every collision of a parent particle emits the child's bursts once, where the
    /// parent was after the collision's response. `hits` = (parent k, birth, life, the hit's age) in the parent's
    /// emission order; a parent's n-th hit takes indices from pk * 4096 + 256 n.
    pub fn alive_collision(&self, tau: f64, hits: &[(u64, f64, f64, f64)], out: &mut Vec<Alive>) {
        let per_hit: u64 = if self.emission_disabled { 1 } else { self.bursts.iter().map(|e| e.n).sum() };
        if self.sub_kind() != Some(1) || per_hit == 0 || per_hit as f64 * hits.len() as f64 > WINDOW_LIMIT {
            return;
        }
        let mut n = 0u64;
        for (i, &(pk, p_birth, p_life, age)) in hits.iter().enumerate() {
            n = if i > 0 && hits[i - 1].0 == pk && hits[i - 1].1 == p_birth { n + 1 } else { 0 };
            if n < 16 {
                self.emit_triggered(tau, pk, p_birth, p_life, p_birth + age, pk * 4096 + 256 * n, out);
            }
        }
    }

    /// A triggered sub-emitter's particles of one parent event at system time `at` (death, collision): every burst's
    /// count (one particle with the EmissionModule off), indices from `k0`.
    #[allow(clippy::too_many_arguments)]
    fn emit_triggered(&self, tau: f64, pk: u64, p_birth: f64, p_life: f64, at: f64, k0: u64, out: &mut Vec<Alive>) {
        let Some(sp) = &self.sub else { return };
        if at > tau || tau - at >= self.life_max + 1e-6 {
            return;
        }
        if sp.prob < 1.0 && rnd(self.seed, pk, ch::SUB) >= sp.prob {
            return;
        }
        let mut q = 0u64;
        let emit = |k: u64, out: &mut Vec<Alive>| {
            let life = self.life_of(k, 0.0, None);
            let age = tau - at;
            if age < life {
                out.push(Alive { k, birth: at, age, life, parent: Some((pk, p_birth, p_life)) });
            }
        };
        if self.emission_disabled {
            emit(k0, out);
            return;
        }
        for e in &self.bursts {
            for _ in 0..e.n {
                let k = k0 + q;
                q += 1;
                if e.p < 1.0 && rnd(self.seed, k, ch::BURST) >= e.p {
                    continue;
                }
                emit(k, out);
            }
        }
    }

    /// (k, birth, life, death age) of every particle born in [from, to] (live or not): sub-emitter parents. The death age
    /// is the life, or earlier when a collision killed the particle before `to`.
    pub fn born_since(&mut self, from: f64, to: f64, out: &mut Vec<(u64, f64, f64, f64)>) {
        let first = out.len();
        if self.cap_binds {
            self.ensure_schedule(to);
            let s = self.schedule.as_ref().unwrap();
            for i in 0..s.birth.len() {
                if s.birth[i] > to {
                    break;
                }
                if s.birth[i] >= from {
                    out.push((s.k[i], s.birth[i], s.life[i] as f64, s.life[i] as f64));
                }
            }
        } else {
            let segs = self.segments();
            let n: f64 = segs.iter().map(|&s| self.births_bound(s, from, to, u64::MAX)).sum();
            if n > WINDOW_LIMIT {
                self.exceed("sub-emitter parent window", n, WINDOW_LIMIT);
                return;
            }
            for seg in segs {
                self.births(seg, from, to, u64::MAX, |k, birth| {
                    let life = self.life_of(k, birth, None);
                    out.push((k, birth, life, life))
                });
            }
        }
        if self.collides() {
            for i in first..out.len() {
                let (k, birth, life, _) = out[i];
                out[i].3 = life.min(self.kill_age(k, birth, (to - birth).min(life), life));
            }
        }
    }

    /// Particle state at `age` (the caller applies the system transform).
    pub fn state(&mut self, k: u64, birth: f64, age: f64, life: f64, ctx: &Ctx) -> State {
        let seed = self.seed;
        let x = if life > 0.0 { (age / life).min(1.0) } else { 0.0 };
        let (ei, _, pos, vel, [nrx, nry, nrz]) = self.path(k, birth, age, life, ctx);
        let mut out = State { frame: -1, pos, vel, ..Default::default() };
        let e: &Entry = &self.entries[ei];
        out.dir = e.dir;
        self.finish_state(e, k, seed, x, life, age, nrx, nry, nrz, &mut out);
        out
    }

    /// The `pos` of [`Sim::state`] alone, bit for bit (a trail's earlier points).
    pub fn pos_at(&mut self, k: u64, birth: f64, age: f64, life: f64, ctx: &Ctx) -> V3 {
        self.path(k, birth, age, life, ctx).2
    }

    /// The particle's entry, loop time, position and velocity at `age`, and the noise's turn (radians, x / y / z).
    fn path(&mut self, k: u64, birth: f64, age: f64, life: f64, ctx: &Ctx) -> (usize, f64, V3, V3, [f64; 3]) {
        let lt = self.loop_t(birth);
        let ei = self.init_of(k, birth, lt);
        // the noise prefix table, grown on demand (init_of renews the entry for a new birth of the index)
        let mut nt = std::mem::take(&mut self.entries[ei].noise);
        // with the noise in the stepped path its table holds only the turn (a rotation amount)
        let in_path = self.noise_in_path();
        let noise = (self.noise.is_some() && !(in_path && self.noise.as_ref().is_some_and(|n| n.rotation.is_none() || mmc_is_zero(n.rotation.as_ref())))).then(|| self.noise_at(birth, &self.entries[ei], &mut nt, lt, age, life, ctx));
        let noise = if in_path { noise.map(|nz| [0.0, 0.0, 0.0, nz[3], nz[4], nz[5]]) } else { noise };
        // orbital / radial velocity, the force fields' velocity and the collisions' responses: the stepped path's offset
        // from the linear one and the added velocity, integrated per step (a collision's segment includes the noise's
        // drift: the table reads it)
        let orbit = if (self.orbital_on && self.orbital.is_some()) || self.has_fields() || self.collides() {
            let mut t = std::mem::take(&mut self.entries[ei].orbit);
            let off = self.orbit_at(k, &self.entries[ei], &mut t, self.noise.is_some().then_some(&mut nt), lt, age, life, ctx);
            self.entries[ei].orbit = t;
            Some(off)
        } else {
            None
        };
        self.entries[ei].noise = nt;
        let e: &Entry = &self.entries[ei];
        let (mut pos, mut vel) = ([0.0; 3], [0.0; 3]);
        self.motion(e, lt, age, life, ctx, &mut pos, &mut vel);
        // an Animator-driven force, integrated over the controlling clock from the particle's birth (the system clock's
        // zero, the prewarm's end, is at force_origin)
        if let Some(fp) = &self.force_profile {
            let (mut d, mut v) = fp.effect(birth - self.prewarm_span + self.force_origin, age);
            if self.force.as_ref().is_some_and(|f| f.world) {
                let q = quat_conj(&ctx.sys_rot);
                quat_rotate(&q, &mut d);
                quat_rotate(&q, &mut v);
            }
            for c in 0..3 {
                pos[c] += d[c];
                vel[c] += v[c];
            }
        }
        let mut turn = [0.0; 3];
        if let Some(nz) = noise {
            pos[0] += nz[0];
            pos[1] += nz[1];
            pos[2] += nz[2];
            turn = [nz[3], nz[4], nz[5]];
        }
        if let Some(o) = orbit {
            for a in 0..3 {
                pos[a] += o[a];
                // the stored velocity holds the fields' part
                vel[a] += o[3 + a];
            }
        }
        (ei, lt, pos, vel, turn)
    }

    /// [`Sim::state`] past the path: size, rotation (with the noise's turn), color, texture-sheet frame.
    #[allow(clippy::too_many_arguments)]
    fn finish_state(&self, e: &Entry, k: u64, seed: u32, x: f64, life: f64, age: f64, nrx: f64, nry: f64, nrz: f64, out: &mut State) {
        out.size = e.size;
        if let Some(s) = &self.size_ol {
            let rs = rnd(seed, k, ch::SIZE_OL);
            if s.separate {
                out.size[0] *= mmc(s.curve.as_ref(), x, rs);
                out.size[1] *= mmc(s.y.as_ref(), x, rnd(seed, k, ch::SIZE_OL_Y));
                out.size[2] *= mmc(s.z.as_ref(), x, rnd(seed, k, ch::SIZE_OL_Z));
            } else {
                let f = mmc(s.curve.as_ref(), x, rs);
                out.size = [out.size[0] * f, out.size[1] * f, out.size[2] * f];
            }
        }
        // rotation (radians): start + rotation over lifetime + the noise turn
        let mut rot = e.rot0 + nrz;
        let mut rot_x = e.rot_x + nrx;
        let mut rot_y = e.rot_y + nry;
        if let Some(ro) = &self.rot_ol {
            // one random per particle for all three axes (the game's dumps: angularVelocity3D x = y = z)
            let (r, sgn) = (e.r_rot, e.rot_sign);
            rot += sgn * integral_at(ro.c.as_ref(), ro.i.as_ref(), x, r, 1) * life;
            if ro.x.is_some() {
                rot_x += sgn * integral_at(ro.x.as_ref(), ro.ix.as_ref(), x, r, 1) * life;
            }
            if ro.y.is_some() {
                rot_y += sgn * integral_at(ro.y.as_ref(), ro.iy.as_ref(), x, r, 1) * life;
            }
        }
        out.rot = rot;
        if self.rot_3d {
            out.rot3 = [rot_x, rot_y, rot];
            out.has_3d = true;
        }
        // ColorModule::Update multiplies the gradient's bytes in (shade); read for a Blend gradient only, the other modes
        // take the float value as bytes
        out.start8 = e.col;
        out.ol = self.col_ol.as_ref().map(|_| match &self.col_ol8 {
            Some(o) => o.eval(x),
            None => mmg(self.col_ol.as_ref(), x, rnd(seed, k, ch::COL)).map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as i32),
        });
        out.color8 = self.shade(e.col, out.ol);
        out.color = out.color8.map(|b| b as f64 / 255.0);
        (out.frame, out.frame_blend) = if self.uv.is_some() { self.frame_of(e, age, x) } else { (-1, 0.0) };
    }

    /// The particle's size at normalized age `x` (the collisions' radius). finish_state keeps its own inline copy:
    /// routing the drawn size through this function changes the records by bits.
    fn size_at(&self, e: &Entry, x: f64) -> V3 {
        let (seed, k) = (self.seed, e.k);
        let mut size = e.size;
        if let Some(s) = &self.size_ol {
            let rs = rnd(seed, k, ch::SIZE_OL);
            if s.separate {
                size[0] *= mmc(s.curve.as_ref(), x, rs);
                size[1] *= mmc(s.y.as_ref(), x, rnd(seed, k, ch::SIZE_OL_Y));
                size[2] *= mmc(s.z.as_ref(), x, rnd(seed, k, ch::SIZE_OL_Z));
            } else {
                let f = mmc(s.curve.as_ref(), x, rs);
                size = [size[0] * f, size[1] * f, size[2] * f];
            }
        }
        size
    }

    /// The drawn color: the start color (or the driven override) times the color over lifetime's bytes:
    /// v = a·b + 128, (v + (v >> 8)) >> 8.
    pub fn shade(&self, start: [u8; 4], ol: Option<[i32; 4]>) -> [u8; 4] {
        let c = self.driven.unwrap_or(start);
        match ol {
            Some(gc) => [0, 1, 2, 3].map(|i| {
                let v = c[i] as i32 * gc[i] + 128;
                ((v + (v >> 8)) >> 8) as u8
            }),
            None => c,
        }
    }

    /// What decides a frame's particles besides the tag and the clock (the game-sequence anchoring, the burst seed): two
    /// systems of one tag with equal keys simulate the same particles.
    pub fn twin_key(&self) -> (u32, i64, u64, String, Option<u32>, bool, bool) {
        let g = self.game.as_ref();
        (
            g.map_or(0, |g| g.seed),
            g.map_or(0, |g| g.init_offset),
            self.tau_shift.to_bits(),
            g.map_or(String::new(), |g| format!("{:?} {:?}", g.jumps, g.table.as_ref().map(|t| (t.k0, &t.off, &t.lane)))),
            self.burst,
            self.game.is_some(),
            self.fast_anchored,
        )
    }

    fn clear_cache(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// The orbital / radial velocity's displacement of particle `k` at `age` from its linear path (system frame). The
    /// game integrates it per frame (the position about the orbital center turned by the Euler angles angular velocity x
    /// the step ([`orbit_turn`]), pushed out by the radial velocity along the turned offset); here on a fixed step
    /// ([`orbit_step`]), cached per particle (grown as it ages; a seek back reads the prefix). The curves are evaluated at
    /// the step's normalized age with one draw per particle. With force fields the table also steps the velocity they
    /// add, in the game's module order: the fields' gravity at the step's start position into the velocity, the orbit's
    /// turn of that position, then the move by the velocity (x the speed modifier). With collisions every step's segment
    /// (the noise's drift `nt` included) is tested ([`Sim::collide_step`]); a hit moves the step's end and changes the
    /// added velocity, a kill ends the table there. Returns [offset, the fields' velocity].
    #[allow(clippy::too_many_arguments)]
    fn orbit_at(&self, k: u64, e: &Entry, t: &mut NoiseTab, mut nt: Option<&mut NoiseTab>, lt: f64, age: f64, life: f64, ctx: &Ctx) -> [f64; 6] {
        let o = self.orbital.as_ref().filter(|_| self.orbital_on);
        let coll = self.collision.as_ref().filter(|_| self.collides());
        let fields = self.has_fields();
        let step = o.map_or(self.field_step, |o| o.step);
        let steps = (life / step).ceil() as usize + 1;
        let (h, max_steps) = if steps > ORBIT_MAX_STEPS { (life / (ORBIT_MAX_STEPS - 1) as f64, ORBIT_MAX_STEPS) } else { (step, steps) };
        let r = rnd(self.seed, k, ch::ORBITAL);
        // constant angular velocity, centre and radial velocity are evaluated once per particle (only for the closed form
        // or when the table grows); without a radial velocity, on a path of constant velocity, the steps' sum is closed
        // ([`orbit_closed`])
        let fixed_of = || {
            o.filter(|o| o.fixed).map(|o| {
                let c = [0, 1, 2].map(|a| mmc(o.offset[a].as_ref(), 0.0, r));
                let q = orbit_turn(&[0, 1, 2].map(|a| mmc(o.w[a].as_ref(), 0.0, r) * h));
                let (w, ang) = q.as_ref().map_or(([0.0; 3], 0.0), rotation_vector);
                (c, w, ang, q, mmc(o.radial.as_ref(), 0.0, r) * h)
            })
        };
        let noise_in = self.noise_in_path();
        let closed = !fields && coll.is_none() && self.affine_motion() && o.is_some_and(|o| o.fixed && mmc(o.radial.as_ref(), 0.0, r) * h == 0.0) && !noise_in;
        if closed {
            if let Some((c, w, ang, q, _)) = fixed_of() {
                // the table's step index and interpolation (cap included), each end in closed form
                let last = max_steps.saturating_sub(1).max(1);
                let jj = ((age.max(0.0) / h).floor() as usize).min(last - 1);
                let f = (age / h - jj as f64).clamp(0.0, 1.0);
                let v = [e.dir[0] * e.speed, e.dir[1] * e.speed, e.dir[2] * e.speed];
                let a = orbit_closed(jj as f64, &e.pos, &v, h, &c, &w, ang, q.as_ref());
                let b = orbit_closed((jj + 1) as f64, &e.pos, &v, h, &c, &w, ang, q.as_ref());
                return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f, 0.0, 0.0, 0.0];
            }
        }
        // the offset, with fields or collisions also the added velocity; a table of another layout or stepped with
        // another set of fields / colliders starts again
        let sw = if fields || coll.is_some() { 6 } else { 3 };
        let epoch = self.field_epoch.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ self.coll_epoch;
        if t.v.is_empty() || t.stride != sw || ((fields || coll.is_some()) && t.epoch != epoch) {
            t.v = vec![0.0; sw];
            t.n = 0;
            t.stride = sw;
            t.epoch = epoch;
            t.kill = None;
            t.hits.clear();
            t.clear = 0.0;
        }
        // up to a step ahead by the particle's phase, as noise_at; a killed particle's table ends at its kill
        let want = ((age.max(0.0) / h + ahead_phase(k)).floor() as usize + 1).min(max_steps.saturating_sub(1)).max(1);
        if t.n < want && t.kill.is_none() {
            let fixed = fixed_of();
            t.v.resize(sw * (want + 1), 0.0);
            let mut v = [0.0; 3];
            let sm = self.speed_mod.as_ref();
            // the noise's drift at a step's age (collisions: the segment's ends); with the noise in the path the offset
            // holds it
            let drift = |nt: &mut Option<&mut NoiseTab>, a: f64| match nt.as_deref_mut() {
                Some(n) if !noise_in => {
                    let d = self.noise_at(e.birth, e, n, lt, a, life, ctx);
                    [d[0], d[1], d[2]]
                }
                _ => [0.0; 3],
            };
            // the drift and the noiseless position at the previous step's end: this step's start
            let mut prev: Option<(usize, V3, V3)> = None;
            // an upper bound of the collision radius: the clearance test skips the radius's curves
            let r_up = coll.map_or(0.0, |c| {
                let sol = self.size_ol.as_ref().map_or(1.0, |s| [&s.curve, &s.y, &s.z].iter().map(|m| mmc_max_abs(m.as_ref())).fold(0.0, f64::max).max(if s.separate { 0.0 } else { mmc_max_abs(s.curve.as_ref()) }));
                e.size.iter().fold(0.0f64, |m, s| m.max(s.abs())) * sol * c.radius_scale
            });
            let mut j = t.n;
            while j < want {
                let mut p0 = [0.0; 3];
                match &prev {
                    Some((pj, _, p)) if *pj == j => p0 = *p,
                    _ => self.motion(e, lt, j as f64 * h, life, ctx, &mut p0, &mut v),
                }
                let off = [0, 1, 2].map(|a| t.v[sw * j + a] as f64);
                let mut next = off;
                let x = if life > 0.0 { (j as f64 * h / life).min(1.0) } else { 0.0 };
                let smv = sm.map_or(1.0, |(c, _)| mmc(Some(c), x, e.r_sm));
                if sw == 6 {
                    // the fields first, on the step's start position: their velocity, then its move (x the speed
                    // modifier, as the position step scales every velocity); the collisions' velocity changes are
                    // carried in the same added velocity
                    let dv = if fields {
                        let p = [p0[0] + off[0], p0[1] + off[1], p0[2] + off[2]];
                        self.field_dv(e, &p, x, h, ctx)
                    } else {
                        [0.0; 3]
                    };
                    for a in 0..3 {
                        let u = t.v[sw * j + 3 + a] as f64 + dv[a];
                        t.v[sw * (j + 1) + 3 + a] = u as f32;
                        next[a] += u * smv * h;
                    }
                }
                if let Some(o) = o {
                    let (c, q, radial) = match &fixed {
                        Some((c, _, _, q, radial)) => (*c, *q, *radial),
                        None => {
                            let xm = if life > 0.0 { ((j as f64 + 0.5) * h / life).min(1.0) } else { 0.0 };
                            let c = [0, 1, 2].map(|a| mmc(o.offset[a].as_ref(), xm, r));
                            let q = orbit_turn(&[0, 1, 2].map(|a| mmc(o.w[a].as_ref(), xm, r) * h));
                            (c, q, mmc(o.radial.as_ref(), xm, r) * h)
                        }
                    };
                    // Unity's order: the position at the step's start turned about the center (pushed out by the radial
                    // velocity), the linear motion added unturned: the offset after the step is
                    // c + R (p0 + offset - c) (+ radial) - p0
                    let mut rel = [0, 1, 2].map(|a| p0[a] + off[a] - c[a]);
                    if let Some(q) = &q {
                        quat_rotate(q, &mut rel);
                    }
                    let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
                    if radial != 0.0 && len > 1e-9 {
                        for a in 0..3 {
                            rel[a] += rel[a] / len * radial;
                        }
                    }
                    for a in 0..3 {
                        next[a] += c[a] + rel[a] - (p0[a] + off[a]);
                    }
                }
                // the noise on the step's start position (before the position step)
                if noise_in {
                    let nd = self.noise_step(e, &[p0[0] + off[0], p0[1] + off[1], p0[2] + off[2]], j as f64 * h, h, life, smv);
                    for a in 0..3 {
                        next[a] += nd[a];
                    }
                }
                // the collision after the position step: the step's segment (with the noise's drift)
                if let Some(c) = coll {
                    let (a0, a1) = (j as f64 * h, (j + 1) as f64 * h);
                    let d0 = match prev.take() {
                        Some((pj, d, _)) if pj == j => d,
                        _ => drift(&mut nt, a0),
                    };
                    let mut p1 = [0.0; 3];
                    self.motion(e, lt, a1, life, ctx, &mut p1, &mut v);
                    let d1 = drift(&mut nt, a1);
                    prev = Some((j + 1, d1, p1));
                    let s0 = [0, 1, 2].map(|i| p0[i] + d0[i] + off[i]);
                    let s1 = [0, 1, 2].map(|i| p1[i] + d1[i] + next[i]);
                    if let Some((np, du)) = self.collide_step(c, e, t, &s0, &s1, h, a1, life, smv, r_up, ctx) {
                        for a in 0..3 {
                            next[a] += np[a] - s1[a];
                            t.v[sw * (j + 1) + 3 + a] += du[a] as f32;
                        }
                    }
                }
                for a in 0..3 {
                    t.v[sw * (j + 1) + a] = next[a] as f32;
                }
                j += 1;
                if t.kill.is_some() {
                    break;
                }
            }
            t.n = j;
        }
        // linear within the step
        let jj = ((age.max(0.0) / h).floor() as usize).min(t.n - 1);
        let f = (age / h - jj as f64).clamp(0.0, 1.0);
        let at = |i: usize| {
            let x = t.v[sw * jj + i] as f64;
            x + (t.v[sw * jj + sw + i] as f64 - x) * f
        };
        if sw == 6 {
            [at(0), at(1), at(2), at(3), at(4), at(5)]
        } else {
            [at(0), at(1), at(2), 0.0, 0.0, 0.0]
        }
    }

    /// One step's collision (CollisionModule::Update, after the position step) of a particle moving from `s0` to `s1`
    /// (the state frame) over the step `h` ending at age `age1`: the World type's sweep (none while the world's
    /// clearance exceeds what the step can reach) or the Planes type's hit, then PerformPlaneCollisions' response, the
    /// lifetime loss (the age in percent of the life + loss x 100: past 100 the particle dies) and the kill speeds. A
    /// particle alive before the hit records it for its Collision sub-emitters (`t.hits`), a killed one its kill
    /// (`t.kill`). Returns the response's position and the stored velocity's change (v' - v) / speedModifier. The
    /// module's RandN draws (one per curve per hit) are hashed: constant curves ignore them.
    #[allow(clippy::too_many_arguments)]
    fn collide_step(&self, c: &CollisionParams, e: &Entry, t: &mut NoiseTab, s0: &V3, s1: &V3, h: f64, age1: f64, life: f64, smv: f64, r_up: f64, ctx: &Ctx) -> Option<(V3, V3)> {
        let x1 = if life > 0.0 { (age1 / life).min(1.0) } else { 0.0 };
        let vt = [(s1[0] - s0[0]) / h, (s1[1] - s0[1]) / h, (s1[2] - s0[2]) / h];
        let (hp, n) = if c.world {
            let w = self.world.as_ref()?;
            let (a, b) = (ctx.to_world(s0), ctx.to_world(s1));
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            // the clearance's lower bound at this step's start: no sweep can touch the world before it (a sweep reaches
            // l + r)
            if t.clear > l + r_up.max(1e-6) {
                t.clear -= l;
                return None;
            }
            // the size's largest axis x radiusScale x 0.5, not scaled into the world (a Local-space ray's ends are)
            let radius = self.size_at(e, x1).iter().fold(0.0f64, |m, s| m.max(s.abs())) * c.radius_scale;
            let skin = collide::SKIN * radius;
            let s = (radius - skin).max(1e-6);
            let reach = l + skin + s;
            let cl = w.clearance(&a, c.mask);
            if cl > reach {
                t.clear = cl - l;
                return None;
            }
            t.clear = 0.0;
            if !(l > 1e-6) {
                return None;
            }
            let dir = [d[0] / l, d[1] / l, d[2] / l];
            match w.sweep(&a, &dir, l + skin, s, c.mask) {
                Sweep::Hit { t: th, normal } => {
                    let hw = [a[0] + dir[0] * (th - skin), a[1] + dir[1] * (th - skin), a[2] + dir[2] * (th - skin)];
                    (ctx.point_to_frame(&hw), ctx.normal_to_frame(&normal))
                }
                // an initial overlap: PhysX's MTD, the point pushed out along it by depth + skin, the normal stored negated
                Sweep::Overlap { depth, normal } => {
                    let k = skin + depth;
                    let hw = [a[0] + normal[0] * k, a[1] + normal[1] * k, a[2] + normal[2] * k];
                    let n = ctx.normal_to_frame(&normal);
                    (ctx.point_to_frame(&hw), [-n[0], -n[1], -n[2]])
                }
                Sweep::Miss => return None,
            }
        } else {
            let radius = self.size_at(e, x1).iter().fold(0.0f64, |m, s| m.max(s.abs())) * c.radius_scale;
            collide::plane_hit(&self.planes, s1, &vt, radius)?
        };
        let hits = t.hits.len() as u64 + t.kill.is_some() as u64;
        let u = [0, 1, 2].map(|i| rnd(self.seed, e.k ^ (hits << 40), ch::COLLISION + i));
        let (dampen, bounce, loss) = c.factors(u);
        let pct = if life > 0.0 { 100.0 * age1 / life } else { 100.0 };
        let sp2 = vt[0] * vt[0] + vt[1] * vt[1] + vt[2] * vt[2];
        let kill = pct + loss * 100.0 > 100.0 || sp2 < c.min_kill * c.min_kill || sp2 > c.max_kill * c.max_kill;
        let (np, nv) = collide::respond(s1, &vt, &hp, &n, dampen, bounce);
        let k = if smv != 0.0 { 1.0 / smv } else { 0.0 };
        let du = [(nv[0] - vt[0]) * k, (nv[1] - vt[1]) * k, (nv[2] - vt[2]) * k];
        if pct <= 100.0 {
            t.hits.push((age1, np, nv));
        }
        if kill {
            t.kill = Some(age1);
        }
        t.clear = 0.0;
        Some((np, du))
    }

    /// The velocity the acting fields add over a step `h` to a particle at `p` (the state frame) of normalized age `x`.
    /// A World-space system's directions are normalized in the world, a Local one's in its frame. `ctx`: the system's
    /// frame now (Local) or at the particle's birth (World).
    fn field_dv(&self, e: &Entry, p: &V3, x: f64, h: f64, ctx: &Ctx) -> V3 {
        let mut dv = [0.0; 3];
        let Some(ext) = &self.externals else { return dv };
        let mult = ext.multiplier_at(x, e.rs);
        if !(mult != 0.0) {
            return dv;
        }
        let pw = ctx.to_world(p);
        for f in &self.fields {
            let pf = f.inv.point(&pw);
            let Some((q, d, tn)) = f.params.inside(&pf) else { continue };
            let qw = f.world.vector(&q);
            let mut dir = if self.space == 1 { qw } else { ctx.vector_to_frame(&qw) };
            let l2 = dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2];
            if !(l2 > 1e-30) {
                continue;
            }
            let inv = 1.0 / l2.sqrt();
            for a in dir.iter_mut() {
                *a *= inv;
            }
            if self.space == 1 {
                dir = ctx.vector_to_frame(&dir);
            }
            let k = f.params.gravity_at(d, tn, e.rs) * mult * h;
            for a in 0..3 {
                dv[a] += k * dir[a];
            }
        }
        dv
    }

    /// The noiseless motion is the emission point plus the start velocity times the age: no speed modifier, velocity
    /// over lifetime, force or gravity.
    fn affine_motion(&self) -> bool {
        self.speed_mod.is_none() && self.vol.is_none() && self.force.is_none() && self.gravity.is_none()
    }

    /// The noiseless motion at `age` (system-local frame): emission point + ∫ velocity, where the velocity = start velocity
    /// + velocity over lifetime + gravity (+ force, not speed-scaled: no system combines a force module with a speed
    /// modifier), all scaled by the speed modifier.
    fn motion(&self, e: &Entry, lt: f64, age: f64, life: f64, ctx: &Ctx, pos: &mut V3, vel: &mut V3) {
        let seed = self.seed;
        let x = if life > 0.0 { (age / life).min(1.0) } else { 0.0 };
        *pos = e.pos;
        let sp = e.speed;
        let v0 = [e.dir[0] * sp, e.dir[1] * sp, e.dir[2] * sp];
        // S1 = ∫0^age sm, Sg = ∫0^age t·sm (age and age²/2 without a speed modifier); sm = 1 in the part of the age spent
        // in a procedural prewarm ([`Sim::prewarm_unmodified`])
        let (mut s1, mut sg, mut sm_now, mut r_s) = (age, 0.5 * age * age, 1.0, 0.0);
        let pre = self.prewarm_unmodified(e.birth, age);
        let xp = if life > 0.0 { (pre / life).min(x) } else { 0.0 };
        if let Some((c, tabs)) = &self.speed_mod {
            r_s = e.r_sm;
            let si = speed_integrals(Some(c), tabs.as_ref(), x, r_s);
            let sp = if pre > 0.0 { speed_integrals(Some(c), tabs.as_ref(), xp, r_s) } else { [0.0; 2] };
            s1 = pre + (si[0] - sp[0]) * life;
            sg = 0.5 * pre * pre + (si[1] - sp[1]) * life * life;
            sm_now = if age < pre { 1.0 } else { mmc(Some(c), x, r_s) };
        }
        for i in 0..3 {
            pos[i] += v0[i] * s1;
            vel[i] = v0[i] * sm_now;
        }
        if let Some(v) = &self.vol {
            let r = e.r_vol;
            let mut d = [0.0; 3];
            let mut vv = [0.0; 3];
            for a in 0..3 {
                d[a] = self.vol_disp(a, x, xp, r[a], r_s, s1, life);
                vv[a] = mmc(v.c[a].as_ref(), x, r[a]) * sm_now;
            }
            if v.world {
                // into the system's local frame (the caller places every state with the system transform)
                let q = quat_conj(&ctx.sys_rot);
                quat_rotate(&q, &mut d);
                quat_rotate(&q, &mut vv);
            }
            for a in 0..3 {
                pos[a] += d[a];
                vel[a] += vv[a];
            }
        }
        // an Animator-driven force replaces the module's constants (Sim::path adds it)
        if let Some(f) = self.force.as_ref().filter(|_| self.force_profile.is_none()) {
            let k = e.k;
            let rr = [rnd(seed, k, ch::FORCE_X), rnd(seed, k, ch::FORCE_Y), rnd(seed, k, ch::FORCE_Z)];
            let l2 = life * life;
            let mut d = [0.0; 3];
            for a in 0..3 {
                d[a] = integral_at(f.c[a].as_ref(), f.ints[a].as_ref(), x, rr[a], 2) * l2;
            }
            if f.world {
                quat_rotate(&quat_conj(&ctx.sys_rot), &mut d);
            }
            for a in 0..3 {
                pos[a] += d[a];
            }
        }
        if let Some(g) = &self.gravity {
            // Particle.velocity accumulates gravity; the position step scales it by the speed modifier like the rest
            let gm = mmc(Some(g), lt, rnd(seed, e.k, ch::GRAV));
            let h = gm * sg;
            let gv = gm * age * sm_now;
            for a in 0..3 {
                pos[a] += ctx.gravity_local[a] * h;
                vel[a] += ctx.gravity_local[a] * gv;
            }
        }
    }

    /// Velocity-over-lifetime displacement of one axis at x (speed-modifier draw r_s, s1 = ∫0^age sm; up to `xp` the
    /// curve moves without the speed modifier: a procedural prewarm's part).
    #[allow(clippy::too_many_arguments)]
    fn vol_disp(&self, axis: usize, x: f64, xp: f64, r: f64, r_s: f64, s1: f64, life: f64) -> f64 {
        let v = self.vol.as_ref().unwrap();
        let c = v.c[axis].as_ref();
        let Some((sm, _)) = &self.speed_mod else {
            return integral_at(c, v.ints[axis].as_ref(), x, r, 1) * life;
        };
        if !mmc_is_curve(c) {
            return mmc(c, x, r) * s1; // constant over the life: value · ∫ sm
        }
        let prod = |at: f64| match &v.sm_tabs[axis] {
            Some(t) => product_integral_at(t, at, r, r_s),
            None => product_integral_at(&product_tables(c.unwrap(), sm), at, r, r_s),
        };
        if xp > 0.0 {
            (integral_at(c, v.ints[axis].as_ref(), xp, r, 1) + prod(x) - prod(xp)) * life
        } else {
            prod(x) * life
        }
    }

    /// How much of a particle's `age` it spent in a procedural prewarm (before the Play at `prewarm_span`): Unity's
    /// procedural prewarm moves those particles without the VelocityModule's speed modifier until the Play.
    fn prewarm_unmodified(&self, birth: f64, age: f64) -> f64 {
        if self.speed_mod.is_none() || !self.prewarm || !self.procedural_prewarm() {
            return 0.0;
        }
        (self.prewarm_span - birth).clamp(0.0, age.max(0.0))
    }

    /// NoiseModule, integrated along the particle's path on a fixed grid from its birth: per step the field at the
    /// noiseless position + the offset so far + the system's offset (the first three draws of a fresh RandN of the
    /// system seed, × 100), with the scroll accumulated since the Play, is the noise velocity strength · positionAmount ·
    /// field, added to the animated velocity (so scaled by the speed modifier), and turns the particle by strength ·
    /// rotationAmount · π/360 · field per second (damping divides by the frequency). The prefix table is a pure function
    /// of the age. Returns [dx, dy, dz, rx, ry, rz] (radians). Matches the game's dumps in 2D; the 3D long-term paths
    /// drift (~0.2 m by 1-2 s).
    #[allow(clippy::too_many_arguments)]
    fn noise_at(&self, birth: f64, e: &Entry, t: &mut NoiseTab, lt: f64, age: f64, life: f64, ctx: &Ctx) -> [f64; 6] {
        let n = self.noise.as_ref().unwrap();
        // a strong field needs a finer grid than a drift
        let damp = if n.damping { 1.0 / n.params.frequency.max(1e-6) } else { 1.0 };
        let h = if damp * mmc_max_abs(n.strength.as_ref()) * mmc_max_abs(n.position.as_ref()) > 1.0 { NOISE_STEP_FINE } else { NOISE_STEP };
        let max_steps = ((life / h).ceil() as usize + 1).min(NOISE_MAX_STEPS);
        if t.v.is_empty() {
            t.v = vec![0.0; 6 * (max_steps.min(64) + 1)];
        }
        // up to a step ahead, by a phase per particle: the particles of one burst would all reach a grid step in the same
        // frame; a step's values depend on the particle alone, so computing one early changes nothing
        let want = ((age / h + ahead_phase(e.k)).floor() as usize + 1).min(max_steps);
        if t.n < want {
            if t.v.len() < 6 * (want + 1) {
                t.v.resize(6 * (max_steps.min(want.max(t.n * 2)) + 1), 0.0);
            }
            let sys_seed = self.burst.or(self.game.as_ref().map(|g| g.seed)).unwrap_or(self.seed);
            let (ox, oy, oz) = (100.0 * game_hash(sys_seed, 0, 0), 100.0 * game_hash(sys_seed, 0, 1), 100.0 * game_hash(sys_seed, 0, 2));
            let rs = e.rs;
            let (sx0, sy0, sz0) = (game_hash(rs, GAME_HASH_NOISE_STRENGTH, 0), game_hash(rs, GAME_HASH_NOISE_STRENGTH, 1), game_hash(rs, GAME_HASH_NOISE_STRENGTH, 2));
            let pos_amt = if n.position.is_some() { mmc(n.position.as_ref(), 0.0, game_hash(rs, GAME_HASH_NOISE_POSITION, 0)) } else { 0.0 };
            let rot_amt = if n.rotation.is_some() { (mmc(n.rotation.as_ref(), 0.0, game_hash(rs, GAME_HASH_NOISE_ROTATION, 0)) * std::f64::consts::PI) / 360.0 } else { 0.0 };
            let scroll = if n.scroll.is_some() { mmc(n.scroll.as_ref(), 0.0, 1.0) } else { 0.0 };
            let sm = self.speed_mod.as_ref();
            let r_s = if sm.is_some() { e.r_sm } else { 0.0 };
            let (mut p, mut vtmp) = ([0.0; 3], [0.0; 3]);
            for j in t.n..want {
                let tm = (j as f64 + 0.5) * h;
                let xm = if life > 0.0 { (tm / life).min(1.0) } else { 0.0 };
                self.motion(e, lt, tm, life, ctx, &mut p, &mut vtmp);
                let o = 6 * j;
                let v = &t.v;
                // with set_noise_stepped the scroll counts from its origin
                let st = match self.noise_origin {
                    Some(origin) => (birth + tm - origin).max(0.0),
                    None => birth + tm,
                };
                let nf = noise::field(&n.params, p[0] + v[o] as f64 + ox, p[1] + v[o + 1] as f64 + oy, p[2] + v[o + 2] as f64 + oz, st * scroll);
                let sx = mmc(n.strength.as_ref(), xm, sx0);
                let sy = if n.separate { mmc(n.strength_y.as_ref(), xm, sy0) } else { sx };
                let sz = if n.separate { mmc(n.strength_z.as_ref(), xm, sz0) } else { sx };
                let (fx, fy, fz) = (nf[0] * sx * damp, nf[1] * sy * damp, nf[2] * sz * damp);
                let smv = sm.map_or(1.0, |(c, _)| mmc(Some(c), xm, r_s));
                let kp = pos_amt * smv * h;
                let kr = rot_amt * h;
                let v = &mut t.v;
                v[o + 6] = (v[o] as f64 + fx * kp) as f32;
                v[o + 7] = (v[o + 1] as f64 + fy * kp) as f32;
                v[o + 8] = (v[o + 2] as f64 + fz * kp) as f32;
                v[o + 9] = (v[o + 3] as f64 + fx * kr) as f32;
                v[o + 10] = (v[o + 4] as f64 + fy * kr) as f32;
                v[o + 11] = (v[o + 5] as f64 + fz * kr) as f32;
            }
            t.n = want;
        }
        // linear within the step
        let jj = ((age / h).floor() as usize).min(t.n - 1);
        let f = (age / h - jj as f64).clamp(0.0, 1.0);
        let v = &t.v;
        let mut out = [0.0; 6];
        for i in 0..6 {
            let a = v[6 * jj + i] as f64;
            out[i] = a + (v[6 * jj + 6 + i] as f64 - a) * f;
        }
        out
    }

    /// The particle's emission-time values (fixed for its life) and its over-lifetime draws, cached per index.
    fn init_of(&mut self, k: u64, birth: f64, lt: f64) -> usize {
        self.seen = (self.seen.0.min(birth), self.seen.1.max(birth));
        let slot = self.index.get(&k).map(|&i| i as usize);
        if let Some(i) = slot {
            if self.entries[i].birth == birth {
                return i;
            }
        }
        let seed = self.seed;
        // the game's streams (game_loc): a fixed-seed burst's lane or the rate emission's block, with the ShapeModule's
        // own block; Particle.randomSeed feeds the modules' GenerateRandom draws (game_hash)
        let loc = if self.burst.is_some() || self.game.is_some() { self.game_loc(k, None) } else { None };
        let g = &self.streams;
        let (ib, iseed) = loc.map_or((0, 0), |l| (l.base, l.seed));
        let rs: u32 = match loc {
            Some(l) => g.raw(iseed, l.rs).unwrap_or(u32::MAX),
            None => (rnd(seed, k, ch::NOISE) * 4_294_967_296.0).floor() as u32,
        };
        let mut gd = [0.0; 7];
        let shape_draws = loc.is_some_and(|l| l.shape_block >= 0 && shape::game_shape_draws(self.shape.as_ref(), g, l.shape_seed, l.shape_block, &mut gd) > 0);
        let (mut pos, mut dir) = ([0.0; 3], [0.0, 0.0, 1.0]);
        shape::sample(self.shape.as_ref(), seed, k, &mut pos, &mut dir, shape_draws.then_some(&gd));
        // a sub-emitter child's shape in its emission frame
        if let Some(m) = &self.emit_rot {
            let turn = |v: &V3| [0, 1, 2].map(|r| m[0][r] * v[0] + m[1][r] * v[1] + m[2][r] * v[2]);
            pos = turn(&pos);
            dir = turn(&dir);
        }
        let inited = loc.is_some();
        let draw = |slot: i64, chn: u32| if inited { g.draw(iseed, ib + slot) } else { rnd(seed, k, chn) };
        let i = &self.init;
        let speed = mmc(i.start_speed.as_ref(), lt, if inited { game_hash(rs, GAME_HASH_START_SPEED, 0) } else { rnd(seed, k, ch::SPEED) });
        let s0 = mmc(i.start_size.as_ref(), lt, draw(2, ch::SIZE));
        let size = [s0, if i.size_3d { mmc(i.start_size_y.as_ref(), lt, draw(3, ch::SIZE_Y)) } else { s0 }, if i.size_3d { mmc(i.start_size_z.as_ref(), lt, draw(4, ch::SIZE_Z)) } else { s0 }];
        // the rotation slot after lifetime / randomSeed / sizes
        let so = self.block_len - 2 - if i.rotation_3d { 2 } else { 0 };
        let mut rot = mmc(i.start_rotation.as_ref(), lt, draw(so, ch::ROT));
        let flip = i.flip;
        let mut rot_sign = 1.0;
        if inited {
            rot_sign = if game_hash(rs, GAME_HASH_FLIP, 0) > flip { 1.0 } else { -1.0 };
        } else if flip != 0.0 && rnd(seed, k, ch::FLIP) < flip {
            rot_sign = -1.0;
        }
        rot *= rot_sign;
        let (mut rot_x, mut rot_y) = (0.0, 0.0);
        if i.rotation_3d {
            rot_x = rot_sign * mmc(i.start_rotation_x.as_ref(), lt, draw(so + 1, ch::ROT_X));
            rot_y = rot_sign * mmc(i.start_rotation_y.as_ref(), lt, draw(so + 2, ch::ROT_Y));
        }
        // the start color is stored per particle as Color32
        let col = mmg(i.start_color.as_ref(), lt, draw(self.block_len - 1, ch::COLOR)).map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8);
        let r_vol = if inited { [game_hash(rs, GAME_HASH_VELOCITY, 0), game_hash(rs, GAME_HASH_VELOCITY, 1), game_hash(rs, GAME_HASH_VELOCITY, 2)] } else { [rnd(seed, k, ch::VOL_X), rnd(seed, k, ch::VOL_Y), rnd(seed, k, ch::VOL_Z)] };
        // VelocityModule::Update splats lane 0's draw over the 4 particles of an update group
        let r_sm = if inited {
            let base_rs = match self.burst {
                Some(bs) => g.raw(bs, loc.unwrap().rs).unwrap_or(u32::MAX),
                None => rs,
            };
            game_hash(base_rs, GAME_HASH_SPEED_MODIFIER, 0)
        } else {
            rnd(seed, k, ch::SPEED_MOD)
        };
        let e = Entry {
            birth,
            pos,
            dir,
            speed,
            size,
            rot0: rot,
            rot_x,
            rot_y,
            col,
            r_vol,
            r_sm,
            r_rot: if inited { game_hash(rs, GAME_HASH_ROTATION, 0) } else { rnd(seed, k, ch::ROT_OL) },
            rot_sign,
            r_uv_frame: if inited { game_hash(rs, GAME_HASH_UV_FRAME, 0) } else { rnd(seed, k, ch::UV_FRAME) },
            r_uv_start: if inited { game_hash(rs, GAME_HASH_UV_START, 0) } else { rnd(seed, k, ch::UV_START) },
            r_uv_row: if inited { game_hash(rs, GAME_HASH_UV_ROW, 0) } else { rnd(seed, k, ch::UV_ROW) },
            rs,
            k,
            noise: NoiseTab::default(),
            orbit: NoiseTab::default(),
        };
        match slot {
            Some(i) => {
                self.entries[i] = e;
                i
            }
            None => {
                self.entries.push(e);
                self.index.insert(k, (self.entries.len() - 1) as u32);
                self.entries.len() - 1
            }
        }
    }

    /// Call once per frame after the iteration: drops cached particles the frame didn't touch.
    pub fn prune(&mut self, live: usize) {
        if self.entries.len() > 2 * live + 512 {
            // keep the entries the frame read (their order: the emission order), re-index them
            let (lo, hi) = self.seen;
            self.entries.retain(|e| e.birth >= lo && e.birth <= hi);
            self.index.clear();
            for (i, e) in self.entries.iter().enumerate() {
                self.index.insert(e.k, i as u32);
            }
        }
        self.seen = (f64::INFINITY, f64::NEG_INFINITY);
    }

    /// TextureSheetAnimation frame (0 = the top-left tile, row-major) and the fraction toward the next one. Whole sheet:
    /// frameOverTime and startFrame are normalized over the sheet; Lifetime mode repeats `cycles` times over the life,
    /// FPS mode advances `fps` frames per second. Single row: rowIndex (Custom) or a random row (rowMode 1).
    fn frame_of(&self, e: &Entry, age: f64, x: f64) -> (i64, f64) {
        let u = self.uv.as_ref().unwrap();
        let tx = u.tiles_x.max(1);
        let ty = u.tiles_y.max(1);
        let single = u.animation_type == 1;
        let n = if single { tx } else { tx * ty };
        let start = mmc(u.start_frame.as_ref(), 0.0, e.r_uv_start);
        let raw = if u.time_mode == 2 {
            start * n as f64 + age * u.fps
        } else {
            let cyc = u.cycles.max(1e-6);
            let xc = (x * cyc) % 1.0;
            (mmc(u.frame_over_time.as_ref(), xc, e.r_uv_frame) + start) * n as f64
        };
        let f = raw.floor();
        let blend = raw - f;
        let f = ((f as i64 % n) + n) % n;
        if single {
            let row = if u.row_mode == 1 { (e.r_uv_row * ty as f64).floor() as i64 } else { u.row_index };
            return (row.min(ty - 1) * tx + f, blend);
        }
        (f, blend)
    }
}

/// How far ahead (in grid steps, [0, 1)) particle `k`'s prefix tables are filled: an even spread over the indices.
fn ahead_phase(k: u64) -> f64 {
    ((k % 1_000_003) as f64 * 0.618_033_988_749_894_8).fract()
}

/// The orbit's offset from the linear path after `n` steps of [`Sim::orbit_at`]'s map in closed form: with a constant
/// rotation R per step (angle `ang` about `w`, quaternion `q`), a constant centre `c`, no radial velocity and a linear
/// path p(t) = p0 + v t (d = v h per step), Unity's step P' = c + R (P - c) + d (the start turned, the linear motion
/// added unturned) gives P_n = c + R^n (p0 - c) + sum_{m=0..n-1} R^m d, where the sum is
/// n d_par + sin(n ang / 2) / sin(ang / 2) R^((n-1)/2) d_perp; the offset is P_n - (p0 + n d).
#[allow(clippy::too_many_arguments)]
fn orbit_closed(n: f64, p0: &V3, v: &V3, h: f64, c: &V3, w: &V3, ang: f64, q: Option<&Q>) -> V3 {
    if q.is_none() || n <= 0.0 {
        return [0.0; 3];
    }
    let axis = [w[0] / ang, w[1] / ang, w[2] / ang];
    let turn = |angle: f64, x: &mut V3| {
        let (s, cs) = ((0.5 * angle).sin(), (0.5 * angle).cos());
        quat_rotate(&[axis[0] * s, axis[1] * s, axis[2] * s, cs], x);
    };
    let d = [v[0] * h, v[1] * h, v[2] * h];
    let along = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
    let mut perp = [d[0] - along * axis[0], d[1] - along * axis[1], d[2] - along * axis[2]];
    turn(0.5 * (n - 1.0) * ang, &mut perp);
    let k = (0.5 * n * ang).sin() / (0.5 * ang).sin();
    let mut rel = [p0[0] - c[0], p0[1] - c[1], p0[2] - c[2]];
    turn(n * ang, &mut rel);
    [0, 1, 2].map(|a| c[a] + rel[a] + n * along * axis[a] + k * perp[a] - (p0[a] + n * d[a]))
}

/// A total order on finite death times (the schedule's min-heap).
#[derive(Clone, Copy, PartialEq)]
struct OrdF64(f64);

impl Eq for OrdF64 {}

impl PartialOrd for OrdF64 {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for OrdF64 {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tag(burst: f64, rate: f64, max: f64, life: f64, duration: f64) -> Value {
        json!({
            "lengthInSec": duration, "looping": true, "playOnAwake": true, "autoRandomSeed": false, "randomSeed": 7,
            "modules": {
                "InitialModule": {"maxNumParticles": max, "startLifetime": {"m": 0, "s": life}, "startSpeed": {"m": 0, "s": 0.0}, "startSize": {"m": 0, "s": 1.0}},
                "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": rate}, "m_Bursts": if burst > 0.0 { json!([{"countCurve": {"m": 0, "s": burst}, "cycleCount": 1, "probability": 1.0, "repeatInterval": 0.01, "time": 0.0}]) } else { json!([]) }}
            }
        })
    }

    /// A burst of 999 999 every 5 s loop into a cap of 1000, living ~forever: the schedule lists at most maxParticles of
    /// one burst instant, so it stays small and the first loop's first 1000 live on.
    #[test]
    fn huge_burst_into_a_small_cap() {
        let mut s = Sim::new(&tag(999_999.0, 0.0, 1000.0, 999_999.0, 5.0), 1, Rc::new(GameStreams::default()));
        assert!(s.cap_binds);
        let mut out = Vec::new();
        let t0 = std::time::Instant::now();
        s.alive(125.0, &mut out);
        assert!(t0.elapsed().as_secs_f64() < 1.0, "{:?}", t0.elapsed());
        assert_eq!(out.len(), 1000);
        assert!(out.iter().all(|a| a.birth == 0.0));
        assert!(s.schedule.as_ref().unwrap().birth.len() <= 1000);
        assert!(s.over_limit.is_none());
    }

    /// A game run drew emission j from block j + 3 of seed 12345's stream and its clock ran 0.13 s ahead of ours; its
    /// dump lists the particles' ages and randomSeeds (or only their rotations): the anchor finds the blocks and the
    /// phase, and the particles we then draw are the game's.
    #[test]
    fn anchor_dump_finds_the_game_stream() {
        let mut t = tag(0.0, 2.0, 100.0, 10.0, 5.0);
        t["modules"]["RotationModule"] = json!({"enabled": true, "curve": {"m": 3, "n": 0.0, "s": 0.785398}});
        let streams = Rc::new(GameStreams::default());
        let (gseed, lead, extra) = (12345u32, 0.13, 3i64);
        let probe = Sim::new(&t, 1, streams.clone());
        let b = probe.block_len;
        let (r, w) = (2.0, 0.785398);
        let truth: Vec<(f64, u32, f64)> = (40..60)
            .map(|j: i64| {
                let age = 30.0 + lead - (j + 1) as f64 / r;
                let rs = streams.raw(gseed, (j + extra) * b).unwrap();
                (age, rs, (w * game_hash(rs, GAME_HASH_ROTATION, 0) * age).to_degrees())
            })
            .collect();
        for with_seeds in [true, false] {
            let mut s = Sim::new(&t, 1, streams.clone());
            let parts: Vec<DumpParticle> = truth.iter().map(|&(age, rs, deg)| DumpParticle { age, life: 10.0, rs: with_seeds.then_some(rs), size: Some(1.0), rot3: Some([0.0, 0.0, deg]) }).collect();
            let log = s.anchor_dump(gseed, 30.0, &parts).unwrap();
            assert!((s.tau_shift - lead).abs() < 1e-9, "{log}");
            assert!(log.contains("20 of 20 listed found"), "{log}");
            let mut out = Vec::new();
            s.alive(30.0 + s.tau_shift, &mut out);
            assert_eq!(out.len(), 20);
            let ctx = Ctx::identity([0.0, -GRAVITY, 0.0]);
            for a in &out {
                let st = s.state(a.k, a.birth, a.age, a.life, &ctx);
                let g = truth.iter().find(|x| (x.0 - a.age).abs() < 1e-6).expect("the game's age");
                assert!((st.rot.to_degrees() - g.2).abs() < 1e-6, "{} vs {} ({log})", st.rot.to_degrees(), g.2);
            }
        }
        // nothing the dump shows identifies the draws: hashed, nothing kept
        let mut s = Sim::new(&t, 1, streams.clone());
        let parts = [DumpParticle { age: 1.0, life: 10.0, rs: None, size: None, rot3: None }];
        assert!(s.anchor_dump(gseed, 30.0, &parts).is_err());
        assert!(s.game.is_none());
    }

    /// Past the viewer's limits a system draws nothing and says why (no allocation of the whole history).
    #[test]
    fn over_the_viewer_limits() {
        // a cap-bound schedule whose 10^6 slots refill every second
        let mut s = Sim::new(&tag(0.0, 1.0e7, 1.0e6, 1.0, 5.0), 1, Rc::new(GameStreams::default()));
        let mut out = Vec::new();
        s.alive(20.0, &mut out);
        assert!(out.is_empty());
        assert!(s.over_limit.as_ref().is_some_and(|w| w.contains("emission schedule")), "{:?}", s.over_limit);
        // a live window of 2 * 10^6 (rate x lifetime under the cap)
        let mut s = Sim::new(&tag(0.0, 2.0e5, 1.0e8, 10.0, 5.0), 1, Rc::new(GameStreams::default()));
        assert!(!s.cap_binds);
        s.alive(20.0, &mut out);
        assert!(out.is_empty());
        assert!(s.over_limit.as_ref().is_some_and(|w| w.contains("live window")), "{:?}", s.over_limit);
    }

    /// The cap-resolved schedule jumps over the emissions a full cap rejects: the births of offering every one.
    #[test]
    fn schedule_skips_a_full_cap() {
        // one particle that never dies, emitted at 10^4 per second (a CustomModels note's block)
        let mut s = Sim::new(&tag(0.0, 1.0e4, 1.0, 1.0e10, 5.0), 1, Rc::new(GameStreams::default()));
        let mut out = Vec::new();
        s.alive(30.0, &mut out);
        assert!(s.over_limit.is_none(), "{:?}", s.over_limit);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].k, 0);
        assert!((out[0].birth - 1.0e-4).abs() < 1e-12);
        for (burst, rate, max, life) in [(3.0, 40.0, 4.0, 0.37), (0.0, 25.0, 2.0, 0.5), (5.0, 7.0, 6.0, 1.3)] {
            let mut s = Sim::new(&tag(burst, rate, max, life, 2.0), 1, Rc::new(GameStreams::default()));
            assert!(s.cap_binds);
            s.ensure_schedule(30.0);
            let mut offered = Vec::new();
            for seg in s.segments() {
                s.births(seg, seg.0, s.schedule_until, s.max_particles as u64, |k, t| offered.push((t, k)));
            }
            offered.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            let mut deaths: Vec<f64> = Vec::new();
            let mut want = Vec::new();
            for (t, k) in offered {
                deaths.retain(|&d| d > t + 1e-9);
                if deaths.len() >= s.max_particles {
                    continue;
                }
                deaths.push(t + s.life_of(k, t, Some(want.len())));
                want.push((t, k));
            }
            let got = s.schedule.as_ref().unwrap();
            assert_eq!(got.k.len(), want.len());
            for (i, (t, k)) in want.iter().enumerate() {
                assert_eq!(got.k[i], *k);
                assert!((got.birth[i] - t).abs() < 1e-12);
            }
        }
    }

    /// A Death sub-emitter (opt-in): each parent's death emits the child's bursts once, born at the death; the dead keep
    /// their trails (alive_until's grace).
    #[test]
    fn death_sub_emitter_and_grace() {
        // parent: one particle per second living 2 s; child: a burst of 3, living 1 s
        let mut parent = Sim::new(&tag(0.0, 1.0, 100.0, 2.0, 5.0), 1, Rc::new(GameStreams::default()));
        let mut child = Sim::new(&tag(3.0, 0.0, 100.0, 1.0, 5.0), 2, Rc::new(GameStreams::default()));
        child.attach_to_parent(&json!({"type": 2, "properties": 0, "emitProbability": 1.0}));
        let mut born = Vec::new();
        parent.born_since(10.0 - 2.0 - 1.0, 10.0, &mut born);
        let mut out = Vec::new();
        child.alive_sub(10.0, &born, &mut out);
        assert!(out.is_empty(), "off by default");
        child.death_subs = true;
        child.alive_sub(10.0, &born, &mut out);
        // parents born at 7, 8 (deaths 9, 10): the death at 9 has its 3 children aged 1.0 (dead), at 10 aged 0
        assert_eq!(out.len(), 3, "{out:?}");
        assert!(out.iter().all(|a| a.birth == 10.0 && a.age == 0.0));
        // the parent's dead within 1.5 s with alive_until: born at 9 and 10 alive, at 7 and 8 dead for 1 s and 0 s
        out.clear();
        parent.alive_until(10.0, 1.5, &mut out);
        let dead = out.iter().filter(|a| a.age >= a.life).count();
        assert_eq!((out.len() - dead, dead), (2, 2), "{out:?}");
    }

    /// World collisions: particles emitted at the origin falling under gravity onto a floor 1 unit below.
    /// With lifetime loss 1 a particle dies at the step it reaches the floor (free fall: 1 = g t² / 2, t = 0.4515 s) and
    /// its Collision child is born there, on the floor; with bounce 0 / dampen 0.4 it rests on it (its height = its
    /// radius: size 0.2 x radiusScale 1 x 0.5).
    #[test]
    fn world_collisions_kill_and_rest() {
        use crate::collide::{ColliderInstance, CollisionWorld, Geom};
        use crate::field::Affine;
        let floor = vec![[[-50.0, -1.0, -50.0], [-50.0, -1.0, 50.0], [50.0, -1.0, 50.0]], [[-50.0, -1.0, -50.0], [50.0, -1.0, 50.0], [50.0, -1.0, -50.0]]];
        let id = Affine([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
        let world = Rc::new(CollisionWorld::new(&[ColliderInstance { geom: Rc::new(Geom::Tris(floor)), world: id, layer: 0, id: 1 }]));
        let falling = |loss: f64, dampen: f64| {
            let mut t = tag(0.0, 1.0, 100.0, 5.0, 5.0);
            t["modules"]["InitialModule"]["gravityModifier"] = json!({"m": 0, "s": 1.0});
            t["modules"]["InitialModule"]["startSize"] = json!({"m": 0, "s": 0.2});
            t["modules"]["CollisionModule"] = json!({"enabled": true, "type": 1, "m_Dampen": {"m": 0, "s": dampen}, "m_Bounce": {"m": 0, "s": 0.0}, "m_EnergyLossOnCollision": {"m": 0, "s": loss}, "minKillSpeed": 0.0, "maxKillSpeed": 10000.0, "radiusScale": 1.0, "collidesWith": {"m_Bits": 4294967295u32}});
            let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
            s.set_collision_world(Some(world.clone()));
            s.set_collision_frame(Ctx::identity([0.0, -GRAVITY, 0.0]));
            s
        };
        let mut kill = falling(1.0, 0.0);
        assert!(kill.collides() && kill.path_step().is_some());
        // births at 1, 2, 3 ...: at 3.0 the one born at 1.0 (age 2) is dead, the one born at 2.0 too (age 1 > 0.45)
        let mut out = Vec::new();
        kill.alive(3.0, &mut out);
        assert_eq!(out.len(), 1, "{out:?}");
        let k1 = kill.kill_age(0, 1.0, 2.0, 5.0);
        let h = kill.field_step;
        assert!(k1 > 0.4 && k1 < 0.5 + h && (k1 / h - (k1 / h).round()).abs() < 1e-9, "{k1}");
        let mut hits = Vec::new();
        kill.collision_hits(0, 1.0, 2.0, 5.0, &mut hits);
        assert_eq!(hits.len(), 1);
        assert!((hits[0].1[1] + 1.0 - 0.1).abs() < 0.02, "the response puts it at its radius above the floor: {hits:?}");
        // its Collision child: a burst of 3 at the hit
        let mut child = Sim::new(&tag(3.0, 0.0, 100.0, 1.0, 5.0), 4, Rc::new(GameStreams::default()));
        child.attach_to_parent(&json!({"type": 1, "properties": 0, "emitProbability": 1.0}));
        let mut c = Vec::new();
        child.alive_collision(1.8, &[(0, 1.0, 5.0, hits[0].0)], &mut c);
        assert_eq!(c.len(), 3);
        assert!(c.iter().all(|a| (a.birth - (1.0 + hits[0].0)).abs() < 1e-12));
        // without lifetime loss: it lands and rests at its radius above the floor (bounce 0, dampen 0.4)
        let mut rest = falling(0.0, 0.4);
        let st = rest.state(0, 1.0, 2.0, 5.0, &Ctx::identity([0.0, -GRAVITY, 0.0]));
        assert!((st.pos[1] + 1.0 - 0.1).abs() < 0.02, "{:?}", st.pos);
        assert!(rest.kill_age(0, 1.0, 2.0, 5.0).is_infinite());
    }

    /// Orbital velocity (opt-in): a particle leaving the origin at 1 m/s turned about y at pi/2 rad/s follows
    /// q(t) = (integral of R(u) du) v: after 1 s ((1 - cos(pi/2)) / (pi/2), 0, sin(pi/2) / (pi/2)) = (2/pi, 0, 2/pi).
    #[test]
    fn orbital_velocity() {
        let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 1.0});
        t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": std::f64::consts::FRAC_PI_2}});
        let mut s = Sim::new(&t, 1, Rc::new(GameStreams::default()));
        let ctx = Ctx::identity([0.0; 3]);
        let straight = s.state(0, 1.0, 1.0, 10.0, &ctx).pos;
        s.orbital_on = true;
        let p = s.state(0, 1.0, 1.0, 10.0, &ctx).pos;
        let len = (straight[0] * straight[0] + straight[1] * straight[1] + straight[2] * straight[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6, "{straight:?}");
        // |p| = sqrt(2) 2/pi and 45 degrees from the straight path's direction (a direction off the y axis: the
        // emission direction is horizontal here)
        let k = 2.0 / std::f64::consts::PI;
        let pl = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        assert!((pl - (2.0f64).sqrt() * k).abs() < 0.02, "{p:?} {pl}");
        let cos = (p[0] * straight[0] + p[1] * straight[1] + p[2] * straight[2]) / pl;
        assert!((cos - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.02, "{cos}");
        // a World-space system or a world-space VelocityModule orbits the same way in the system's frame; a Custom-space
        // one keeps its line
        for (space, world, orbits) in [(1, false, true), (0, true, true), (1, true, true), (2, false, false)] {
            let mut t2 = t.clone();
            t2["moveWithTransform"] = json!(space);
            t2["modules"]["VelocityModule"]["inWorldSpace"] = json!(world);
            let mut s2 = Sim::new(&t2, 1, Rc::new(GameStreams::default()));
            s2.orbital_on = true;
            let q = s2.state(0, 1.0, 1.0, 10.0, &ctx).pos;
            let want = if orbits { p } else { straight };
            assert!((0..3).all(|a| (q[a] - want[a]).abs() < 1e-9), "{space} {world}: {q:?} {want:?}");
        }
        // ExternalForces on and no field acting: the same orbit
        let mut t3 = t.clone();
        t3["modules"]["ExternalForcesModule"] = json!({"enabled": true});
        let mut s3 = Sim::new(&t3, 1, Rc::new(GameStreams::default()));
        s3.orbital_on = true;
        let q = s3.state(0, 1.0, 1.0, 10.0, &ctx).pos;
        assert!((0..3).all(|a| (q[a] - p[a]).abs() < 1e-9), "{q:?} {p:?}");
    }

    /// A procedurally prewarmed system moves its prewarm-born particles without the speed modifier until the Play, with
    /// it after; a non-procedural (World-space) system with it all along.
    #[test]
    fn procedural_prewarm_ignores_the_speed_modifier() {
        let ctx = Ctx::identity([0.0; 3]);
        let mut t = tag(0.0, 4.0, 100.0, 5.0, 5.0);
        t["prewarm"] = json!(true);
        t["modules"]["VelocityModule"] = json!({"enabled": true, "z": {"m": 1, "s": 5.0, "c": {"k": [[0.0, -0.27, 0.0, -1.1, 0, 0.333333, 0.333333], [0.664, -1.0, -1.1, 0.0, 0, 0.333333, 0.333333]], "pre": 2, "post": 2}}, "speedModifier": {"m": 0, "s": 24.55}});
        let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        assert!(s.procedural_prewarm() && (s.prewarm_span - 5.0).abs() < 1e-12);
        // born 4.5 s before the Play, now 0.5 s after it
        let (birth, age) = (0.5, 5.0 - 0.01);
        let z = s.state(0, birth, age, 5.0, &ctx).pos[2];
        let (zp, zt) = (s.state(0, birth, 4.5, 5.0, &ctx).pos[2], s.state(0, birth, 0.0, 5.0, &ctx).pos[2]);
        let mut w = t.clone();
        w["moveWithTransform"] = json!(1);
        let mut sw = Sim::new(&w, 3, Rc::new(GameStreams::default()));
        assert!(!sw.procedural_prewarm());
        let zw = sw.state(0, birth, age, 5.0, &ctx).pos[2];
        // the prewarm part: the velocity alone (|z| ~ 16); after the Play x 24.55 (0.49 s at ~-5: ~ -60)
        assert!((zp - zt) < -10.0 && (zp - zt) > -25.0, "{zp} {zt}");
        assert!((z - zp) < -50.0 && (z - zp) > -70.0, "{z} {zp}");
        assert!(zw < -300.0, "{zw}");
        // a particle born after the Play: the modifier from its birth
        let born_after = s.state(1, 5.5, 0.5, 5.0, &ctx).pos[2] - s.state(1, 5.5, 0.0, 5.0, &ctx).pos[2];
        let world_after = sw.state(1, 5.5, 0.5, 5.0, &ctx).pos[2] - sw.state(1, 5.5, 0.0, 5.0, &ctx).pos[2];
        assert!((born_after - world_after).abs() < 1e-9, "{born_after} {world_after}");
    }

    /// The force fields' table against a direct step loop in the game's module order (the field's gravity on the step's
    /// start position into the velocity, the orbit's turn, the move), for a World-space system in a rotated, scaled,
    /// moved frame under a rotated, scaled field with a focus radius, and for a Local-space one. A changed set of fields
    /// restarts the tables.
    #[test]
    fn force_field_steps_are_unitys() {
        use crate::field::{Affine, FieldParams};
        // (a mild pull, so the f32 table and this f64 loop stay together)
        let params = Rc::new(FieldParams::parse(&json!({"m_Shape": 0, "m_StartRange": 0.0, "m_EndRange": 5.9, "m_GravityFocus": 0.2, "m_GravityCurve": {"m": 0, "s": 0.02}})));
        // the field: scale 8, turned about y, at (-12, 1, 20)
        let (c, s) = (0.6f64.cos(), 0.6f64.sin());
        let world = Affine([[8.0 * c, 0.0, 8.0 * s, -12.0], [0.0, 8.0, 0.0, 1.0], [-8.0 * s, 0.0, 8.0 * c, 20.0]]);
        let field = ActingField { params: params.clone(), world, inv: world.inverse().unwrap() };
        let mut ctx = Ctx::identity([0.0; 3]);
        ctx.sys_pos = [3.0, 5.0, 26.0];
        ctx.sys_rot = crate::vecmath::quat_from_euler_deg([20.0, 50.0, -10.0]);
        ctx.sys_scale = [2.0, 2.0, 2.0];
        for space in [1, 0] {
            let mut t = tag(0.0, 1.0, 100.0, 12.0, 5.0);
            t["moveWithTransform"] = json!(space);
            t["simulationSpeed"] = json!(1.6);
            t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 3.0});
            t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": 2.5}, "orbitalOffsetX": {"m": 0, "s": 1.5}, "radial": {"m": 0, "s": 0.3}});
            t["modules"]["ExternalForcesModule"] = json!({"enabled": true, "multiplierCurve": {"m": 0, "s": 1.3}, "influenceFilter": 0});
            let mut sim = Sim::new(&t, 3, Rc::new(GameStreams::default()));
            sim.orbital_on = true;
            sim.set_fields(vec![field.clone()], vec![1]);
            let h = orbit_step(1.6);
            let n = 300;
            let got = sim.state(0, 1.0, n as f64 * h, 12.0, &ctx);
            let lin = |sim: &Sim, age: f64| {
                let (mut p, mut v) = ([0.0; 3], [0.0; 3]);
                sim.motion(&sim.entries[0], sim.loop_t(1.0), age, 12.0, &ctx, &mut p, &mut v);
                p
            };
            let q = orbit_turn(&[0.0, 2.5 * h, 0.0]).unwrap();
            let cen = [1.5, 0.0, 0.0];
            let (mut p, mut u) = (lin(&sim, 0.0), [0.0f64; 3]);
            let mut inside = 0;
            for j in 0..n {
                // the field in the world: the particle through the state frame
                let pw = ctx.to_world(&p);
                let pf = field.inv.point(&pw);
                let d = (pf[0] * pf[0] + pf[1] * pf[1] + pf[2] * pf[2]).sqrt();
                if d <= 5.9 {
                    inside += 1;
                    let qw = world.vector(&pf);
                    let dir = if space == 1 {
                        let l = (qw[0] * qw[0] + qw[1] * qw[1] + qw[2] * qw[2]).sqrt();
                        ctx.vector_to_frame(&[qw[0] / l, qw[1] / l, qw[2] / l])
                    } else {
                        let v = ctx.vector_to_frame(&qw);
                        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        [v[0] / l, v[1] / l, v[2] / l]
                    };
                    let sign = if d < 0.2 * 5.9 { -1.0 } else { 1.0 };
                    for a in 0..3 {
                        u[a] += -0.02 * 1.3 * h * 30.0 * sign * dir[a];
                    }
                }
                let mut rel = [p[0] - cen[0], p[1] - cen[1], p[2] - cen[2]];
                quat_rotate(&q, &mut rel);
                let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
                let (a0, a1) = (lin(&sim, j as f64 * h), lin(&sim, (j + 1) as f64 * h));
                p = [0, 1, 2].map(|i| cen[i] + rel[i] + 0.3 * h * rel[i] / len + a1[i] - a0[i] + u[i] * h);
            }
            assert!(inside > 50, "space {space}: the path stays outside the field ({inside} steps in)");
            let d = (0..3).map(|a| (got.pos[a] - p[a]).abs()).fold(0.0, f64::max);
            assert!(d < 2e-3, "space {space}: {:?} vs {p:?}", got.pos);
            let lv = {
                let (mut q0, mut v) = ([0.0; 3], [0.0; 3]);
                sim.motion(&sim.entries[0], sim.loop_t(1.0), n as f64 * h, 12.0, &ctx, &mut q0, &mut v);
                v
            };
            assert!((0..3).all(|a| (got.vel[a] - (lv[a] + u[a])).abs() < 1e-3), "space {space}: velocity {:?} vs {:?} + {u:?}", got.vel, lv);
            // the same set again keeps the table; another set (none) restarts it: the orbit alone
            sim.set_fields(vec![field.clone()], vec![1]);
            assert_eq!(sim.state(0, 1.0, n as f64 * h, 12.0, &ctx).pos, got.pos);
            sim.set_fields(Vec::new(), Vec::new());
            let mut plain = Sim::new(&t, 3, Rc::new(GameStreams::default()));
            plain.orbital_on = true;
            assert_eq!(sim.state(0, 1.0, n as f64 * h, 12.0, &ctx).pos, plain.state(0, 1.0, n as f64 * h, 12.0, &ctx).pos);
        }
    }

    /// One orbital step as UnityPlayer.dll 1.44.1 computes it: the angles a = w h as R = Ry(a.y) Rx(a.x) Rz(a.z) on the
    /// offset from the center, the displacement added to the unturned linear step; the step is a 90 Hz frame times
    /// simulationSpeed, split at maximumParticleDeltaTime 0.3.
    #[test]
    fn orbital_step_is_unitys() {
        let (wh, r): (V3, V3) = ([0.556, -0.33, 0.043], [3.0, -1.5, 2.25]);
        let (cx, sx, cy, sy, cz, sz) = (wh[0].cos(), wh[0].sin(), wh[1].cos(), wh[1].sin(), wh[2].cos(), wh[2].sin());
        // the disassembly's rows
        let m = [
            (sx * sy * sz + cz * cy) * r[0] + (sx * sy * cz - sz * cy) * r[1] + sy * cx * r[2],
            sz * cx * r[0] + cz * cx * r[1] - sx * r[2],
            (sx * cy * sz - cz * sy) * r[0] + (sx * cy * cz + sy * sz) * r[1] + cx * cy * r[2],
        ];
        let mut v = r;
        quat_rotate(&orbit_turn(&wh).unwrap(), &mut v);
        assert!((0..3).all(|a| (v[a] - m[a]).abs() < 1e-12), "{v:?} {m:?}");
        assert!((orbit_step(1.0) - 1.0 / 90.0).abs() < 1e-15 && (orbit_step(1.587) - 1.587 / 90.0).abs() < 1e-15);
        // 39x: 0.433 s per frame, two sub-steps
        assert!((orbit_step(39.0) - 39.0 / 180.0).abs() < 1e-12, "{}", orbit_step(39.0));
        // the table (a particle with a start speed, a constant orbit, a radial velocity: no closed form) equals the
        // map p' = c + R (p - c) + radial h n + v h stepped by hand
        let mut t = tag(0.0, 1.0, 100.0, 10.0, 5.0);
        t["moveWithTransform"] = json!(1);
        t["simulationSpeed"] = json!(1.6);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 0, "s": 9.3});
        t["modules"]["VelocityModule"] = json!({"enabled": true, "inWorldSpace": true, "orbitalX": {"m": 0, "s": 5.56}, "orbitalY": {"m": 0, "s": -3.3}, "orbitalZ": {"m": 0, "s": 0.43}, "orbitalOffsetX": {"m": 0, "s": 39.48}, "orbitalOffsetY": {"m": 0, "s": 7.92}, "orbitalOffsetZ": {"m": 0, "s": 6.59}, "radial": {"m": 0, "s": -2.0}});
        let mut s = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        s.orbital_on = true;
        let ctx = Ctx::identity([0.0; 3]);
        let h = orbit_step(1.6);
        let n = 40;
        let got = s.state(0, 1.0, n as f64 * h, 10.0, &ctx).pos;
        let lin = |age: f64| {
            let mut p = [0.0; 3];
            let mut v = [0.0; 3];
            s.motion(&s.entries[0], s.loop_t(1.0), age, 10.0, &ctx, &mut p, &mut v);
            p
        };
        let (c, q) = ([39.48, 7.92, 6.59], orbit_turn(&[5.56 * h, -3.3 * h, 0.43 * h]).unwrap());
        let mut p = lin(0.0);
        for j in 0..n {
            let mut rel = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            quat_rotate(&q, &mut rel);
            let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
            let (a, b) = (lin(j as f64 * h), lin((j + 1) as f64 * h));
            p = [0, 1, 2].map(|i| c[i] + rel[i] - 2.0 * h * rel[i] / len + b[i] - a[i]);
        }
        assert!((0..3).all(|a| (got[a] - p[a]).abs() < 1e-3), "{got:?} {p:?}");
    }

    /// The noise and orbit prefix tables give a particle's state independent of the order its ages were asked in: frame
    /// by frame, a seek back and forth, or a fresh simulation per age, bit for bit.
    #[test]
    fn tables_are_order_free() {
        let ctx = Ctx::identity([0.0; 3]);
        let mut t = tag(0.0, 4.0, 100.0, 12.0, 5.0);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 3, "n": 0.5, "s": 3.0});
        t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalY": {"m": 0, "s": 0.8}, "orbitalOffsetX": {"m": 0, "s": 2.0}, "radial": {"m": 3, "n": -0.5, "s": 1.5}});
        t["modules"]["NoiseModule"] = json!({"enabled": true, "strength": {"m": 0, "s": 1.5}, "frequency": 0.7, "quality": 2, "octaves": 1, "positionAmount": {"m": 0, "s": 1.0}, "rotationAmount": {"m": 0, "s": 0.5}, "scrollSpeed": {"m": 0, "s": 0.3}});
        let ages: Vec<f64> = (0..1000).map(|i| i as f64 / 90.0).collect();
        let picks = [0usize, 7, 9, 10, 333, 512, 900, 999];
        let mut seq = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        seq.orbital_on = true;
        let mut want = Vec::new();
        for k in 0..5u64 {
            for (i, &age) in ages.iter().enumerate() {
                let st = seq.state(k, 1.0, age, 12.0, &ctx);
                if picks.contains(&i) {
                    want.push((st.pos, st.rot));
                }
            }
        }
        // a fresh system per age, and one asked backwards
        let mut back = Sim::new(&t, 3, Rc::new(GameStreams::default()));
        back.orbital_on = true;
        let mut n = 0;
        for k in 0..5u64 {
            for &i in &picks {
                let mut fresh = Sim::new(&t, 3, Rc::new(GameStreams::default()));
                fresh.orbital_on = true;
                let a = fresh.state(k, 1.0, ages[i], 12.0, &ctx);
                assert_eq!((a.pos, a.rot), want[n], "fresh k {k} age {}", ages[i]);
                // the position alone (trails' earlier points)
                let mut lone = Sim::new(&t, 3, Rc::new(GameStreams::default()));
                lone.orbital_on = true;
                assert_eq!(lone.pos_at(k, 1.0, ages[i], 12.0, &ctx), a.pos);
                n += 1;
            }
            for (j, &i) in picks.iter().enumerate().rev() {
                let b = back.state(k, 1.0, ages[i], 12.0, &ctx);
                assert_eq!((b.pos, b.rot), want[k as usize * picks.len() + j], "backwards k {k} age {}", ages[i]);
            }
        }
    }

    /// An Animator-driven force profile against a fine explicit integration (a ramp from 0.015 to -10 over 0.083 s, held
    /// after; births before, during and after the ramp, the clock's zero).
    #[test]
    fn force_profile_matches_integration() {
        let step = 1.0 / 60.0;
        let force = |t: f64| -> [f64; 3] {
            let r = ((t - 1.0) / 0.083).clamp(0.0, 1.0);
            [0.015 * (1.0 - r), 0.2 * r, 0.02 + (-10.02) * r]
        };
        let samples: Vec<[f64; 3]> = (0..240).map(|i| force(i as f64 * step)).collect();
        let fp = ForceProfile::new(step, samples.clone()).unwrap();
        // the profile's own (linear between samples) force, integrated explicitly
        let lin = |t: f64| -> [f64; 3] {
            if t <= 0.0 {
                return samples[0];
            }
            let x = t / step;
            let i = (x as usize).min(samples.len() - 2);
            if i + 1 >= samples.len() || x >= (samples.len() - 1) as f64 {
                return samples[samples.len() - 1];
            }
            let u = x - i as f64;
            std::array::from_fn(|c| samples[i][c] + (samples[i + 1][c] - samples[i][c]) * u)
        };
        for &(tb, age) in &[(-0.5, 0.4), (-0.2, 3.0), (0.5, 0.6), (0.98, 0.2), (1.03, 1.7), (3.5, 2.0), (4.5, 0.25)] {
            let (d, v) = fp.effect(tb, age);
            let n = 200_000;
            let h = age / n as f64;
            let (mut p, mut w) = ([0.0f64; 3], [0.0f64; 3]);
            for k in 0..n {
                let f0 = lin(tb + k as f64 * h);
                let f1 = lin(tb + (k + 1) as f64 * h);
                for c in 0..3 {
                    let w1 = w[c] + 0.5 * (f0[c] + f1[c]) * h;
                    p[c] += 0.5 * (w[c] + w1) * h;
                    w[c] = w1;
                }
            }
            for c in 0..3 {
                assert!((d[c] - p[c]).abs() < 1e-6, "birth {tb} age {age} axis {c}: displacement {} vs {}", d[c], p[c]);
                assert!((v[c] - w[c]).abs() < 1e-6, "birth {tb} age {age} axis {c}: velocity {} vs {}", v[c], w[c]);
            }
        }
        // a constant force: v = F t, d = F t² / 2
        let c = ForceProfile::new(step, vec![[0.0, -10.0, 0.0]; 3]).unwrap();
        let (d, v) = c.effect(0.3, 1.2);
        assert!((d[1] + 7.2).abs() < 1e-9 && (v[1] + 12.0).abs() < 1e-9, "{d:?} {v:?}");
    }

    /// The constant orbit's closed form gives the step table's positions (an off-centre orbit, a life past the table's
    /// step cap, ages across it), and with a radial velocity the once-evaluated constants give exactly the per-step
    /// evaluation's table.
    #[test]
    fn orbit_closed_form_matches_the_steps() {
        let ctx = Ctx::identity([0.0; 3]);
        let mut t = tag(0.0, 1.0, 100.0, 120.0, 5.0);
        t["modules"]["InitialModule"]["startSpeed"] = json!({"m": 3, "n": 0.5, "s": 3.0});
        t["modules"]["VelocityModule"] = json!({"enabled": true, "orbitalX": {"m": 0, "s": 0.05}, "orbitalY": {"m": 3, "n": 0.2, "s": 0.9}, "orbitalZ": {"m": 0, "s": 0.002}, "orbitalOffsetX": {"m": 0, "s": 6.0}, "orbitalOffsetZ": {"m": 0, "s": -2.5}});
        let mut a = Sim::new(&t, 7, Rc::new(GameStreams::default()));
        a.orbital_on = true;
        let mut b = Sim::new(&t, 7, Rc::new(GameStreams::default()));
        b.orbital_on = true;
        b.orbital.as_mut().unwrap().fixed = false;
        // (the table keeps its offsets in f32: over thousands of steps they drift by ~1e-4 of the radius)
        for k in 0..6u64 {
            for &age in &[0.0, 0.004, 1.3, 17.77, 90.5, 119.99, 120.0] {
                let (p, q) = (a.state(k, 2.0, age, 120.0, &ctx).pos, b.state(k, 2.0, age, 120.0, &ctx).pos);
                let d = (0..3).map(|i| (p[i] - q[i]).abs()).fold(0.0, f64::max);
                let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
                assert!(d < 1e-3 * len.max(1.0), "k {k} age {age}: closed {p:?} steps {q:?}");
            }
        }
        // the closed form against the map iterated in f64
        let (p0, v, h, c, w): (V3, V3, f64, V3, V3) = ([3.0, -1.0, 7.5], [0.4, 2.0, -1.1], 1.0 / 90.0, [6.0, 0.5, -2.5], [0.05 / 90.0, 0.7 / 90.0, 0.002 / 90.0]);
        let ang = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        let (s, cs) = ((0.5 * ang).sin() / ang, (0.5 * ang).cos());
        let q = [w[0] * s, w[1] * s, w[2] * s, cs];
        let mut pp = p0;
        for n in 1..=9000 {
            // Unity's order: the step's start turned, its linear motion added unturned
            let mut rel = [0, 1, 2].map(|i| pp[i] - c[i]);
            quat_rotate(&q, &mut rel);
            pp = [0, 1, 2].map(|i| c[i] + rel[i] + v[i] * h);
            if n % 1500 == 0 {
                let off = orbit_closed(n as f64, &p0, &v, h, &c, &w, ang, Some(&q));
                let lin = [0, 1, 2].map(|i| p0[i] + n as f64 * v[i] * h);
                let d = (0..3).map(|i| (lin[i] + off[i] - pp[i]).abs()).fold(0.0, f64::max);
                assert!(d < 1e-9, "n {n}: {d}");
            }
        }
        // a radial velocity: the table either way, bit for bit
        t["modules"]["VelocityModule"]["radial"] = json!({"m": 3, "n": -2.0, "s": 4.0});
        let mut a = Sim::new(&t, 7, Rc::new(GameStreams::default()));
        a.orbital_on = true;
        let mut b = Sim::new(&t, 7, Rc::new(GameStreams::default()));
        b.orbital_on = true;
        b.orbital.as_mut().unwrap().fixed = false;
        for k in 0..4u64 {
            for &age in &[0.5, 33.3, 119.0] {
                assert_eq!(a.state(k, 2.0, age, 120.0, &ctx).pos, b.state(k, 2.0, age, 120.0, &ctx).pos, "k {k} age {age}");
            }
        }
    }
}
