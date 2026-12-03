//! The prefab instances' Animators: each runs its controller's state machine (planned once per instance from its
//! SetAnimatorProperty writes); a layer's pose is its motions' clips, two while a transition cross-fades. Write
//! Defaults: a property only one of the two clips animates fades from / to its default (the rest pose, the serialized
//! activity, the material's own value, the slot's own material).

use std::collections::HashMap;
use std::sync::Arc;

use bsr_vivify::animator::{self, Motion, ParamInput, Plan};
use bsr_vivify::pack::{self, AnimTarget};
use glam::{Quat, Vec3};

use super::{euler, euler_of, Override, VivifyRenderer};

/// Seconds between the samples of an animated SetAnimatorProperty write (the coroutine writes once per frame).
pub(super) const PARAM_DT: f32 = 1.0 / 90.0;

/// What a layer's motions write into an instance.
#[derive(Clone)]
struct Pose {
    local: Vec<(Vec3, Quat, Vec3)>,
    /// Euler components, kept apart until baked into `local`
    eulers: HashMap<usize, [f32; 3]>,
    active: Vec<bool>,
    overrides: Vec<Vec<Override>>,
    slots: Vec<Vec<(usize, usize)>>,
    /// the current Animator's human values (empty without a humanoid Avatar) and whether a clip wrote any
    human: Vec<f32>,
    human_set: bool,
    /// per node its Camera's animated values in pack::CAMERA_PROPERTIES order
    cams: Vec<[Option<f32>; 4]>,
    /// per node its renderer's animated enabled flag
    rend: Vec<Option<bool>>,
}

impl Pose {
    fn bake_eulers(&mut self) {
        for (node, e) in self.eulers.drain() {
            self.local[node].1 = euler(e);
        }
    }
}

/// Sample clip `clip_index` at clip time `ct` into `pose`.
fn apply_clip(r: &VivifyRenderer, clip_index: usize, ct: f32, paths: &HashMap<u32, usize>, pose: &mut Pose) {
    let clip = &r.pack.tables.clips[clip_index];
    for (k, cv) in clip.curves.iter().enumerate() {
        let Some(&node) = paths.get(&cv.path) else { continue };
        let v = pack::eval_curve(&r.clip_keys[clip_index][k], ct);
        let c = cv.comp as usize;
        match &cv.target {
            AnimTarget::Position if c < 3 => pose.local[node].0[c] = v,
            AnimTarget::Scale if c < 3 => pose.local[node].2[c] = v,
            AnimTarget::Rotation if c < 4 => {
                let mut q = pose.local[node].1.to_array();
                q[c] = v;
                pose.local[node].1 = Quat::from_array(q);
            }
            AnimTarget::Euler if c < 3 => {
                let rest = pose.local[node].1;
                let e = pose.eulers.entry(node).or_insert_with(|| euler_of(rest));
                e[c] = v;
            }
            AnimTarget::Active => pose.active[node] = v > 0.5,
            AnimTarget::Material(name) | AnimTarget::MaterialColor(name) if c < 4 => {
                let color = matches!(cv.target, AnimTarget::MaterialColor(_));
                let list = &mut pose.overrides[node];
                match list.iter_mut().find(|o| o.0 == *name) {
                    Some(o) => {
                        o.1[c] = v;
                        o.2 |= 1 << c;
                    }
                    None => {
                        let mut val = [0.0; 4];
                        val[c] = v;
                        list.push((name.clone(), val, 1 << c, color));
                    }
                }
            }
            AnimTarget::MaterialSlot => {
                if let Some(Some(m)) = clip.pptr.get(v.round().max(0.0) as usize) {
                    let s = &mut pose.slots[node];
                    s.retain(|(slot, _)| *slot != c);
                    s.push((c, *m));
                }
            }
            AnimTarget::Human(i) => {
                if let Some(x) = pose.human.get_mut(*i as usize) {
                    *x = v;
                    pose.human_set = true;
                }
            }
            AnimTarget::Camera(name) => {
                if let Some(k) = pack::CAMERA_PROPERTIES.iter().position(|p| p == name) {
                    pose.cams[node][k] = Some(v);
                }
            }
            // a bool property: on above 0.5, as m_IsActive
            AnimTarget::RendererEnabled => pose.rend[node] = Some(v > 0.5),
            _ => {}
        }
    }
}

