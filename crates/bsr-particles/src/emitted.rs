//! Systems a script feeds with `ParticleSystem.Emit(EmitParams, count)`: NoteCutParticlesEffect's
//! sparkles and BombExplosionEffect's explosion, op by op in f32 as UnityPlayer.dll 1.44.1 runs
//! them.
//!
//! Such a system plays from the level's SetSeed on and never restarts, so its two 4-lane RandN
//! streams (InitialModule's and ShapeModule's, lane L = InitState(seed + 367·L)) run through every
//! emit of the level. A census over the frame grid (start draws and ages only) records each emit's
//! stream states and how many of its particles the cap let in; the drawn particles are simulated
//! from the emits still alive, stepped on from a cached frame while playing.

use crate::curve::{Gradient, OptimizedGradient};
use crate::noise::{field, NoiseParams};
use crate::rng::{init_state, xorshift, GAME_HASH_ROTATION, GAME_HASH_START_SPEED};

pub type Vec3f = [f32; 3];

/// 100 · (1 + 2⁻²³): ParticleSystem's age clamp.
const PERCENT_MAX: f32 = f32::from_bits(0x42c8_0001);
const NORMALIZE_EPSILON: f32 = 1e-30;
const DRAG_EPSILON: f32 = 1e-15;
const MIN_LIFETIME: f32 = 1e-5;
const UNIT_SCALE: f32 = f32::from_bits(0x3400_0001);
const INV_TWO_PI: f32 = f32::from_bits(0x3e22_f983);
const TWO_PI: f32 = f32::from_bits(0x40c9_0fdb);
const DEG_TO_RAD: f32 = f32::from_bits(0x3c8e_fa35);
/// BurstSpread's reciprocal: rcpps, then Newton steps with 2 + 2⁻²² and 2.
const NEWTON_FIRST: f32 = f32::from_bits(0x4000_0002);
/// StartCone's disc: ρ² = lerp(1, max(0.001, 1 − radius thickness), u), the inner fraction neither
/// squared (as StartCircle's) nor ever 0.
const CONE_INNER_FRACTION: f32 = 0.001;
/// A cached state further back is rebuilt from the live emits instead of stepped on.
const MAX_CATCH_UP_FRAMES: usize = 240;

/// RandN: four xorshift128 lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lanes([[u32; 4]; 4]);

impl Lanes {
    /// Lane L = InitState(seed + 367·L).
    pub fn new(seed: u32) -> Lanes {
        Lanes(std::array::from_fn(|l| {
            init_state(seed.wrapping_add(367 * l as u32))
        }))
    }

    fn next(&mut self) -> [u32; 4] {
        let mut out = [0; 4];
        for (o, lane) in out.iter_mut().zip(&mut self.0) {
            *o = xorshift(lane);
        }
        out
    }

    fn uniform(&mut self) -> [f32; 4] {
        self.next().map(unit)
    }

    fn skip(&mut self, draws: usize) {
        for _ in 0..draws {
            self.next();
        }
    }
}

fn unit(w: u32) -> f32 {
    (w & 0x7f_ffff) as f32 * UNIT_SCALE
}

/// GenerateRandom(seed): a fresh RandN's output `n`.
fn generate_unit(seed: u32, n: usize) -> f32 {
    let mut state = init_state(seed);
    let mut w = 0;
    for _ in 0..=n {
        w = xorshift(&mut state);
    }
    unit(w)
}

/// The player's polynomial sin(2π·t) for t in [-0.25, 0.25].
fn sin_turn(t: f32) -> f32 {
    let s = t * t;
    let a = f32::from_bits(0xc225_5ddc) * s + f32::from_bits(0x40c9_0fda);
    let b = f32::from_bits(0xc299_2322) * s + f32::from_bits(0x42a3_3422);
    let s2 = s * s;
    ((b * s2 + a) + (s2 * s2) * f32::from_bits(0x421e_a0cd)) * t
}

/// (cos θ, sin θ) as the shape code computes them.
fn cos_sin(theta: f32) -> (f32, f32) {
    let a = INV_TWO_PI * theta;
    let cos_t = 0.25 - (a - a.round_ties_even()).abs();
    let b = a + -0.25;
    let sin_t = 0.25 - (b - b.round_ties_even()).abs();
    (sin_turn(cos_t), sin_turn(sin_t))
}

/// StartSphere's cube root: a polynomial log2 / exp2 (up to 0.55 % high between powers of 8).
fn cube_root(v: f32) -> f32 {
    let bits = v.to_bits();
    let exponent = ((bits as i32) >> 23) as f32 - 127.0;
    let m = f32::from_bits((bits & 0x807f_ffff) | 0x3f80_0000) - 1.0;
    let linear = exponent + m * f32::from_bits(0x3fb8_0d57);
    let q = m * f32::from_bits(0x3e47_0bd9) + f32::from_bits(0xbf21_dda4);
    let log2 = (m * m) * q + linear;
    let y = (log2 * f32::from_bits(0x3eaa_aaab)).max(-127.0);
    let r = y.round_ties_even();
    let floor = if y < r { r - 1.0 } else { r };
    let f = y - floor;
    let p = f32::from_bits(0x3f2e_a941) * f + 1.0;
    let q2 = (f * f) * f32::from_bits(0x3ea2_ad7f);
    f32::from_bits(((floor as i32 + 127) << 23) as u32) * (q2 + p)
}

