use super::frame::{rotate_scale, Placement};
use super::{History, ParticleScene, TRAIL_POINTS_MAX, TRAIL_POINTS_STEPPED};
use crate::rng::{channel, hash_random};
use crate::sim::{Alive, State};
use crate::trail::{push_chunked, Trail, TrailPoint, TRAIL_POINTS};
use crate::vecmath::Vector3;

impl ParticleScene {
    /// Unity drops a vertex per minVertexDistance; here points at evenly spaced earlier ages.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_trail(
        &mut self,
        i: usize,
        trail: &Trail,
        a: &Alive,
        state: &State,
        color32: [u8; 4],
        world: Vector3,
        place: &Placement,
        song: f64,
        history: Option<(History, bool)>,
    ) {
        let seed = self.systems[i].sim.seed;
        let x = if a.life > 0.0 {
            (a.age / a.life).min(1.0)
        } else {
            0.0
        };
        let size = state.size[0] * self.size_scale(i, &place.size_scale);
        if trail.mode == 1 {
            self.ribbon_particles
                .push((a.birth, world, size, color32, x));
            return;
        }
        if trail.ratio < 1.0 && hash_random(seed, a.index, channel::TRAIL_RATIO) >= trail.ratio {
            return;
        }
        let r = hash_random(seed, a.index, channel::TRAIL);
        let duration = trail.duration(a.life, x, r, size);
        let (head, span) = if a.age < a.life {
            (a.age, duration.min(a.age))
        } else {
            (a.life, a.life - (a.age - duration).max(0.0))
        };
        if span.is_nan() || span <= 0.0 {
            return;
        }
        let particle_color = self
            .packed_color(i, color32)
            .to_le_bytes()
            .map(|b| b as f64 / 255.0);
        let mut v0 = state.position;
        rotate_scale(&place.rotation, &place.scale, &mut v0);
        let base = [world[0] - v0[0], world[1] - v0[1], world[2] - v0[2]];
        let n = match history {
            Some(_) => {
                let mut v = state.velocity;
                rotate_scale(&place.rotation, &place.scale, &mut v);
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() * span;
                let n = ((len / trail.min_vertex_distance).ceil() as usize + 1)
                    .clamp(TRAIL_POINTS, TRAIL_POINTS_MAX);
                // the game drops a vertex per frame: a stepped path gets a point per step
                match self.systems[i].sim.path_step() {
                    Some(h) if h > 0.0 => {
                        n.max(((span / h).ceil() as usize + 1).min(TRAIL_POINTS_STEPPED))
                    }
                    _ => n,
                }
            }
            None => TRAIL_POINTS,
        };
        let moving = history.filter(|&(_, world_sim)| trail.world_space && !world_sim);
        let mut points = Vec::with_capacity(n);
        for j in 0..n {
            let tj = j as f64 / (n - 1) as f64;
            let point = if j == 0 {
                world
            } else {
                let age = head - span * tj;
                let local =
                    self.systems[i]
                        .sim
                        .position_at(a.index, a.birth, age, a.life, &place.frame);
                match moving.and_then(|(h, _)| self.placement_at(i, song - (a.age - age), h)) {
                    Some(then) => then.place(&local),
                    None => {
                        let mut v = local;
                        rotate_scale(&place.rotation, &place.scale, &mut v);
                        [base[0] + v[0], base[1] + v[1], base[2] + v[2]]
                    }
                }
            };
            let (width, color) = trail.point(tj, x, r, size, particle_color);
            points.push((point, width, color, tj));
        }
        push_chunked(&mut self.trail_out, &points, trail.texture_mode);
    }

    /// attachRibbonsToTransform starts each ribbon at the system's position.
    pub(super) fn finish_trails(&mut self, i: usize, trail: Option<Trail>, position: Vector3) {
        let Some(trail) = trail else { return };
        if trail.mode == 1 && !self.ribbon_particles.is_empty() {
            let seed = self.systems[i].sim.seed;
            let r = hash_random(seed, 0, channel::TRAIL);
            let mut particles = std::mem::take(&mut self.ribbon_particles);
            particles.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut list = Vec::new();
            for ribbon in 0..trail.ribbons {
                list.clear();
                for &(_, world, size, color32, x) in
                    particles.iter().skip(ribbon).step_by(trail.ribbons)
                {
                    let color = self
                        .packed_color(i, color32)
                        .to_le_bytes()
                        .map(|b| b as f64 / 255.0);
                    list.push((world, size, color, x));
                }
                if trail.attach_to_transform {
                    if let Some(&(_, size, color, x)) = list.first() {
                        list.insert(0, (position, size, color, x));
                    }
                }
                let m = list.len();
                if m < 2 {
                    continue;
                }
                let points: Vec<TrailPoint> = list
                    .iter()
                    .enumerate()
                    .map(|(j, &(world, size, color, x))| {
                        let tj = j as f64 / (m - 1) as f64;
                        let (width, point_color) = trail.point(tj, x, r, size, color);
                        (world, width, point_color, tj)
                    })
                    .collect();
                push_chunked(&mut self.trail_out, &points, trail.texture_mode);
            }
            self.ribbon_particles = particles;
        }
        self.systems[i].trail = Some(trail);
    }
}
