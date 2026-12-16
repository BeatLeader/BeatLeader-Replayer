//! Write Defaults: a property only one of two cross-fading clips animates fades from / to its
//! default.

use std::collections::HashMap;
use std::sync::Arc;

use bsr_vivify::pack::{self, AnimTarget};
use bsr_vivify::runtime::animator::{self, Motion, ParamInput, Plan};
use bsr_vivify::runtime::clip;
use glam::{Quat, Vec3};

use super::{renderer_enabled_own, Override, VivifyRenderer};

mod pose;

use pose::{apply_clip, apply_human, blend, Pose};
pub(super) use pose::{light_with, LightValues};

/// SetAnimatorProperty's coroutine writes once per frame.
pub(super) const PARAM_DT: f32 = 1.0 / 90.0;

impl VivifyRenderer {
    pub(super) fn plan_animators(
        &mut self,
        ii: usize,
        writes: &[bsr_game::vivify::AnimatorWrites],
        horizon: f32,
    ) {
        let start = self.instances[ii].start - self.instances[ii].lead.unwrap_or(0.0);
        let inputs: Vec<ParamInput> = writes
            .iter()
            .map(|w| ParamInput {
                hash: bsr_vivify::crc32(w.name.as_bytes()),
                writes: w.writes.iter().map(|&(t, v)| (t - start, v)).collect(),
                triggers: w.triggers.iter().map(|&(t, s)| (t - start, s)).collect(),
            })
            .collect();
        let tables = &self.pack.tables;
        let machines = self.instances[ii]
            .animators
            .iter()
            .map(|(_, ci, _)| {
                tables
                    .controllers
                    .get(*ci)
                    .map(|c| Arc::new(Plan::new(c, &tables.clips, &inputs, horizon)))
            })
            .collect();
        self.instances[ii].machines = machines;
        let inst = &self.instances[ii];
        let mut moving = vec![false; inst.nodes.len()];
        for (_, ci, paths) in &inst.animators {
            let Some(ctrl) = tables.controllers.get(*ci) else {
                continue;
            };
            for st in ctrl.layers.iter().flat_map(|l| l.states.iter()) {
                let Some(c) = st.clip.and_then(|c| tables.clips.get(c)) else {
                    continue;
                };
                for cv in c.curves.iter().filter(|cv| {
                    matches!(
                        cv.target,
                        AnimTarget::Position
                            | AnimTarget::Rotation
                            | AnimTarget::Euler
                            | AnimTarget::Scale
                            | AnimTarget::Human(_)
                    )
                }) {
                    if let Some(&n) = paths.get(&cv.path) {
                        moving[n] = true;
                    }
                }
            }
        }
        for i in 0..moving.len() {
            if let Some(p) = inst.nodes[i].parent {
                moving[i] |= moving[p];
            }
        }
        self.instances[ii].moving = moving;
        self.particle_gates(ii, horizon);
    }