/// The humanoid pose of the Animator on node `root` from the pose's human values: the human bones' local rotations,
/// the hips placed under their parents in the Animator's space.
fn apply_human(r: &VivifyRenderer, nodes: &[pack::NodeT], root: usize, avatar: usize, paths: &HashMap<u32, usize>, pose: &mut Pose) {
    let Some(a) = r.pack.tables.avatars.get(avatar) else { return };
    let hp = bsr_vivify::humanoid::pose(a, &pose.human);
    for (k, q) in hp.rotations {
        if let Some(&n) = a.nodes.get(k).and_then(|x| paths.get(&x.path)) {
            pose.local[n].1 = Quat::from_array(q);
        }
    }
    let Some((k, x)) = hp.hips else { return };
    let Some(&hips) = a.nodes.get(k).and_then(|x| paths.get(&x.path)) else { return };
    // the hips' parent chain up to the Animator's node, in the Animator's space
    let mut m = glam::Mat4::IDENTITY;
    let mut p = nodes[hips].parent;
    while let Some(i) = p {
        if i == root {
            break;
        }
        let (t, q, s) = pose.local[i];
        m = glam::Mat4::from_scale_rotation_translation(s, q.normalize(), t) * m;
        p = nodes[i].parent;
    }
    let target = glam::Mat4::from_rotation_translation(Quat::from_array(x.q).normalize(), Vec3::from(x.t));
    let (_, q, t) = (m.inverse() * target).to_scale_rotation_translation();
    pose.local[hips].0 = t;
    pose.local[hips].1 = q;
}

/// A material property's own value on a node's renderers (the default an animated value fades from / to).
fn material_default(r: &VivifyRenderer, node: &pack::NodeT, name: &str, color: bool) -> Option<[f32; 4]> {
    node.renderers.iter().flat_map(|re| re.materials.iter().flatten()).find_map(|&m| {
        let mt = r.pack.tables.materials.get(m)?;
        if color {
            mt.color(name)
        } else {
            mt.float(name).map(|f| [f, 0.0, 0.0, 0.0])
        }
    })
}