/// RandomUnitVectorWithAngle: z = 2u − 1 around the angle.
fn unit_vector_with_angle(angle: f32, u: f32) -> Vec3f {
    let z = 2.0 * u - 1.0;
    let r = (1.0 - z * z).sqrt();
    let (c, s) = cos_sin(angle);
    [c * r, s * r, z]
}

/// RandomUnitVector for the four lanes: two draws.
fn random_unit_vectors(lanes: &mut Lanes) -> [Vec3f; 4] {
    let angle = lanes.uniform().map(|u| u * TWO_PI);
    let z = lanes.uniform();
    std::array::from_fn(|l| unit_vector_with_angle(angle[l], z[l]))
}

/// BurstSpread's step: 1 / count over a full circle, else 1 / max(count − 1, 1).
fn burst_factor(arc_degrees: f32, count: u32) -> f32 {
    let n = if arc_degrees == 360.0 {
        count
    } else {
        count.saturating_sub(1).max(1)
    } as f32;
    // rcpps's estimate taken exact
    let r0 = 1.0 / n;
    let r1 = (NEWTON_FIRST - n * r0) * r0;
    let r2 = r1 * (2.0 - r1 * n);
    if r2.is_nan() {
        r0
    } else {
        r2
    }
}

fn add3(a: Vec3f, b: Vec3f) -> Vec3f {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn squared_length(v: Vec3f) -> f32 {
    (v[2] * v[2] + v[1] * v[1]) + v[0] * v[0]
}

/// EmitterStoreData's normalize: +Z below 1e-30.
fn normalize_or_forward(v: Vec3f) -> Vec3f {
    let len2 = squared_length(v);
    if NORMALIZE_EPSILON < len2 {
        let inv = 1.0 / len2.sqrt();
        [inv * v[0], inv * v[1], inv * v[2]]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// float3x3 · v (columns).
fn rotate(m: &[Vec3f; 3], v: Vec3f) -> Vec3f {
    std::array::from_fn(|i| (m[1][i] * v[1] + m[2][i] * v[2]) + m[0][i] * v[0])
}

/// The shape's affine on a position (no translation).
fn place(m: &[Vec3f; 3], v: Vec3f) -> Vec3f {
    std::array::from_fn(|i| ((m[2][i] * v[2] + 0.0) + m[1][i] * v[1]) + m[0][i] * v[0])
}

const IDENTITY: [Vec3f; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// 8-bit color times a gradient byte.
fn modulate(color: [u8; 4], gradient: [i32; 4]) -> [u8; 4] {
    std::array::from_fn(|i| {
        let v = color[i] as i32 * gradient[i] + 128;
        ((v + (v >> 8)) >> 8) as u8
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EmitShape {
    /// Circle with arc mode BurstSpread (spread 0): particle i of n at i / (n − 1) of the arc.
    BurstArc {
        radius: f32,
        radius_thickness: f32,
        arc_degrees: f32,
    },
    Sphere {
        radius: f32,
        radius_thickness: f32,
    },
    /// Cone from its base, radius thickness 1 and a random full arc: the direction leans out by
    /// the angle at the base's rim.
    Cone {
        radius: f32,
        angle_degrees: f32,
    },
}

impl EmitShape {
    /// The shape's own draws per group of four.
    fn draws(self) -> usize {
        match self {
            EmitShape::BurstArc { .. } => 1,
            EmitShape::Sphere { .. } => 3,
            EmitShape::Cone { .. } => 2,
        }
    }
}

/// RotationBySpeed-free RotationModule with separate axes, each random between two constants
/// (rad/s) on one draw.
pub type AngularVelocityRange = [[f32; 2]; 3];

/// ClampVelocityModule: one magnitude, not in world space, drag multiplied by neither size nor
/// velocity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitVelocity {
    pub magnitude: f32,
    pub dampen: f32,
    pub drag: f32,
}

/// NoiseModule without separate axes, damping or remapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub strength: f32,
    pub position_amount: f32,
    pub scroll_speed: f32,
    pub frequency: f32,
    pub octaves: i64,
    pub octave_multiplier: f32,
    pub octave_scale: f32,
    /// 2: 3D, else 2D.
    pub quality: i64,
}

/// A white gradient's alpha keys: (u16 time, alpha).
pub type AlphaKeys = Vec<(u16, f32)>;

#[derive(Clone, Debug)]
pub struct SystemSettings {
    pub max_particles: u32,
    /// TwoConstants (min, max); an emit may set its own.
    pub start_lifetime: [f32; 2],
    pub start_speed: [f32; 2],
    /// TwoConstants (min, max).
    pub start_size: [f32; 2],
    /// Physics.gravity.y · gravityModifier.
    pub gravity: f32,
    pub size_over_lifetime: Option<crate::Curve>,
    pub rotation_over_lifetime: Option<AngularVelocityRange>,
    /// The main module's start color, for emits that set none.
    pub start_color: [u8; 4],
    pub shape: EmitShape,
    /// ShapeModule.alignToDirection: the particles rotate in 3D, three rotation draws per group.
    pub align_to_direction: bool,
    pub random_direction: f32,
    pub color_over_lifetime: AlphaKeys,
    /// Alpha keys over the speed range (min, max).
    pub color_by_speed: Option<(AlphaKeys, [f32; 2])>,
    pub limit_velocity: Option<LimitVelocity>,
    pub noise: Option<Noise>,
    pub seed: u32,
}

fn white_gradient(keys: &[(u16, f32)]) -> OptimizedGradient {
    OptimizedGradient::new(&Gradient {
        color: vec![[0.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]],
        alpha: keys
            .iter()
            .map(|&(t, a)| [t as f64 / 65535.0, a as f64])
            .collect(),
        mode: 0,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emit {
    /// Its frame on the grid.
    pub frame: usize,
    /// Emitted after that frame's update (a harness freeze's first frozen frame).
    pub after_update: bool,
    /// EmitParams.position, in simulation space.
    pub position: Vec3f,
    /// The ShapeModule rotation set for it, as columns; None: the identity.
    pub shape_rotation: Option<[Vec3f; 3]>,
    pub count: u32,
    /// EmitParams.startColor; None: the main module's, one more draw per group.
    pub color: Option<[u8; 4]>,
    /// The main module's startLifetime set for it.
    pub lifetime: Option<[f32; 2]>,
    /// The caller's.
    pub tag: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: Vec3f,
    pub velocity: Vec3f,
    /// The last update's noise velocity.
    pub animated_velocity: Vec3f,
    /// Age in percent of the lifetime.
    pub percent: f32,
    pub inv_lifetime: f32,
    pub lifetime: f32,
    pub start_color: [u8; 4],
    pub start_size: f32,
    /// rotation3D (radians, Euler).
    pub rotation: Vec3f,
    pub angular_velocity: Vec3f,
    pub random_seed: u32,
    /// Its emit and its index there.
    pub emit: u32,
    pub index: u32,
}

impl Particle {
    pub fn total_velocity(&self) -> Vec3f {
        add3(self.velocity, self.animated_velocity)
    }

    pub fn age(&self) -> f32 {
        self.percent / 100.0 * self.lifetime
    }
}

/// Each emit's stream states before it, its particles admitted by the cap and the last frame any
/// of them is drawn at.
#[derive(Clone, Copy, Debug)]
pub struct EmitRecord {
    pub initial: Lanes,
    pub shape: Lanes,
    pub count_before: u32,
    pub accepted: u32,
    /// usize::MAX while one lives at the census's end.
    pub last_frame: usize,
}

struct Start {
    seed: u32,
    lifetime: f32,
    size: f32,
}

/// InitialModule::StartExternal: attribute by attribute, one draw per group of the requested count
/// (three for a 3D rotation), before the cap.
fn start_draws(lanes: &mut Lanes, settings: &SystemSettings, emit: &Emit) -> Vec<Start> {
    let groups = emit.count.div_ceil(4) as usize;
    let rotation_draws = if settings.align_to_direction { 3 } else { 1 };
    lanes.skip(rotation_draws * groups);
    let [size_min, size_max] = settings.start_size;
    let sizes: Vec<f32> = (0..groups)
        .flat_map(|_| lanes.uniform())
        .map(|u| (size_max - size_min) * u + size_min)
        .collect();
    if emit.color.is_none() {
        lanes.skip(groups);
    }
    let seeds: Vec<u32> = (0..groups).flat_map(|_| lanes.next()).collect();
    let [min, max] = emit.lifetime.unwrap_or(settings.start_lifetime);
    (0..groups)
        .flat_map(|_| lanes.uniform())
        .zip(seeds)
        .zip(sizes)
        .map(|((u, seed), size)| Start {
            seed,
            lifetime: ((max - min) * u + min).max(MIN_LIFETIME),
            size,
        })
        .collect()
}

/// alignToDirection's rotation3D: LookRotation's pitch and yaw of the direction with z mirrored
/// (measured on the game's DebrisPS).
fn aligned_rotation(d: Vec3f) -> Vec3f {
    [-d[1].clamp(-1.0, 1.0).asin(), d[0].atan2(-d[2]), 0.0]
}

#[derive(Clone, Copy)]
struct Aging {
    percent: f32,
    inv_lifetime: f32,
    emit: u32,
}

#[derive(Clone, Default)]
struct Census {
    frames: usize,
    emits: usize,
    initial: Option<Lanes>,
    shape: Option<Lanes>,
    alive: Vec<Aging>,
    alive_per_emit: Vec<u32>,
    scroll: f32,
    /// Per frame: the scroll its update used, NaN without an update.
    scrolls: Vec<f32>,
    scroll_after: Vec<f32>,
    counts: Vec<u32>,
    records: Vec<EmitRecord>,
}

#[derive(Clone)]
struct State {
    frame: usize,
    particles: Vec<Particle>,
}

pub struct EmittedSystem {
    settings: SystemSettings,
    color_over_lifetime: OptimizedGradient,
    color_by_speed: Option<(OptimizedGradient, [f32; 2])>,
    noise: Option<(Noise, NoiseParams)>,
    noise_offset: Vec3f,
    /// Each frame's Time.deltaTime.
    dts: Vec<f32>,
    emits: Vec<Emit>,
    census: Census,
    cache: Option<State>,
}

impl EmittedSystem {
    pub fn new(settings: SystemSettings, dts: Vec<f32>) -> EmittedSystem {
        let noise_offset = std::array::from_fn(|i| 100.0 * generate_unit(settings.seed, i));
        EmittedSystem {
            color_over_lifetime: white_gradient(&settings.color_over_lifetime),
            color_by_speed: settings
                .color_by_speed
                .as_ref()
                .map(|(keys, range)| (white_gradient(keys), *range)),
            noise: settings.noise.map(|n| {
                (
                    n,
                    NoiseParams {
                        frequency: n.frequency as f64,
                        octaves: n.octaves,
                        octave_multiplier: n.octave_multiplier as f64,
                        octave_scale: n.octave_scale as f64,
                        quality: n.quality,
                    },
                )
            }),
            noise_offset,
            settings,
            dts,
            emits: Vec::new(),
            census: Census::default(),
            cache: None,
        }
    }

    pub fn settings(&self) -> &SystemSettings {
        &self.settings
    }

    pub fn emits(&self) -> &[Emit] {
        &self.emits
    }

    pub fn frames(&self) -> usize {
        self.dts.len()
    }

    /// Emits come in grid order; one the census already passed restarts it.
    pub fn push_emit(&mut self, emit: Emit) {
        let key = |e: &Emit| (e.frame, e.after_update);
        let at = self.emits.partition_point(|e| key(e) <= key(&emit));
        let passed = emit.frame < self.census.frames || at < self.census.emits;
        self.emits.insert(at, emit);
        if passed {
            self.restart();
        }
    }

    /// The grid's deltaTimes from frame `from` on are `dts` (the frames streamed in since).
    pub fn replace_frames(&mut self, from: usize, dts: &[f32]) {
        self.dts.truncate(from);
        self.dts.extend_from_slice(dts);
        if self.census.frames > from {
            self.restart();
        }
    }

    /// Drops the emits at frame `frame` and later.
    pub fn remove_emits_from(&mut self, frame: usize) {
        let keep = self.emits.partition_point(|e| e.frame < frame);
        if keep == self.emits.len() {
            return;
        }
        self.emits.truncate(keep);
        if keep < self.census.emits {
            self.restart();
        }
    }

    fn restart(&mut self) {
        self.census = Census::default();
        self.cache = None;
    }

    pub fn record(&mut self, emit: usize) -> Option<&EmitRecord> {
        let frame = self.emits.get(emit)?.frame;
        self.advance_census(frame + 1);
        self.census.records.get(emit)
    }

    /// The live particles at song frame `frame` (after its update and emits), then `partial_dt`
    /// seconds on, sorted by emit and index.
    pub fn particles_at(&mut self, frame: usize, partial_dt: f32, out: &mut Vec<Particle>) {
        out.clear();
        if self.dts.is_empty() {
            return;
        }
        let frame = frame.min(self.dts.len() - 1);
        self.advance_census(frame + 1);
        let state = match self.cache.take() {
            Some(mut s) if s.frame <= frame && frame - s.frame <= MAX_CATCH_UP_FRAMES => {
                for k in s.frame + 1..=frame {
                    self.step_frame(&mut s.particles, k, None);
                }
                s.frame = frame;
                s
            }
            _ => self.rebuild(frame),
        };
        out.extend_from_slice(&state.particles);
        self.cache = Some(state);
        if partial_dt > 0.0 && !out.is_empty() {
            let scroll = self.census.scroll_after[frame]
                + self
                    .noise
                    .as_ref()
                    .map_or(0.0, |(n, _)| n.scroll_speed * partial_dt);
            self.update(out, partial_dt, scroll);
        }
        out.sort_unstable_by_key(|p| (p.emit, p.index));
    }

    /// Every particle after frame `frame` in the game's array order, simulated from the level's
    /// start (diagnostics).
    pub fn ordered_at(&mut self, frame: usize) -> Vec<Particle> {
        let mut particles = Vec::new();
        if self.dts.is_empty() {
            return particles;
        }
        let frame = frame.min(self.dts.len() - 1);
        self.advance_census(frame + 1);
        for k in 0..=frame {
            self.step_frame(&mut particles, k, None);
        }
        particles
    }

    /// The live count after frame `frame`.
    pub fn census_count(&mut self, frame: usize) -> usize {
        if self.dts.is_empty() {
            return 0;
        }
        let frame = frame.min(self.dts.len() - 1);
        self.advance_census(frame + 1);
        self.census.counts[frame] as usize
    }

    /// SizeModule on the start size.
    pub fn size(&self, p: &Particle) -> f32 {
        self.settings
            .size_over_lifetime
            .as_ref()
            .map_or(p.start_size, |c| {
                p.start_size * c.eval((p.percent / 100.0) as f64) as f32
            })
    }

    /// ColorModule, then ColorBySpeedModule, on the start color.
    pub fn color(&self, p: &Particle) -> [u8; 4] {
        let mut c = modulate(
            p.start_color,
            self.color_over_lifetime.eval((p.percent / 100.0) as f64),
        );
        if let Some((gradient, [min, max])) = &self.color_by_speed {
            let speed = squared_length(p.total_velocity()).sqrt();
            let x = ((speed - min) / (max - min)).clamp(0.0, 1.0);
            c = modulate(c, gradient.eval(x as f64));
        }
        c
    }

    fn advance_census(&mut self, through: usize) {
        let through = through.min(self.dts.len());
        let c = &mut self.census;
        let initial = c
            .initial
            .get_or_insert_with(|| Lanes::new(self.settings.seed));
        let mut initial = *initial;
        let mut shape = *c
            .shape
            .get_or_insert_with(|| Lanes::new(self.settings.seed));
        let scroll_speed = self.noise.as_ref().map_or(0.0, |(n, _)| n.scroll_speed);
        while c.frames < through {
            let k = c.frames;
            Self::census_emits(
                c,
                &self.emits,
                &self.settings,
                &mut initial,
                &mut shape,
                k,
                false,
            );
            let dt = self.dts[k];
            if c.alive.is_empty() || dt == 0.0 {
                c.scrolls.push(f32::NAN);
            } else {
                c.scroll += scroll_speed * dt;
                c.scrolls.push(c.scroll);
                let step = 100.0 * dt;
                let mut i = 0;
                while i < c.alive.len() {
                    let a = &mut c.alive[i];
                    a.percent = (a.percent + a.inv_lifetime * step).min(PERCENT_MAX);
                    if a.percent > 100.0 {
                        let e = a.emit as usize;
                        c.alive.swap_remove(i);
                        c.alive_per_emit[e] -= 1;
                        if c.alive_per_emit[e] == 0 {
                            c.records[e].last_frame = k.wrapping_sub(1);
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            c.scroll_after.push(c.scroll);
            Self::census_emits(
                c,
                &self.emits,
                &self.settings,
                &mut initial,
                &mut shape,
                k,
                true,
            );
            c.counts.push(c.alive.len() as u32);
            c.frames += 1;
        }
        c.initial = Some(initial);
        c.shape = Some(shape);
    }

    fn census_emits(
        c: &mut Census,
        emits: &[Emit],
        settings: &SystemSettings,
        initial: &mut Lanes,
        shape: &mut Lanes,
        frame: usize,
        after_update: bool,
    ) {
        while let Some(emit) = emits
            .get(c.emits)
            .filter(|e| e.frame == frame && e.after_update == after_update)
        {
            let record_initial = *initial;
            let record_shape = *shape;
            let count_before = c.alive.len() as u32;
            let starts = start_draws(initial, settings, emit);
            let accepted = if count_before >= settings.max_particles {
                0
            } else {
                emit.count.min(settings.max_particles - count_before)
            };
            let per_group = settings.shape.draws()
                + if settings.random_direction > 0.0 {
                    2
                } else {
                    0
                };
            shape.skip(accepted.div_ceil(4) as usize * per_group);
            c.alive
                .extend(starts.iter().take(accepted as usize).map(|s| Aging {
                    percent: 0.0,
                    inv_lifetime: 1.0 / s.lifetime,
                    emit: c.emits as u32,
                }));
            c.alive_per_emit.push(accepted);
            c.records.push(EmitRecord {
                initial: record_initial,
                shape: record_shape,
                count_before,
                accepted,
                last_frame: if accepted > 0 { usize::MAX } else { 0 },
            });
            c.emits += 1;
        }
    }

    /// The emits with a particle drawn at `frame`, simulated from the first of them.
    fn rebuild(&self, frame: usize) -> State {
        let live: Vec<bool> = self.census.records[..self.census.emits]
            .iter()
            .zip(&self.emits)
            .map(|(r, e)| e.frame <= frame && r.accepted > 0 && r.last_frame >= frame)
            .collect();
        let mut particles = Vec::new();
        if let Some(first) = live.iter().position(|&l| l) {
            for k in self.emits[first].frame..=frame {
                self.step_frame(&mut particles, k, Some(&live));
            }
        }
        State { frame, particles }
    }

    /// Frame `k`: its emits, the update (with particles), its emits after the update.
    fn step_frame(&self, particles: &mut Vec<Particle>, k: usize, only: Option<&[bool]>) {
        let lo = self.emits.partition_point(|e| e.frame < k);
        let hi = self.emits.partition_point(|e| e.frame <= k);
        let wanted = |e: usize| only.is_none_or(|o| o.get(e).copied().unwrap_or(false));
        for e in lo..hi {
            if !self.emits[e].after_update && wanted(e) {
                self.spawn(e, particles);
            }
        }
        // a frozen frame's re-clamp moves a velocity by an ulp at most
        if !particles.is_empty() && self.dts[k] != 0.0 {
            self.update(particles, self.dts[k], self.census.scrolls[k]);
        }
        for e in lo..hi {
            if self.emits[e].after_update && wanted(e) {
                self.spawn(e, particles);
            }
        }
    }

    /// Shape draws before emit `emit` (diagnostics).
    pub fn shape_draws_before(&mut self, emit: usize) -> usize {
        let frame = self.emits.get(emit).map_or(0, |e| e.frame);
        self.advance_census(frame + 1);
        let per_group = self.settings.shape.draws()
            + if self.settings.random_direction > 0.0 {
                2
            } else {
                0
            };
        self.census.records[..emit]
            .iter()
            .map(|r| r.accepted.div_ceil(4) as usize * per_group)
            .sum()
    }

    /// Particle `index` of emit `emit` had the shape stream stood `shape_draws` draws in, stepped
    /// alone to frame `frame` (diagnostics).
    pub fn particle_with_shape_draws(
        &mut self,
        emit: usize,
        index: u32,
        shape_draws: usize,
        frame: usize,
    ) -> Option<Particle> {
        let e = self.emits.get(emit)?;
        let start_frame = e.frame;
        let after_update = e.after_update;
        self.advance_census(frame + 1);
        let mut shape = Lanes::new(self.settings.seed);
        shape.skip(shape_draws);
        let mut all = Vec::new();
        self.spawn_with(emit, shape, &mut all);
        let mut one: Vec<Particle> = all.into_iter().filter(|p| p.index == index).collect();
        for k in start_frame..=frame {
            if k == start_frame && after_update {
                continue;
            }
            if !one.is_empty() && self.dts[k] != 0.0 {
                self.update(&mut one, self.dts[k], self.census.scrolls[k]);
            }
        }
        one.pop()
    }

    /// ShapeModule start and EmitterStoreData per group of four, then StartVelocity.
    fn spawn(&self, e: usize, out: &mut Vec<Particle>) {
        self.spawn_with(e, self.census.records[e].shape, out);
    }

    fn spawn_with(&self, e: usize, mut shape: Lanes, out: &mut Vec<Particle>) {
        let emit = &self.emits[e];
        let record = &self.census.records[e];
        let mut initial = record.initial;
        let starts = start_draws(&mut initial, &self.settings, emit);
        let n = record.accepted;
        let rotation = emit.shape_rotation.unwrap_or(IDENTITY);
        let color = emit.color.unwrap_or(self.settings.start_color);
        let [speed_min, speed_max] = self.settings.start_speed;
        for g in 0..n.div_ceil(4) as usize {
            let (positions, directions) = self.shape_group(&mut shape, g, n);
            let random =
                (self.settings.random_direction > 0.0).then(|| random_unit_vectors(&mut shape));
            for l in 0..4 {
                let index = 4 * g + l;
                if index >= n as usize {
                    continue;
                }
                let mut d = normalize_or_forward(directions[l]);
                if let Some(r) = random {
                    let a = self.settings.random_direction;
                    d = std::array::from_fn(|i| (r[l][i] - d[i]) * a + d[i]);
                }
                let d = rotate(&rotation, d);
                let p = place(&rotation, positions[l]);
                let start = &starts[index];
                let u = generate_unit(start.seed.wrapping_add(GAME_HASH_START_SPEED), 0);
                let speed = (speed_max - speed_min) * u + speed_min;
                let v = normalize_or_forward(d);
                let angular_velocity = self.settings.rotation_over_lifetime.map_or([0.0; 3], |r| {
                    let u = generate_unit(start.seed.wrapping_add(GAME_HASH_ROTATION), 0);
                    r.map(|[min, max]| (max - min) * u + min)
                });
                out.push(Particle {
                    position: add3(emit.position, p),
                    velocity: v.map(|x| x * speed),
                    animated_velocity: [0.0; 3],
                    percent: 0.0,
                    inv_lifetime: 1.0 / start.lifetime,
                    lifetime: start.lifetime,
                    start_color: color,
                    start_size: start.size,
                    rotation: if self.settings.align_to_direction {
                        aligned_rotation(v)
                    } else {
                        [0.0; 3]
                    },
                    angular_velocity,
                    random_seed: start.seed,
                    emit: e as u32,
                    index: index as u32,
                });
            }
        }
    }

    fn shape_group(&self, lanes: &mut Lanes, g: usize, n: u32) -> ([Vec3f; 4], [Vec3f; 4]) {
        let mut positions = [[0.0; 3]; 4];
        let mut directions = [[0.0; 3]; 4];
        match self.settings.shape {
            EmitShape::BurstArc {
                radius,
                radius_thickness,
                arc_degrees,
            } => {
                let arc = arc_degrees * DEG_TO_RAD;
                let factor = burst_factor(arc_degrees, n);
                let inner = (1.0 - radius_thickness) * (1.0 - radius_thickness);
                let u = lanes.uniform();
                for l in 0..4 {
                    let angle = ((4 * g + l) as f32 * factor) * arc;
                    let r = radius * ((1.0 - inner) * u[l] + inner).sqrt();
                    let (c, s) = cos_sin(angle);
                    positions[l] = [r * c, r * s, 0.0];
                    directions[l] = [c, s, 0.0];
                }
            }
            EmitShape::Cone {
                radius,
                angle_degrees,
            } => {
                let arc = 360.0 * DEG_TO_RAD;
                let (cos_angle, sin_angle) = cos_sin(angle_degrees * DEG_TO_RAD);
                let angle = lanes.uniform();
                let disc = lanes.uniform();
                for l in 0..4 {
                    let (c, s) = cos_sin(angle[l] * arc);
                    let rho = (CONE_INNER_FRACTION * disc[l] + (1.0 - disc[l])).sqrt();
                    let (x, y) = (c * rho, s * rho);
                    positions[l] = [x * radius, y * radius, 0.0];
                    directions[l] = [sin_angle * x, sin_angle * y, cos_angle];
                }
            }
            EmitShape::Sphere {
                radius,
                radius_thickness,
            } => {
                let arc = 360.0 * DEG_TO_RAD;
                let inner = (3.0 * (1.0 - radius_thickness).ln()).exp();
                let angle = lanes.uniform();
                let z = lanes.uniform();
                let shell = lanes.uniform();
                for l in 0..4 {
                    let d = unit_vector_with_angle(angle[l] * arc, z[l]);
                    let r = cube_root(inner * shell[l] + (1.0 - shell[l]) * 1.0) * radius;
                    positions[l] = d.map(|x| r * x);
                    directions[l] = d;
                }
            }
        }
        (positions, directions)
    }

    /// Noise, ClampVelocity (dampen, drag), the age, the position; the dead removed from the last.
    fn update(&self, particles: &mut Vec<Particle>, dt: f32, scroll: f32) {
        match &self.noise {
            Some((n, params)) => {
                let o = self.noise_offset;
                for p in particles.iter_mut() {
                    let f = field(
                        params,
                        (p.position[0] + o[0]) as f64,
                        (p.position[1] + o[1]) as f64,
                        (p.position[2] + o[2]) as f64,
                        scroll as f64,
                    );
                    p.animated_velocity = f.map(|x| (x as f32 * n.strength) * n.position_amount);
                }
            }
            None => particles
                .iter_mut()
                .for_each(|p| p.animated_velocity = [0.0; 3]),
        }
        if let Some(limit) = self.settings.limit_velocity {
            let damp = 1.0 - ((1.0 - limit.dampen) as f64).powf((dt.abs() * 30.0) as f64) as f32;
            for p in particles.iter_mut() {
                let total = p.total_velocity();
                let len2 = squared_length(total);
                let len = len2.sqrt().abs();
                let dir = if NORMALIZE_EPSILON < len2 {
                    let inv = 1.0 / len2.sqrt();
                    total.map(|x| inv * x)
                } else {
                    [0.0; 3]
                };
                let target = if limit.magnitude < len {
                    len + (limit.magnitude - len) * damp
                } else {
                    len
                };
                p.velocity = std::array::from_fn(|i| target * dir[i] - p.animated_velocity[i]);
            }
            if limit.drag != 0.0 {
                let k = limit.drag * dt;
                for p in particles.iter_mut() {
                    let total = p.total_velocity();
                    let speed = squared_length(total).sqrt();
                    let dir = if speed > DRAG_EPSILON {
                        total.map(|x| x / speed)
                    } else {
                        [0.0; 3]
                    };
                    let slowed = (speed - k).max(0.0);
                    p.velocity = std::array::from_fn(|i| slowed * dir[i] - p.animated_velocity[i]);
                }
            }
        }
        if self.settings.gravity != 0.0 {
            let g = self.settings.gravity * dt;
            particles.iter_mut().for_each(|p| p.velocity[1] += g);
        }
        let step = 100.0 * dt;
        for p in particles.iter_mut() {
            p.percent = (p.percent + p.inv_lifetime * step).min(PERCENT_MAX);
            let v = p.total_velocity();
            p.position = std::array::from_fn(|i| p.position[i] + v[i] * dt);
            p.rotation = std::array::from_fn(|i| p.rotation[i] + p.angular_velocity[i] * dt);
        }
        let mut i = 0;
        while i < particles.len() {
            if particles[i].percent > 100.0 {
                particles.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sparkles() -> SystemSettings {
        SystemSettings {
            max_particles: 500,
            start_lifetime: [0.8, 1.2],
            start_speed: [5.0, 15.0],
            start_size: [0.015; 2],
            gravity: 0.0,
            size_over_lifetime: None,
            rotation_over_lifetime: None,
            start_color: [255; 4],
            shape: EmitShape::BurstArc {
                radius: 0.5,
                radius_thickness: 1.0,
                arc_degrees: 130.0,
            },
            align_to_direction: true,
            random_direction: 0.05,
            color_over_lifetime: vec![(0, 0.0), (1966, 1.0), (65535, 0.0)],
            color_by_speed: None,
            limit_velocity: Some(LimitVelocity {
                magnitude: 1.0,
                dampen: 0.3,
                drag: 0.0,
            }),
            noise: Some(Noise {
                strength: 1.0,
                position_amount: 1.0,
                scroll_speed: 0.1,
                frequency: 1.0,
                octaves: 1,
                octave_multiplier: 0.5,
                octave_scale: 2.0,
                quality: 1,
            }),
            seed: 0,
        }
    }

    fn explosion() -> SystemSettings {
        SystemSettings {
            start_lifetime: [0.3, 0.6],
            start_speed: [8.0, 10.0],
            shape: EmitShape::Sphere {
                radius: 0.25,
                radius_thickness: 1.0,
            },
            random_direction: 0.0,
            color_over_lifetime: vec![(2699, 0.0), (4433, 1.0), (65535, 0.0)],
            limit_velocity: Some(LimitVelocity {
                magnitude: 1.0,
                dampen: 0.5,
                drag: 1.0,
            }),
            noise: None,
            ..sparkles()
        }
    }

    fn emit(frame: usize, count: u32, k: u32) -> Emit {
        let a = k as f32 * 0.7;
        Emit {
            frame,
            after_update: false,
            position: [a.sin() * 0.5, 1.0 + a.cos() * 0.3, 0.8],
            shape_rotation: Some([
                [a.cos(), a.sin(), 0.0],
                [-a.sin(), a.cos(), 0.0],
                [0.0, 0.0, 1.0],
            ]),
            count,
            color: Some([130, 0, 0, 128]),
            lifetime: Some([0.8, 1.2 + 0.1 * (k % 5) as f32]),
            tag: k,
        }
    }

    fn system(settings: SystemSettings) -> EmittedSystem {
        let dts = (0..900)
            .map(|k| 1.0 / 90.0 + 0.0004 * (k % 3) as f32)
            .collect();
        let mut s = EmittedSystem::new(settings, dts);
        for k in 0..40u32 {
            s.push_emit(emit(
                10 + 17 * k as usize,
                if k % 3 == 0 { 50 } else { 150 },
                k,
            ));
        }
        s
    }

    #[test]
    fn sincos_and_cube_root_track_libm() {
        for i in -400..400 {
            let theta = i as f32 * 0.0371;
            let (c, s) = cos_sin(theta);
            assert!((c as f64 - (theta as f64).cos()).abs() < 2e-6, "{theta}");
            assert!((s as f64 - (theta as f64).sin()).abs() < 2e-6, "{theta}");
        }
        for i in 1..1000 {
            let v = i as f32 / 997.0;
            let r = cube_root(v) as f64 / (v as f64).cbrt();
            assert!((0.999..1.0056).contains(&r), "{v} {r}");
        }
        assert_eq!(cube_root(1.0), 1.0);
    }

    #[test]
    fn lanes_are_generate_random_streams() {
        let mut lanes = Lanes::new(0);
        lanes.next();
        let second = lanes.next();
        for (l, w) in second.iter().enumerate() {
            assert_eq!(
                crate::rng::uniform(*w),
                crate::rng::generate_random(367 * l as u32, 0, 1)
            );
        }
    }

    #[test]
    fn burst_arc_spreads_evenly() {
        let mut settings = sparkles();
        settings.random_direction = 0.0;
        settings.noise = None;
        settings.limit_velocity = None;
        let mut s = EmittedSystem::new(settings, vec![0.01; 4]);
        let mut e = emit(1, 6, 0);
        e.shape_rotation = None;
        e.after_update = true;
        s.push_emit(e);
        let mut out = Vec::new();
        s.particles_at(1, 0.0, &mut out);
        assert_eq!(out.len(), 6);
        for (i, p) in out.iter().enumerate() {
            let angle = (i as f64 / 5.0) * 130f64.to_radians();
            let v = p.velocity;
            let speed = squared_length(v).sqrt() as f64;
            assert!((v[0] as f64 / speed - angle.cos()).abs() < 1e-5);
            assert!((v[1] as f64 / speed - angle.sin()).abs() < 1e-5);
            let r = ((p.position[0] - e.position[0]).powi(2)
                + (p.position[1] - e.position[1]).powi(2))
            .sqrt();
            assert!(r <= 0.5);
        }
    }

    #[test]
    fn the_cap_admits_the_rest() {
        let mut s = EmittedSystem::new(explosion(), vec![0.011; 50]);
        for k in 0..12u32 {
            let mut e = emit(2, 50, k);
            e.lifetime = None;
            s.push_emit(e);
        }
        let mut out = Vec::new();
        s.particles_at(2, 0.0, &mut out);
        assert_eq!(out.len(), 500);
        let r = *s.record(10).unwrap();
        assert_eq!((r.count_before, r.accepted), (500, 0));
        assert_eq!(s.record(9).unwrap().accepted, 50);
        // the shape stream stands still for a refused emit, the initial one runs on
        let r11 = *s.record(11).unwrap();
        assert_eq!(r11.shape, r.shape);
        assert_ne!(r11.initial, r.initial);
    }

    #[test]
    fn seeks_match_playback() {
        for settings in [sparkles(), explosion()] {
            let mut played = system(settings.clone());
            let mut out = Vec::new();
            let mut at = Vec::new();
            for k in 0..900 {
                played.particles_at(k, 0.004, &mut out);
                at.push(out.clone());
            }
            let mut seeking = system(settings.clone());
            for &k in &[600, 20, 899, 300, 301, 302, 450, 5] {
                seeking.particles_at(k, 0.004, &mut out);
                assert_eq!(out, at[k], "frame {k}");
            }
            // the ordered simulation holds the same particles
            let mut ordered = system(settings);
            let mut all = ordered.ordered_at(455);
            played.particles_at(455, 0.0, &mut out);
            all.sort_unstable_by_key(|p| (p.emit, p.index));
            assert_eq!(all, out);
            assert!(!out.is_empty());
            for k in (0..900).step_by(7) {
                played.particles_at(k, 0.0, &mut out);
                assert_eq!(played.census_count(k), out.len(), "frame {k}");
            }
        }
    }

    #[test]
    fn streamed_frames_match_the_whole_grid() {
        let whole = system(sparkles());
        let dts = whole.dts.clone();
        let mut streamed = EmittedSystem::new(sparkles(), dts[..400].to_vec());
        let early = |e: &&Emit| e.frame < 400;
        for e in whole.emits().iter().filter(early) {
            streamed.push_emit(*e);
        }
        let mut out = Vec::new();
        streamed.particles_at(399, 0.0, &mut out);
        // a provisional emit at the old last frame, moved by the frames streaming in
        let mut provisional = emit(399, 150, 99);
        provisional.after_update = true;
        streamed.push_emit(provisional);
        streamed.particles_at(399, 0.0, &mut out);
        streamed.remove_emits_from(399);
        streamed.replace_frames(400, &dts[400..]);
        for e in whole.emits().iter().filter(|e| e.frame >= 399) {
            streamed.push_emit(*e);
        }
        let mut whole = whole;
        let mut expected = Vec::new();
        for k in [380, 399, 420, 700] {
            whole.particles_at(k, 0.002, &mut expected);
            streamed.particles_at(k, 0.002, &mut out);
            assert_eq!(out, expected, "frame {k}");
        }
    }

    #[test]
    fn particles_age_out() {
        let mut s = system(explosion());
        let mut out = Vec::new();
        s.particles_at(680, 0.0, &mut out);
        assert!(!out.is_empty());
        for p in &out {
            assert!(p.percent <= 100.0 && p.age() <= p.lifetime);
        }
        let c = s.color(&out[0]);
        assert_eq!((c[0], c[1], c[2]), (130, 0, 0));
        s.particles_at(899, 0.0, &mut out);
        assert!(out.is_empty());
        assert_eq!(s.census_count(899), 0);
    }
}
