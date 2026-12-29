use super::build::driven_two_constants;
use super::limit_velocity::LimitRandoms;
use super::particle_init::ParticleInit;
use super::stepped_path::{ahead_phase, orbit_turn, OrbitRandoms};
use super::{Sim, SystemFrame};
use crate::curve::{curve_at, curve_at_scalars, is_curve_mode, MinMaxCurve};
use crate::rng::{generate_random, GAME_HASH_DRAG, GAME_HASH_LIMIT_VELOCITY};
use crate::vecmath::{quat_conjugate, quat_rotate, Vector3};

/// The viewer's limits, not game rules: past them a particle keeps its last velocity.
const LIMITED_MAX_STEPS: usize = 8192;

const LIMITED_SYSTEM_STEPS: usize = 1 << 22;

const LIMITED_MIN_STEPS: usize = 256;

const SETTLED: f64 = 1e-9;

#[derive(Default)]
pub(super) struct LimitedTable {
    positions: Vec<f32>,
    turns: Vec<f32>,
    steps: usize,
    ages: Vec<f64>,
    scheduled: usize,
    schedule_epoch: u64,
    position: Vector3,
    velocity: Vector3,
    rate: Vector3,
    turn: Vector3,
    spin: Vector3,
    settled: bool,
    epoch: u64,
    frames_lag: Option<f64>,
}

pub(super) struct LimitedPoint {
    pub(super) position: Vector3,
    pub(super) velocity: Vector3,
    pub(super) turn: Vector3,
}

#[derive(Clone, Copy)]
struct StepSpan {
    a0: f64,
    a1: f64,
    h: f64,
    mid: f64,
}

impl StepSpan {
    fn grid(j: usize, h: f64) -> Self {
        Self {
            a0: j as f64 * h,
            a1: (j + 1) as f64 * h,
            h,
            mid: (j as f64 + 0.5) * h,
        }
    }

    fn scheduled(a0: f64, a1: f64) -> Self {
        let h = a1 - a0;
        Self {
            a0,
            a1,
            h,
            mid: a0 + 0.5 * h,
        }
    }
}

struct ParticleDraws {
    gravity_modifier: f64,
    gravity_random: f64,
    limit: LimitRandoms,
    orbit: OrbitRandoms,
    force: Vector3,
    size: f64,
}

impl Sim {
    /// ClampVelocity and a speed-read RotationBySpeed need the game's per-frame velocity.
    pub(super) fn steps_velocity(&self) -> bool {
        !self.collides()
            && ((self.limit_velocity_on && self.limit_velocity.is_some())
                || self.rotation_by_speed_steps())
    }

    fn limited_settles(&self) -> bool {
        let curves = |c: &[Option<MinMaxCurve>; 3]| c.iter().any(|c| is_curve_mode(c.as_ref()));
        self.noise.is_none()
            && !(self.orbital_on && self.orbital.is_some())
            && !self.has_fields()
            && !self.animated.moves()
            && !self.animated.orbits()
            && self.animated.rotation_by_speed.is_none()
            && self.force_profile.is_none()
            && self.speed_modifier.is_none()
            && !self
                .limit_velocity
                .as_ref()
                .is_some_and(|l| l.varies_with_age())
            && !self
                .velocity_over_lifetime
                .as_ref()
                .is_some_and(|v| curves(&v.curves))
            && !self
                .force_over_lifetime
                .as_ref()
                .is_some_and(|f| curves(&f.curves))
    }

    fn limited_step_cap(&self, life: f64, h: f64) -> usize {
        let per_particle =
            (LIMITED_SYSTEM_STEPS / self.max_particles.max(1)).max(LIMITED_MIN_STEPS);
        ((life.max(0.0) / h).ceil() as usize + 1)
            .min(LIMITED_MAX_STEPS)
            .min(per_particle)
    }

