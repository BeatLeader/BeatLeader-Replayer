use super::particle_init::ParticleInit;
use super::step_store::{StepStore, STORE_MARK_SPACING};
use super::{Sim, SystemFrame, PREWARM_FIXED_DT};
use crate::curve::{curve_at, curve_is_zero};
use crate::noise;
use crate::rng::{
    generate_random, GAME_HASH_NOISE_POSITION, GAME_HASH_NOISE_ROTATION, GAME_HASH_NOISE_STRENGTH,
};
use crate::vecmath::Vector3;

/// The viewer's limits, not game rules: past a particle's share of the steps they lengthen.
const NOISE_SYSTEM_STEPS: usize = 1 << 24;

const NOISE_MIN_STEPS: usize = 1024;

const NOISE_SYSTEM_STORED: usize = 1 << 21;

const NOISE_MAX_STORED: usize = 8192;

struct NoiseDraws {
    offset: Vector3,
    strength: Vector3,
    position: f64,
    rotation: f64,
}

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

    pub(crate) fn steps_noise(&self) -> bool {
        self.noise.is_some()
    }

    fn noise_draws(&self, particle: &ParticleInit) -> NoiseDraws {
        let sys_seed = self
            .burst_seed
            .or(self.game_sequence.as_ref().map(|g| g.seed))
            .unwrap_or(self.seed);
        let rs = particle.random_seed;
        NoiseDraws {
            offset: [0, 1, 2].map(|i| 100.0 * generate_random(sys_seed, 0, i)),
            strength: [0, 1, 2].map(|i| generate_random(rs, GAME_HASH_NOISE_STRENGTH, i)),
            position: generate_random(rs, GAME_HASH_NOISE_POSITION, 0),
            rotation: generate_random(rs, GAME_HASH_NOISE_ROTATION, 0),
        }
    }

    // NoiseModule::Update scrolls before CalculateNoise: a step samples at its start, scrolled to
    // its end
    // World simulation space samples and pushes in world units
    #[allow(clippy::too_many_arguments)]
    fn noise_push(
        &self,
        draws: &NoiseDraws,
        q: &Vector3,
        birth: f64,
        a1: f64,
        xm: f64,
        frame: &SystemFrame,
    ) -> (Vector3, Vector3) {
        let settings = self.noise.as_ref().unwrap();
        let world = self.simulation_space == 1;
        let q = if world { frame.point_to_world(q) } else { *q };
        let damp = if settings.damping {
            1.0 / settings.params.frequency.max(1e-6)
        } else {
            1.0
        };
        let scroll = if settings.scroll_speed.is_some() {
            curve_at(settings.scroll_speed.as_ref(), 0.0, 1.0)
        } else {
            0.0
        };
        let st = (birth + a1 - self.noise_origin.unwrap_or(0.0)).max(0.0);
        let o = draws.offset;
        let nf = noise::field(
            &settings.params,
            q[0] + o[0],
            q[1] + o[1],
            q[2] + o[2],
            st * scroll,
        );
        let sx = curve_at(settings.strength.as_ref(), xm, draws.strength[0]);
        let (sy, sz) = if settings.separate_axes {
            (
                curve_at(settings.strength_y.as_ref(), xm, draws.strength[1]),
                curve_at(settings.strength_z.as_ref(), xm, draws.strength[2]),
            )
        } else {
            (sx, sx)
        };
        let push = [nf[0] * sx * damp, nf[1] * sy * damp, nf[2] * sz * damp];
        let moves = if world {
            frame.vector_to_frame(&push)
        } else {
            push
        };
        (moves, push)
    }

    fn noise_amounts(&self, draws: &NoiseDraws, xm: f64) -> (f64, f64) {
        let settings = self.noise.as_ref().unwrap();
        let position = if settings.position_amount.is_some() {
            curve_at(settings.position_amount.as_ref(), xm, draws.position)
        } else {
            0.0
        };
        let rotation = if settings.rotation_amount.is_some() {
            curve_at(settings.rotation_amount.as_ref(), xm, draws.rotation) * std::f64::consts::PI
                / 360.0
        } else {
            0.0
        };
        (position, rotation)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn noise_step(
        &self,
        particle: &ParticleInit,
        position: &Vector3,
        a0: f64,
        h: f64,
        life: f64,
        smv: f64,
        frame: &SystemFrame,
    ) -> Vector3 {
        if self.noise.is_none() {
            return [0.0; 3];
        }
        let draws = self.noise_draws(particle);
        let xm = if life > 0.0 {
            (a0 / life).min(1.0)
        } else {
            0.0
        };
        let (moves, _) = self.noise_push(&draws, position, particle.birth, a0 + h, xm, frame);
        let k = self.noise_amounts(&draws, xm).0 * smv * h;
        moves.map(|f| f * k)
    }

    // CalculateNoiseJob adds to the animated velocity: an Euler step per update, from where the
    // particle starts it
    #[allow(clippy::too_many_arguments)]
    pub(super) fn noise_at(
        &self,
        birth: f64,
        particle: &ParticleInit,
        table: &mut StepStore,
        loop_time: f64,
        age: f64,
        life: f64,
        frame: &SystemFrame,
    ) -> [f64; 6] {
        let settings = self.noise.as_ref().unwrap();
        let stride = if curve_is_zero(settings.rotation_amount.as_ref()) {
            3
        } else {
            6
        };
        let schedule = self.step_schedule.active().then_some(&self.step_schedule);
        let epoch = self.step_schedule.epoch();
        if table.is_empty()
            || table.stride() != stride
            || table.key != epoch
            || schedule
                .zip(table.fell_off())
                .is_some_and(|(s, a)| s.next_age(birth, a, 0.0).is_some())
        {
            let per_particle = |total: usize| total / self.max_particles.max(1);
            let run_cap =
                per_particle(NOISE_SYSTEM_STORED).clamp(STORE_MARK_SPACING, NOISE_MAX_STORED);
            table.reset(&[0.0; 6][..stride], run_cap, epoch);
        }
        let exact = (NOISE_SYSTEM_STEPS / self.max_particles.max(1)).max(NOISE_MIN_STEPS);
        let h = self.field_step;
        let late = if life.is_finite() {
            h.max(life / exact as f64)
        } else {
            h
        };
        let draws = self.noise_draws(particle);
        let r_s = if self.speed_modifier.is_some() {
            particle.speed_modifier_random
        } else {
            0.0
        };
        let next = |j: usize, a: f64| match schedule {
            _ if j >= exact => (a + late, false),
            Some(s) => s
                .next_age(birth, a, 0.0)
                .map_or((a + h, true), |end| (end, false)),
            None => (a + h, false),
        };
        let bracket = table.bracket(age.max(0.0), next, |a0, a1, s, out| {
            let (mut p, mut v) = ([0.0; 3], [0.0; 3]);
            self.motion(particle, loop_time, a0, life, frame, &mut p, &mut v);
            let q = [p[0] + s[0], p[1] + s[1], p[2] + s[2]];
            let xm = if life > 0.0 {
                (a0 / life).min(1.0)
            } else {
                0.0
            };
            let (moves, push) = self.noise_push(&draws, &q, birth, a1, xm, frame);
            let (position, rotation) = self.noise_amounts(&draws, xm);
            let smv = self.speed_modifier_at(xm, r_s, birth + a0);
            let (kp, kr) = (position * smv * (a1 - a0), rotation * (a1 - a0));
            for i in 0..3 {
                out[i] = s[i] + moves[i] * kp;
                out[3 + i] = s[3 + i] + push[i] * kr;
            }
        });
        std::array::from_fn(|i| if i < stride { bracket.at(age, i) } else { 0.0 })
    }
}
