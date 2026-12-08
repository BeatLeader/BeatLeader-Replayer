use super::particle_init::ParticleInit;
use super::stepped_path::{ahead_phase, StepTable};
use super::{Sim, SystemFrame, PREWARM_FIXED_DT};
use crate::curve::{curve_at, curve_max_abs};
use crate::noise;
use crate::rng::{
    generate_random, GAME_HASH_NOISE_POSITION, GAME_HASH_NOISE_ROTATION, GAME_HASH_NOISE_STRENGTH,
};
use crate::vecmath::Vector3;

/// The drift holds after 600 s.
pub(super) const NOISE_STEP: f64 = 0.1;

pub(super) const NOISE_STEP_FINE: f64 = 0.02;

pub(super) const NOISE_MAX_STEPS: usize = 6000;

impl Sim {
    /// NoiseModule::Update scrolls only in steps that start with particles (opt-in: Vivify).
    pub fn set_noise_stepped(&mut self, on: bool) {
        self.noise_stepped = on && self.noise.is_some();
        self.noise_origin = self.noise_stepped.then(|| self.noise_scroll_origin());
        self.clear_cache();
    }

    pub(super) fn noise_in_path(&self) -> bool {
        self.noise_stepped
            && ((self.orbital_on && self.orbital.is_some()) || self.has_fields() || self.collides())
    }

