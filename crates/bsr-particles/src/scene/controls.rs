use super::speed_steps::profile_integral;
use super::{NodePose, ParticleScene};
use crate::collide::{CollisionWorld, Plane};
use crate::field::{ActingField, Affine, FieldParams};
use crate::sim::{AnimatedProperty, SampledProfile, SystemFrame};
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

    pub fn set_limit_velocity(&mut self, on: bool) {
        for system in self.systems.iter_mut() {
            system.sim.limit_velocity_on = on;
        }
    }

    pub fn set_trail_slot_holds(&mut self, on: bool) {
        for system in self.systems.iter_mut() {
            let hold = system.trail.as_ref().and_then(|t| t.slot_hold());
            let hold = if on { hold.unwrap_or(0.0) } else { 0.0 };
            system.sim.set_slot_hold(hold);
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

    /// An Animator driving EmissionModule.rateOverTime to other values than its own: `rates[i]`
    /// written in the frame at `times[i]` on its clock.
    pub fn set_rate_profile_local(&mut self, node: u32, times: &[f64], rates: &[f64]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].animator_inputs.rate = Some((times.to_vec(), rates.to_vec()));
            self.apply_rate(i);
        }
        for i in 0..self.systems.len() {
            self.systems[i].capacity = self.capacity_of(i).clamp(1, super::MAX_CAPACITY);
        }
    }

    fn apply_rate(&mut self, i: usize) {
        let system = &mut self.systems[i];
        let (sim, inputs) = (&mut system.sim, &system.animator_inputs);
        let Some((times, rates)) = &inputs.rate else {
            return;
        };
        let prewarm = sim.prewarm_span;
        if inputs.lag.is_empty() {
            sim.set_rate_profile(prewarm, times, rates);
        } else {
            sim.set_rate_profile(prewarm, &inputs.lag.rate_times(times), rates);
        }
    }

    /// An Animator-driven main.simulationSpeed: `speeds[i]` at `i * step`.
    pub fn set_speed_profile(&mut self, node: u32, step: f64, speeds: &[f64]) {
        // ParticleSystem::SetSimulationSpeed clamps to [0, 100] (UnityPlayer 1.44.1)
        let speeds: Vec<f64> = speeds.iter().map(|s| s.clamp(0.0, 100.0)).collect();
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
                (!prefix.is_empty() && step > 0.0).then(|| (step, speeds.clone(), prefix.clone()));
            self.systems[i].sim.step_schedule.clear();
        }
    }

    pub fn set_speed_frames(&mut self, node: u32, times: &[f64], speeds: &[f64]) {
        let speeds: Vec<f64> = speeds.iter().map(|s| s.clamp(0.0, 100.0)).collect();
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].speed_frames = Some((times.to_vec(), speeds.clone()));
        }
    }

    /// An Animator-driven ForceModule: `forces[i]` at `i * step`, in place of its constants.
    pub fn set_force_profile(&mut self, node: u32, step: f64, forces: &[[f64; 3]]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].animator_inputs.force = Some((step, forces.to_vec()));
            self.apply_force(i);
        }
    }

    fn apply_force(&mut self, i: usize) {
        let system = &mut self.systems[i];
        let inputs = &system.animator_inputs;
        let Some((step, forces)) = &inputs.force else {
            return;
        };
        system.sim.force_profile = if inputs.lag.is_empty() {
            SampledProfile::new(*step, forces.clone())
        } else {
            inputs.lag.frames(*step, forces)
        };
    }

    /// `scalar[i]` / `min_scalar[i]` at `i * step` on the Animator's clock.
    pub fn set_animated(
        &mut self,
        node: u32,
        property: AnimatedProperty,
        step: f64,
        scalar: &[[f64; 3]],
        min_scalar: &[[f64; 3]],
    ) -> Result<(), &'static str> {
        let mut out = Ok(());
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            let inputs = &mut self.systems[i].animator_inputs;
            inputs.animated.retain(|a| a.0 != property);
            inputs
                .animated
                .push((property, step, scalar.to_vec(), min_scalar.to_vec()));
            let k = inputs.animated.len() - 1;
            out = out.and(self.apply_animated(i, k));
        }
        if property == AnimatedProperty::StartLifetime {
            for i in 0..self.systems.len() {
                self.systems[i].capacity = self.capacity_of(i).clamp(1, super::MAX_CAPACITY);
            }
        }
        out
    }

    fn apply_animated(&mut self, i: usize, k: usize) -> Result<(), &'static str> {
        let system = &mut self.systems[i];
        let (sim, inputs) = (&mut system.sim, &system.animator_inputs);
        let (property, step, scalar, min_scalar) = &inputs.animated[k];
        if inputs.lag.is_empty() {
            sim.set_animated(*property, *step, scalar, min_scalar)
        } else {
            let (lag, step) = (&inputs.lag, *step);
            match (lag.frames(step, scalar), lag.frames(step, min_scalar)) {
                (Some(s), Some(m)) => sim.set_animated_profiles(*property, s, m),
                _ => Err("no samples"),
            }
        }
    }

    pub fn set_looping_profile(&mut self, node: u32, step: f64, values: &[f64]) {
        for i in self.systems_by_node.get(&node).cloned().unwrap_or_default() {
            self.systems[i].animator_inputs.looping = Some((step, values.to_vec()));
            self.apply_looping(i);
        }
    }

    fn apply_looping(&mut self, i: usize) {
        let system = &mut self.systems[i];
        let (sim, inputs) = (&mut system.sim, &system.animator_inputs);
        let Some((step, values)) = &inputs.looping else {
            return;
        };
        if inputs.lag.is_empty() {
            sim.set_looping_profile(*step, values);
        } else {
            sim.set_looping_profile(*step, &inputs.lag.held(*step, values));
        }
    }

    /// AnimatorSyncController keeps the Animator on the song: (clock, Animator - origin - clock).
    pub fn set_animator_lag(&mut self, node: u32, knots: &[(f64, f64)]) {
        let mut moved = Vec::new();
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            let sim = &self.systems[i].sim;
            let shift = sim.force_origin + sim.tau_shift;
            let lag = super::lag::Lag(knots.iter().map(|&(c, b)| (c + shift, b)).collect());
            if lag != self.systems[i].animator_inputs.lag {
                moved.push((i, lag));
            }
        }
        if moved.is_empty() {
            return;
        }
        for (i, lag) in moved {
            self.systems[i].animator_inputs.lag = lag;
            self.apply_rate(i);
            self.apply_force(i);
            self.apply_looping(i);
            for k in 0..self.systems[i].animator_inputs.animated.len() {
                let _ = self.apply_animated(i, k);
            }
        }
        for i in 0..self.systems.len() {
            self.systems[i].capacity = self.capacity_of(i).clamp(1, super::MAX_CAPACITY);
        }
    }

    pub fn set_force_origin(&mut self, node: u32, origin: f64) {
        for &i in self.systems_by_node.get(&node).into_iter().flatten() {
            self.systems[i].sim.set_animator_origin(origin);
        }
    }

    /// The speed's integral over [since, local]; the last sample's speed past the end.
    pub fn speed_clock(&self, node: u32, local: f64, since: f64) -> Option<f64> {
        let &i = self.systems_by_node.get(&node)?.first()?;
        let (step, _, prefix) = self.systems[i].speed_profile.as_ref()?;
        let at = |t: f64| profile_integral(*step, prefix, t);
        Some((at(local) - at(since)).max(0.0))
    }

    pub fn speed_at(&self, node: u32, local: f64) -> Option<f64> {
        let &i = self.systems_by_node.get(&node)?.first()?;
        let (step, speeds, _) = self.systems[i].speed_profile.as_ref()?;
        if let Some((times, written)) = &self.systems[i].speed_frames {
            let k = times.partition_point(|&t| t < local - 1e-9);
            if times.get(k).is_some_and(|&t| (t - local).abs() <= 1e-9) {
                return Some(written[k]);
            }
        }
        let x = (local / step).max(0.0);
        let j = x.floor() as usize;
        match (speeds.get(j), speeds.get(j + 1)) {
            (Some(a), Some(b)) => Some(a + (b - a) * (x - j as f64)),
            _ => speeds.last().copied(),
        }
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
        assert_eq!(scene.speed_at(0, 0.75), Some(15.0));
        assert_eq!(scene.speed_at(0, 9.0), Some(20.0));
        scene.set_speed_frames(0, &[0.6, 0.7], &[17.0, 400.0]);
        assert_eq!(scene.speed_at(0, 0.7), Some(100.0));
        assert_eq!(scene.speed_at(0, 0.6), Some(17.0));
        assert_eq!(scene.speed_at(0, 0.75), Some(15.0));
        assert!((scene.speed_clock(0, 1.0, 0.0).unwrap() - 10.0).abs() < 1e-9);
        scene.set_speed_profile(0, 0.5, &[1000.0, -1.0]);
        assert_eq!(scene.speed_at(0, 0.0), Some(100.0));
        assert_eq!(scene.speed_at(0, 0.5), Some(0.0));
    }

    #[test]
    fn rate_profile_follows_the_animator_through_a_clamped_frame() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 1000.0, "startLifetime": {"m": 0, "s": 10.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}}}});
        let views = [NodeView {
            name: "Vortex",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        let times: Vec<f64> = (1..=16).map(|i| i as f64 * 0.25).collect();
        let rates: Vec<f64> = times
            .iter()
            .map(|&t| if t > 2.0 { 10.0 } else { 0.0 })
            .collect();
        scene.set_rate_profile_local(0, &times, &rates);
        let first = |scene: &mut ParticleScene| {
            let mut out = Vec::new();
            scene.systems[0].sim.alive(3.0, &mut out);
            out.iter().map(|a| a.birth).fold(f64::INFINITY, f64::min)
        };
        assert!((first(&mut scene) - 2.1).abs() < 1e-9);
        // clock 1.0 to 1.3 while the Animator ran 1.0 to 1.8
        scene.set_animator_lag(0, &[(1.0, 0.0), (1.3, 0.5)]);
        assert!((first(&mut scene) - 1.6).abs() < 1e-9);
        scene.set_force_origin(0, 0.25);
        scene.set_animator_lag(0, &[(1.0, 0.0), (1.3, 0.5)]);
        assert!((first(&mut scene) - 1.38125).abs() < 1e-9);
        scene.set_force_origin(0, 0.0);
        scene.set_animator_lag(0, &[]);
        assert!((first(&mut scene) - 2.1).abs() < 1e-9);
    }

    #[test]
    fn no_knots_leave_the_profiles_as_written() {
        let tag = json!({"psys": {"lengthInSec": 1.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 1000.0, "startLifetime": {"m": 0, "s": 3.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}}}});
        let views = [NodeView {
            name: "Vortex",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        let times: Vec<f64> = (1..=40).map(|i| i as f64 * 0.1).collect();
        let rates: Vec<f64> = times
            .iter()
            .map(|&t| (t * 7.0).sin().abs() * 30.0)
            .collect();
        scene.set_rate_profile_local(0, &times, &rates);
        let looping: Vec<f64> = (0..240).map(|i| ((i / 50) % 2) as f64).collect();
        scene.set_looping_profile(0, 1.0 / 60.0, &looping);
        let births = |scene: &mut ParticleScene| {
            let mut out = Vec::new();
            scene.systems[0].sim.alive(3.9, &mut out);
            out.iter()
                .map(|a| (a.index, a.birth.to_bits(), a.life.to_bits()))
                .collect::<Vec<_>>()
        };
        let written = births(&mut scene);
        assert!(!written.is_empty());
        scene.set_animator_lag(0, &[]);
        assert_eq!(births(&mut scene), written);
        scene.set_animator_lag(0, &[(0.0, 0.0), (1.0, 0.4)]);
        assert_ne!(births(&mut scene), written);
        scene.set_animator_lag(0, &[]);
        assert_eq!(births(&mut scene), written);
    }

    #[test]
    fn trail_slot_holds() {
        let tag = json!({"psys": {"lengthInSec": 5.0, "looping": true, "playOnAwake": true, "modules": {"InitialModule": {"maxNumParticles": 60.0, "startLifetime": {"m": 0, "s": 5.0}}, "EmissionModule": {"enabled": true, "rateOverTime": {"m": 0, "s": 10.0}}, "TrailModule": {"enabled": true, "mode": 0, "ratio": 1.0, "lifetime": {"m": 0, "s": 0.5}, "dieWithParticles": false, "minVertexDistance": 0.2}}}});
        let views = [NodeView {
            name: "Lines",
            parent: None,
            extras: &tag,
        }];
        let mut scene = ParticleScene::new(&views, false, 1);
        assert!(!scene.systems[0].sim.cap_binds);
        scene.set_trail_slot_holds(true);
        assert!(scene.systems[0].sim.cap_binds);
        assert_eq!(scene.systems[0].sim.slot_life_max(), 7.5);
        scene.set_trail_slot_holds(false);
        assert!(!scene.systems[0].sim.cap_binds);
    }
}
