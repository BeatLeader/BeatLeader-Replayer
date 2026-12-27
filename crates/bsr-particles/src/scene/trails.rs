use super::frame::{rotate_scale, Placement};
use super::{History, ParticleScene, TRAIL_POINTS_MAX, TRAIL_POINTS_STEPPED};
use crate::curve::is_curve_mode;
use crate::rng::{
    channel, generate_random, hash_random, GAME_HASH_TRAIL_COLOR, GAME_HASH_TRAIL_LIFETIME,
    GAME_HASH_TRAIL_LIFE_COLOR, GAME_HASH_TRAIL_RATIO, GAME_HASH_TRAIL_WIDTH,
};
use crate::sim::{Alive, Sim, State};
use crate::trail::{line_params, push_chunked, Trail, TrailPoint, TRAIL_POINTS};
use crate::vecmath::Vector3;

impl ParticleScene {
    /// At a constant velocity the game's vertices; else points at evenly spaced earlier ages.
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
        let random_seed = self.systems[i].sim.random_seed_of(a.index, a.birth);
        let draw = |c: u32| generate_random(random_seed, c, 0);
        if trail.ratio < 1.0 && !(trail.ratio != 0.0 && draw(GAME_HASH_TRAIL_RATIO) <= trail.ratio)
        {
            return;
        }
        let r = [
            draw(GAME_HASH_TRAIL_WIDTH),
            draw(GAME_HASH_TRAIL_COLOR),
            draw(GAME_HASH_TRAIL_LIFE_COLOR),
        ];
        let r_life = draw(GAME_HASH_TRAIL_LIFETIME);
        let now = a.birth + a.age;
        let scalars = self.systems[i].sim.trail_lifetime_scalars(now);
        let duration = trail.duration(a.life, x, r_life, size, scalars);
        let mut v0 = state.position;
        rotate_scale(&place.rotation, &place.scale, &mut v0);
        let base = [world[0] - v0[0], world[1] - v0[1], world[2] - v0[2]];
        let moving = history.filter(|&(_, world_sim)| trail.world_space && !world_sim);
        if a.age < a.life
            && moving.is_none()
            && !trail.size_affects_lifetime
            && !is_curve_mode(trail.lifetime.as_ref())
        {
            let life = (duration, r_life, size);
            let line = if self.systems[i].sim.moves_straight() {
                self.straight_trail(i, trail, a, state, world, place, base, life)
            } else {
                self.run_trail(i, trail, a, world, place, base, life)
            };
            if let Some(line) = line {
                if line.len() >= 2 {
                    let params = line_params(&line, trail.texture_mode);
                    let points: Vec<TrailPoint> = line
                        .iter()
                        .zip(&params)
                        .map(|(&p, &t)| {
                            let (width, color) = trail.point(t, x, r, size, color32);
                            (p, width, self.trail_color(i, color), t)
                        })
                        .collect();
                    push_chunked(&mut self.trail_out, &points, trail.texture_mode);
                }
                return;
            }
        }
        let sim = &mut self.systems[i].sim;
        let cut = match sim.trail_lifetime_peak() {
            Some(peak)
                if sim.trail_lifetime_rose(now, trail.max_duration(sim.life_max, Some(peak))) =>
            {
                Some(trail_cut(sim, trail, a, r_life, size, now, duration))
            }
            _ => None,
        };
        let (head, span) = if let Some(cut) = cut {
            let head = a.age.min(a.life);
            (head, head - (cut - a.birth).max(0.0))
        } else if a.age < a.life {
            (a.age, duration.min(a.age))
        } else {
            (a.life, a.life - (a.age - duration).max(0.0))
        };
        if span.is_nan() || span <= 0.0 {
            return;
        }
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
        let mut line = Vec::with_capacity(n);
        for j in 0..n {
            let tj = j as f64 / (n - 1) as f64;
            line.push(if j == 0 {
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
            });
        }
        let params = line_params(&line, trail.texture_mode);
        let points: Vec<TrailPoint> = line
            .iter()
            .zip(&params)
            .map(|(&p, &t)| {
                let (width, color) = trail.point(t, x, r, size, color32);
                (p, width, self.trail_color(i, color), t)
            })
            .collect();
        push_chunked(&mut self.trail_out, &points, trail.texture_mode);
    }

    /// ParticleSystemTrailGeometryJob: the head, the vertices newest first, the oldest moved toward the next.
    #[allow(clippy::too_many_arguments)]
    fn straight_trail(
        &mut self,
        i: usize,
        trail: &Trail,
        a: &Alive,
        state: &State,
        world: Vector3,
        place: &Placement,
        base: Vector3,
        (lifetime, r_life, size): (f64, f64, f64),
    ) -> Option<Vec<Vector3>> {
        let system = &mut self.systems[i];
        let sim = &mut system.sim;
        let mut v = state.velocity;
        if trail.world_space || sim.simulation_space == 1 {
            rotate_scale(&place.rotation, &place.scale, &mut v);
        }
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        let gap = if speed > 0.0 {
            trail.min_vertex_distance / speed
        } else {
            f64::INFINITY
        };
        let now = a.birth + a.age;
        let cap = TRAIL_POINTS_STEPPED - 1;
        let vertices = match sim.run_updates(&system.run_frames, a.birth, now) {
            Some(updates) => {
                let lives = Lives::over(sim, trail, a, r_life, size, &updates, lifetime);
                vertex_times_over(a.birth, &updates, |k| lives.at(k), gap, cap)?
            }
            None if sim.trail_lifetime_peak().is_some() => return None,
            None => straight_vertex_times(a.birth, now, sim.update_step(), lifetime, gap, cap)?,
        };
        let mut line = Vec::with_capacity(vertices.len() + 1);
        line.push(world);
        for &(_, at) in vertices.iter().rev() {
            let mut p = sim.position_at(a.index, a.birth, at - a.birth, a.life, &place.frame);
            rotate_scale(&place.rotation, &place.scale, &mut p);
            line.push([base[0] + p[0], base[1] + p[1], base[2] + p[2]]);
        }
        let n = line.len();
        if n > 2 {
            let (t0, t1) = (vertices[0].0, vertices[1].0);
            let frac = ((now - t0 - lifetime) / (t1 - t0)).clamp(0.0, 1.0);
            let (oldest, next) = (line[n - 1], line[n - 2]);
            line[n - 1] = std::array::from_fn(|c| oldest[c] + (next[c] - oldest[c]) * frac);
        }
        Some(line)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_trail(
        &mut self,
        i: usize,
        trail: &Trail,
        a: &Alive,
        world: Vector3,
        place: &Placement,
        base: Vector3,
        (lifetime, r_life, size): (f64, f64, f64),
    ) -> Option<Vec<Vector3>> {
        let system = &mut self.systems[i];
        let sim = &mut system.sim;
        let now = a.birth + a.age;
        let updates = sim.run_updates(&system.run_frames, a.birth, now)?;
        let lives = Lives::over(sim, trail, a, r_life, size, &updates, lifetime);
        let in_world = trail.world_space || sim.simulation_space == 1;
        let at = |t: f64| {
            let local = sim.position_at(a.index, a.birth, t - a.birth, a.life, &place.frame);
            let mut drawn = local;
            rotate_scale(&place.rotation, &place.scale, &mut drawn);
            let drawn = [base[0] + drawn[0], base[1] + drawn[1], base[2] + drawn[2]];
            (if in_world { drawn } else { local }, drawn)
        };
        let cap = TRAIL_POINTS_STEPPED - 1;
        let vertices = vertex_points_over(
            a.birth,
            &updates,
            |k| lives.at(k),
            trail.min_vertex_distance,
            cap,
            at,
        )?;
        let mut line = Vec::with_capacity(vertices.len() + 1);
        line.push(world);
        line.extend(vertices.iter().rev().map(|v| v.1));
        let n = line.len();
        if n > 2 {
            let (t0, t1) = (vertices[0].0, vertices[1].0);
            let frac = ((now - t0 - lifetime) / (t1 - t0)).clamp(0.0, 1.0);
            let (oldest, next) = (line[n - 1], line[n - 2]);
            line[n - 1] = std::array::from_fn(|c| oldest[c] + (next[c] - oldest[c]) * frac);
        }
        Some(line)
    }

    /// The LineBuilder linearizes the vertex colour, not the particle colour.
    fn trail_color(&self, i: usize, color32: [u8; 4]) -> [f64; 4] {
        self.packed_color(i, color32)
            .to_le_bytes()
            .map(|b| b as f64 / 255.0)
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
                    list.push((world, size, color32, x));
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
                        let (width, point_color) = trail.point(tj, x, [r; 3], size, color);
                        (world, width, self.trail_color(i, point_color), tj)
                    })
                    .collect();
                push_chunked(&mut self.trail_out, &points, trail.texture_mode);
            }
            self.ribbon_particles = particles;
        }
        self.systems[i].trail = Some(trail);
    }
}

