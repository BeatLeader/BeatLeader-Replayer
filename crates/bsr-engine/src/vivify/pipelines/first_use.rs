use super::*;

pub(in crate::vivify) const BEFORE_START: f32 = 1.0e6;

const EVENT_SPAN_CAP: f32 = 600.0;

pub(super) fn first_use_samples(t0: f32, end: f32, spawns: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut forward: Vec<f32> = vec![t0];
    forward.extend((1..=8).map(|k| t0 + 0.25 * k as f32));
    forward.extend((3..=60).map(|k| t0 + k as f32));
    // counted, not accumulated: an f32 time stops advancing by 3 s past 2^26 s (maps with ~1e9-beat
    // events)
    let steps = if end > t0 + 63.0 {
        ((end - (t0 + 63.0)) / 3.0).floor() as usize
    } else {
        0
    };
    forward.extend(
        (0..=steps)
            .map(|k| t0 + 63.0 + 3.0 * k as f32)
            .filter(|&t| t <= end),
    );
    for &s in spawns {
        if s > t0 && s <= end {
            forward.push(s);
            forward.push(s + 0.05);
        }
    }
    forward.retain(|&t| t <= end || t == t0);
    forward.sort_by(f32::total_cmp);
    forward.dedup();
    let mut backward: Vec<f32> = (0..)
        .map(|k| 3.0 * k as f32)
        .take_while(|&t| t < t0)
        .collect();
    backward.extend(spawns.iter().copied().filter(|&s| s < t0));
    backward.sort_by(f32::total_cmp);
    backward.dedup();
    (forward, backward)
}

impl VivifyRenderer {
    pub(in crate::vivify) fn key_first_uses(&mut self, keys: &[PipeKey], t0: f32) -> Vec<f32> {
        let n_events = self.show.prefabs.len();
        let mut end = t0;
        for p in &self.show.prefabs {
            end = end.max(p.time).max(p.destroyed.unwrap_or(0.0));
        }
        for e in &self.show.props {
            end = end.max(e.time + e.duration.min(EVENT_SPAN_CAP));
        }
        for b in &self.show.blits {
            end = end.max(b.time + b.duration.min(EVENT_SPAN_CAP));
        }
        for a in &self.show.assigns {
            end = end.max(a.time);
        }
        let spawns: Vec<f32> = self.show.prefabs.iter().map(|p| p.time).collect();
        let (forward, backward) = first_use_samples(t0, end + 10.0, &spawns);
        let from = self.pooled_from();
        let mut first = vec![f32::INFINITY; self.draws.len()];
        let mut first_m = vec![[f32::INFINITY; 2]; self.draws.len()];
        let mut left = self
            .draws
            .iter()
            .filter(|d| !self.is_sky_instance(d.instance))
            .count();
        for (t, at) in forward
            .iter()
            .map(|&t| (t, t))
            .chain(backward.iter().map(|&t| (t, BEFORE_START + t)))
        {
            if left == 0 {
                break;
            }
            let mut active = vec![false; self.instances.len()];
            for i in self.show.active_prefabs(t) {
                if let Some(a) = active.get_mut(i) {
                    *a = true;
                }
            }
            for (ii, f) in from.iter().enumerate().skip(n_events) {
                active[ii] = f.is_some_and(|f| f <= t);
            }
            self.active = active;
            self.animate(t);
            self.vertex_lights = self.vertex_lights_at(t);
            self.update_game_globals(t);
            self.update_switches(t);
            self.update_mirrors();
            for di in 0..self.draws.len() {
                if self.draw_shows(di, &[], false) {
                    let m = self.draws[di].mirror as usize;
                    if first_m[di][m].is_infinite() {
                        first_m[di][m] = at;
                    }
                    if first[di].is_infinite() {
                        first[di] = at;
                        left -= 1;
                    }
                }
            }
        }
        self.active.clear();
        self.mirror_keys.clear();
        for (di, d) in self.draws.iter().enumerate() {
            if self.skies.iter().any(|s| s.1 == d.instance) {
                continue;
            }
            for (m, &f) in first_m[di].iter().enumerate() {
                if f.is_finite() {
                    let mut k = d.pipe_key(self.samples);
                    k.state[9] = (k.state[9] & !MIRROR_BIT) | if m == 1 { MIRROR_BIT } else { 0 };
                    self.mirror_keys.push((k, f));
                }
            }
        }
        let mut blit_first = vec![f32::INFINITY; self.blit_draws.len()];
        let shown_at_t0: Vec<&str> = [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect]
            .into_iter()
            .flat_map(|o| self.show.active_blits(t0, 1.0 / 60.0, o))
            .filter_map(|b| b.asset.as_deref())
            .collect();
        for (mi, list) in &self.blit_of_material {
            let Some(asset) = self.material_asset.get(*mi).cloned().flatten() else {
                continue;
            };
            let t = if shown_at_t0.contains(&asset.as_str()) {
                t0
            } else {
                let times = self.show.blits.iter().filter(|b| {
                    b.asset.as_deref() == Some(asset.as_str())
                        && matches!(
                            b.order,
                            BlitOrder::BeforeMainEffect | BlitOrder::AfterMainEffect
                        )
                });
                let (mut later, mut before) = (f32::INFINITY, f32::INFINITY);
                for b in times {
                    if b.time >= t0 {
                        later = later.min(b.time);
                    } else {
                        before = before.min(BEFORE_START + b.time);
                    }
                }
                later.min(before)
            };
            for &bd in list {
                blit_first[bd] = t;
            }
        }
        let mut by_key: HashMap<PipeKey, f32> = HashMap::new();
        for (k, f) in &self.mirror_keys {
            let e = by_key.entry(k.clone()).or_insert(f32::INFINITY);
            *e = e.min(*f);
        }
        for (bd, b) in self.blit_draws.iter().enumerate() {
            for f in self.blit_formats(bd) {
                let k = b.key(f);
                let e = by_key.entry(k).or_insert(f32::INFINITY);
                *e = e.min(blit_first[bd]);
            }
        }
        for (k, di, from, kind) in self.extra_key_draws() {
            let t = match first.get(di) {
                Some(&f) if f.is_finite() && f < BEFORE_START => f.max(from),
                Some(_) if kind == "camera" && self.vertex_lit_draws.contains(&di) => from.max(t0),
                Some(&f) => f,
                None => from.max(t0),
            };
            let e = by_key.entry(k).or_insert(f32::INFINITY);
            *e = e.min(t);
        }
        for (k, t) in self.sky_first_uses(t0) {
            let e = by_key.entry(k).or_insert(f32::INFINITY);
            *e = e.min(t);
        }
        keys.iter()
            .map(|k| by_key.get(k).copied().unwrap_or(f32::INFINITY))
            .collect()
    }

