use super::apply::Params;
use super::clock::Clock;
use super::env::Env;
use super::rig::{
    FireColorEvent, LightFrame, LightRig, LightUnit, NodeRef, RingInstance, Slot, Toggle,
    ToggleKind, Trs, UnitKind,
};
use super::runtime::{ChevronRt, Driven, ExtendJob, Op, ToggleOp, UnitRt};
use super::scheme::{Color, ColorScheme, CLEAR};
use super::{
    chroma, cinema, effects, environment, eval_curve, spawn_rotation, v3, valid_id, LightShow,
};
use glam::Quat;
use std::collections::HashMap;

impl LightShow {
    pub(super) fn add_clocked(&mut self) -> bool {
        if self.spins.len() < self.clocked.spins.len() {
            let s = self
                .clocked
                .spin(self.spins.len(), &self.clock, &self.rings);
            self.spins.push(s);
            return true;
        }
        if self.sins.len() < self.clocked.sins.len() {
            let s = self.clocked.sin(self.sins.len(), &self.clock);
            self.sins.push(s);
            return true;
        }
        if !self.freeze_frames.is_empty() && self.freeze_spins.is_empty() {
            for (i, ..) in &self.env_tracks.entries {
                for op in &self.driven[*i].ops {
                    if let Op::Laser { spin, .. } = op {
                        if self.spins[*spin].pair {
                            self.freeze_spins.push((*i, *spin));
                        }
                    }
                }
            }
        }
        false
    }

    pub fn has_lane(&self) -> bool {
        self.lane.is_some()
    }

    /// Feeds the level to EnvironmentSpawnRotation and the FlyingGameHUDRotations
    pub fn set_level(&mut self, level: &crate::Level) {
        let ts = self.time_scale;
        if level.rotation_mode {
            if let Some((ahead, smooth)) = self.spawn_setup.env {
                let smooths: Vec<f32> = self.spawn_setup.huds.iter().map(|h| h.1).collect();
                let first = self.lane.is_none();
                self.lane = Some(spawn_rotation::LaneRotation::new(
                    level, ahead, smooth, smooths, ts,
                ));
                if first {
                    for (k, &(node, _, parent)) in self.spawn_setup.huds.iter().enumerate() {
                        let r = NodeRef::scene(node);
                        let i = match self.driven_of_node[node as usize] {
                            u32::MAX => {
                                let i = self.rig.transforms.len();
                                self.rig.transforms.push(r);
                                self.rig.transform_rest.push(self.scene_rest[node as usize]);
                                self.driven.push(Driven { ops: Vec::new() });
                                self.driven_of_node[node as usize] = i as u32;
                                i
                            }
                            i => i as usize,
                        };
                        self.driven[i].ops.push(Op::Hud {
                            k,
                            parent_inv: parent.inverse(),
                        });
                    }
                }
            }
        }
        let Some(setup) = &self.spawn_setup.chevron else {
            return;
        };
        let objects = spawn_rotation::beatmap_objects(level);
        let curve = |keys: &[[f32; 4]], x: f32| eval_curve(keys, x);
        if let Some(c) = &mut self.chevrons {
            c.objects = objects
                .into_iter()
                .filter(|o| c.dirs.binary_search(&o.2).is_ok())
                .collect();
            c.movement = level.movement.clone();
            c.data = spawn_rotation::Chevrons::new(
                &c.objects,
                &c.dirs,
                &c.movement,
                &c.params,
                self.clock.frames(),
                curve,
            );
            return;
        }
        let mut dirs: Vec<i32> = objects.iter().map(|o| o.2).collect();
        dirs.sort_unstable();
        dirs.dedup();
        let mut units = Vec::with_capacity(dirs.len());
        for (k, &dir) in dirs.iter().enumerate() {
            // a pooled SpawnRotationChevron: transform.rotation = Euler(0, rotation, 0)
            self.rig.instances.push(RingInstance {
                manager: u32::MAX,
                index: k as u32,
                template: setup.template,
                parent: None,
                parent_instance: 0,
            });
            let instance = self.rig.instances.len() as u32;
            let root = NodeRef {
                instance,
                node: setup.template,
            };
            self.rig.transforms.push(root);
            self.rig.transform_rest.push(Trs {
                rotation: crate::unity_math::yaw_deg(dir as f32),
                ..setup.rest
            });
            self.driven.push(Driven { ops: Vec::new() });
            self.rig.toggles.push(Toggle {
                target: root,
                kind: ToggleKind::GameObject,
            });
            self.toggle_ops.push(ToggleOp::Chevron { dir: k as u32 });
            let mut tubes = Vec::new();
            for &(node, reg) in &setup.tubes {
                tubes.push(self.rig.units.len() as u32);
                self.rig.units.push(LightUnit {
                    light_id: setup.id,
                    light_ids: Vec::new(),
                    target: NodeRef { instance, node },
                    kind: UnitKind::Tube,
                    class: "TubeBloomPrePassLight".into(),
                    property: None,
                    alpha_property: None,
                    array_index: 0,
                    reg,
                });
                self.units.push(UnitRt {
                    params: Params::Tube {
                        set_color_only: false,
                        own_alpha: 0.0,
                    },
                    ids: Vec::new(),
                    entries: Vec::new(),
                });
                self.chroma_frozen.push(false);
            }
            units.push(tubes);
        }
        let movement = level.movement.clone();
        let data = spawn_rotation::Chevrons::new(
            &objects,
            &dirs,
            &movement,
            &setup.params,
            self.clock.frames(),
            curve,
        );
        self.chevrons = Some(ChevronRt {
            id: setup.id,
            objects,
            dirs,
            movement,
            params: setup.params.clone(),
            units,
            data,
        });
    }