/// Mix `poses` (their weights sum to 1) into `out`: positions, scales and material values linearly, rotations as
/// sign-aligned normalized sums, activity by its weighted share (> 0.5), material slots from the heaviest pose that
/// sets them. A material value a pose lacks counts as the material's own value (else the poses that have it share
/// the whole weight).
fn blend(r: &VivifyRenderer, nodes: &[pack::NodeT], poses: &[(Pose, f32)], out: &mut Pose) {
    let n = out.local.len();
    for i in 0..n {
        let (mut p, mut s, mut q, mut a) = (Vec3::ZERO, Vec3::ZERO, glam::Vec4::ZERO, 0.0f32);
        let first = poses[0].0.local[i].1;
        for (pose, w) in poses {
            let (pp, pq, ps) = pose.local[i];
            p += pp * *w;
            s += ps * *w;
            let pq = if pq.dot(first) < 0.0 { -pq } else { pq };
            q += glam::Vec4::from(pq) * *w;
            a += pose.active[i] as i32 as f32 * *w;
        }
        out.local[i] = (p, Quat::from_vec4(q).normalize(), s);
        out.active[i] = a > 0.5;
        // material values by name
        let mut names: Vec<(String, bool)> = Vec::new();
        for (pose, _) in poses {
            for o in &pose.overrides[i] {
                if !names.iter().any(|(nm, _)| *nm == o.0) {
                    names.push((o.0.clone(), o.3));
                }
            }
        }
        out.overrides[i].clear();
        for (name, color) in names {
            let default = material_default(r, &nodes[i], &name, color);
            let (mut val, mut mask, mut wsum) = ([0.0f32; 4], 0u8, 0.0f32);
            for (pose, w) in poses {
                match pose.overrides[i].iter().find(|o| o.0 == name) {
                    Some(o) => {
                        for c in 0..4 {
                            val[c] += if o.2 & (1 << c) != 0 { o.1[c] } else { default.map_or(o.1[c], |d| d[c]) } * w;
                        }
                        mask |= o.2;
                        wsum += w;
                    }
                    None => {
                        if let Some(d) = default {
                            for c in 0..4 {
                                val[c] += d[c] * w;
                            }
                            wsum += w;
                        }
                    }
                }
            }
            if wsum > 0.0 {
                out.overrides[i].push((name, val.map(|x| x / wsum), mask, color));
            }
        }
        // material slots: the heaviest pose's choice per slot
        out.slots[i].clear();
        let mut heaviest: Vec<(usize, usize, f32)> = Vec::new();
        for (pose, w) in poses {
            for &(slot, m) in &pose.slots[i] {
                match heaviest.iter_mut().find(|h| h.0 == slot) {
                    Some(h) if h.2 < *w => *h = (slot, m, *w),
                    Some(_) => {}
                    None => heaviest.push((slot, m, *w)),
                }
            }
        }
        out.slots[i].extend(heaviest.into_iter().map(|(slot, m, _)| (slot, m)));
        // the renderer's enabled flag by its weighted share, as activity; a pose without one counts the renderer's own
        if poses.iter().any(|(p, _)| p.rend[i].is_some()) {
            let own = super::renderer_enabled_own(&nodes[i]);
            let on: f32 = poses.iter().map(|(p, w)| p.rend[i].unwrap_or(own) as i32 as f32 * w).sum();
            out.rend[i] = Some(on > 0.5);
        }
        // camera values linearly, a pose without one counting the camera's own
        if let Some(c) = &nodes[i].camera {
            let own = [c.ortho_size, c.fov, c.near, c.far];
            for k in 0..4 {
                if poses.iter().any(|(p, _)| p.cams[i][k].is_some()) {
                    out.cams[i][k] = Some(poses.iter().map(|(p, w)| p.cams[i][k].unwrap_or(own[k]) * w).sum());
                }
            }
        }
    }
    // human values: muscles, RootT and the goals linearly, RootQ as a sign-aligned normalized sum
    if !out.human.is_empty() {
        use bsr_vivify::humanoid::ROOT_Q;
        let q0 = &poses[0].0.human[ROOT_Q..ROOT_Q + 4];
        for k in 0..out.human.len() {
            out.human[k] = poses.iter().map(|(p, w)| p.human[k] * w * if (ROOT_Q..ROOT_Q + 4).contains(&k) && p.human[ROOT_Q..ROOT_Q + 4].iter().zip(q0).map(|(a, b)| a * b).sum::<f32>() < 0.0 { -1.0 } else { 1.0 }).sum();
        }
        let q = glam::Vec4::from_slice(&out.human[ROOT_Q..ROOT_Q + 4]).normalize_or_zero();
        out.human[ROOT_Q..ROOT_Q + 4].copy_from_slice(&q.to_array());
        out.human_set = poses.iter().any(|(p, _)| p.human_set);
    }
}

