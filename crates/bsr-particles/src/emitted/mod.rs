//! Systems a script feeds with ParticleSystem.Emit(EmitParams, count), op by op in f32 as the game.

mod census;
mod lanes;
mod shape;
mod simulate;
#[cfg(test)]
mod tests;
mod vector;

use crate::curve::{Gradient, OptimizedGradient};
use crate::noise::NoiseParams;
use census::Census;
use lanes::generate_unit;
pub use lanes::Lanes;
pub use shape::EmitShape;
use vector::{add3, squared_length};

type Vec3f = [f32; 3];

/// 100 · (1 + 2⁻²³): ParticleSystem's age clamp.
const PERCENT_MAX: f32 = f32::from_bits(0x42c8_0001);
/// A cached state further back is rebuilt from the live emits instead of stepped on.
const MAX_CATCH_UP_FRAMES: usize = 240;

/// 8-bit color times a gradient byte.
fn modulate(color: [u8; 4], gradient: [i32; 4]) -> [u8; 4] {
    std::array::from_fn(|i| {
        let v = color[i] as i32 * gradient[i] + 128;
        ((v + (v >> 8)) >> 8) as u8
    })
}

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
    /// RotationModule with separate axes, each random between two constants (rad/s) on one draw.
    pub rotation_over_lifetime: Option<[[f32; 2]; 3]>,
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

impl SystemSettings {
    /// The shape stream's draws per group of four: the shape's, then randomizeDirection's two.
    fn shape_draws_per_group(&self) -> usize {
        self.shape.draws() + if self.random_direction > 0.0 { 2 } else { 0 }
    }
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
        let noise_offset = std::array::from_fn(|i| 100.0 * generate_unit(settings.seed, i as u32));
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

    pub fn emits(&self) -> &[Emit] {
        &self.emits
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

    /// [`Self::particles_at`] for a second view at another time: the first view's state stays where
    /// it is, so its next frame doesn't simulate its particles again.
    pub fn particles_aside(&mut self, frame: usize, partial_dt: f32, out: &mut Vec<Particle>) {
        let kept = self.cache.take();
        self.particles_at(frame, partial_dt, out);
        self.cache = kept;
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
        let per_group = self.settings.shape_draws_per_group();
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
}