    pub fn rig(&self) -> &LightRig {
        &self.rig
    }

    pub fn refresh_fx_toggles(&self, out: &mut LightFrame) {
        for (k, op) in self.toggle_ops.iter().enumerate() {
            if let Some(on) = op.fx_active(|fx| out.fx[fx][0]) {
                out.active[k] = on;
            }
        }
    }

    /// The FireEffect elements' color events by light id
    pub fn fire_color_events(&self) -> &[(i32, Vec<FireColorEvent>)] {
        &self.fire_events
    }

    pub fn env_objects(&self) -> (&[environment::EnvObject], &[String]) {
        (&self.env_objects, &self.env_errors)
    }

    /// Per environment entry: what it acted on (a duplicate's copies, the geometry it made).
    pub fn env_entry_targets(&self) -> &[Vec<NodeRef>] {
        &self.env_entry_targets
    }

    pub fn cinema_applied(&self) -> Option<&cinema::Applied> {
        self.cinema.as_ref()
    }

    pub fn geometry(&self) -> &[environment::Geometry] {
        &self.geometry
    }

    /// Chroma's track-driven environment objects at the Game's track frame
    pub fn frame_tracks(
        &self,
        heck: &crate::heck::Heck,
        tracks: &crate::heck::TrackFrame,
        out: &mut LightFrame,
    ) {
        let t = out.song_time;
        let held: Vec<(usize, Quat)> = if self.freeze_frames.iter().any(|&f| (f - t).abs() < 1e-4) {
            self.freeze_spins
                .iter()
                .filter(|&&(_, s)| self.spins[s].writes_every_frame(t))
                .map(|&(k, _)| (k, out.transforms[k].rotation))
                .collect()
        } else {
            Vec::new()
        };
        if !(self.env_tracks.entries.is_empty()
            && self.env_tracks.geometry.is_empty()
            && self.env_tracks.cinema.is_empty())
        {
            self.env_tracks.write(
                heck,
                tracks,
                &mut out.transforms,
                &mut out.geometry,
                &mut out.cinema_screens,
                &self.ring_raw,
            );
        }
        for (k, q) in held {
            out.transforms[k].rotation = q;
        }
        // MaterialColorAnimator, FogAnimatorV2 / AnimateComponent fog, AnimateComponent tubes
        if !self.env_components.is_empty() || !heck.fog.is_empty() {
            self.env_components.write(
                heck,
                tracks,
                &mut out.material_colors,
                &mut out.fog,
                &mut out.tube_multipliers,
            );
        }
    }

    pub fn extend_frames(&mut self, frames: &[f32]) {
        let Some(mut job) = self.extend_begin(frames) else {
            return;
        };
        self.extend_step(&mut job, &mut || true);
        self.extend_finish(job);
    }

    pub fn extend_begin(&self, frames: &[f32]) -> Option<ExtendJob> {
        if self.clocked.fixed {
            return None;
        }
        Some(ExtendJob {
            clock: Clock::new(frames.to_vec()),
            spins: Vec::with_capacity(self.spins.len()),
            sins: Vec::with_capacity(self.sins.len()),
            chroma: Vec::with_capacity(self.chroma.len()),
            chevrons: None,
            done: false,
        })
    }