enum Lives {
    Constant(f64),
    PerUpdate(Vec<f64>),
}

impl Lives {
    fn over(
        sim: &Sim,
        trail: &Trail,
        a: &Alive,
        r: f64,
        size: f64,
        updates: &[f64],
        lifetime: f64,
    ) -> Lives {
        if sim.trail_lifetime_peak().is_none() {
            return Lives::Constant(lifetime);
        }
        let at = |&u: &f64| trail_duration_at(sim, trail, a, r, size, u);
        Lives::PerUpdate(updates.iter().map(at).collect())
    }

    fn at(&self, k: usize) -> f64 {
        match self {
            Lives::Constant(lifetime) => *lifetime,
            Lives::PerUpdate(lives) => lives[k],
        }
    }
}

fn trail_duration_at(sim: &Sim, trail: &Trail, a: &Alive, r: f64, size: f64, t: f64) -> f64 {
    let x = if a.life > 0.0 {
        ((t - a.birth) / a.life).clamp(0.0, 1.0)
    } else {
        0.0
    };
    trail.duration(a.life, x, r, size, sim.trail_lifetime_scalars(t))
}

/// The oldest time the vertices reach: each update dropped those past its own lifetime.
fn trail_cut(
    sim: &Sim,
    trail: &Trail,
    a: &Alive,
    r: f64,
    size: f64,
    now: f64,
    lifetime: f64,
) -> f64 {
    let h = sim.update_step();
    let mut cut = now - lifetime;
    if !(h > 0.0) {
        return cut;
    }
    let mut u = now - h;
    while u > cut && u > a.birth {
        cut = cut.max(u - trail_duration_at(sim, trail, a, r, size, u));
        u -= h;
    }
    cut
}

