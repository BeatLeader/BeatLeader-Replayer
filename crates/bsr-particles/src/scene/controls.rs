use super::{NodePose, ParticleScene};
use crate::collide::{CollisionWorld, Plane};
use crate::field::{ActingField, Affine, FieldParams};
use crate::sim::{ForceProfile, SystemFrame};
use glam::Mat4;
use std::rc::Rc;

/// `own_node`: in the scene's own prefab instance (an influence list names those).
#[derive(Clone, Debug)]
pub struct FieldInstance {
    pub params: Rc<FieldParams>,
    pub world: Mat4,
    pub layer: u32,
    pub own_node: Option<u32>,
    pub id: u64,
}

impl ParticleScene {
    pub fn set_time_scale(&mut self, time_scale: f64) {
        if time_scale > 0.0 && time_scale != self.time_scale {
            self.time_scale = time_scale;
            for i in 0..self.systems.len() {
                self.apply_gate(i);
            }
        }
    }

    /// ParticleSystemLightWithId / EventEffect: main.startColor AND every live particle's.
    pub fn set_start_color(&mut self, node: u32, color: [f32; 4]) {
        let byte = |v: f32| (v.clamp(0.0, 1.0) as f64 * 255.0 + 0.5).floor() as u8;
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            if self.systems[i].event_spawn.is_none() {
                self.systems[i].sim.start_color_override = Some([
                    byte(color[0]),
                    byte(color[1]),
                    byte(color[2]),
                    byte(color[3]),
                ]);
            }
        }
    }

    /// ParticleSystemContinuousEventEffect.
    pub fn set_emission_gate(&mut self, node: u32, events: Vec<(f64, bool)>) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            if self.systems[i].event_spawn.is_none() {
                self.systems[i].gate_events = Some(events.clone());
                self.apply_gate(i);
            }
        }
    }

    /// CalculateSubEmitterMaximumLifeTime: the prewarm adds the children's lifetime chain.
    pub fn set_subemitter_prewarm(&mut self) {
        for i in 0..self.systems.len() {
            if self.systems[i].sim.prewarm && self.systems[i].parent.is_none() {
                let chain = self.child_life_chain(i, 0);
                if chain > 0.0 {
                    let sim = &mut self.systems[i].sim;
                    sim.prewarm_span = sim.life_max + chain;
                }
            }
        }
    }

    pub fn set_noise_stepped(&mut self, on: bool) {
        for system in self.systems.iter_mut() {
            system.sim.set_noise_stepped(on);
        }
    }

    fn child_life_chain(&self, i: usize, depth: usize) -> f64 {
        if depth > 8 {
            return 0.0;
        }
        (0..self.systems.len())
            .filter(|&child| child != i && self.systems[child].parent == Some(i))
            .map(|child| self.systems[child].sim.life_max + self.child_life_chain(child, depth + 1))
            .fold(0.0, f64::max)
    }

    pub fn set_death_subemitters(&mut self, on: bool) {
        for system in self.systems.iter_mut() {
            system.sim.death_sub_emitters = on;
        }
    }

    pub fn set_orbital(&mut self, on: bool) {
        for system in self.systems.iter_mut() {
            system.sim.orbital_on = on;
        }
    }

    /// Without a call no field acts.
    pub fn set_force_fields(&mut self, fields: &[FieldInstance]) {
        for system in self.systems.iter_mut() {
            let Some(externals) = &system.sim.externals else {
                continue;
            };
            let mut acting = Vec::new();
            let mut ids = Vec::new();
            for field in fields
                .iter()
                .filter(|f| f.params.acts() && externals.selects(f.layer, f.own_node))
            {
                let world = Affine::from_cols(&field.world.to_cols_array_2d());
                let Some(inv) = world.inverse() else { continue };
                acting.push(ActingField {
                    params: field.params.clone(),
                    world,
                    inv,
                });
                ids.push(field.id);
            }
            system.sim.set_fields(acting, ids);
        }
    }

    /// Also turns the Planes type on. Without a call nothing collides.
    pub fn set_collision_world(&mut self, world: Option<Rc<CollisionWorld>>) {
        self.collisions_enabled = true;
        for system in self.systems.iter_mut() {
            system.sim.set_collision_world(world.clone());
        }
    }

    pub(super) fn prepare_collisions(
        &mut self,
        i: usize,
        frame: &SystemFrame,
        pose: &dyn Fn(u32) -> NodePose,
    ) {
        if !self.collisions_enabled {
            return;
        }
        let sim = &mut self.systems[i].sim;
        let Some(collision) = &sim.collision else {
            return;
        };
        if !collision.world {
            let nodes = collision.planes.clone();
            let mut planes = Vec::with_capacity(nodes.len());
            for &node in &nodes {
                let world = pose(node).world;
                let (position, up) = (world.w_axis.truncate(), world.y_axis.truncate());
                let normal = frame.normal_to_frame(&[up.x as f64, up.y as f64, up.z as f64]);
                let point = frame.point_to_frame(&[
                    position.x as f64,
                    position.y as f64,
                    position.z as f64,
                ]);
                planes.push(Plane {
                    n: normal,
                    d: -(normal[0] * point[0] + normal[1] * point[1] + normal[2] * point[2]),
                });
            }
            sim.set_planes(planes, nodes.iter().map(|&n| n as u64).collect());
        }
        sim.set_collision_frame(*frame);
    }

    /// An Animator driving EmissionModule.rateOverTime, in the system's own time.
    pub fn set_emission_gate_local(&mut self, node: u32, events: &[(f64, bool)]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            let prewarm = self.systems[i].sim.prewarm_span;
            let mapped: Vec<(f64, bool)> = events
                .iter()
                .map(|&(t, play)| (t + prewarm, play))
                .collect();
            self.systems[i].sim.set_gate(&mapped);
        }
    }

    /// An Animator driving EmissionModule.rateOverTime to other values than its own: `rates[i]` at
    /// `i * step`, in the system's own time.
    pub fn set_rate_profile_local(&mut self, node: u32, step: f64, rates: &[f64]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            let prewarm = self.systems[i].sim.prewarm_span;
            self.systems[i].sim.set_rate_profile(prewarm, step, rates);
        }
        for i in 0..self.systems.len() {
            self.systems[i].capacity = self.capacity_of(i).clamp(1, super::MAX_CAPACITY);
        }
    }

    /// An Animator-driven main.simulationSpeed: `speeds[i]` at `i * step`.
    pub fn set_speed_profile(&mut self, node: u32, step: f64, speeds: &[f64]) {
        let mut prefix = Vec::with_capacity(speeds.len());
        let mut integral = 0.0;
        for (i, &speed) in speeds.iter().enumerate() {
            if i > 0 {
                integral += 0.5 * (speeds[i - 1] + speed) * step;
            }
            prefix.push(integral);
        }
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].speed_profile =
                (!prefix.is_empty() && step > 0.0).then(|| (step, prefix.clone()));
        }
    }

    /// An Animator-driven ForceModule: `forces[i]` at `i * step`, in place of its constants.
    pub fn set_force_profile(&mut self, node: u32, step: f64, forces: &[[f64; 3]]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].sim.force_profile = ForceProfile::new(step, forces.to_vec());
        }
    }

    pub fn set_force_origin(&mut self, node: u32, origin: f64) {
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            self.systems[i].sim.force_origin = origin;
        }
    }

    /// The speed's integral over [since, local]; the last sample's speed past the end.
    pub fn speed_clock(&self, node: u32, local: f64, since: f64) -> Option<f64> {
        let &i = self.systems_by_node.get(&node)?.first()?;
        let (step, prefix) = self.systems[i].speed_profile.as_ref()?;
        let at = |t: f64| -> f64 {
            let x = (t / step).max(0.0);
            let j = x.floor() as usize;
            if j + 1 >= prefix.len() {
                let n = prefix.len() - 1;
                let last = if n > 0 {
                    (prefix[n] - prefix[n - 1]) / step
                } else {
                    0.0
                };
                return prefix[n] + last * (x - n as f64) * step;
            }
            prefix[j] + (prefix[j + 1] - prefix[j]) * (x - j as f64)
        };
        Some((at(local) - at(since)).max(0.0))
    }

    fn apply_gate(&mut self, i: usize) {
        let Some(events) = self.systems[i].gate_events.clone() else {
            return;
        };
        let offset = self.clock_offset(None);
        let prewarm = self.systems[i].sim.prewarm_span;
        let time_scale = self.time_scale;
        let mapped: Vec<(f64, bool)> = events
            .iter()
            .map(|&(t, play)| (t / time_scale + offset + prewarm, play))
            .collect();
        self.systems[i].sim.set_gate(&mapped);
    }

    /// Timeline ParticleControlPlayable; None: outside the clip (Initialize stops and clears it).
    pub fn set_control_time(&mut self, node: u32, local: Option<f64>) {
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            let system = &mut self.systems[i];
            if system.control_time.is_none() {
                system.sim.play_on_awake = true;
            }
            system.control_time = Some(local);
        }
    }

    pub fn set_emit_events(&mut self, node: u32, index: usize, times: &[f64]) {
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            if let Some(spawn) = &mut self.systems[i].event_spawn {
                if spawn.index == index {
                    let mut start_times: Vec<f64> =
                        times.iter().copied().take(spawn.max_spawned).collect();
                    start_times.sort_by(|a, b| a.total_cmp(b));
                    spawn.start_times = start_times;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::NodeView;
    use serde_json::json;

    #[test]
    fn speed_profile_clock() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 10.0, "startLifetime": {"m": 0, "s": 1.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 2.0}}}}});
        let views = [NodeView {
            name: "Lines",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        assert_eq!(scene.speed_clock(0, 3.0, 1.0), None);
        // 0, 10, 20 at 0 / 0.5 / 1 s, then 20
        scene.set_speed_profile(0, 0.5, &[0.0, 10.0, 20.0, 20.0]);
        let c = |a: f64, b: f64| scene.speed_clock(0, a, b).unwrap();
        assert!((c(0.5, 0.0) - 2.5).abs() < 1e-9);
        assert!((c(1.0, 0.0) - 10.0).abs() < 1e-9);
        assert!((c(1.25, 0.5) - (7.5 + 5.0)).abs() < 1e-9);
        // past the end (1.5 s): 20 per second
        assert!((c(3.0, 1.0) - 40.0).abs() < 1e-9);
        assert_eq!(c(0.2, 0.7), 0.0);
    }
}