    /// Unity flips a mirrored object's front face.
    pub(in crate::vivify) fn update_mirrors(&mut self) {
        for di in 0..self.draws.len() {
            let d = &self.draws[di];
            if !self.active.get(d.instance).copied().unwrap_or(false) {
                continue;
            }
            let inst = &self.instances[d.instance];
            let m = match (d.particle, d.skin) {
                (Some(_), _) => false,
                (None, Some(s)) => inst
                    .world
                    .get(self.skinned[s].root.unwrap_or(d.node))
                    .is_some_and(|w| w.determinant() < 0.0),
                (None, None) => inst
                    .world
                    .get(d.node)
                    .is_some_and(|w| w.determinant() < 0.0),
            };
            if m != d.mirror {
                self.draws[di].mirror = m;
                self.draws[di].pipe = None;
            }
        }
    }

    pub(in crate::vivify) fn keys_shown_at(&mut self, t: f32) -> Vec<PipeKey> {
        let n_events = self.show.prefabs.len();
        let mut active = vec![false; self.instances.len()];
        for i in self.show.active_prefabs(t) {
            if let Some(a) = active.get_mut(i) {
                *a = true;
            }
        }
        for (ii, f) in self.pooled_from().iter().enumerate().skip(n_events) {
            active[ii] = f.is_some_and(|f| f <= t);
        }
        self.active = active;
        self.animate(t);
        self.vertex_lights = self.vertex_lights_at(t);
        self.update_game_globals(t);
        self.update_switches(t);
        self.update_mirrors();
        let shown: Vec<bool> = (0..self.draws.len())
            .map(|di| self.draw_shows(di, &[], false))
            .collect();
        let mut keys: Vec<PipeKey> = self
            .draws
            .iter()
            .zip(&shown)
            .filter(|(_, &s)| s)
            .map(|(d, _)| d.pipe_key(self.samples))
            .collect();
        for (k, di, from, kind) in self.extra_key_draws() {
            if from <= t
                && (di == usize::MAX
                    || shown.get(di).copied().unwrap_or(false)
                    || (kind == "camera" && self.vertex_lit_draws.contains(&di)))
            {
                keys.push(k);
            }
        }
        keys.extend(self.sky_keys_at(t));
        for order in [BlitOrder::BeforeMainEffect, BlitOrder::AfterMainEffect] {
            for b in self.show.active_blits(t, 1.0 / 60.0, order) {
                let Some(m) = b
                    .asset
                    .as_ref()
                    .and_then(|a| self.pack.tables.material_names.get(a))
                else {
                    continue;
                };
                for &bd in self
                    .blit_of_material
                    .get(m)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[])
                {
                    for f in b
                        .destinations
                        .iter()
                        .filter_map(|d| self.show.screen_textures.iter().find(|s| &s.id == d))
                        .map(|s| screen_texture_format(s, self.out_format))
                        .chain(std::iter::once(self.out_format))
                    {
                        let k = self.blit_draws[bd].key(f);
                        if !keys.contains(&k) {
                            keys.push(k);
                        }
                    }
                }
            }
        }
        self.active.clear();
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        keys
    }

    pub(in crate::vivify) fn extra_key_draws(&self) -> Vec<(PipeKey, usize, f32, &'static str)> {
        let spawn = |ii: usize| self.show.prefabs.get(ii).map_or(0.0, |p| p.time);
        let mut out = Vec::new();
        let candidates: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                !d.caster
                    && !d.screen
                    && !self.add_draws.contains(&di)
                    && !self.vertex_lit_draws.contains(&di)
                    && !self.is_sky_instance(d.instance)
                    && !self.reads_depth_texture(d.program)
            })
            .collect();
        let vlit_candidates: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                self.vertex_lit_draws.contains(&di)
                    || (candidates.contains(&di) && self.always_pass(di))
            })
            .collect();
        let mut seen_targets: std::collections::HashSet<(TargetKind, u32, u64, bool, usize)> =
            std::collections::HashSet::new();
        for &(ii, ni) in &self.cameras {
            let Some(cam) = self.instances[ii].nodes[ni]
                .camera
                .as_ref()
                .filter(|c| c.enabled)
            else {
                continue;
            };
            let Some(ti) = cam.target else { continue };
            let Some(rt) = self
                .textures
                .get(ti)
                .and_then(|g| g.as_ref())
                .and_then(|g| g.target.as_ref())
            else {
                continue;
            };
            let depth_only = self.pack.tables.textures[ti]
                .render_target
                .as_ref()
                .is_some_and(|r| r.color_format == 0 && r.depth_bits > 0);
            let game = self.camera_takes_game(ii, ni);
            let (target, samples) = match (&rt.depth, depth_only) {
                _ if game => (TargetKind::Main, self.samples),
                (Some(d), true) => (TargetKind::CameraDepth(d.format()), 1),
                _ => (
                    TargetKind::Camera(rt.color.format(), rt.depth.as_ref().map(|d| d.format())),
                    1,
                ),
            };
            let vertex_lit = cam.rendering_path == 0;
            if !seen_targets.insert((
                target,
                cam.culling_mask,
                spawn(ii).to_bits() as u64,
                vertex_lit,
                ti,
            )) {
                continue;
            }
            for &di in if vertex_lit {
                &vlit_candidates
            } else {
                &candidates
            } {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                if (cam.culling_mask >> layer) & 1 != 0
                    && (depth_only || !self.draw_reads_texture(di, ti))
                {
                    out.push((
                        PipeKey {
                            program: d.program,
                            state: d.key_state(),
                            target,
                            samples,
                        },
                        di,
                        spawn(ii),
                        "camera",
                    ));
                }
            }
        }
        for g in self.probes.iter().filter(|g| g.cube.is_some()) {
            let Some(p) = self.instances[g.instance].nodes[g.node]
                .probe
                .as_ref()
                .filter(|p| p.enabled && p.mode == 1)
            else {
                continue;
            };
            let target = TargetKind::Probe(g.format);
            for &di in &candidates {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                if (p.culling_mask >> layer) & 1 != 0 {
                    out.push((
                        PipeKey {
                            program: d.program,
                            state: d.key_state(),
                            target,
                            samples: 1,
                        },
                        di,
                        spawn(g.instance),
                        "probe",
                    ));
                }
            }
            if p.clear == 1 {
                for (_, _, draws) in &self.skies {
                    for &di in draws {
                        let d = &self.draws[di];
                        out.push((
                            PipeKey {
                                program: d.program,
                                state: d.key_state(),
                                target,
                                samples: 1,
                            },
                            usize::MAX,
                            spawn(g.instance),
                            "probe",
                        ));
                    }
                }
            }
        }
        if self.shadows_used || self.local_shadows.used {
            for di in 0..self.draws.len() {
                if self.casts_shadows(di) {
                    out.push((
                        self.shadow_key(di),
                        di,
                        spawn(self.draws[di].instance),
                        "shadow",
                    ));
                }
            }
        }
        out
    }
}
