use super::frame::{rotate_scale, Placement};
use super::{History, NodePose, ParticleInstance, ParticleScene, EXTRA_VEC4S};
use crate::sim::{Alive, Sim, SystemFrame};
use crate::trail::Trail;
use crate::vecmath::{cross, quat_conjugate, quat_rotate, Quaternion, Vector3};
use glam::Mat4;

pub(super) type TwinKey = (
    u64,
    [u64; 3],
    [u64; 4],
    (u32, i64, u64, String, Option<u32>, bool, bool, [u64; 3]),
);

fn twin_key(tau: f64, frame: &SystemFrame, sim: &Sim) -> TwinKey {
    (
        tau.to_bits(),
        frame.gravity_local.map(f64::to_bits),
        frame.rotation.map(f64::to_bits),
        sim.twin_key(),
    )
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ChildSpawn {
    position: Vector3,
    color: [f64; 4],
    clock: f64,
}

/// ParticleSystem::Emit's LookRotationToMatrix(velocity, up) for a Collision child.
fn emission_frame(v: &Vector3, world: &Mat4, rotation: &Quaternion) -> Option<[Vector3; 3]> {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !(l > 1e-5) {
        return None;
    }
    let d = [v[0] / l, v[1] / l, v[2] / l];
    let (y, z) = (
        world.y_axis.truncate().as_dvec3().to_array(),
        world.z_axis.truncate().as_dvec3().to_array(),
    );
    let t = (d[0] * z[0] + d[1] * z[1] + d[2] * z[2]).abs();
    let up = [
        y[0] * t + z[0] * (1.0 - t),
        y[1] * t + z[1] * (1.0 - t),
        y[2] * t + z[2] * (1.0 - t),
    ];
    let mut r = cross(up, d);
    let rl = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
    if !(rl > 1e-12) {
        return None;
    }
    r = [r[0] / rl, r[1] / rl, r[2] / rl];
    let u = cross(d, r);
    let look = |w: &Vector3| {
        [
            r[0] * w[0] + u[0] * w[1] + d[0] * w[2],
            r[1] * w[0] + u[1] * w[1] + d[1] * w[2],
            r[2] * w[0] + u[2] * w[1] + d[2] * w[2],
        ]
    };
    Some(
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| {
            let mut w = e;
            quat_rotate(rotation, &mut w);
            let mut back = look(&w);
            quat_rotate(&quat_conjugate(rotation), &mut back);
            back
        }),
    )
}

fn push_drawn(out: &mut Vec<[f32; 4]>, record: ParticleInstance, drawn_stride: u32) {
    out.push(record.a);
    out.push(record.b);
    if drawn_stride == 4 {
        out.push(record.c);
        out.push(record.d);
    }
}