    pub(super) fn limited_at(
        &self,
        particle: &ParticleInit,
        table: &mut LimitedTable,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> LimitedPoint {
        let h = self.field_step;
        let spins = self.rotation_by_speed_steps();
        let schedule = self.step_schedule.on_run_frames();
        if table.positions.is_empty()
            || table.epoch != self.field_epoch
            || table.turns.is_empty() == spins
            || !self.frames_hold(table.frames_lag)
            || table.schedule_epoch != self.step_schedule.run_epoch()
            || schedule.is_some_and(|s| {
                s.outgrown(
                    particle.birth,
                    &table.ages,
                    table.scheduled,
                    table.steps,
                    0.0,
                )
            })
        {
            let v = particle.direction.map(|d| d * particle.speed);
            *table = LimitedTable {
                positions: particle.position.map(|p| p as f32).to_vec(),
                turns: if spins { vec![0.0; 3] } else { Vec::new() },
                steps: 0,
                ages: if schedule.is_some() {
                    vec![0.0]
                } else {
                    Vec::new()
                },
                scheduled: 0,
                schedule_epoch: self.step_schedule.run_epoch(),
                position: particle.position,
                velocity: v,
                rate: v,
                turn: [0.0; 3],
                spin: [0.0; 3],
                settled: false,
                epoch: self.field_epoch,
                frames_lag: self.frames_lag(),
            };
        }
        let age = age.max(0.0);
        let cap = self.limited_step_cap(life, h);
        let want = match schedule {
            Some(s) => {
                s.extend_ages(
                    particle.birth,
                    &mut table.ages,
                    &mut table.scheduled,
                    age,
                    |_| (h, 0.0),
                    cap + 1,
                );
                table.ages.len() - 1
            }
            None => ((age / h + ahead_phase(particle.index)).floor() as usize + 1).min(cap),
        };
        let scheduled = schedule.is_some();
        if !table.settled && table.steps < want {
            self.limited_extend(particle, table, want, h, scheduled, loop_time, life, frame);
        }
        // a frame's end holds the velocity that moved it there; the game's frames end anywhere in
        // a step
        let j = if scheduled {
            table.ages[..=table.steps]
                .partition_point(|&a| a < age)
                .saturating_sub(1)
        } else {
            ((age / h).ceil() as usize).saturating_sub(1)
        };
        if j < table.steps {
            let ages = &table.ages;
            let f = if scheduled {
                (age - ages[j]) / (ages[j + 1] - ages[j])
            } else {
                age / h - j as f64
            }
            .clamp(0.0, 1.0);
            let span = |s: usize| if scheduled { ages[s + 1] - ages[s] } else { h };
            let at = |s: usize, a: usize| table.positions[3 * s + a] as f64;
            let turn_at = |s: usize, a: usize| table.turns[3 * s + a] as f64;
            let moved = |s: usize, a: usize| (at(s + 1, a) - at(s, a)) / span(s);
            LimitedPoint {
                position: std::array::from_fn(|a| at(j, a) + (at(j + 1, a) - at(j, a)) * f),
                velocity: std::array::from_fn(|a| match j {
                    0 => moved(0, a),
                    j => moved(j - 1, a) + (moved(j, a) - moved(j - 1, a)) * f,
                }),
                turn: if spins {
                    std::array::from_fn(|a| turn_at(j, a) + (turn_at(j + 1, a) - turn_at(j, a)) * f)
                } else {
                    [0.0; 3]
                },
            }
        } else {
            let since = if scheduled {
                age - table.ages[table.steps]
            } else {
                age - table.steps as f64 * h
            };
            LimitedPoint {
                position: std::array::from_fn(|a| table.position[a] + table.rate[a] * since),
                velocity: table.rate,
                turn: std::array::from_fn(|a| table.turn[a] + table.spin[a] * since),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn limited_extend(
        &self,
        particle: &ParticleInit,
        table: &mut LimitedTable,
        want: usize,
        h: f64,
        scheduled: bool,
        loop_time: f64,
        life: f64,
        frame: &SystemFrame,
    ) {
        let rs = particle.random_seed;
        let gravity_random = particle.gravity_random;
        let draws = ParticleDraws {
            gravity_modifier: curve_at(self.gravity_modifier.as_ref(), loop_time, gravity_random),
            gravity_random,
            limit: LimitRandoms {
                limit: generate_random(rs, GAME_HASH_LIMIT_VELOCITY, 0),
                drag: generate_random(rs, GAME_HASH_DRAG, 0),
            },
            orbit: particle.orbit_random,
            force: particle.force_random,
            size: particle
                .size
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max),
        };
        let settles = self.limited_settles();
        let spins = !table.turns.is_empty();
        let (mut p, mut v) = (table.position, table.velocity);
        table.positions.reserve(3 * (want - table.steps));
        for j in table.steps..want {
            let span = if scheduled {
                StepSpan::scheduled(table.ages[j], table.ages[j + 1])
            } else {
                StepSpan::grid(j, h)
            };
            let (rate, spin) =
                self.limited_step(particle, &draws, &mut p, &mut v, span, life, frame);
            table.positions.extend(p.map(|c| c as f32));
            if spins {
                for a in 0..3 {
                    table.turn[a] += spin[a] * span.h;
                }
                table.turns.extend(table.turn.map(|c| c as f32));
                table.spin = spin;
            }
            table.steps = j + 1;
            let change = [0, 1, 2].map(|a| rate[a] - table.rate[a]);
            let still = change.iter().map(|c| c * c).sum::<f64>().sqrt()
                <= SETTLED * rate.iter().map(|c| c * c).sum::<f64>().sqrt().max(1.0);
            table.rate = rate;
            if settles && still {
                table.settled = true;
                break;
            }
        }
        table.position = p;
        table.velocity = v;
    }

    // the game's module order: gravity, fields, velocity, noise, force, ClampVelocity,
    // RotationBySpeed, position
    #[allow(clippy::too_many_arguments)]
    fn limited_step(
        &self,
        particle: &ParticleInit,
        draws: &ParticleDraws,
        p: &mut Vector3,
        v: &mut Vector3,
        span: StepSpan,
        life: f64,
        frame: &SystemFrame,
    ) -> (Vector3, Vector3) {
        let (a0, h) = (span.a0, span.h);
        let x = if life > 0.0 {
            (a0 / life).min(1.0)
        } else {
            0.0
        };
        let tb = self.profile_time(particle.birth);
        let gravity_modifier = match &self.animated.gravity {
            Some(a) => {
                let (s, n) = a.at(tb + a0, 0);
                if driven_two_constants(self.gravity_modifier.as_ref()) {
                    n + (s - n) * draws.gravity_random
                } else {
                    s
                }
            }
            None => draws.gravity_modifier,
        };
        for (va, g) in v.iter_mut().zip(&frame.gravity_local) {
            *va += g * gravity_modifier * h;
        }
        if self.has_fields() {
            let dv = self.field_velocity_change(particle, p, x, h, frame);
            for a in 0..3 {
                v[a] += dv[a];
            }
        }
        let smv = self.speed_modifier_at(x, particle.speed_modifier_random, particle.birth + a0);
        let mut animated = self.lifetime_velocity(particle, x, tb + a0, frame);
        if smv != 0.0 {
            let at = particle.birth + span.a1;
            let turn = self.orbit_in_frame(particle.birth, at, p, |p| {
                self.orbit_displacement(p, &draws.orbit, span, smv, life, tb)
            });
            for a in 0..3 {
                animated[a] += turn[a] / (h * smv);
            }
        }
        if self.noise.is_some() {
            let n = self.noise_step(particle, p, a0, h, life, 1.0, frame);
            for a in 0..3 {
                animated[a] += n[a] / h;
            }
        }
        let force = self.force_at(&draws.force, x, tb + a0, frame);
        for a in 0..3 {
            v[a] += force[a] * h;
        }
        if let Some(limit) = self
            .limit_velocity
            .as_ref()
            .filter(|_| self.limit_velocity_on)
        {
            let world = self.simulation_space == 1;
            limit.apply(v, &animated, x, draws.limit, draws.size, h, frame, world);
        }
        let total: Vector3 = std::array::from_fn(|a| v[a] + animated[a]);
        let spin = if self.rotation_by_speed_steps() {
            let speed = total.iter().map(|c| c * c).sum::<f64>().sqrt();
            self.rotation_by_speed_rate(particle, speed, tb + a0)
        } else {
            [0.0; 3]
        };
        let rate = total.map(|c| c * smv);
        for a in 0..3 {
            p[a] += rate[a] * h;
        }
        (rate, spin)
    }

    pub(super) fn lifetime_velocity(
        &self,
        particle: &ParticleInit,
        x: f64,
        t: f64,
        frame: &SystemFrame,
    ) -> Vector3 {
        let r = particle.velocity_random;
        let vol = self.velocity_over_lifetime.as_ref();
        let mut lv = match (&self.animated.velocity, vol) {
            (Some(a), _) => std::array::from_fn(|axis| {
                let (s, n) = a.at(t, axis);
                if vol.is_some_and(|v| driven_two_constants(v.curves[axis].as_ref())) {
                    n + (s - n) * r[axis]
                } else {
                    s
                }
            }),
            (None, Some(v)) => {
                std::array::from_fn(|axis| curve_at(v.curves[axis].as_ref(), x, r[axis]))
            }
            (None, None) => return [0.0; 3],
        };
        if vol.is_some_and(|v| v.world_space) {
            quat_rotate(&quat_conjugate(&frame.rotation), &mut lv);
        }
        lv
    }

    #[allow(clippy::too_many_arguments)]
    fn orbit_displacement(
        &self,
        p: &Vector3,
        r: &OrbitRandoms,
        span: StepSpan,
        speed_modifier: f64,
        life: f64,
        tb: f64,
    ) -> Vector3 {
        let Some(orbit) = self.orbital.as_ref().filter(|_| self.orbital_on) else {
            return [0.0; 3];
        };
        let h = span.h;
        let x = if life > 0.0 {
            (span.a0 / life).min(1.0)
        } else {
            0.0
        };
        let tm = tb + span.mid;
        let value = |c: Option<&MinMaxCurve>,
                     driven: Option<&super::animated::AnimatedValues>,
                     axis,
                     random| match driven {
            Some(a) => {
                let (s, n) = a.at(tm, axis);
                curve_at_scalars(c, x, random, s, n)
            }
            None => curve_at(c, x, random),
        };
        let center: Vector3 =
            std::array::from_fn(|a| curve_at(orbit.offset[a].as_ref(), x, r.offset[a]));
        let q = orbit_turn(&std::array::from_fn(|a| {
            value(
                orbit.angular_velocity[a].as_ref(),
                self.animated.orbital.as_ref(),
                a,
                r.angular_velocity[a],
            ) * h
                * speed_modifier
        }));
        let radial = value(
            orbit.radial.as_ref(),
            self.animated.radial.as_ref(),
            0,
            r.radial,
        ) * h
            * speed_modifier;
        let start: Vector3 = std::array::from_fn(|a| p[a] - center[a]);
        let mut rel = start;
        if let Some(q) = &q {
            quat_rotate(q, &mut rel);
        }
        let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
        if radial != 0.0 && len > 1e-9 {
            for c in rel.iter_mut() {
                *c += *c / len * radial;
            }
        }
        std::array::from_fn(|a| rel[a] - start[a])
    }

    fn force_at(&self, randoms: &Vector3, x: f64, t: f64, frame: &SystemFrame) -> Vector3 {
        let module = self.force_over_lifetime.as_ref();
        let mut f = match (&self.force_profile, module) {
            (Some(profile), _) => profile.sample(t),
            (None, Some(m)) => {
                std::array::from_fn(|a| curve_at(m.curves[a].as_ref(), x, randoms[a]))
            }
            (None, None) => return [0.0; 3],
        };
        if module.is_some_and(|m| m.world_space) {
            quat_rotate(&quat_conjugate(&frame.rotation), &mut f);
        }
        f
    }
}
