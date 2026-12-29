use super::build::driven_two_constants;
use super::particle_init::ParticleInit;
use super::stepped_path::MAX_PARTICLE_DT;
use super::{Sim, SystemFrame};
use crate::curve::{
    curve_at, integral_at, is_curve_mode, product_integral_at, product_tables, speed_integrals,
};
use crate::vecmath::{quat_conjugate, quat_rotate, Vector3};

struct SpeedTerms {
    x: f64,
    xp: f64,
    s1: f64,
    sg: f64,
    sm_now: f64,
    r_s: f64,
}

pub(super) struct MotionTerms {
    speed: SpeedTerms,
    lifetime: Option<(Vector3, Vector3)>,
    curve_velocity: Vector3,
}

impl Sim {
    pub(super) fn affine_motion(&self) -> bool {
        self.speed_modifier.is_none()
            && self.velocity_over_lifetime.is_none()
            && self.force_over_lifetime.is_none()
            && self.gravity_modifier.is_none()
            && !self.animated.moves()
    }

    pub fn moves_straight(&self) -> bool {
        self.affine_motion()
            && self.force_profile.is_none()
            && self.noise.is_none()
            && !(self.limit_velocity_on && self.limit_velocity.is_some())
            && !(self.orbital_on && (self.orbital.is_some() || self.animated.orbits()))
            && !self.has_fields()
            && !self.collides()
    }

    /// Particle.randomSeed.
    pub fn random_seed_of(&mut self, k: u64, birth: f64) -> u32 {
        let loop_time = self.loop_time(birth);
        let entry = self.particle_init(k, birth, loop_time);
        self.entries[entry].random_seed
    }

    /// One Update1Incremental step on the sim clock.
    pub fn update_step(&self) -> f64 {
        self.field_step
    }

    /// The updates from the emitting one to `now` on a run's frame ends; None when they stop short.
    pub fn run_updates(&self, frames: &[f64], birth: f64, now: f64) -> Option<Vec<f64>> {
        let h = self.field_step;
        let tol = 0.25 * h;
        let eps = 1e-9 * now.abs().max(1.0);
        let end = frames.partition_point(|&f| f <= now + tol);
        let recorded = &frames[..end];
        let (&oldest, &newest) = (recorded.first()?, recorded.last()?);
        if now - newest > 1.5 * h {
            return None;
        }
        let mut out = Vec::new();
        let mut j = ((birth - eps) / h).ceil();
        while j * h < oldest - tol {
            out.push(j * h);
            j += 1.0;
        }
        let start = recorded.partition_point(|&f| f < birth - eps);
        let last = if now - newest <= tol { end - 1 } else { end };
        for &f in recorded[start.min(last)..last].iter().chain([now].iter()) {
            // Update1b splits a step over maximumParticleTimestep
            if let Some(&prev) = out.last() {
                let n = ((f - prev) / MAX_PARTICLE_DT).ceil();
                for k in 1..n as usize {
                    out.push(prev + (f - prev) * k as f64 / n);
                }
            }
            out.push(f);
        }
        Some(out)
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
        let terms = self.motion_terms(particle, age, life, frame);
        self.motion_with(particle, loop_time, age, life, frame, &terms, pos, vel);
    }