    pub fn extend_step(&self, job: &mut ExtendJob, more: &mut dyn FnMut() -> bool) -> bool {
        let mut first = true;
        while !job.done && (first || more()) {
            first = false;
            if job.spins.len() < self.spins.len() {
                job.spins
                    .push(self.clocked.spin(job.spins.len(), &job.clock, &self.rings));
            } else if job.sins.len() < self.sins.len() {
                job.sins.push(self.clocked.sin(job.sins.len(), &job.clock));
            } else if job.chroma.len() < self.chroma.len() {
                job.chroma.push(self.clocked.chroma_switch(
                    job.chroma.len(),
                    &self.boost,
                    &job.clock,
                ));
            } else {
                if let Some(c) = &self.chevrons {
                    job.chevrons = Some(spawn_rotation::Chevrons::new(
                        &c.objects,
                        &c.dirs,
                        &c.movement,
                        &c.params,
                        job.clock.frames(),
                        |k, x| eval_curve(k, x),
                    ));
                }
                job.done = true;
            }
        }
        job.done
    }

    pub fn extend_finish(&mut self, mut job: ExtendJob) {
        if !job.done {
            self.extend_step(&mut job, &mut || true);
        }
        self.clock = job.clock;
        self.spins = job.spins;
        self.sins = job.sins;
        self.chroma = job.chroma;
        if let (Some(c), Some(data)) = (&mut self.chevrons, job.chevrons) {
            c.data = data;
        }
    }

    pub(super) fn chroma_frame(&mut self, t: f32, out: &mut LightFrame) {
        self.chroma_set.clear();
        self.chroma_set
            .resize(self.rig.units.len(), (f32::NEG_INFINITY, 0, false));
        let units = &self.units;
        let frozen = &self.chroma_frozen;
        let set = &mut self.chroma_set;
        for s in &self.chroma {
            let id = s.lights_id;
            if !valid_id(id) {
                continue;
            }
            let list = &self.rig.id_slots[id as usize];
            let entry_raw = &mut out.entry_raw;
            let unit_raw = &mut out.unit_raw;
            let mut write = |pos: u32, c: Color, smp: &chroma::Sample| {
                let u = match list.get(pos as usize) {
                    Some(Slot::Unit(u)) => *u as usize,
                    Some(Slot::Entry(e)) => {
                        entry_raw[*e as usize] = c;
                        return;
                    }
                    _ => return,
                };
                let (at, ord, touched) = set[u];
                // a tube several LightWithIds drive (one unit here)
                if touched
                    && units[u].ids.len() > 1
                    && (smp.changed_at, smp.changed_ord) < (at, ord)
                {
                    return;
                }
                set[u] = (smp.changed_at, smp.changed_ord, true);
                unit_raw[u] = c;
            };
            let entry_frozen = &self.entry_frozen;
            let is_frozen = |pos: u32| match list.get(pos as usize) {
                Some(Slot::Unit(u)) => frozen[*u as usize],
                Some(Slot::Entry(e)) => entry_frozen[*e as usize],
                _ => false,
            };
            if let Some(g) = &s.single {
                let smp = s.group_color(g, t, &self.boost, &self.clock);
                let pre = s.group_color(g, f32::NEG_INFINITY, &self.boost, &self.clock);
                for &pos in &g.units {
                    let late = s.late_units.binary_search(&pos).is_ok();
                    let (c, smp) = if is_frozen(pos) {
                        (if late { CLEAR } else { pre.color }, &pre)
                    } else {
                        (
                            if smp.pre_event && late {
                                CLEAR
                            } else {
                                smp.color
                            },
                            &smp,
                        )
                    };
                    write(pos, c, smp);
                }
            } else {
                for g in &s.groups {
                    let smp = s.group_color(g, t, &self.boost, &self.clock);
                    let pre = s.group_color(g, f32::NEG_INFINITY, &self.boost, &self.clock);
                    for &pos in &g.units {
                        if is_frozen(pos) {
                            write(pos, pre.color, &pre);
                        } else {
                            write(pos, smp.color, &smp);
                        }
                    }
                }
            }
        }
    }

    /// The scheme the show uses (after the beatmap / SongCore overrides).
    pub fn scheme(&self) -> &ColorScheme {
        &self.scheme
    }

    /// Whether the last color boost event switched the boost colors on.
    pub fn boost_at(&self, t: f32) -> bool {
        self.boost.active_at(t)
    }