/// TrailModule::Update's vertices (stamp, position time; oldest first) on the update grid at a
/// constant velocity.
pub(super) fn straight_vertex_times(
    birth: f64,
    now: f64,
    h: f64,
    lifetime: f64,
    gap: f64,
    cap: usize,
) -> Option<Vec<(f64, f64)>> {
    if !(h > 0.0) || !lifetime.is_finite() {
        return None;
    }
    let eps = 1e-9 * now.abs().max(1.0);
    let last = ((now - eps) / h).ceil() as i64 - 1;
    let emitting = ((birth - eps) / h).ceil() as i64;
    if emitting > last {
        return Some(vec![(now, birth)]);
    }
    let stamp = emitting as f64 * h;
    let steps_over = |span: f64| (span.max(0.0) / h).floor() as i64 + 1;
    let expires = emitting + steps_over(lifetime);
    let passes = if gap.is_finite() {
        (((birth + gap) / h).floor() as i64 + 1).max(emitting + 1)
    } else {
        i64::MAX
    };
    let second = expires.min(passes);
    if second > last {
        return Some(if now - stamp > lifetime {
            vec![(now, now)]
        } else if now - birth > gap {
            vec![(stamp, birth), (now, now)]
        } else {
            vec![(stamp, birth)]
        });
    }
    let later = grid_vertex_times(second, last, now, h, lifetime, gap, cap)?;
    let keeps_birth = passes < expires && now - second as f64 * h <= lifetime;
    let vertices: Vec<(f64, f64)> = keeps_birth
        .then_some((stamp, birth))
        .into_iter()
        .chain(later.into_iter().map(|t| (t, t)))
        .collect();
    (vertices.len() <= cap).then_some(vertices)
}

