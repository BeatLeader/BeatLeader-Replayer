use super::animated::AnimatedValues;
use super::motion::MotionTerms;
use super::particle_init::ParticleInit;
use super::path_grid::PathGrid;
use super::step_store::StepStore;
use super::{Sim, SystemFrame};
use crate::curve::{curve_at, curve_at_scalars, curve_max_abs, MinMaxCurve};
use crate::rng::{generate_random, GAME_HASH_ORBITAL, GAME_HASH_ORBITAL_OFFSET, GAME_HASH_RADIAL};
use crate::vecmath::{quat_from_euler_deg, quat_rotate, Quaternion, Vector3};

#[derive(Default)]
pub(super) struct StepTable {
    pub(super) steps: usize,
    pub(super) values: Vec<f32>,
    pub(super) stride: usize,
    pub(super) epoch: u64,
    pub(super) frames_lag: Option<f64>,
    pub(super) schedule_epoch: u64,
    pub(super) ages: Vec<f64>,
    pub(super) scheduled: usize,
    pub(super) kill_age: Option<f64>,
    pub(super) hits: Vec<(f64, Vector3, Vector3)>,
    pub(super) clearance: f64,
}

pub(super) struct Orbital {
    pub(super) angular_velocity: [Option<MinMaxCurve>; 3],
    pub(super) offset: [Option<MinMaxCurve>; 3],
    pub(super) radial: Option<MinMaxCurve>,
    pub(super) constant: bool,
    pub(super) step: f64,
}

#[derive(Clone, Copy)]
pub(super) struct OrbitRandoms {
    pub(super) angular_velocity: Vector3,
    pub(super) offset: Vector3,
    pub(super) radial: f64,
}

impl OrbitRandoms {
    pub(super) fn game(random_seed: u32) -> Self {
        let xyz = |c| std::array::from_fn(|a| generate_random(random_seed, c, a as u32));
        Self {
            angular_velocity: xyz(GAME_HASH_ORBITAL),
            offset: xyz(GAME_HASH_ORBITAL_OFFSET),
            radial: generate_random(random_seed, GAME_HASH_RADIAL, 0),
        }
    }

    pub(super) fn shared(r: f64) -> Self {
        Self {
            angular_velocity: [r; 3],
            offset: [r; 3],
            radial: r,
        }
    }
}

/// The game integrates the orbital path per frame.
pub(super) const ORBIT_FRAME: f64 = 1.0 / 90.0;

/// TimeManager.maximumParticleDeltaTime in BS 1.44.1 (not Unity's default 0.03).
pub(crate) const MAX_PARTICLE_DT: f64 = 0.3;

pub(super) const ORBIT_MAX_STEPS: usize = 8192;