impl ParticleScene {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update_system(
        &mut self,
        i: usize,
        clock: f64,
        node_pose: &NodePose,
        pose: &dyn Fn(u32) -> NodePose,
        out: &mut Vec<[f32; 4]>,
        song: f64,
        history: Option<History>,
    ) {
        let stream_data = self.systems[i].stream_data;
        let drawn_stride = self.systems[i].stride - if stream_data { EXTRA_VEC4S } else { 0 };
        let trail = if self.systems[i].trails_enabled {
            self.systems[i].trail.take()
        } else {
            None
        };
        self.ribbon_particles.clear();
        let owner = self.systems[i].parent.unwrap_or(i);
        let tau = clock + self.systems[owner].sim.prewarm_span + self.systems[owner].sim.tau_shift;
        let here = self.placement(i, node_pose);
        self.systems[i].sim.set_emitter_scale(here.emitter_scale);
        self.prepare_collisions(i, &here.frame, pose);
        let key = (self.systems[i].has_twins || self.systems[i].twin_of.is_some())
            .then(|| twin_key(tau, &here.frame, &self.systems[i].sim));
        if let (Some(j), Some(key), None) = (self.systems[i].twin_of, &key, history) {
            if self.draw_twin(i, j, key, &here, &trail, out, song) {
                self.finish_trails(i, trail, here.position);
                return;
            }
        }
        let keep = self.systems[i].has_twins;
        let mut states = if keep {
            self.systems[i]
                .twin_states
                .take()
                .map(|s| s.1)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        states.clear();
        let mut alive = std::mem::take(&mut self.alive_scratch);
        alive.clear();
        self.collect_alive(i, clock, tau, pose, &trail, history, &mut alive);
        let capacity = self.systems[i].capacity;
        let parent_placement = self.systems[i].parent.map(|parent| {
            let parent_pose = pose(self.systems[parent].node);
            self.placement(parent, &parent_pose)
        });
        let world_sim = history.is_some()
            && self.systems[i].sim.simulation_space == 1
            && self.systems[i].parent.is_none();
        let sim = &self.systems[i].sim;
        let reach = sim.life_max
            + trail.as_ref().map_or(0.0, |t| {
                t.max_duration(sim.life_max, sim.trail_lifetime_peak())
            });
        let frames = history.and_then(|h| self.orbit_frames(i, song, tau, reach, h));
        self.systems[i].sim.orbit_frames = frames;
        self.schedule_steps(i, tau);
        let mut drawn = 0;
        for a in alive.iter() {
            if drawn >= capacity {
                break;
            }
            if a.age >= a.life {
                if let (Some(t), Some(h)) = (&trail, history) {
                    let state =
                        self.systems[i]
                            .sim
                            .state(a.index, a.birth, a.life, a.life, &here.frame);
                    let at = if world_sim {
                        self.placement_at(i, song - a.age, h).unwrap_or(here)
                    } else {
                        here
                    };
                    let world = at.place(&state.position);
                    self.push_trail(
                        i,
                        t,
                        a,
                        &state,
                        state.color32,
                        world,
                        &at,
                        song,
                        Some((h, world_sim)),
                    );
                }
                continue;
            }
            let birth_placement = if world_sim {
                history.and_then(|h| self.placement_at(i, song - a.age, h))
            } else {
                None
            };
            let mut place = birth_placement.unwrap_or(here);
            let spawn = match (a.parent, &parent_placement) {
                (Some(parent), Some(parent_place)) => {
                    match self.child_spawn(
                        i,
                        a,
                        parent,
                        parent_place,
                        &mut place,
                        clock,
                        &node_pose.world,
                    ) {
                        Some(spawn) => Some(spawn),
                        None => continue,
                    }
                }
                _ => None,
            };
            let mut state =
                self.systems[i]
                    .sim
                    .state(a.index, a.birth, a.age, a.life, &place.frame);
            self.systems[i].sim.emission_rotation = None;
            let world = if let Some(spawn) = spawn {
                for c in 0..4 {
                    state.color[c] *= spawn.color[c];
                }
                let mut v = state.position;
                rotate_scale(&place.rotation, &place.scale, &mut v);
                [
                    spawn.position[0] + v[0],
                    spawn.position[1] + v[1],
                    spawn.position[2] + v[2],
                ]
            } else {
                place.place(&state.position)
            };
            push_drawn(
                out,
                self.particle_record(
                    i,
                    world,
                    &state,
                    state.color32,
                    &place.rotation,
                    &place.size_scale,
                ),
                drawn_stride,
            );
            if stream_data {
                out.extend_from_slice(&self.stream_data_record(i, a, &state, &place.rotation));
            }
            if let Some(t) = &trail {
                let h = history
                    .filter(|_| a.parent.is_none())
                    .map(|h| (h, world_sim));
                self.push_trail(i, t, a, &state, state.color32, world, &place, song, h);
            }
            if let Some(debug) = &mut self.debug {
                debug.push((i, *a, state, world));
            }
            if keep {
                states.push((*a, state));
            }
            drawn += 1;
        }
        if let (true, Some(key)) = (keep, key) {
            self.systems[i].twin_states = Some((key, states));
        }
        self.finish_trails(i, trail, here.position);
        let system = &mut self.systems[i];
        system.sim.orbit_frames = None;
        system.sim.prune(drawn);
        if system.child_spawns.len() > 4 * system.capacity + 64 {
            system.child_spawns.retain(|_, spawn| spawn.clock == clock);
        }
        self.alive_scratch = alive;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_twin(
        &mut self,
        i: usize,
        j: usize,
        key: &TwinKey,
        here: &Placement,
        trail: &Option<Trail>,
        out: &mut Vec<[f32; 4]>,
        song: f64,
    ) -> bool {
        let stream_data = self.systems[i].stream_data;
        let drawn_stride = self.systems[i].stride - if stream_data { EXTRA_VEC4S } else { 0 };
        let taken = self.systems[j].twin_states.take();
        let Some((_, states)) = taken.as_ref().filter(|(other, _)| other == key) else {
            self.systems[j].twin_states = taken;
            return false;
        };
        let capacity = self.systems[i].capacity;
        let same_color =
            self.systems[i].sim.start_color_override == self.systems[j].sim.start_color_override;
        for (a, state) in states.iter().take(capacity) {
            let color32 = if same_color {
                state.color32
            } else {
                self.systems[i]
                    .sim
                    .shade(state.start_color32, state.color_over_lifetime_bytes)
            };
            let world = here.place(&state.position);
            push_drawn(
                out,
                self.particle_record(i, world, state, color32, &here.rotation, &here.size_scale),
                drawn_stride,
            );
            if stream_data {
                out.extend_from_slice(&self.stream_data_record(i, a, state, &here.rotation));
            }
            if let Some(t) = trail {
                self.push_trail(i, t, a, state, color32, world, here, song, None);
            }
            if let Some(debug) = &mut self.debug {
                let mut state = *state;
                state.color32 = color32;
                state.color = color32.map(|b| b as f64 / 255.0);
                debug.push((i, *a, state, world));
            }
        }
        self.systems[j].twin_states = taken;
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_alive(
        &mut self,
        i: usize,
        clock: f64,
        tau: f64,
        pose: &dyn Fn(u32) -> NodePose,
        trail: &Option<Trail>,
        history: Option<History>,
        alive: &mut Vec<Alive>,
    ) {
        if let Some(spawn) = &self.systems[i].event_spawn {
            // ParticleSystemEventController sets simulationSpeed to the song speed
            let start_times = spawn.start_times.clone();
            let sim = &mut self.systems[i].sim;
            for &start in start_times.iter().filter(|&&start| start <= clock) {
                let age = clock - start;
                if age <= sim.duration + sim.life_max {
                    sim.alive(age, alive);
                }
            }
        } else if let Some(parent) = self.systems[i].parent {
            let mut born = std::mem::take(&mut self.parents_born);
            born.clear();
            let from = tau - self.systems[parent].sim.life_max - self.systems[i].sim.life_max;
            if self.collisions_enabled {
                let parent_place = self.placement(parent, &pose(self.systems[parent].node));
                self.prepare_collisions(parent, &parent_place.frame, pose);
            }
            self.systems[parent].sim.born_since(from, tau, &mut born);
            if self.systems[i].sim.sub_emitter_kind() == Some(1) {
                let child_life = self.systems[i].sim.life_max;
                let mut events = Vec::new();
                let mut hits = std::mem::take(&mut self.hit_scratch);
                for &(pk, pb, pl, pd) in &born {
                    hits.clear();
                    self.systems[parent].sim.collision_hits(
                        pk,
                        pb,
                        (tau - pb).min(pd),
                        pl,
                        &mut hits,
                    );
                    events.extend(
                        hits.iter()
                            .filter(|h| pb + h.0 >= tau - child_life - 1e-6)
                            .map(|h| (pk, pb, pl, h.0)),
                    );
                }
                self.hit_scratch = hits;
                self.systems[i].sim.alive_collision(tau, &events, alive);
            } else {
                self.systems[i].sim.alive_sub(tau, &born, alive);
            }
            self.parents_born = born;
        } else {
            let grace = match (trail, history) {
                (Some(t), Some(_)) if !t.die_with_particles && t.mode == 0 => {
                    let sim = &self.systems[i].sim;
                    t.max_duration(sim.life_max, sim.trail_lifetime_peak())
                }
                _ => 0.0,
            };
            self.systems[i].sim.alive_until(tau, grace, alive);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn child_spawn(
        &mut self,
        i: usize,
        a: &Alive,
        (pk, p_birth, p_life): (u64, f64, f64),
        parent_place: &Placement,
        place: &mut Placement,
        clock: f64,
        node_world: &Mat4,
    ) -> Option<ChildSpawn> {
        let parent = self.systems[i].parent.unwrap();
        let inherit = self.systems[i].inherit_color;
        let cached = self.systems[i].child_spawns.get(&a.index).copied();
        let (position, color) = if let Some(cached) = cached {
            (cached.position, cached.color)
        } else {
            let parent_state = self.systems[parent].sim.state(
                pk,
                p_birth,
                a.birth - p_birth,
                p_life,
                &parent_place.frame,
            );
            let world = parent_place.place(&parent_state.position);
            let color = if inherit {
                parent_state.color
            } else {
                [1.0; 4]
            };
            (world, color)
        };
        let spawn = ChildSpawn {
            position,
            color,
            clock,
        };
        self.systems[i].child_spawns.insert(a.index, spawn);
        place.frame.position = position;
        if self.systems[i].sim.sub_emitter_kind() == Some(1) {
            let mut hits = std::mem::take(&mut self.hit_scratch);
            hits.clear();
            self.systems[parent].sim.collision_hits(
                pk,
                p_birth,
                a.birth - p_birth + 1e-6,
                p_life,
                &mut hits,
            );
            let hit_velocity = hits
                .iter()
                .min_by(|x, y| {
                    (x.0 - (a.birth - p_birth))
                        .abs()
                        .total_cmp(&(y.0 - (a.birth - p_birth)).abs())
                })
                .map(|h| h.2);
            self.hit_scratch = hits;
            self.systems[i].sim.emission_rotation = hit_velocity.and_then(|v| {
                let mut world_velocity = v;
                rotate_scale(
                    &parent_place.rotation,
                    &parent_place.scale,
                    &mut world_velocity,
                );
                emission_frame(&world_velocity, node_world, &place.rotation)
            });
        }
        if self.collisions_enabled && self.systems[i].sim.collides() {
            self.systems[i].sim.set_collision_frame(place.frame);
            if a.age
                >= self.systems[i]
                    .sim
                    .kill_age(a.index, a.birth, a.age, a.life)
            {
                self.systems[i].sim.emission_rotation = None;
                return None;
            }
        }
        Some(spawn)
    }
}