    #[inline(always)]
    pub(super) fn motion_terms(
        &self,
        particle: &ParticleInit,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> MotionTerms {
        let speed = self.speed_terms(particle, age, life);
        let mut curve_velocity = [0.0; 3];
        let lifetime =
            self.lifetime_motion(particle, age, life, frame, &speed, &mut curve_velocity);
        MotionTerms {
            speed,
            lifetime,
            curve_velocity,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn motion_with(
        &self,
        particle: &ParticleInit,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
        terms: &MotionTerms,
        pos: &mut Vector3,
        vel: &mut Vector3,
    ) {
        let st = &terms.speed;
        let (x, sg, sm_now) = (st.x, st.sg, st.sm_now);
        *pos = particle.position;
        let sp = particle.speed;
        let start_velocity = [
            particle.direction[0] * sp,
            particle.direction[1] * sp,
            particle.direction[2] * sp,
        ];
        for i in 0..3 {
            pos[i] += start_velocity[i] * st.s1;
            vel[i] = start_velocity[i] * sm_now;
        }
        let tb = self.profile_time(particle.birth);
        if let Some((d, lifetime_velocity)) = terms.lifetime {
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
            let randoms = particle.force_random;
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
        if let Some(a) = &self.animated.gravity {
            let r = particle.gravity_random;
            let two = driven_two_constants(self.gravity_modifier.as_ref());
            let ((max_d, max_v), (min_d, min_v)) =
                (a.scalar.effect(tb, age), a.min_scalar.effect(tb, age));
            let (h, gravity_velocity) = if two {
                (
                    min_d[0] + (max_d[0] - min_d[0]) * r,
                    min_v[0] + (max_v[0] - min_v[0]) * r,
                )
            } else {
                (max_d[0], max_v[0])
            };
            for a in 0..3 {
                pos[a] += frame.gravity_local[a] * h;
                vel[a] += frame.gravity_local[a] * gravity_velocity;
            }
        } else if let Some(g) = &self.gravity_modifier {
            // Particle.velocity accumulates gravity; the position step scales it by the speed
            // modifier
            let gravity_modifier = curve_at(Some(g), loop_time, particle.gravity_random);
            let h = gravity_modifier * sg;
            let gravity_velocity = gravity_modifier * age * sm_now;
            for a in 0..3 {
                pos[a] += frame.gravity_local[a] * h;
                vel[a] += frame.gravity_local[a] * gravity_velocity;
            }
        }
    }

    #[inline(always)]
    fn speed_terms(&self, particle: &ParticleInit, age: f64, life: f64) -> SpeedTerms {
        let x = if life > 0.0 {
            (age / life).min(1.0)
        } else {
            0.0
        };
        // a procedural prewarm's part of the age moves without the speed modifier
        let (mut s1, mut sg, mut sm_now, mut r_s) = (age, 0.5 * age * age, 1.0, 0.0);
        let pre = self.prewarm_unmodified(particle.birth, age);
        let xp = if life > 0.0 { (pre / life).min(x) } else { 0.0 };
        if let (Some((c, _)), Some(a)) = (&self.speed_modifier, &self.animated.speed_modifier) {
            r_s = particle.speed_modifier_random;
            (s1, sg, sm_now) = self.animated_speed_integrals(
                a,
                driven_two_constants(Some(c)),
                particle.birth,
                pre,
                age,
                r_s,
            );
        } else if let Some((c, tabs)) = &self.speed_modifier {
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
        SpeedTerms {
            x,
            xp,
            s1,
            sg,
            sm_now,
            r_s,
        }
    }

    pub(super) fn linear_rate_varies(&self) -> bool {
        let curve_vol = self
            .velocity_over_lifetime
            .as_ref()
            .is_some_and(|v| v.curves.iter().any(|c| is_curve_mode(c.as_ref())));
        let curve_speed = self
            .speed_modifier
            .as_ref()
            .is_some_and(|(c, _)| is_curve_mode(Some(c)));
        self.animated.velocity.is_none()
            && self.animated.speed_modifier.is_none()
            && (curve_vol || curve_speed)
    }

    pub(super) fn linear_displacement(
        &self,
        particle: &ParticleInit,
        terms: &MotionTerms,
    ) -> Vector3 {
        let d = terms.lifetime.map_or([0.0; 3], |(d, _)| d);
        [0, 1, 2].map(|a| particle.direction[a] * particle.speed * terms.speed.s1 + d[a])
    }

    pub(super) fn linear_rate_of(
        &self,
        particle: &ParticleInit,
        age: f64,
        frame: &SystemFrame,
        terms: &MotionTerms,
    ) -> Vector3 {
        let mut lv = terms.curve_velocity;
        if self
            .velocity_over_lifetime
            .as_ref()
            .is_some_and(|v| v.world_space)
        {
            quat_rotate(&quat_conjugate(&frame.rotation), &mut lv);
        }
        let sm = if self.prewarm_unmodified(particle.birth, f64::INFINITY) > age {
            1.0
        } else {
            terms.speed.sm_now
        };
        [0, 1, 2].map(|a| (particle.direction[a] * particle.speed + lv[a]) * sm)
    }

    fn linear_rate(
        &self,
        particle: &ParticleInit,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> Vector3 {
        let x = if life > 0.0 {
            (age / life).min(1.0)
        } else {
            0.0
        };
        let lv =
            self.lifetime_velocity(particle, x, self.profile_time(particle.birth) + age, frame);
        let sm = if self.prewarm_unmodified(particle.birth, f64::INFINITY) > age {
            1.0
        } else {
            self.speed_modifier_at(x, particle.speed_modifier_random, particle.birth + age)
        };
        [0, 1, 2].map(|a| (particle.direction[a] * particle.speed + lv[a]) * sm)
    }

    pub(super) fn linear_left_sum_lag(
        &self,
        particle: &ParticleInit,
        age: f64,
        life: f64,
        frame: &SystemFrame,
        terms: &MotionTerms,
    ) -> Vector3 {
        if !self.linear_rate_varies() {
            return [0.0; 3];
        }
        let (end, start) = (
            self.linear_rate_of(particle, age, frame, terms),
            self.linear_rate(particle, 0.0, life, frame),
        );
        // the position step moves at the update's start age: a left sum
        [0, 1, 2].map(|a| -0.5 * self.field_step * (end[a] - start[a]))
    }

    #[inline(always)]
    fn lifetime_motion(
        &self,
        particle: &ParticleInit,
        age: f64,
        life: f64,
        frame: &SystemFrame,
        st: &SpeedTerms,
        curve_velocity: &mut Vector3,
    ) -> Option<(Vector3, Vector3)> {
        let tb = self.profile_time(particle.birth);
        if let Some(a) = &self.animated.velocity {
            let r = particle.velocity_random;
            let curves = self.velocity_over_lifetime.as_ref().map(|v| &v.curves);
            let two = |axis: usize| curves.is_some_and(|c| driven_two_constants(c[axis].as_ref()));
            let ((_, max_d), (_, min_d)) = (a.scalar.effect(tb, age), a.min_scalar.effect(tb, age));
            let mut d = [0.0; 3];
            let mut lifetime_velocity = [0.0; 3];
            for axis in 0..3 {
                let (s, n) = a.at(tb + age, axis);
                (d[axis], lifetime_velocity[axis]) = if two(axis) {
                    (
                        min_d[axis] + (max_d[axis] - min_d[axis]) * r[axis],
                        n + (s - n) * r[axis],
                    )
                } else {
                    (max_d[axis], s)
                };
            }
            if self
                .velocity_over_lifetime
                .as_ref()
                .is_some_and(|v| v.world_space)
            {
                let q = quat_conjugate(&frame.rotation);
                quat_rotate(&q, &mut d);
                quat_rotate(&q, &mut lifetime_velocity);
            }
            return Some((d, lifetime_velocity));
        }
        let v = self.velocity_over_lifetime.as_ref()?;
        let r = particle.velocity_random;
        let mut d = [0.0; 3];
        let mut lifetime_velocity = [0.0; 3];
        for a in 0..3 {
            d[a] = self.velocity_displacement(a, st.x, st.xp, r[a], st.r_s, st.s1, life);
            curve_velocity[a] = curve_at(v.curves[a].as_ref(), st.x, r[a]);
            lifetime_velocity[a] = curve_velocity[a] * st.sm_now;
        }
        if v.world_space {
            let q = quat_conjugate(&frame.rotation);
            quat_rotate(&q, &mut d);
            quat_rotate(&q, &mut lifetime_velocity);
        }
        Some((d, lifetime_velocity))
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