    /// Update1Incremental's prewarm steps; after it the frames (unknown: the emission time).
    pub(super) fn noise_scroll_origin(&self) -> f64 {
        let first = self.bursts.iter().map(|b| b.time).fold(
            if self.rate_const > 0.0 {
                1.0 / self.rate_const
            } else {
                f64::INFINITY
            },
            f64::min,
        ) + self.start_delay;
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

    pub(super) fn noise_step(
        &self,
        particle: &ParticleInit,
        position: &Vector3,
        a0: f64,
        h: f64,
        life: f64,
        smv: f64,
    ) -> Vector3 {
        let Some(settings) = self.noise.as_ref() else {
            return [0.0; 3];
        };
        let damp = if settings.damping {
            1.0 / settings.params.frequency.max(1e-6)
        } else {
            1.0
        };
        let sys_seed = self
            .burst_seed
            .or(self.game_sequence.as_ref().map(|g| g.seed))
            .unwrap_or(self.seed);
        let o = [0, 1, 2].map(|i| 100.0 * generate_random(sys_seed, 0, i));
        let rs = particle.random_seed;
        let pos_amt = if settings.position_amount.is_some() {
            curve_at(
                settings.position_amount.as_ref(),
                0.0,
                generate_random(rs, GAME_HASH_NOISE_POSITION, 0),
            )
        } else {
            0.0
        };
        let scroll = if settings.scroll_speed.is_some() {
            curve_at(settings.scroll_speed.as_ref(), 0.0, 1.0)
        } else {
            0.0
        };
        let st = (particle.birth + a0 - self.noise_origin.unwrap_or(0.0)).max(0.0);
        let nf = noise::field(
            &settings.params,
            position[0] + o[0],
            position[1] + o[1],
            position[2] + o[2],
            st * scroll,
        );
        let xm = if life > 0.0 {
            (a0 / life).min(1.0)
        } else {
            0.0
        };
        let sx = curve_at(
            settings.strength.as_ref(),
            xm,
            generate_random(rs, GAME_HASH_NOISE_STRENGTH, 0),
        );
        let sy = if settings.separate_axes {
            curve_at(
                settings.strength_y.as_ref(),
                xm,
                generate_random(rs, GAME_HASH_NOISE_STRENGTH, 1),
            )
        } else {
            sx
        };
        let sz = if settings.separate_axes {
            curve_at(
                settings.strength_z.as_ref(),
                xm,
                generate_random(rs, GAME_HASH_NOISE_STRENGTH, 2),
            )
        } else {
            sx
        };
        let k = pos_amt * smv * h * damp;
        [nf[0] * sx * k, nf[1] * sy * k, nf[2] * sz * k]
    }

    /// Matches the game's dumps in 2D; the 3D long-term paths drift (~0.2 m by 1-2 s).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn noise_at(
        &self,
        birth: f64,
        particle: &ParticleInit,
        table: &mut StepTable,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> [f64; 6] {
        let settings = self.noise.as_ref().unwrap();
        let damp = if settings.damping {
            1.0 / settings.params.frequency.max(1e-6)
        } else {
            1.0
        };
        let h = if damp
            * curve_max_abs(settings.strength.as_ref())
            * curve_max_abs(settings.position_amount.as_ref())
            > 1.0
        {
            NOISE_STEP_FINE
        } else {
            NOISE_STEP
        };
        let max_steps = ((life / h).ceil() as usize + 1).min(NOISE_MAX_STEPS);
        if table.values.is_empty() {
            table.values = vec![0.0; 6 * (max_steps.min(64) + 1)];
        }
        // a burst's particles would all reach a grid step in the same frame
        let want = ((age / h + ahead_phase(particle.index)).floor() as usize + 1).min(max_steps);
        if table.steps < want {
            if table.values.len() < 6 * (want + 1) {
                table
                    .values
                    .resize(6 * (max_steps.min(want.max(table.steps * 2)) + 1), 0.0);
            }
            let sys_seed = self
                .burst_seed
                .or(self.game_sequence.as_ref().map(|g| g.seed))
                .unwrap_or(self.seed);
            let (ox, oy, oz) = (
                100.0 * generate_random(sys_seed, 0, 0),
                100.0 * generate_random(sys_seed, 0, 1),
                100.0 * generate_random(sys_seed, 0, 2),
            );
            let rs = particle.random_seed;
            let (sx0, sy0, sz0) = (
                generate_random(rs, GAME_HASH_NOISE_STRENGTH, 0),
                generate_random(rs, GAME_HASH_NOISE_STRENGTH, 1),
                generate_random(rs, GAME_HASH_NOISE_STRENGTH, 2),
            );
            let pos_amt = if settings.position_amount.is_some() {
                curve_at(
                    settings.position_amount.as_ref(),
                    0.0,
                    generate_random(rs, GAME_HASH_NOISE_POSITION, 0),
                )
            } else {
                0.0
            };
            let rot_amt = if settings.rotation_amount.is_some() {
                (curve_at(
                    settings.rotation_amount.as_ref(),
                    0.0,
                    generate_random(rs, GAME_HASH_NOISE_ROTATION, 0),
                ) * std::f64::consts::PI)
                    / 360.0
            } else {
                0.0
            };
            let scroll = if settings.scroll_speed.is_some() {
                curve_at(settings.scroll_speed.as_ref(), 0.0, 1.0)
            } else {
                0.0
            };
            let sm = self.speed_modifier.as_ref();
            let r_s = if sm.is_some() {
                particle.speed_modifier_random
            } else {
                0.0
            };
            let (mut p, mut vtmp) = ([0.0; 3], [0.0; 3]);
            for j in table.steps..want {
                let tm = (j as f64 + 0.5) * h;
                let xm = if life > 0.0 {
                    (tm / life).min(1.0)
                } else {
                    0.0
                };
                self.motion(particle, loop_time, tm, life, frame, &mut p, &mut vtmp);
                let o = 6 * j;
                let v = &table.values;
                let st = match self.noise_origin {
                    Some(origin) => (birth + tm - origin).max(0.0),
                    None => birth + tm,
                };
                let nf = noise::field(
                    &settings.params,
                    p[0] + v[o] as f64 + ox,
                    p[1] + v[o + 1] as f64 + oy,
                    p[2] + v[o + 2] as f64 + oz,
                    st * scroll,
                );
                let sx = curve_at(settings.strength.as_ref(), xm, sx0);
                let sy = if settings.separate_axes {
                    curve_at(settings.strength_y.as_ref(), xm, sy0)
                } else {
                    sx
                };
                let sz = if settings.separate_axes {
                    curve_at(settings.strength_z.as_ref(), xm, sz0)
                } else {
                    sx
                };
                let (fx, fy, fz) = (nf[0] * sx * damp, nf[1] * sy * damp, nf[2] * sz * damp);
                let smv = sm.map_or(1.0, |(c, _)| curve_at(Some(c), xm, r_s));
                let kp = pos_amt * smv * h;
                let kr = rot_amt * h;
                let v = &mut table.values;
                v[o + 6] = (v[o] as f64 + fx * kp) as f32;
                v[o + 7] = (v[o + 1] as f64 + fy * kp) as f32;
                v[o + 8] = (v[o + 2] as f64 + fz * kp) as f32;
                v[o + 9] = (v[o + 3] as f64 + fx * kr) as f32;
                v[o + 10] = (v[o + 4] as f64 + fy * kr) as f32;
                v[o + 11] = (v[o + 5] as f64 + fz * kr) as f32;
            }
            table.steps = want;
        }
        let jj = ((age / h).floor() as usize).min(table.steps - 1);
        let f = (age / h - jj as f64).clamp(0.0, 1.0);
        let v = &table.values;
        let mut out = [0.0; 6];
        for i in 0..6 {
            let a = v[6 * jj + i] as f64;
            out[i] = a + (v[6 * jj + 6 + i] as f64 - a) * f;
        }
        out
    }
}