    /// Unity applies these Animator ParticleSystem curves: rateOverTime as an emission gate (on
    /// from half the own rate) while it stays within the own rate, else as the rate itself,
    /// simulationSpeed (written after the sync controllers' Update: it wins) and ForceModule x / y /
    /// z.
    fn particle_gates(&mut self, ii: usize, horizon: f32) {
        const RATE: &str = "EmissionModule.rateOverTime.scalar";
        const SPEED: &str = "simulationSpeed";
        const FORCE: [&str; 3] = [
            "ForceModule.x.scalar",
            "ForceModule.y.scalar",
            "ForceModule.z.scalar",
        ];
        let inst = &self.instances[ii];
        let Some(scene) = inst.particles.as_ref() else {
            return;
        };
        let mut gates: Vec<(u32, Vec<(f64, bool)>)> = Vec::new();
        let mut speeds: Vec<(u32, Vec<f64>)> = Vec::new();
        let mut forces: Vec<(u32, usize, Vec<f64>)> = Vec::new();
        let mut rates: Vec<(u32, Vec<f64>)> = Vec::new();
        let tables = &self.pack.tables;
        for (ai, (_, ci, paths)) in inst.animators.iter().enumerate() {
            let (Some(ctrl), Some(Some(plan))) =
                (tables.controllers.get(*ci), inst.machines.get(ai))
            else {
                continue;
            };
            for prop in [RATE, SPEED, FORCE[0], FORCE[1], FORCE[2]] {
                let mut nodes: Vec<u32> = Vec::new();
                for st in ctrl.layers.iter().flat_map(|l| l.states.iter()) {
                    let Some(c) = st.clip.and_then(|c| tables.clips.get(c)) else {
                        continue;
                    };
                    for cv in c
                        .curves
                        .iter()
                        .filter(|cv| matches!(&cv.target, AnimTarget::Particle(n) if n == prop))
                    {
                        if let Some(&n) = paths.get(&cv.path) {
                            if !nodes.contains(&(n as u32)) {
                                nodes.push(n as u32);
                            }
                        }
                    }
                }
                for node in nodes {
                    let Some(&si) = scene.systems_of(node).first() else {
                        continue;
                    };
                    // the serialized value a state without the curve writes back (Write Defaults)
                    let axis = FORCE.iter().position(|f| *f == prop);
                    let tag = inst.nodes[node as usize].particle.as_ref().map(|p| &p.tag);
                    let base = match axis {
                        _ if prop == RATE => scene.systems[si].sim.rate_const,
                        Some(a) => tag
                            .and_then(|t| t["ForceModule"][["x", "y", "z"][a]]["s"].as_f64())
                            .unwrap_or(0.0),
                        None => tag
                            .and_then(|t| t["simulationSpeed"].as_f64())
                            .unwrap_or(1.0),
                    };
                    // built before the renderer's clip_keys
                    let keys: HashMap<usize, Vec<f32>> = ctrl
                        .layers
                        .iter()
                        .flat_map(|l| l.states.iter())
                        .filter_map(|st| st.clip)
                        .filter_map(|ci| {
                            let c = &tables.clips[ci];
                            let cv = c.curves.iter().find(|cv| {
                                matches!(&cv.target, AnimTarget::Particle(n) if n == prop)
                                    && paths.get(&cv.path) == Some(&(node as usize))
                            })?;
                            Some((ci, self.pack.floats(cv.keys)))
                        })
                        .collect();
                    let rate = if prop == RATE { 30.0 } else { 60.0 };
                    let steps = (horizon.min(animator::MAX_HORIZON) * rate).ceil() as usize;
                    let values =
                        plan.sample_property(ctrl, &tables.clips, &keys, base, rate, steps);
                    if prop == SPEED {
                        speeds.push((node, values));
                        continue;
                    }
                    if let Some(a) = axis {
                        forces.push((node, a, values));
                        continue;
                    }
                    // a gate can only switch the own rate on and off
                    let peak = values.iter().copied().fold(0.0, f64::max);
                    if base <= 0.0 || peak > base * (1.0 + 1e-6) {
                        if peak > 0.0 {
                            rates.push((node, values));
                        }
                        continue;
                    }
                    let mut on = true;
                    let mut events = Vec::new();
                    for (s, v) in values.iter().enumerate() {
                        let now = *v >= 0.5 * base;
                        if now != on {
                            events.push(((s as f32 / rate) as f64, now));
                            on = now;
                        }
                    }
                    if !events.is_empty() {
                        gates.push((node, events));
                    }
                }
            }
        }
        if gates.is_empty() && speeds.is_empty() && forces.is_empty() && rates.is_empty() {
            return;
        }
        let mut force_nodes: Vec<(u32, Vec<[f64; 3]>)> = Vec::new();
        for (node, _, values) in &forces {
            if force_nodes.iter().any(|(n, _)| n == node) {
                continue;
            }
            let tag = self.instances[ii].nodes[*node as usize]
                .particle
                .as_ref()
                .map(|p| &p.tag);
            let base = |c: usize| {
                tag.and_then(|t| t["ForceModule"][["x", "y", "z"][c]]["s"].as_f64())
                    .unwrap_or(0.0)
            };
            let n = forces
                .iter()
                .filter(|f| f.0 == *node)
                .map(|f| f.2.len())
                .max()
                .unwrap_or(values.len());
            let mut out = vec![[base(0), base(1), base(2)]; n];
            for (_, c, vs) in forces.iter().filter(|f| f.0 == *node) {
                for (k, v) in vs.iter().enumerate() {
                    out[k][*c] = *v;
                }
            }
            force_nodes.push((*node, out));
        }
        let scene = self.instances[ii].particles.as_mut().unwrap();
        for (node, events) in gates {
            scene.set_emission_gate_local(node, &events);
        }
        for (node, values) in rates {
            scene.set_rate_profile_local(node, 1.0 / 30.0, &values);
        }
        for (node, values) in speeds {
            scene.set_speed_profile(node, 1.0 / 60.0, &values);
        }
        for (node, values) in force_nodes {
            scene.set_force_profile(node, 1.0 / 60.0, &values);
        }
    }