    /// Whether a node is active at `t`
    pub(super) fn node_active_at(
        &self,
        env: &Env,
        node: u32,
        t: f32,
        toggles: &HashMap<u32, Vec<usize>>,
    ) -> bool {
        let mut n = Some(node);
        while let Some(i) = n {
            let own = match toggles.get(&i) {
                Some(list) => list.iter().all(|&k| self.toggle_value(k, t)),
                None => !env.nodes[i as usize].inactive,
            };
            if !own {
                return false;
            }
            n = env.nodes[i as usize].parent;
        }
        true
    }

    pub(super) fn build_activity_timelines(&mut self, env: &Env) {
        let mut toggles: HashMap<u32, Vec<usize>> = HashMap::new();
        for (k, t) in self.rig.toggles.iter().enumerate() {
            if t.kind == ToggleKind::GameObject
                && t.target.instance == 0
                && !matches!(
                    self.toggle_ops[k],
                    ToggleOp::FxGo { .. } | ToggleOp::FxGoArray { .. }
                )
            {
                toggles.entry(t.target.node).or_default().push(k);
            }
        }
        let mut times: Vec<f32> = vec![f32::NEG_INFINITY];
        for (k, op) in self.toggle_ops.iter().enumerate() {
            if self.rig.toggles[k].kind != ToggleKind::GameObject {
                continue;
            }
            match op {
                ToggleOp::Int { list, .. } => times.extend(self.lists[*list].iter().map(|e| e.t)),
                ToggleOp::Boost { .. } => times.extend(self.boost.toggles.iter().copied()),
                _ => {}
            }
        }
        times.sort_by(f32::total_cmp);
        times.dedup();
        let mut order: Vec<u32> = Vec::new();
        let mut last_tint: Option<Option<usize>> = None;
        for &t in &times {
            let at = if t == f32::NEG_INFINITY { f32::MIN } else { t };
            let active: Vec<bool> = self
                .rig
                .dir_lights
                .iter()
                .map(|d| self.node_active_at(env, d.target.node, at, &toggles))
                .collect();
            order.retain(|&i| active[i as usize]);
            for (i, &a) in active.iter().enumerate() {
                if a && !order.contains(&(i as u32)) {
                    order.push(i as u32);
                }
            }
            if self.dir_order.last().is_none_or(|l| l.1 != order) {
                self.dir_order.push((t, order.clone()));
            }
            let mut best: Option<usize> = None;
            for (i, d) in self.tints.iter().enumerate() {
                if !d.enabled
                    || d.node
                        .is_some_and(|n| !self.node_active_at(env, n, at, &toggles))
                {
                    continue;
                }
                best = match best {
                    Some(b)
                        if !(d.reg.is_some()
                            && self.tints[b].reg.is_some()
                            && d.reg < self.tints[b].reg) =>
                    {
                        Some(b)
                    }
                    _ => Some(i),
                };
            }
            if last_tint != Some(best) {
                self.tint_active.push((t, best));
                last_tint = Some(best);
            }
        }
    }

    /// Toggle `k` at `t` (GameObject active / renderer enabled).
    pub(super) fn toggle_value(&self, k: usize, t: f32) -> bool {
        match &self.toggle_ops[k] {
            ToggleOp::Int {
                list,
                default,
                ignore_on_fail,
                values,
            } => {
                let cur = effects::int_value_at(&self.lists[*list], *default, *ignore_on_fail, t);
                values.contains(&cur)
            }
            ToggleOp::Boost { activate_on_boost } => self.boost.active_at(t) == *activate_on_boost,
            ToggleOp::Renderer {
                list,
                activate_on,
                initial_on,
            } => effects::renderer_switch_at(&self.lists[*list], *activate_on, *initial_on, t),
            op @ (ToggleOp::FxGo { .. } | ToggleOp::FxGoArray { .. }) => {
                op.fx_active(|fx| self.fx_value(fx, t)) == Some(true)
            }
            ToggleOp::Fixed { on } => *on,
            ToggleOp::Chevron { dir } => self
                .chevrons
                .as_ref()
                .is_some_and(|c| c.data.at(t).iter().any(|a| a.0 == *dir)),
        }
    }

    pub(super) fn fx_value(&self, fx: usize, t: f32) -> f32 {
        let mut cursor = 0;
        self.fx_rt[fx]
            .timeline
            .map_or(0.0, |tl| v3::fx_at(&self.fx_timelines[tl], t, &mut cursor))
    }

    /// BasicSpectrogramData.ProcessedSamples at the song time of the next [`LightShow::frame`]
    pub fn set_spectrum(&mut self, bands: &[f32]) {
        self.spectrum = [0.0; 64];
        for (s, &b) in self.spectrum.iter_mut().zip(bands) {
            *s = b;
        }
    }
}