impl VivifyRenderer {
    /// The state machines of instance `ii`'s Animators: the parameter `writes` (song time) planned over `horizon`
    /// seconds of its life.
    pub(super) fn plan_animators(&mut self, ii: usize, writes: &[bsr_game::vivify::AnimatorWrites], horizon: f32) {
        let start = self.instances[ii].start;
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
            .map(|(_, ci, _)| tables.controllers.get(*ci).map(|c| Arc::new(Plan::new(c, &tables.clips, &inputs, horizon))))
            .collect();
        self.instances[ii].machines = machines;
        // the nodes an Animator moves (a transform or humanoid curve on them or a parent): the particles' history
        let inst = &self.instances[ii];
        let mut moving = vec![false; inst.nodes.len()];
        for (_, ci, paths) in &inst.animators {
            let Some(ctrl) = tables.controllers.get(*ci) else { continue };
            for st in ctrl.layers.iter().flat_map(|l| l.states.iter()) {
                let Some(c) = st.clip.and_then(|c| tables.clips.get(c)) else { continue };
                for cv in c.curves.iter().filter(|cv| matches!(cv.target, AnimTarget::Position | AnimTarget::Rotation | AnimTarget::Euler | AnimTarget::Scale | AnimTarget::Human(_))) {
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

    /// Animator-driven ParticleSystem properties over the instance's life (other ParticleSystem curves are not applied):
    /// - `EmissionModule.rateOverTime.scalar`, sampled every 1/30 s, as an emission gate: on while at least half the
    ///   system's own rate (a linear fade's emissions = a cut at its midpoint);
    /// - `simulationSpeed`, sampled every 1/60 s into the speed profile (the Animator writes after the sync controllers'
    ///   Update, so its value wins on a synced system too);
    /// - `ForceModule.x / y / z.scalar`, sampled every 1/60 s into the force profile (an axis no clip writes keeps its
    ///   serialized constant).
    fn particle_gates(&mut self, ii: usize, horizon: f32) {
        const RATE: &str = "EmissionModule.rateOverTime.scalar";
        const SPEED: &str = "simulationSpeed";
        const FORCE: [&str; 3] = ["ForceModule.x.scalar", "ForceModule.y.scalar", "ForceModule.z.scalar"];
        let inst = &self.instances[ii];
        let Some(scene) = inst.psys.as_ref() else { return };
        let mut gates: Vec<(u32, Vec<(f64, bool)>)> = Vec::new();
        let mut speeds: Vec<(u32, Vec<f64>)> = Vec::new();
        let mut forces: Vec<(u32, usize, Vec<f64>)> = Vec::new();
        let tables = &self.pack.tables;
        for (ai, (_, ci, paths)) in inst.animators.iter().enumerate() {
            let (Some(ctrl), Some(Some(plan))) = (tables.controllers.get(*ci), inst.machines.get(ai)) else { continue };
            for prop in [RATE, SPEED, FORCE[0], FORCE[1], FORCE[2]] {
                // the nodes this Animator's states write the property on
                let mut nodes: Vec<u32> = Vec::new();
                for st in ctrl.layers.iter().flat_map(|l| l.states.iter()) {
                    let Some(c) = st.clip.and_then(|c| tables.clips.get(c)) else { continue };
                    for cv in c.curves.iter().filter(|cv| matches!(&cv.target, AnimTarget::Particle(n) if n == prop)) {
                        if let Some(&n) = paths.get(&cv.path) {
                            if !nodes.contains(&(n as u32)) {
                                nodes.push(n as u32);
                            }
                        }
                    }
                }
                for node in nodes {
                    let Some(&si) = scene.systems_of(node).first() else { continue };
                    // the serialized value a state without the curve writes back (Write Defaults)
                    let axis = FORCE.iter().position(|f| *f == prop);
                    let tag = inst.nodes[node as usize].particle.as_ref().map(|p| &p.tag);
                    let base = match axis {
                        _ if prop == RATE => scene.systems[si].sim.rate_const,
                        Some(a) => tag.and_then(|t| t["ForceModule"][["x", "y", "z"][a]]["s"].as_f64()).unwrap_or(0.0),
                        None => tag.and_then(|t| t["simulationSpeed"].as_f64()).unwrap_or(1.0),
                    };
                    if prop == RATE && base <= 0.0 {
                        continue;
                    }
                    // the instances are built before the renderer's clip_keys: the curves' keys read here
                    let keys: HashMap<usize, Vec<f32>> = ctrl
                        .layers
                        .iter()
                        .flat_map(|l| l.states.iter())
                        .filter_map(|st| st.clip)
                        .filter_map(|ci| {
                            let c = &tables.clips[ci];
                            let cv = c.curves.iter().find(|cv| matches!(&cv.target, AnimTarget::Particle(n) if n == prop) && paths.get(&cv.path) == Some(&(node as usize)))?;
                            Some((ci, self.pack.floats(cv.keys)))
                        })
                        .collect();
                    let rate = if prop == RATE { 30.0 } else { 60.0 };
                    let steps = (horizon.min(animator::MAX_HORIZON) * rate).ceil() as usize;
                    let values = plan.sample_property(ctrl, &tables.clips, &keys, base, rate, steps);
                    if prop == SPEED {
                        speeds.push((node, values));
                        continue;
                    }
                    if let Some(a) = axis {
                        forces.push((node, a, values));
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
        if gates.is_empty() && speeds.is_empty() && forces.is_empty() {
            return;
        }
        // the force axes per node (an axis no clip writes: its serialized constant)
        let mut force_nodes: Vec<(u32, Vec<[f64; 3]>)> = Vec::new();
        for (node, _, values) in &forces {
            if force_nodes.iter().any(|(n, _)| n == node) {
                continue;
            }
            let tag = self.instances[ii].nodes[*node as usize].particle.as_ref().map(|p| &p.tag);
            let base = |c: usize| tag.and_then(|t| t["ForceModule"][["x", "y", "z"][c]]["s"].as_f64()).unwrap_or(0.0);
            let n = forces.iter().filter(|f| f.0 == *node).map(|f| f.2.len()).max().unwrap_or(values.len());
            let mut out = vec![[base(0), base(1), base(2)]; n];
            for (_, c, vs) in forces.iter().filter(|f| f.0 == *node) {
                for (k, v) in vs.iter().enumerate() {
                    out[k][*c] = *v;
                }
            }
            force_nodes.push((*node, out));
        }
        let scene = self.instances[ii].psys.as_mut().unwrap();
        for (node, events) in gates {
            scene.set_emission_gate_local(node, &events);
        }
        for (node, values) in speeds {
            scene.set_speed_profile(node, 1.0 / 60.0, &values);
        }
        for (node, values) in force_nodes {
            scene.set_force_profile(node, 1.0 / 60.0, &values);
        }
    }

    /// Instance `ii`'s pose at song time `t`: the rest pose (`root`: the root's local pose), then every Animator's layers
    /// (cross-fades mixed, humanoid Avatars applied).
    fn evaluate(&self, ii: usize, t: f32, root: Option<(glam::Mat4, (Vec3, Quat, Vec3))>, motions: &mut Vec<Motion>) -> Pose {
        let inst = &self.instances[ii];
        let mut local = inst.local.clone();
        if let Some((_, r)) = root {
            local[0] = r;
        }
        let n = inst.nodes.len();
        let mut pose = Pose { local, eulers: HashMap::new(), active: inst.nodes.iter().map(|n| n.active).collect(), overrides: vec![Vec::new(); n], slots: vec![Vec::new(); n], human: Vec::new(), human_set: false, cams: vec![[None; 4]; n], rend: vec![None; n] };
        let elapsed = t - inst.start;
        for (ai, (anode, ci, paths)) in inst.animators.iter().enumerate() {
            let Some(ctrl) = self.pack.tables.controllers.get(*ci) else { continue };
            // a humanoid Avatar: its human values from the rest, written by the clips' muscle curves
            let avatar = inst.nodes[*anode].animator.as_ref().and_then(|a| a.avatar);
            pose.human = match avatar.and_then(|a| self.pack.tables.avatars.get(a)) {
                Some(a) => bsr_vivify::humanoid::rest_values(a),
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
                let mine: Vec<&Motion> = motions.iter().filter(|m| m.layer == li && m.weight > 0.0).collect();
                let clip_of = |m: &Motion| {
                    let st = layer.states.get(m.state)?;
                    let ci = st.clip?;
                    Some((ci, animator::clip_time_at(&self.pack.tables.clips[ci], st, m.normalized)))
                };
                if mine.len() == 1 {
                    if let Some((ci, ct)) = clip_of(mine[0]) {
                        apply_clip(self, ci, ct, paths, &mut pose);
                    }
                } else if mine.len() > 1 {
                    // a cross-fade: each motion's full pose from the pose so far, mixed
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

    /// The world matrices and activity of a pose's nodes under `parent`.
    fn worlds(&self, ii: usize, pose: &Pose, parent: glam::Mat4, world: &mut [glam::Mat4], active: &mut [bool]) {
        for (i, n) in self.instances[ii].nodes.iter().enumerate() {
            let (p, r, s) = pose.local[i];
            let m = glam::Mat4::from_scale_rotation_translation(s, r.normalize(), p);
            let (w, a) = match n.parent {
                Some(pi) => (world[pi] * m, active[pi] && pose.active[i]),
                None => (parent * m, pose.active[i]),
            };
            world[i] = w;
            active[i] = a;
        }
    }

    /// Instance `ii`'s world matrices and activity at song time `t`, the root under its current parent and track pose.
    fn worlds_at(&self, ii: usize, t: f32) -> (Vec<glam::Mat4>, Vec<bool>) {
        let inst = &self.instances[ii];
        let mut motions = Vec::new();
        let pose = self.evaluate(ii, t, Some((inst.parent, inst.root_now)), &mut motions);
        let n = inst.nodes.len();
        let (mut world, mut active) = (vec![glam::Mat4::IDENTITY; n], vec![false; n]);
        self.worlds(ii, &pose, inst.parent, &mut world, &mut active);
        (world, active)
    }

    /// Whether node `node` of instance `ii` is active (with its parents) at song time `t`.
    pub(super) fn node_active_at(&self, ii: usize, node: usize, t: f32) -> bool {
        self.worlds_at(ii, t).1.get(node).copied().unwrap_or(false)
    }

    /// Node `node` of instance `ii` at an earlier song time `t`, for the trails' and World-space particles' history.
    /// None for a node no Animator moves (the current pose holds; the history of tracks is not modelled).
    pub(super) fn node_world_at(&self, ii: usize, node: usize, t: f32) -> Option<(glam::Mat4, bool)> {
        if !self.instances[ii].moving.get(node).copied().unwrap_or(false) {
            return None;
        }
        let (world, active) = self.worlds_at(ii, t);
        Some((world.get(node).copied().unwrap_or(glam::Mat4::IDENTITY), active.get(node).copied().unwrap_or(false)))
    }

    /// The Animators of every active instance at song time `t`, then the world matrices.
    pub(super) fn animate(&mut self, t: f32) {
        let n_events = self.show.prefabs.len();
        let mut motions: Vec<Motion> = Vec::new();
        for ii in 0..self.instances.len() {
            if !self.active.get(ii).copied().unwrap_or(false) || self.instances[ii].nodes.is_empty() {
                continue;
            }
            // the rest pose; an InstantiatePrefab instance (ii < n_events) under its tracks (set_tracks at this time),
            // before the Animators, which write their curves every frame after Update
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
            let (mut world, mut active) = (std::mem::take(&mut self.instances[ii].world), std::mem::take(&mut self.instances[ii].active));
            self.worlds(ii, &pose, parent, &mut world, &mut active);
            let inst = &mut self.instances[ii];
            inst.parent = parent;
            inst.root_now = root;
            inst.world = world;
            inst.active = active;
            inst.overrides = pose.overrides;
            // diagnostic (ANIM_COLOR_AB): colours converted here only where the shader flags the property [HDR] (2) /
            // does not (3); the rest kept as the clip holds them
            let ab = super::ANIM_COLOR_AB.load(std::sync::atomic::Ordering::Relaxed);
            if ab >= 2 {
                let tables = &self.pack.tables;
                for (n, list) in inst.overrides.iter_mut().enumerate() {
                    for o in list.iter_mut().filter(|o| o.3) {
                        let hdr = inst.nodes[n].renderers.iter().flat_map(|r| r.materials.iter().flatten()).filter_map(|&m| tables.materials.get(m).and_then(|m| m.shader).and_then(|s| tables.shaders.get(s))).any(|s| s.props.iter().any(|p| p.name == o.0 && p.flags & 16 != 0));
                        if hdr == (ab == 2) {
                            let g = crate::env::gamma_to_linear;
                            o.1 = [g(o.1[0]), g(o.1[1]), g(o.1[2]), o.1[3]];
                        }
                        o.3 = false;
                    }
                }
            }
            inst.slots = pose.slots;
            inst.cams = pose.cams;
            inst.rend = pose.rend;
        }
    }
}