    fn evaluate(
        &self,
        ii: usize,
        t: f32,
        root: Option<(glam::Mat4, (Vec3, Quat, Vec3))>,
        motions: &mut Vec<Motion>,
    ) -> Pose {
        let inst = &self.instances[ii];
        let mut local = inst.local.clone();
        if let Some((_, r)) = root {
            local[0] = r;
        }
        let n = inst.nodes.len();
        let mut pose = Pose {
            local,
            eulers: HashMap::new(),
            active: inst.nodes.iter().map(|n| n.active).collect(),
            overrides: vec![Vec::new(); n],
            slots: vec![Vec::new(); n],
            human: Vec::new(),
            human_set: false,
            camera_values: vec![[None; 4]; n],
            renderer_enabled: vec![None; n],
            light_values: vec![Default::default(); n],
        };
        let elapsed = t - inst.start + inst.lead.unwrap_or(0.0);
        for (ai, (anode, ci, paths)) in inst.animators.iter().enumerate() {
            let Some(ctrl) = self.pack.tables.controllers.get(*ci) else {
                continue;
            };
            let avatar = inst.nodes[*anode].animator.as_ref().and_then(|a| a.avatar);
            pose.human = match avatar.and_then(|a| self.pack.tables.avatars.get(a)) {
                Some(a) => bsr_vivify::runtime::humanoid::rest_values(a),
                None => Vec::new(),
            };
            pose.human_set = false;
            match inst.machines.get(ai).and_then(|m| m.as_ref()) {
                Some(plan) => plan.motions(elapsed, motions),
                None => motions.clear(),
            }
            for (li, layer) in ctrl.layers.iter().enumerate() {
                if layer.weight <= 0.0 {
                    continue;
                }
                let mine: Vec<&Motion> = motions
                    .iter()
                    .filter(|m| m.layer == li && m.weight > 0.0)
                    .collect();
                let clip_of = |m: &Motion| {
                    let st = layer.states.get(m.state)?;
                    let ci = st.clip?;
                    Some((
                        ci,
                        animator::clip_time_at_normalized(
                            &self.pack.tables.clips[ci],
                            st,
                            m.normalized,
                        ),
                    ))
                };
                if mine.len() == 1 {
                    if let Some((ci, ct)) = clip_of(mine[0]) {
                        apply_clip(self, ci, ct, paths, &mut pose);
                    }
                } else if mine.len() > 1 {
                    pose.bake_eulers();
                    let mut poses: Vec<(Pose, f32)> = Vec::with_capacity(mine.len());
                    for m in &mine {
                        let mut p = pose.clone();
                        if let Some((ci, ct)) = clip_of(m) {
                            apply_clip(self, ci, ct, paths, &mut p);
                        }
                        p.bake_eulers();
                        poses.push((p, m.weight));
                    }
                    let total: f32 = poses.iter().map(|p| p.1).sum();
                    for p in poses.iter_mut() {
                        p.1 /= total.max(1e-6);
                    }
                    blend(self, &inst.nodes, &poses, &mut pose);
                }
            }
            if let (Some(av), true) = (avatar, pose.human_set) {
                pose.bake_eulers();
                apply_human(self, &inst.nodes, *anode, av, paths, &mut pose);
            }
        }
        pose.bake_eulers();
        pose
    }

    fn worlds(
        &self,
        ii: usize,
        pose: &Pose,
        parent: glam::Mat4,
        world: &mut [glam::Mat4],
        active: &mut [bool],
    ) {
        for (i, n) in self.instances[ii].nodes.iter().enumerate() {
            let (p, r, s) = pose.local[i];
            let m = glam::Mat4::from_scale_rotation_translation(s, r.normalize(), p);
            let (w, a) = match n.parent {
                Some(pi) => (world[pi] * m, active[pi] && pose.active[i]),
                None => (parent * m, pose.active[i]),
            };
            world[i] = if n.position_only {
                glam::Mat4::from_translation(w.w_axis.truncate())
            } else {
                w
            };
            active[i] = a;
        }
    }

    fn worlds_at(&self, ii: usize, t: f32) -> (Vec<glam::Mat4>, Vec<bool>) {
        let inst = &self.instances[ii];
        let mut motions = Vec::new();
        let pose = self.evaluate(ii, t, Some((inst.parent, inst.root_now)), &mut motions);
        let n = inst.nodes.len();
        let (mut world, mut active) = (vec![glam::Mat4::IDENTITY; n], vec![false; n]);
        self.worlds(ii, &pose, inst.parent, &mut world, &mut active);
        (world, active)
    }