fn grid_vertex_times(
    first: i64,
    last: i64,
    now: f64,
    h: f64,
    lifetime: f64,
    gap: f64,
    cap: usize,
) -> Option<Vec<f64>> {
    let steps_over = |span: f64| (span.max(0.0) / h).floor() as i64 + 1;
    let k_life = steps_over(lifetime);
    let k_gap = if gap.is_finite() {
        steps_over(gap)
    } else {
        i64::MAX
    };
    let appends = k_gap < k_life;
    let k = if appends { k_gap } else { k_life };
    let at = |m: i64| (first + m * k) as f64 * h;
    let m_last = (last - first) / k;
    let mut times = if appends {
        let within = ((now - lifetime) / h - first as f64) / k as f64;
        let m0 = (within.ceil() as i64 - 1).clamp(0, m_last);
        if (m_last - m0) as usize + 2 > cap {
            return None;
        }
        (m0..=m_last).map(at).collect()
    } else {
        vec![at(m_last)]
    };
    let newest = at(m_last);
    if now - newest > lifetime {
        times = vec![now];
    } else if now - newest > gap {
        times.push(now);
    }
    Some(times)
}

/// TrailModule::Update over `updates` (the emitting one first, the last = now): (stamp, position
/// time).
pub(super) fn vertex_times_over(
    birth: f64,
    updates: &[f64],
    lifetime_at: impl Fn(usize) -> f64,
    gap: f64,
    cap: usize,
) -> Option<Vec<(f64, f64)>> {
    let Some((&emitting, later)) = updates.split_first() else {
        return Some(Vec::new());
    };
    let mut v = std::collections::VecDeque::from([(emitting, birth)]);
    for (k, &f) in later.iter().enumerate() {
        let lifetime = lifetime_at(k + 1);
        while v.len() > 1 && f - v[1].0 > lifetime {
            v.pop_front();
        }
        if v.len() == 1 && f - v[0].0 > lifetime {
            v.pop_front();
        }
        if v.back().is_none_or(|&(_, at)| f - at > gap) {
            v.push_back((f, f));
            if v.len() > cap {
                return None;
            }
        }
    }
    Some(v.into())
}

/// A new particle's first vertex is its birth position, stamped with the emitting update's time
/// (game trail dumps).
pub(super) fn vertex_points_over(
    birth: f64,
    updates: &[f64],
    lifetime_at: impl Fn(usize) -> f64,
    min_distance: f64,
    cap: usize,
    mut at: impl FnMut(f64) -> (Vector3, Vector3),
) -> Option<Vec<(f64, Vector3)>> {
    let (&emitting, later) = updates.split_first()?;
    let (measured, drawn) = at(birth);
    let mut v: std::collections::VecDeque<(f64, Vector3, Vector3)> =
        std::collections::VecDeque::from([(emitting, measured, drawn)]);
    for (k, &f) in later.iter().enumerate() {
        let lifetime = lifetime_at(k + 1);
        while v.len() > 1 && f - v[1].0 > lifetime {
            v.pop_front();
        }
        if v.len() == 1 && f - v[0].0 > lifetime {
            v.pop_front();
        }
        let (measured, drawn) = at(f);
        let past = v.back().is_none_or(|b| {
            let d: f64 = (0..3).map(|c| (measured[c] - b.1[c]).powi(2)).sum();
            d.sqrt() > min_distance
        });
        if past {
            v.push_back((f, measured, drawn));
            if v.len() > cap {
                return None;
            }
        }
    }
    Some(v.into_iter().map(|(t, _, drawn)| (t, drawn)).collect())
}

#[cfg(test)]
mod tests {
    use super::{straight_vertex_times, vertex_points_over, vertex_times_over};
    use crate::scene::{NodePose, NodeView, ParticleScene, ENV_SCENE_LEAD};
    use crate::trail::TRAIL_STRIDE;
    use crate::AnimatedProperty;
    use glam::{Mat4, Vec3};
    use serde_json::json;

