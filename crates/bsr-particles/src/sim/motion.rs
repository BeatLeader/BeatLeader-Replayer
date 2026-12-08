use super::particle_init::ParticleInit;
use super::{Sim, SystemFrame};
use crate::curve::{
    curve_at, integral_at, is_curve_mode, product_integral_at, product_tables, speed_integrals,
};
use crate::rng::{channel, hash_random};
use crate::vecmath::{quat_conjugate, quat_rotate, Vector3};

pub struct ForceProfile {
    pub(super) step: f64,
    pub(super) forces: Vec<[f64; 3]>,
    pub(super) velocity_integrals: Vec<[f64; 3]>,
    pub(super) moment_integrals: Vec<[f64; 3]>,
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
        Some(ForceProfile {
            step,
            forces: f,
            velocity_integrals: a,
            moment_integrals: b,
        })
    }

    fn segment(t0: f64, h: f64, f0: f64, f1: f64, u: f64) -> (f64, f64) {
        let df = (f1 - f0) / h;
        let ia = f0 * u + 0.5 * df * u * u;
        let ib = t0 * ia + 0.5 * f0 * u * u + df * u * u * u / 3.0;
        (ia, ib)
    }

    fn at(&self, t: f64) -> ([f64; 3], [f64; 3]) {
        let n = self.forces.len();
        let end = (n - 1) as f64 * self.step;
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        for c in 0..3 {
            (a[c], b[c]) = if t <= 0.0 {
                let f0 = self.forces[0][c];
                (f0 * t, 0.5 * f0 * t * t)
            } else if t >= end {
                let (u, fl) = (t - end, self.forces[n - 1][c]);
                (
                    self.velocity_integrals[n - 1][c] + fl * u,
                    self.moment_integrals[n - 1][c] + fl * (end * u + 0.5 * u * u),
                )
            } else {
                let i = ((t / self.step) as usize).min(n - 2);
                let t0 = i as f64 * self.step;
                let (sa, sb) = Self::segment(
                    t0,
                    self.step,
                    self.forces[i][c],
                    self.forces[i + 1][c],
                    t - t0,
                );
                (
                    self.velocity_integrals[i][c] + sa,
                    self.moment_integrals[i][c] + sb,
                )
            };
        }
        (a, b)
    }

    pub fn effect(&self, tb: f64, age: f64) -> (Vector3, Vector3) {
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

impl Sim {
    pub(super) fn affine_motion(&self) -> bool {
        self.speed_modifier.is_none()
            && self.velocity_over_lifetime.is_none()
            && self.force_over_lifetime.is_none()
            && self.gravity_modifier.is_none()
    }

    /// No system combines a ForceModule with a speed modifier: the force is not speed-scaled.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn motion(
        &self,
        particle: &ParticleInit,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
        pos: &mut Vector3,
        vel: &mut Vector3,
    ) {
        let seed = self.seed;
        let x = if life > 0.0 {
            (age / life).min(1.0)
        } else {
            0.0
        };
        *pos = particle.position;
        let sp = particle.speed;
        let start_velocity = [
            particle.direction[0] * sp,
            particle.direction[1] * sp,
            particle.direction[2] * sp,
        ];
        // a procedural prewarm's part of the age moves without the speed modifier
        let (mut s1, mut sg, mut sm_now, mut r_s) = (age, 0.5 * age * age, 1.0, 0.0);
        let pre = self.prewarm_unmodified(particle.birth, age);
        let xp = if life > 0.0 { (pre / life).min(x) } else { 0.0 };
        if let Some((c, tabs)) = &self.speed_modifier {
            r_s = particle.speed_modifier_random;
            let si = speed_integrals(Some(c), tabs.as_ref(), x, r_s);
            let sp = if pre > 0.0 {
                speed_integrals(Some(c), tabs.as_ref(), xp, r_s)
            } else {
                [0.0; 2]
            };
            s1 = pre + (si[0] - sp[0]) * life;
            sg = 0.5 * pre * pre + (si[1] - sp[1]) * life * life;
            sm_now = if age < pre {
                1.0
            } else {
                curve_at(Some(c), x, r_s)
            };
        }
        for i in 0..3 {
            pos[i] += start_velocity[i] * s1;
            vel[i] = start_velocity[i] * sm_now;
        }
        if let Some(v) = &self.velocity_over_lifetime {
            let r = particle.velocity_random;
            let mut d = [0.0; 3];
            let mut lifetime_velocity = [0.0; 3];
            for a in 0..3 {
                d[a] = self.velocity_displacement(a, x, xp, r[a], r_s, s1, life);
                lifetime_velocity[a] = curve_at(v.curves[a].as_ref(), x, r[a]) * sm_now;
            }
            if v.world_space {
                let q = quat_conjugate(&frame.rotation);
                quat_rotate(&q, &mut d);
                quat_rotate(&q, &mut lifetime_velocity);
            }
            for a in 0..3 {
                pos[a] += d[a];
                vel[a] += lifetime_velocity[a];
            }
        }
        if let Some(f) = self
            .force_over_lifetime
            .as_ref()
            .filter(|_| self.force_profile.is_none())
        {
            let k = particle.index;
            let randoms = [
                hash_random(seed, k, channel::FORCE_X),
                hash_random(seed, k, channel::FORCE_Y),
                hash_random(seed, k, channel::FORCE_Z),
            ];
            let l2 = life * life;
            let mut d = [0.0; 3];
            for a in 0..3 {
                d[a] = integral_at(
                    f.curves[a].as_ref(),
                    f.integrals[a].as_ref(),
                    x,
                    randoms[a],
                    2,
                ) * l2;
            }
            if f.world_space {
                quat_rotate(&quat_conjugate(&frame.rotation), &mut d);
            }
            for a in 0..3 {
                pos[a] += d[a];
            }
        }
        if let Some(g) = &self.gravity_modifier {
            // Particle.velocity accumulates gravity; the position step scales it by the speed
            // modifier
            let gravity_modifier = curve_at(
                Some(g),
                loop_time,
                hash_random(seed, particle.index, channel::GRAV),
            );
            let h = gravity_modifier * sg;
            let gravity_velocity = gravity_modifier * age * sm_now;
            for a in 0..3 {
                pos[a] += frame.gravity_local[a] * h;
                vel[a] += frame.gravity_local[a] * gravity_velocity;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn velocity_displacement(
        &self,
        axis: usize,
        x: f64,
        xp: f64,
        r: f64,
        r_s: f64,
        s1: f64,
        life: f64,
    ) -> f64 {
        let v = self.velocity_over_lifetime.as_ref().unwrap();
        let c = v.curves[axis].as_ref();
        let Some((sm, _)) = &self.speed_modifier else {
            return integral_at(c, v.integrals[axis].as_ref(), x, r, 1) * life;
        };
        if !is_curve_mode(c) {
            return curve_at(c, x, r) * s1;
        }
        let prod = |at: f64| match &v.speed_modifier_tables[axis] {
            Some(t) => product_integral_at(t, at, r, r_s),
            None => product_integral_at(&product_tables(c.unwrap(), sm), at, r, r_s),
        };
        if xp > 0.0 {
            (integral_at(c, v.integrals[axis].as_ref(), xp, r, 1) + prod(x) - prod(xp)) * life
        } else {
            prod(x) * life
        }
    }

    /// Unity's procedural prewarm moves particles without the speed modifier until the Play.
    pub(super) fn prewarm_unmodified(&self, birth: f64, age: f64) -> f64 {
        if self.speed_modifier.is_none() || !self.prewarm || !self.procedural_prewarm() {
            return 0.0;
        }
        (self.prewarm_span - birth).clamp(0.0, age.max(0.0))
    }
}