    pub(super) fn node_active_at(&self, ii: usize, node: usize, t: f32) -> bool {
        self.worlds_at(ii, t).1.get(node).copied().unwrap_or(false)
    }

    /// None when no Animator moves it (the tracks' history is not modelled).
    pub(super) fn node_world_at(
        &self,
        ii: usize,
        node: usize,
        t: f32,
    ) -> Option<(glam::Mat4, bool)> {
        if !self.instances[ii]
            .moving
            .get(node)
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let (world, active) = self.worlds_at(ii, t);
        Some((
            world.get(node).copied().unwrap_or(glam::Mat4::IDENTITY),
            active.get(node).copied().unwrap_or(false),
        ))
    }

    pub(super) fn animate(&mut self, t: f32) {
        let n_events = self.show.prefabs.len();
        let mut motions: Vec<Motion> = Vec::new();
        for ii in 0..self.instances.len() {
            if !self.active.get(ii).copied().unwrap_or(false) || self.instances[ii].nodes.is_empty()
            {
                continue;
            }
            // the tracks' pose first: the Animators write their curves after Update
            let mut root = self.instances[ii].local[0];
            let mut parent = self.instances[ii].parent;
            if ii < n_events {
                parent = glam::Mat4::IDENTITY;
                if self.track_roots.0 == t {
                    if let Some(Some((p, pose))) = self.track_roots.1.get(ii) {
                        parent = *p;
                        root = *pose;
                    }
                }
            }
            let pose = self.evaluate(ii, t, Some((parent, root)), &mut motions);
            let (mut world, mut active) = (
                std::mem::take(&mut self.instances[ii].world),
                std::mem::take(&mut self.instances[ii].active),
            );
            self.worlds(ii, &pose, parent, &mut world, &mut active);
            let inst = &mut self.instances[ii];
            inst.parent = parent;
            inst.root_now = root;
            inst.world = world;
            inst.active = active;
            inst.overrides = pose.overrides;
            let ab = ANIM_COLOR_AB.load(std::sync::atomic::Ordering::Relaxed);
            if ab >= 2 {
                let tables = &self.pack.tables;
                for (n, list) in inst.overrides.iter_mut().enumerate() {
                    for o in list.iter_mut().filter(|o| o.3) {
                        let hdr = inst.nodes[n]
                            .renderers
                            .iter()
                            .flat_map(|r| r.materials.iter().flatten())
                            .filter_map(|&m| {
                                tables
                                    .materials
                                    .get(m)
                                    .and_then(|m| m.shader)
                                    .and_then(|s| tables.shaders.get(s))
                            })
                            .any(|s| s.props.iter().any(|p| p.name == o.0 && p.flags & 16 != 0));
                        if hdr == (ab == 2) {
                            let g = crate::env::gamma_to_linear;
                            o.1 = [g(o.1[0]), g(o.1[1]), g(o.1[2]), o.1[3]];
                        }
                        o.3 = false;
                    }
                }
            }
            inst.slots = pose.slots;
            inst.camera_values = pose.camera_values;
            inst.renderer_enabled = pose.renderer_enabled;
            inst.light_values = pose.light_values;
        }
    }
}

/// Diagnostic (bsr-shot --vivify-anim-colors): 1 colour curves as the clip holds them, 2 only [HDR]
/// converted.
pub static ANIM_COLOR_AB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Unity's Quaternion.Euler: degrees, Z then X then Y.
pub(super) fn euler(v: [f32; 3]) -> Quat {
    let [x, y, z] = v.map(f32::to_radians);
    Quat::from_rotation_y(y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(z)
}

/// Unity's Quaternion.eulerAngles.
pub(super) fn euler_of(q: Quat) -> [f32; 3] {
    // R = Ry Rx Rz: x = asin(-m21) with m21 = 2 (yz - wx)
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    let sx = (-2.0 * (y * z - w * x)).clamp(-1.0, 1.0);
    let ax = sx.asin();
    let (ay, az) = if sx.abs() < 0.9999 {
        (
            (2.0 * (x * z + w * y)).atan2(1.0 - 2.0 * (x * x + y * y)),
            (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (x * x + z * z)),
        )
    } else {
        (
            (-2.0 * (x * z - w * y)).atan2(1.0 - 2.0 * (y * y + z * z)),
            0.0,
        )
    };
    [ax.to_degrees(), ay.to_degrees(), az.to_degrees()]
}