pub(super) static PATH_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Comparison-only: a capture run's frame step (None: 90 Hz), for systems built after it.
pub fn set_path_frame(dt: Option<f64>) {
    PATH_FRAME.store(
        dt.filter(|d| *d > 1e-4).map_or(0, f64::to_bits),
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub(crate) fn path_frame() -> f64 {
    match PATH_FRAME.load(std::sync::atomic::Ordering::Relaxed) {
        0 => ORBIT_FRAME,
        b => f64::from_bits(b),
    }
}

/// ParticleSystem::Update1b: dt / ceil(dt / maximumParticleDeltaTime).
pub(super) fn orbit_step(speed: f64) -> f64 {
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

/// UpdateOrbitalAndRadialTpl: Euler angles (ZXY), not a rotation about w.
pub(super) fn orbit_turn(wh: &Vector3) -> Option<Quaternion> {
    (wh.iter().any(|a| a.abs() > 1e-15))
        .then(|| quat_from_euler_deg([wh[0].to_degrees(), wh[1].to_degrees(), wh[2].to_degrees()]))
}

pub(super) fn rotation_vector(q: &Quaternion) -> (Vector3, f64) {
    let s = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    if s < 1e-300 {
        return ([0.0; 3], 0.0);
    }
    let ang = 2.0 * s.atan2(q[3]);
    ([q[0] / s * ang, q[1] / s * ang, q[2] / s * ang], ang)
}

pub(super) fn ahead_phase(k: u64) -> f64 {
    ((k % 1_000_003) as f64 * 0.618_033_988_749_894_8).fract()
}

/// P_n = c + R^n (p0 - c) + sum R^m d; the sum: n d_par + sin(n a/2) / sin(a/2) R^((n-1)/2) d_perp.
#[allow(clippy::too_many_arguments)]
pub(super) fn orbit_closed(
    n: f64,
    p0: &Vector3,
    v: &Vector3,
    h: f64,
    c: &Vector3,
    w: &Vector3,
    ang: f64,
    q: Option<&Quaternion>,
) -> Vector3 {
    if q.is_none() || n <= 0.0 {
        return [0.0; 3];
    }
    let axis = [w[0] / ang, w[1] / ang, w[2] / ang];
    let turn = |angle: f64, x: &mut Vector3| {
        let (s, cs) = ((0.5 * angle).sin(), (0.5 * angle).cos());
        quat_rotate(&[axis[0] * s, axis[1] * s, axis[2] * s, cs], x);
    };
    let d = [v[0] * h, v[1] * h, v[2] * h];
    let along = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
    let mut perp = [
        d[0] - along * axis[0],
        d[1] - along * axis[1],
        d[2] - along * axis[2],
    ];
    turn(0.5 * (n - 1.0) * ang, &mut perp);
    let k = (0.5 * n * ang).sin() / (0.5 * ang).sin();
    let mut rel = [p0[0] - c[0], p0[1] - c[1], p0[2] - c[2]];
    turn(n * ang, &mut rel);
    [0, 1, 2].map(|a| c[a] + rel[a] + n * along * axis[a] + k * perp[a] - (p0[a] + n * d[a]))
}

impl Sim {
    pub fn path_step(&self) -> Option<f64> {
        match &self.orbital {
            Some(o) if self.orbital_on => Some(o.step),
            _ if self.has_fields() || self.collides() || self.steps_velocity() => {
                Some(self.field_step)
            }
            _ => None,
        }
    }

    /// Fields act first in the game's module order: their velocity, the orbit's turn, then the
    /// move.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn orbit_at(
        &self,
        k: u64,
        particle: &ParticleInit,
        table: &mut StepTable,
        mut noise_table: Option<&mut StepStore>,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> [f64; 6] {
        let orbit = self.orbital.as_ref().filter(|_| self.orbital_on);
        let collision_params = self.collision.as_ref().filter(|_| self.collides());
        let fields = self.has_fields();
        let h = orbit.map_or(self.field_step, |orbit| orbit.step);
        let steps = ((life / h).ceil() as usize).saturating_add(1);
        let grid = PathGrid::new(h, life);
        let schedule = self.step_schedule.active().then_some(&self.step_schedule);
        let r = particle.orbit_random;
        let animated = self.animated.orbits();
        let tb = self.profile_time(particle.birth);
        let fixed_of = || {
            orbit
                .filter(|orbit| orbit.constant && !animated && self.speed_modifier.is_none())
                .map(|orbit| {
                    let c = [0, 1, 2].map(|a| curve_at(orbit.offset[a].as_ref(), 0.0, r.offset[a]));
                    let q = orbit_turn(&[0, 1, 2].map(|a| {
                        curve_at(
                            orbit.angular_velocity[a].as_ref(),
                            0.0,
                            r.angular_velocity[a],
                        ) * h
                    }));
                    let (w, ang) = q.as_ref().map_or(([0.0; 3], 0.0), rotation_vector);
                    (
                        c,
                        w,
                        ang,
                        q,
                        curve_at(orbit.radial.as_ref(), 0.0, r.radial) * h,
                    )
                })
        };
        let noise_in = self.noise_in_path();
        let closed = !fields
            && collision_params.is_none()
            && self.affine_motion()
            && orbit.is_some_and(|orbit| {
                orbit.constant && curve_at(orbit.radial.as_ref(), 0.0, r.radial) * h == 0.0
            })
            && !noise_in
            && !animated
            && self.orbit_frames.is_none()
            && schedule.is_none();
        if closed {
            if let Some((c, w, ang, q, _)) = fixed_of() {
                let last = steps.saturating_sub(1).max(1);
                let jj = ((age.max(0.0) / h).floor() as usize).min(last - 1);
                let f = (age / h - jj as f64).clamp(0.0, 1.0);
                let v = [
                    particle.direction[0] * particle.speed,
                    particle.direction[1] * particle.speed,
                    particle.direction[2] * particle.speed,
                ];
                let a = orbit_closed(
                    jj as f64,
                    &particle.position,
                    &v,
                    h,
                    &c,
                    &w,
                    ang,
                    q.as_ref(),
                );
                let b = orbit_closed(
                    (jj + 1) as f64,
                    &particle.position,
                    &v,
                    h,
                    &c,
                    &w,
                    ang,
                    q.as_ref(),
                );
                return [
                    a[0] + (b[0] - a[0]) * f,
                    a[1] + (b[1] - a[1]) * f,
                    a[2] + (b[2] - a[2]) * f,
                    0.0,
                    0.0,
                    0.0,
                ];
            }
        }
        let floats_per_step = if fields || collision_params.is_some() {
            6
        } else {
            3
        };
        let epoch = self.field_epoch.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ self.collider_epoch;
        if table.values.is_empty()
            || table.stride != floats_per_step
            || ((fields || collision_params.is_some()) && table.epoch != epoch)
            || !self.frames_hold(table.frames_lag)
            || table.schedule_epoch != self.step_schedule.epoch()
            || schedule.is_some_and(|s| {
                s.outgrown(
                    particle.birth,
                    &table.ages,
                    table.scheduled,
                    table.steps,
                    grid.min_step(table.scheduled),
                )
            })
        {
            table.values = vec![0.0; floats_per_step];
            table.steps = 0;
            table.stride = floats_per_step;
            table.epoch = epoch;
            table.frames_lag = self.frames_lag();
            table.schedule_epoch = self.step_schedule.epoch();
            table.ages.clear();
            table.ages.push(0.0);
            table.scheduled = 0;
            table.kill_age = None;
            table.hits.clear();
            table.clearance = 0.0;
        }
        let want = match schedule {
            Some(s) => {
                s.extend_ages(
                    particle.birth,
                    &mut table.ages,
                    &mut table.scheduled,
                    age,
                    |j| (grid.span(j), grid.min_step(j)),
                    ORBIT_MAX_STEPS,
                );
                table.ages.len() - 1
            }
            None => (grid.index(age, ahead_phase(k)) + 1)
                .min(grid.max_steps.saturating_sub(1))
                .max(1),
        };
        if table.steps < want && table.kill_age.is_none() {
            let fixed = if schedule.is_none() { fixed_of() } else { None };
            table.values.resize(floats_per_step * (want + 1), 0.0);
            let mut v = [0.0; 3];
            let drift = |noise_table: &mut Option<&mut StepStore>, a: f64| match noise_table
                .as_deref_mut()
            {
                Some(n) if !noise_in => {
                    let d = self.noise_at(particle.birth, particle, n, loop_time, a, life, frame);
                    [d[0], d[1], d[2]]
                }
                _ => [0.0; 3],
            };
            let mut prev: Option<(usize, Vector3, Vector3)> = None;
            let linear_steps = self.linear_rate_varies();
            let mut linear_prev: Option<(usize, MotionTerms)> = None;
            let r_up = collision_params.map_or(0.0, |c| {
                let sol = self.size_over_lifetime.as_ref().map_or(1.0, |s| {
                    [&s.curve, &s.y, &s.z]
                        .iter()
                        .map(|m| curve_max_abs(m.as_ref()))
                        .fold(0.0, f64::max)
                        .max(if s.separate_axes {
                            0.0
                        } else {
                            curve_max_abs(s.curve.as_ref())
                        })
                });
                particle.size.iter().fold(0.0f64, |m, s| m.max(s.abs())) * sol * c.radius_scale
            });
            let mut j = table.steps;
            while j < want {
                let (a0, a1) = match schedule {
                    Some(_) => (table.ages[j], table.ages[j + 1]),
                    None => (grid.age(j), grid.age(j + 1)),
                };
                let h = if schedule.is_some() {
                    a1 - a0
                } else {
                    grid.span(j)
                };
                let linear_terms =
                    (linear_steps && (schedule.is_some() || grid.uniform(j))).then(|| {
                        match linear_prev.take() {
                            Some((pj, t)) if pj == j => t,
                            _ => self.motion_terms(particle, a0, life, frame),
                        }
                    });
                let mut p0 = [0.0; 3];
                match (&prev, &linear_terms) {
                    (Some((pj, _, p)), _) if *pj == j => p0 = *p,
                    (_, Some(t)) => {
                        self.motion_with(particle, loop_time, a0, life, frame, t, &mut p0, &mut v)
                    }
                    _ => self.motion(particle, loop_time, a0, life, frame, &mut p0, &mut v),
                }
                let off = [0, 1, 2].map(|a| table.values[floats_per_step * j + a] as f64);
                let mut next = off;
                let x = if life > 0.0 {
                    (a0 / life).min(1.0)
                } else {
                    0.0
                };
                let smv =
                    self.speed_modifier_at(x, particle.speed_modifier_random, particle.birth + a0);
                if let Some(t0) = &linear_terms {
                    let t1 = self.motion_terms(particle, a1, life, frame);
                    let d0 = self.linear_displacement(particle, t0);
                    let d1 = self.linear_displacement(particle, &t1);
                    linear_prev = Some((j + 1, t1));
                    let rate = self.linear_rate_of(particle, a0, frame, t0);
                    // the position step moves at the step's start age: a left sum
                    for a in 0..3 {
                        next[a] += rate[a] * h - (d1[a] - d0[a]);
                    }
                }
                if floats_per_step == 6 {
                    let dv = if fields {
                        let p = [p0[0] + off[0], p0[1] + off[1], p0[2] + off[2]];
                        self.field_velocity_change(particle, &p, x, h, frame)
                    } else {
                        [0.0; 3]
                    };
                    for a in 0..3 {
                        let u = table.values[floats_per_step * j + 3 + a] as f64 + dv[a];
                        table.values[floats_per_step * (j + 1) + 3 + a] = u as f32;
                        next[a] += u * smv * h;
                    }
                }
                if let Some(orbit) = orbit {
                    let (c, q, radial) = match fixed.as_ref().filter(|_| grid.uniform(j)) {
                        Some((c, _, _, q, radial)) => (*c, *q, *radial),
                        None => {
                            let tm = match schedule {
                                None if grid.uniform(j) => tb + (j as f64 + 0.5) * h,
                                _ => tb + a0 + 0.5 * h,
                            };
                            let value =
                                |c: Option<&MinMaxCurve>,
                                 driven: Option<&AnimatedValues>,
                                 axis: usize,
                                 random: f64| match driven {
                                    Some(a) => {
                                        let (s, n) = a.at(tm, axis);
                                        curve_at_scalars(c, x, random, s, n)
                                    }
                                    None => curve_at(c, x, random),
                                };
                            let c = [0, 1, 2]
                                .map(|a| curve_at(orbit.offset[a].as_ref(), x, r.offset[a]));
                            let orbital = self.animated.orbital.as_ref();
                            let q = orbit_turn(&[0, 1, 2].map(|a| {
                                value(
                                    orbit.angular_velocity[a].as_ref(),
                                    orbital,
                                    a,
                                    r.angular_velocity[a],
                                ) * h
                                    * smv
                            }));
                            let radial = self.animated.radial.as_ref();
                            (
                                c,
                                q,
                                value(orbit.radial.as_ref(), radial, 0, r.radial) * h * smv,
                            )
                        }
                    };
                    // Unity's order: the start turned about the center, the linear motion added
                    // unturned
                    let p = [0, 1, 2].map(|a| p0[a] + off[a]);
                    let at = particle.birth + a1;
                    let moved = self.orbit_in_frame(particle.birth, at, &p, |p| {
                        let mut rel = [0, 1, 2].map(|a| p[a] - c[a]);
                        if let Some(q) = &q {
                            quat_rotate(q, &mut rel);
                        }
                        let len = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
                        if radial != 0.0 && len > 1e-9 {
                            for v in rel.iter_mut() {
                                *v += *v / len * radial;
                            }
                        }
                        [0, 1, 2].map(|a| c[a] + rel[a] - p[a])
                    });
                    for a in 0..3 {
                        next[a] += moved[a];
                    }
                }
                if noise_in {
                    let nd = self.noise_step(
                        particle,
                        &[p0[0] + off[0], p0[1] + off[1], p0[2] + off[2]],
                        a0,
                        h,
                        life,
                        smv,
                        frame,
                    );
                    for a in 0..3 {
                        next[a] += nd[a];
                    }
                }
                if let Some(c) = collision_params {
                    let d0 = match prev.take() {
                        Some((pj, d, _)) if pj == j => d,
                        _ => drift(&mut noise_table, a0),
                    };
                    let mut p1 = [0.0; 3];
                    self.motion(particle, loop_time, a1, life, frame, &mut p1, &mut v);
                    let d1 = drift(&mut noise_table, a1);
                    prev = Some((j + 1, d1, p1));
                    let s0 = [0, 1, 2].map(|i| p0[i] + d0[i] + off[i]);
                    let s1 = [0, 1, 2].map(|i| p1[i] + d1[i] + next[i]);
                    if let Some((np, du)) = self
                        .collide_step(c, particle, table, &s0, &s1, h, a1, life, smv, r_up, frame)
                    {
                        for a in 0..3 {
                            next[a] += np[a] - s1[a];
                            table.values[floats_per_step * (j + 1) + 3 + a] += du[a] as f32;
                        }
                    }
                }
                for a in 0..3 {
                    table.values[floats_per_step * (j + 1) + a] = next[a] as f32;
                }
                j += 1;
                if table.kill_age.is_some() {
                    break;
                }
            }
            table.steps = j;
        }
        let (jj, f) = match schedule {
            Some(_) => {
                let jj = table.ages[..=table.steps]
                    .partition_point(|&a| a <= age)
                    .saturating_sub(1)
                    .min(table.steps - 1);
                let span = table.ages[jj + 1] - table.ages[jj];
                (jj, ((age - table.ages[jj]) / span).clamp(0.0, 1.0))
            }
            None => {
                let jj = grid.index(age, 0.0).min(table.steps - 1);
                (jj, grid.fraction(age, jj))
            }
        };
        let at = |i: usize| {
            let x = table.values[floats_per_step * jj + i] as f64;
            x + (table.values[floats_per_step * jj + floats_per_step + i] as f64 - x) * f
        };
        if floats_per_step == 6 {
            [at(0), at(1), at(2), at(3), at(4), at(5)]
        } else {
            [at(0), at(1), at(2), 0.0, 0.0, 0.0]
        }
    }
}
