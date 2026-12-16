use super::census::start_draws;
use super::lanes::{generate_unit, random_unit_vectors, Lanes};
use super::vector::{
    add3, aligned_rotation, normalize_or_forward, place, rotate, squared_length, IDENTITY,
    NORMALIZE_EPSILON,
};
use super::{EmittedSystem, Particle, PERCENT_MAX};
use crate::noise::field;
use crate::rng::{GAME_HASH_ROTATION, GAME_HASH_START_SPEED};

const DRAG_EPSILON: f32 = 1e-15;

impl EmittedSystem {
    /// ShapeModule start and EmitterStoreData per group of four, then StartVelocity.
    pub(super) fn spawn(&self, e: usize, out: &mut Vec<Particle>) {
        self.spawn_with(e, self.census.records[e].shape, out);
    }

    pub(super) fn spawn_with(&self, e: usize, mut shape: Lanes, out: &mut Vec<Particle>) {
        let emit = &self.emits[e];
        let record = &self.census.records[e];
        let mut initial = record.initial;
        let starts = start_draws(&mut initial, &self.settings, emit);
        let n = record.accepted;
        let rotation = emit.shape_rotation.unwrap_or(IDENTITY);
        let color = emit.color.unwrap_or(self.settings.start_color);
        let [speed_min, speed_max] = self.settings.start_speed;
        for g in 0..n.div_ceil(4) as usize {
            let (positions, directions) = self.settings.shape.group(&mut shape, g, n);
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

    /// Noise, ClampVelocity (dampen, drag), the age, the position; the dead removed from the last.
    pub(super) fn update(&self, particles: &mut Vec<Particle>, dt: f32, scroll: f32) {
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