    #[test]
    fn vertices_past_an_updates_lifetime_stay_gone() {
        let updates = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
        let times = |lifetime: &dyn Fn(usize) -> f64| -> Vec<f64> {
            let v = vertex_times_over(0.06, &updates, lifetime, 0.05, 64).unwrap();
            v.iter().map(|v| v.0).collect()
        };
        assert_eq!(times(&|_| 0.5), [0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0]);
        let dip = |k: usize| if k == 5 { 0.05 } else { 0.5 };
        assert_eq!(times(&dip), [0.6, 0.7, 0.8, 0.9, 1.0]);
    }

    #[test]
    fn an_animated_trail_lifetime_acts_on_the_whole_trail() {
        let tag = json!({"psys": {"lengthInSec": 20.0, "looping": true, "playOnAwake": true,
            "renderer": {"m_RenderMode": 5},
            "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 10.0},
                "startSpeed": {"m": 0, "s": 0.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 1.0}},
            "VelocityModule": {"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 0, "s": 0.0},
                "z": {"m": 0, "s": 1.0}},
            "TrailModule": {"enabled": true, "lifetime": {"m": 0, "s": 0.5}, "minVertexDistance": 10.0}}}});
        let longest = |scalar: Option<fn(f64) -> f64>| -> f64 {
            let views = [NodeView {
                name: "Streaks",
                parent: None,
                extras: &tag,
            }];
            let mut scene = ParticleScene::new(&views, false, 1);
            scene.set_drawn(0, true);
            scene.set_trails(0, true);
            if let Some(f) = scalar {
                let s: Vec<[f64; 3]> = (0..=100).map(|k| [f(k as f64 * 0.1); 3]).collect();
                let set = scene.set_animated(0, AnimatedProperty::TrailLifetime, 0.1, &s, &s);
                set.unwrap();
            }
            let pose = |_: u32| NodePose {
                world: Mat4::IDENTITY,
                local_scale: Vec3::ONE,
                visible: true,
            };
            let (mut out, mut ranges) = (Vec::new(), Vec::new());
            scene.frame(4.0, &pose, &mut out, &mut ranges);
            let (first, count) = scene.trail_ranges[0];
            let records = &scene.trail_out[first as usize..][..(count * TRAIL_STRIDE) as usize];
            records
                .chunks(TRAIL_STRIDE as usize)
                .map(|r| {
                    let (head, tail) = (r[0], r[r.len() - 2]);
                    let d: f32 = (0..3).map(|c| (tail[c] - head[c]).powi(2)).sum();
                    d.sqrt() as f64
                })
                .fold(0.0, f64::max)
        };
        let constant = longest(None);
        assert!(constant > 2.5, "{constant}");
        let dropped = longest(Some(|t| if t < 3.0 { 0.5 } else { 0.1 }));
        assert!((0.95..1.05).contains(&dropped), "{dropped}");
        let rose = longest(Some(|t| if t < 3.0 { 0.0 } else { 0.5 }));
        let since_rise = 4.0 + ENV_SCENE_LEAD - 2.9;
        assert!((rose - since_rise).abs() < 0.02, "{rose}");
    }

    fn uniform_updates(birth: f64, now: f64, h: f64) -> Vec<f64> {
        let eps = 1e-9 * now.abs().max(1.0);
        let mut updates: Vec<f64> = (0..)
            .map(|j| j as f64 * h)
            .skip_while(|&t| t < birth - eps)
            .take_while(|&t| t < now - eps)
            .collect();
        updates.push(now);
        updates
    }

    fn per_update(birth: f64, now: f64, h: f64, lifetime: f64, gap: f64) -> Vec<(f64, f64)> {
        let updates = uniform_updates(birth, now, h);
        vertex_times_over(birth, &updates, |_| lifetime, gap, usize::MAX).unwrap()
    }

    #[test]
    fn trail_vertices_grow_and_restart() {
        let close = |a: &[(f64, f64)], b: &[(f64, f64)]| {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(x, y)| (x.0 - y.0).abs() < 1e-12 && (x.1 - y.1).abs() < 1e-12)
        };
        let updates = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.62];
        let reset = vertex_times_over(0.06, &updates, |_| 0.25, f64::INFINITY, 64).unwrap();
        assert!(close(&reset, &[(0.4, 0.4)]), "{reset:?}");
        let young = vertex_times_over(0.06, &updates[..3], |_| 0.25, f64::INFINITY, 64).unwrap();
        assert!(close(&young, &[(0.1, 0.06)]), "{young:?}");
        let updates = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.72];
        let append = vertex_times_over(0.06, &updates, |_| 0.25, 0.17, 64).unwrap();
        assert!(
            close(&append, &[(0.3, 0.3), (0.5, 0.5), (0.7, 0.7)]),
            "{append:?}"
        );
        let held = vertex_times_over(0.06, &updates[..4], |_| 0.25, 0.17, 64).unwrap();
        assert!(close(&held, &[(0.1, 0.06), (0.3, 0.3)]), "{held:?}");
        assert_eq!(
            vertex_times_over(0.06, &updates[..1], |_| 0.25, 0.15, 64),
            Some(vec![(0.1, 0.06)])
        );
        let closed = straight_vertex_times(0.06, 0.62, 0.1, 0.25, f64::INFINITY, 64).unwrap();
        assert!(close(&closed, &[(0.4, 0.4)]), "{closed:?}");
        let closed = straight_vertex_times(0.06, 0.72, 0.1, 0.25, 0.17, 64).unwrap();
        assert!(
            close(&closed, &[(0.3, 0.3), (0.5, 0.5), (0.7, 0.7)]),
            "{closed:?}"
        );
        let closed = straight_vertex_times(0.06, 0.09, 0.1, 0.25, 0.17, 64).unwrap();
        assert!(close(&closed, &[(0.09, 0.06)]), "{closed:?}");
    }

    #[test]
    fn distance_vertices_follow_the_updates() {
        let speed = 3.0;
        let updates: Vec<f64> = (0..40).map(|j| 1.0 + j as f64 * 0.0213).collect();
        let line = |t: f64| ([speed * t, 0.0, 0.0], [speed * t, 0.0, 0.0]);
        let got = vertex_points_over(1.0, &updates, |_| 2.0, 0.2, usize::MAX, line).unwrap();
        let want: Vec<f64> = updates.iter().step_by(4).copied().collect();
        assert_eq!(got.iter().map(|v| v.0).collect::<Vec<_>>(), want);
        let ring = |t: f64| {
            let p = [(4.0 * t).cos(), (4.0 * t).sin(), 0.0];
            (p, p)
        };
        let times = |birth: f64, updates: &[f64]| -> Vec<f64> {
            let got = vertex_points_over(birth, updates, |_| 1.0, 0.2, usize::MAX, ring).unwrap();
            got.iter().map(|v| v.0).collect()
        };
        let hitches = [0.0, 0.006, 0.012, 0.16, 0.166, 0.172, 0.39, 0.396];
        assert_eq!(times(0.0, &hitches), [0.0, 0.16, 0.39]);
        assert_eq!(times(0.1, &[0.16, 0.39]), [0.16, 0.39]);
        assert_eq!(times(0.2, &[0.39]), [0.39]);
        assert_eq!(times(0.2, &[0.21, 0.39]), [0.21, 0.39]);
        let first = vertex_points_over(0.1, &[0.16, 0.39], |_| 1.0, 0.2, usize::MAX, ring).unwrap();
        assert_eq!(first[0].1, ring(0.1).1);
    }

    #[test]
    fn straight_vertices_follow_the_updates() {
        let mut seed = 12345u64;
        let mut u = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let (mut resets, mut appends) = (0, 0);
        for case in 0..4000 {
            let h = [1.0 / 60.0, 1.0 / 90.0, 0.0213][case % 3];
            let lifetime = 0.05 + 0.2 * u();
            let gap = if case % 7 == 0 {
                f64::INFINITY
            } else {
                0.005 + 0.4 * u()
            };
            let birth = 3.0 * u();
            let now = birth + 1.2 * u();
            let want = per_update(birth, now, h, lifetime, gap);
            let got = straight_vertex_times(birth, now, h, lifetime, gap, 10_000).unwrap();
            assert_eq!(got.len(), want.len(), "{case}: {got:?} {want:?}");
            for (g, w) in got.iter().zip(&want) {
                assert!(
                    (g.0 - w.0).abs() < 1e-9 && (g.1 - w.1).abs() < 1e-9,
                    "{case}: {got:?} {want:?}"
                );
            }
            if want.len() == 1 {
                resets += 1;
            } else if want.len() > 2 {
                appends += 1;
            }
        }
        assert!(resets > 500 && appends > 500, "{resets} {appends}");
    }

    #[test]
    fn the_vertex_colour_is_linearized_after_the_gradients() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true,
            "renderer": {"m_RenderMode": 5, "m_ApplyActiveColorSpace": true},
            "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 5.0},
                "startSpeed": {"m": 0, "s": 1.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 2.0}},
            "TrailModule": {"enabled": true, "colorOverTrail": {"m": 0, "a": [1.0, 0.622146, 0.0, 1.0]}}}}});
        let views = [NodeView {
            name: "ChargeF",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        scene.set_trails(0, true);
        let pose = |_: u32| NodePose {
            world: Mat4::IDENTITY,
            local_scale: Vec3::ONE,
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(2.0, &pose, &mut out, &mut ranges);
        let (first, count) = scene.trail_ranges[0];
        assert!(count > 0);
        let records = &scene.trail_out[first as usize..][..(count * TRAIL_STRIDE) as usize];
        for vertex in records.chunks(2) {
            assert_eq!(vertex[1][0].to_bits().to_le_bytes(), [255, 88, 0, 255]);
        }
    }

    #[test]
    fn trail_gradients_run_over_the_distance_not_the_age() {
        let stop = json!({"m": 1, "s": 1.0, "c": {"pre": 2, "post": 2, "k": [
            [0.0, 1.0, 0.0, 0.0, 0, 0.333333, 0.333333], [0.25, 1.0, 0.0, 0.0, 0, 0.333333, 0.333333],
            [0.3, 0.0, 0.0, 0.0, 0, 0.333333, 0.333333], [1.0, 0.0, 0.0, 0.0, 0, 0.333333, 0.333333]]}});
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true,
            "renderer": {"m_RenderMode": 5},
            "modules": {"InitialModule": {"maxNumParticles": 1.0, "startLifetime": {"m": 0, "s": 2.0},
                "startSpeed": {"m": 0, "s": 0.0}},
            "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}},
            "VelocityModule": {"enabled": true, "x": {"m": 0, "s": 0.0}, "y": {"m": 0, "s": 0.0}, "z": stop},
            "TrailModule": {"enabled": true, "lifetime": {"m": 0, "s": 1.0}, "colorOverTrail": {"m": 1, "g": {"mode": 0,
                "a": [[0.0, 1.0], [1.0, 1.0]], "c": [[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]]}}}}}});
        let views = [NodeView {
            name: "Closest Ribbons",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        scene.set_drawn(0, true);
        scene.set_trails(0, true);
        let pose = |_: u32| NodePose {
            world: Mat4::IDENTITY,
            local_scale: Vec3::ONE,
            visible: true,
        };
        let (mut out, mut ranges) = (Vec::new(), Vec::new());
        scene.frame(1.2, &pose, &mut out, &mut ranges);
        let (first, count) = scene.trail_ranges[0];
        assert_eq!(count, 1);
        let records = &scene.trail_out[first as usize..][..TRAIL_STRIDE as usize];
        let head = records[0];
        let colour = |v: &[[f32; 4]]| v[1][0].to_bits().to_le_bytes();
        let held: Vec<_> = records
            .chunks(2)
            .filter(|v| (0..3).all(|c| (v[0][c] - head[c]).abs() < 1e-5))
            .collect();
        assert!(held.len() >= 4, "{records:?}");
        for v in &held {
            assert_eq!(colour(v), [255, 0, 0, 255], "{records:?}");
        }
        assert_eq!(colour(&records[records.len() - 2..]), [0, 0, 255, 255]);
    }
}
