use super::*;

#[derive(Default)]
pub(super) struct DirtySet {
    pub(super) flags: Vec<bool>,
    pub(super) list: Vec<u32>,
}

impl DirtySet {
    pub(super) const GAP: u32 = 8;

    pub(super) fn new(n: usize) -> DirtySet {
        DirtySet {
            flags: vec![false; n],
            list: Vec::new(),
        }
    }

    pub(super) fn mark(&mut self, i: u32) {
        if let Some(f) = self.flags.get_mut(i as usize) {
            if !*f {
                *f = true;
                self.list.push(i);
            }
        }
    }

    pub(super) fn clear(&mut self) {
        for &i in &self.list {
            self.flags[i as usize] = false;
        }
        self.list.clear();
    }

    pub(super) fn upload<T: Pod>(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        data: &[T],
    ) {
        self.list.sort_unstable();
        let size = std::mem::size_of::<T>();
        let mut k = 0;
        while k < self.list.len() {
            let start = self.list[k];
            let mut end = start + 1;
            k += 1;
            while k < self.list.len() && self.list[k] <= end + Self::GAP {
                end = self.list[k] + 1;
                k += 1;
            }
            queue.write_buffer(
                buffer,
                (start as usize * size) as u64,
                bytemuck::cast_slice(&data[start as usize..end as usize]),
            );
        }
        self.clear();
    }
}

impl EnvScene {
    /// Only the subtrees under a changed transform or toggle and the changed units' slots are
    /// recomputed, and only changed runs uploaded.
    pub fn apply(
        &mut self,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
        f: &bsr_game::LightFrame,
    ) {
        let mut ranges = std::mem::take(&mut self.ranges);
        ranges.clear();
        // FireEffect.SetRenderersEnabled: on while the effect runs
        let fire_state: Vec<(i32, f32, f32, bool)> =
            self.fires.iter().map(|fx| fx.state(f.song_time)).collect();
        for (fx, st) in self.fires.iter().zip(&fire_state) {
            if fx.last.is_some_and(|l| l.3 == st.3) {
                continue;
            }
            for &(k, p) in &fx.toggled {
                let inst = &mut self.instances[k as usize];
                if inst.renderer_on[p as usize] != st.3 {
                    inst.renderer_on[p as usize] = st.3;
                    ranges.push((k, p, p + 1));
                }
            }
        }
        for (i, t) in f.transforms.iter().enumerate() {
            if let Some(Some((k, p))) = self.binding.transforms.get(i) {
                let m = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
                let inst = &mut self.instances[*k as usize];
                if inst.local[*p as usize] != m {
                    inst.local[*p as usize] = m;
                    ranges.push((*k, *p, inst.end[*p as usize]));
                }
            }
        }
        for (i, &on) in f.active.iter().enumerate() {
            if let Some(Some((k, p, game_object))) = self.binding.toggles.get(i) {
                let inst = &mut self.instances[*k as usize];
                let state = if *game_object {
                    &mut inst.go_active[*p as usize]
                } else {
                    &mut inst.renderer_on[*p as usize]
                };
                if *state != on {
                    *state = on;
                    ranges.push((
                        *k,
                        *p,
                        if *game_object {
                            inst.end[*p as usize]
                        } else {
                            *p + 1
                        },
                    ));
                }
            }
        }
        // the legacy Animations sample after Update: they overwrite this frame's transforms
        self.apply_legacy_animations(f.song_time, &mut ranges);
        // subtrees nest or are disjoint: a range starting inside the previous one is covered; a
        // clone follows its manager node when a range of its parent instance covers it
        ranges.sort_unstable();
        let mut done: Vec<(u32, u32, u32)> = Vec::new();
        let mut i = 0;
        while i < ranges.len() {
            let (k, s, e) = ranges[i];
            i += 1;
            if done.last().is_some_and(|&(dk, _, de)| dk == k && s < de) {
                continue;
            }
            self.refresh_range(k as usize, s as usize, e as usize);
            done.push((k, s, e));
            if i == ranges.len() || ranges[i].0 != k {
                // instance k is done: queue the clones under a refreshed node of it (later
                // instances sort after this point)
                let from = done.iter().rposition(|d| d.0 != k).map_or(0, |x| x + 1);
                let pushed = ranges.len();
                for j in 0..self.instances[k as usize].child_instances.len() {
                    let c = self.instances[k as usize].child_instances[j];
                    let inst = &self.instances[c as usize];
                    if inst.parent_at.is_some_and(|(_, sp)| {
                        done[from..].iter().any(|&(_, ds, de)| sp >= ds && sp < de)
                    }) {
                        ranges.push((c, 0, inst.order.len() as u32));
                    }
                }
                if ranges.len() > pushed {
                    ranges[i..].sort_unstable();
                }
            }
        }
        self.ranges = ranges;
        if !self.target_points.is_empty() {
            self.update_target_points();
        }
        self.apply_collisions(f);
        // a slot's property block recomputes (from its base state, its units in order) when one of
        // its units changed
        let mut recompute = std::mem::take(&mut self.recompute);
        recompute.clear();
        for (u, (slots, code)) in self.binding.units.iter().enumerate() {
            let Some(&uf) = f.units.get(u) else { continue };
            let uf = match self.unit_override.get(u).copied().flatten() {
                Some((color, visible)) => bsr_game::lights::UnitFrame { color, visible },
                None => uf,
            };
            if *code == 0.0
                || (self.unit_prev[u].0 == uf.color && self.unit_prev[u].1 == uf.visible)
            {
                continue;
            }
            self.unit_prev[u] = (uf.color, uf.visible);
            self.unit_lin[u] = if *code == PROP_SPRITE_COLOR {
                // SpriteRenderer.color: an 8-bit vertex color, built in the active (linear) color
                // space
                let c01 = |x: f32| x.clamp(0.0, 1.0);
                [
                    srgb_to_linear(c01(uf.color[0])),
                    srgb_to_linear(c01(uf.color[1])),
                    srgb_to_linear(c01(uf.color[2])),
                    c01(uf.color[3]),
                ]
            } else {
                linear4(uf.color)
            };
            for &s in slots {
                if !std::mem::replace(&mut self.slot_flag[s as usize], true) {
                    recompute.push(s);
                }
            }
        }
        // FireEffect: the flipbook's _StartTime and alpha, the bloom quad's alpha ·
        // _bloomIntensityMultiplier, the fixture's _pointLightColor · bloom alpha. A first
        // evaluation with the fire out keeps what SetInitialValues wrote.
        for (fx, &(seg, flip, bloom, active)) in self.fires.iter_mut().zip(&fire_state) {
            let last = fx.last.replace((seg, flip, bloom, active));
            if last.map(|l| l.0) != Some(seg) && seg >= 0 {
                let start = fx.segments[seg as usize].0;
                for &s in &fx.flip_slots {
                    let d = &mut self.draw_data[s as usize];
                    d.fx2[3] = start;
                    d.extra[3] = ((d.extra[3] as u32) | FX_START_TIME) as f32;
                    self.dirty.mark(s);
                }
            }
            let set = |slots: &[u32],
                       code: f32,
                       c: [f32; 4],
                       base: &mut Vec<([f32; 4], [f32; 4], f32, f32)>,
                       flags: &mut Vec<bool>,
                       list: &mut Vec<u32>| {
                for &s in slots {
                    let b = &mut base[s as usize];
                    if b.2 == 0.0 || b.2 == code {
                        b.0 = c;
                        b.2 = code;
                    } else {
                        b.1 = c;
                        b.3 = code;
                    }
                    if !std::mem::replace(&mut flags[s as usize], true) {
                        list.push(s);
                    }
                }
            };
            if last.map(|l| l.1) != Some(flip) {
                set(
                    &fx.flip_slots,
                    PROP_COLOR,
                    [1.0, 1.0, 1.0, flip],
                    &mut self.base_props,
                    &mut self.slot_flag,
                    &mut recompute,
                );
            }
            if last.map(|l| l.2) != Some(bloom) && !(last.is_none() && bloom == 0.0) {
                set(
                    &fx.bloom_slots,
                    PROP_COLOR,
                    [1.0, 1.0, 1.0, bloom * fx.bloom_mul],
                    &mut self.base_props,
                    &mut self.slot_flag,
                    &mut recompute,
                );
                let code = if fx.use_emission {
                    PROP_EMISSION_TEX_COLOR
                } else {
                    PROP_PPL_COLOR
                };
                set(
                    &fx.fixture_slots,
                    code,
                    linear4(fx.point_light.map(|c| c * bloom)),
                    &mut self.base_props,
                    &mut self.slot_flag,
                    &mut recompute,
                );
            }
        }
        // SongTimeSyncedVideoPlayer.ColorWasSet keeps only the alpha (white until the id has a
        // value)
        if let Some(v) = self.video.as_mut() {
            let a = usize::try_from(v.light_id)
                .ok()
                .filter(|&i| f.id_set.get(i) == Some(&true))
                .map_or(1.0, |i| f.id_colors[i][3]);
            if a.to_bits() != v.alpha.to_bits() {
                v.alpha = a;
                for &s in &v.slots {
                    let b = &mut self.base_props[s as usize];
                    b.0 = [1.0, 1.0, 1.0, a];
                    b.2 = PROP_COLOR;
                    if !std::mem::replace(&mut self.slot_flag[s as usize], true) {
                        recompute.push(s);
                    }
                }
            }
        }
        for &s in &recompute {
            self.slot_flag[s as usize] = false;
            let b = self.base_props[s as usize];
            let mut n = (b.0, b.1, b.2, b.3, false);
            let (lo, hi) = (
                self.slot_unit_off[s as usize] as usize,
                self.slot_unit_off[s as usize + 1] as usize,
            );
            for &u in &self.slot_unit_list[lo..hi] {
                let code = self.binding.units[u as usize].1;
                let c = self.unit_lin[u as usize];
                if n.2 == 0.0 || n.2 == code {
                    n.0 = c;
                    n.2 = code;
                } else {
                    n.1 = c;
                    n.3 = code;
                }
                if !self.unit_prev[u as usize].1 {
                    n.4 = true;
                }
            }
            let (k, p) = self.slot_pos[s as usize];
            let inst = &self.instances[k as usize];
            let drawn = if inst.visible[p as usize] && inst.renderer_on[p as usize] && !n.4 {
                1.0
            } else {
                0.0
            };
            self.slot_hidden[s as usize] = n.4;
            let d = &mut self.draw_data[s as usize];
            if d.color != n.0
                || d.color2 != n.1
                || d.extra[1] != n.2
                || d.extra[2] != n.3
                || d.extra[0] != drawn
            {
                d.color = n.0;
                d.color2 = n.1;
                d.extra[1] = n.2;
                d.extra[2] = n.3;
                d.extra[0] = drawn;
                self.dirty.mark(s);
            }
        }
        self.recompute = recompute;
        // LightManager slots: position and -forward from the light's node now, color and radius
        // from the show
        let lights_hidden = self.part_is_hidden("lighting");
        for (k, slot) in f.dir_lights.iter().enumerate() {
            self.dir_used[k] = slot.light >= 0;
            let placed = (slot.light >= 0 && !lights_hidden)
                .then(|| {
                    self.binding
                        .dir_lights
                        .get(slot.light as usize)
                        .copied()
                        .flatten()
                })
                .flatten()
                .map(|(inst, p)| self.instances[inst as usize].world[p as usize]);
            match placed {
                Some(w) => {
                    let fwd = w.transform_vector3(Vec3::Z).normalize();
                    let pos = w.transform_point3(Vec3::ZERO);
                    self.scene.dir_direction[k] = [-fwd.x, -fwd.y, -fwd.z, 0.0];
                    self.scene.dir_color[k] = [slot.color[0], slot.color[1], slot.color[2], 1.0];
                    self.scene.dir_pos_radius[k] = [pos.x, pos.y, pos.z, slot.radius];
                }
                None => {
                    self.scene.dir_color[k] = [0.0; 4];
                    self.scene.dir_pos_radius[k][3] = 100.0;
                }
            }
        }
        // ParticleSystemLightWithId[s].ColorWasSet: main.startColor AND every live particle's
        // startColor
        if let Some(p) = &mut self.particles {
            for &(u, node) in &self.binding.particles {
                if let Some(uf) = f.units.get(u as usize) {
                    if p.unit_colors.get(&(u as usize)) != Some(&uf.color) {
                        p.unit_colors.insert(u as usize, uf.color);
                        p.scene.set_start_color(node, uf.color);
                    }
                }
            }
        }
        // ColorArrayLightWithIds: color.linear, SetVectorArray at ProcessNewColorData
        for &(u, e) in &self.binding.color_arrays {
            if let Some(uf) = f.units.get(u as usize) {
                self.scene.color_arrays[e as usize] = uf.color;
            }
        }
        self.scene.probe_bake = f.probe_bake_ids;
        self.scene.lightmap_bake = f.lightmap_bake_ids;
        // TextureProcessor3D.LateUpdate (WriteTextures)
        if let Some((base, r, c, d)) = self.lookup {
            let n = ((r * c * d) as usize).min(f.motion_lookup.len());
            self.scene.color_arrays[base as usize..base as usize + n]
                .copy_from_slice(&f.motion_lookup[..n]);
        }
        for (i, bind) in self.binding.fx.iter().enumerate() {
            // VertexDisplacementFloatFxGroupEffectTarget.SetValue:
            // SetVector(_DisplacementAxisMultiplier, (v.xyz, 1))
            if let (Some(FxBind::Vector { slots, bit }), Some(v)) = (bind, f.fx.get(i)) {
                let v4 = [v[0], v[1], v[2], 1.0];
                for &s in slots {
                    let d = &mut self.draw_data[s as usize];
                    if d.vec != v4 || (d.extra[3] as u32) & bit == 0 {
                        d.vec = v4;
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                continue;
            }
            if let (Some(FxBind::MatVec4 { slots, padding }), Some(v)) = (bind, f.fx.get(i)) {
                let (bit, v) = (
                    if *padding {
                        FX_CUSTOM_PADDING
                    } else {
                        FX_MAIN_ST
                    },
                    *v,
                );
                for &s in slots {
                    let d = &mut self.draw_data[s as usize];
                    let cur = if *padding {
                        [d.fx2[0], d.fx2[1], 0.0, 0.0]
                    } else {
                        d.vec
                    };
                    let want = if *padding { [v[0], v[1], 0.0, 0.0] } else { v };
                    if cur != want || (d.extra[3] as u32) & bit == 0 {
                        if *padding {
                            d.fx2[0] = v[0];
                            d.fx2[1] = v[1];
                        } else {
                            d.vec = v;
                        }
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                continue;
            }
            let (Some(bind), Some(v)) = (bind, f.fx.get(i).map(|v| v[0])) else {
                continue;
            };
            if self.fx_prev[i].to_bits() == v.to_bits() {
                continue;
            }
            self.fx_prev[i] = v;
            match bind {
                FxBind::Float {
                    slots,
                    component,
                    bit,
                } => {
                    for &s in slots {
                        let d = &mut self.draw_data[s as usize];
                        if *component < 4 {
                            d.fx[*component] = v;
                        } else {
                            d.fx2[*component - 4] = v;
                        }
                        d.extra[3] = ((d.extra[3] as u32) | bit) as f32;
                        self.dirty.mark(s);
                    }
                }
                FxBind::WidthEnd { tubes } => {
                    for &t in tubes {
                        self.tube_end_width[t as usize] = v;
                    }
                }
                FxBind::SpecMul { rows } => {
                    for &r in rows {
                        self.spec_rows[r as usize].multiplier = v;
                    }
                }
                FxBind::SdfRadius { point } => self.sdf_radius[*point as usize] = v,
                FxBind::MatSwitch { draws } => {
                    // _materialIndex = RoundToInt(|v|), clamped to the array at LateUpdate
                    let index =
                        bsr_game::lights::motion_presets::round_to_int(v.abs()).max(0) as usize;
                    for (li, k, groups) in draws {
                        let Some(&g) = groups.get(index.min(groups.len().saturating_sub(1))) else {
                            continue;
                        };
                        let list = match li {
                            0 => &mut self.main,
                            1 => &mut self.mirror,
                            _ => &mut self.soft_depth,
                        };
                        if list[*k as usize].material != g {
                            list[*k as usize].material = g;
                            self.bundles_dirty = true;
                        }
                    }
                }
                FxBind::Vector { .. } | FxBind::MatVec4 { .. } => {}
            }
        }
        // SDFArrayManager.Update (after this frame's FloatFx values)
        for &(p, slot) in &self.sdf_nodes {
            let w = self.instances[0].world[p as usize].w_axis;
            self.scene.sdf_points[slot as usize] = [w.x, w.y, w.z, self.sdf_radius[slot as usize]];
        }
        // TextureIntSwitchEventEffect.SetTextureByIndex (-1: the material's texture)
        for (k, (main, mirror, cur)) in self.tex_switch_draws.iter_mut().enumerate() {
            let idx = f.tex_index.get(k).copied().unwrap_or(-1);
            if idx == *cur {
                continue;
            }
            *cur = idx;
            for (list, draws) in [(&mut self.main, &*main), (&mut self.mirror, &*mirror)] {
                for (i, groups, own) in draws {
                    let g = usize::try_from(idx)
                        .ok()
                        .and_then(|x| groups.get(x).copied().flatten())
                        .unwrap_or(*own);
                    if list[*i as usize].material != g {
                        list[*i as usize].material = g;
                        self.bundles_dirty = true;
                    }
                }
            }
        }
        // the spectrogram rows (Update): multiplier · curve(ProcessedSamples[band]), or the raw
        // sample
        for r in &mut self.spec_rows {
            let x = self.spectrum[r.band];
            let v = match &r.curve {
                Some(c) => r.multiplier * eval_unity_curve(c, x),
                None => x,
            };
            if r.last.to_bits() == v.to_bits() {
                continue;
            }
            r.last = v;
            for &s in &r.slots {
                let d = &mut self.draw_data[s as usize];
                d.fx2[r.component] = v;
                d.extra[3] = ((d.extra[3] as u32) | r.bit) as f32;
                self.dirty.mark(s);
            }
        }
        for (ti, t) in self.tubes.iter().enumerate() {
            let inst = &self.instances[t.instance as usize];
            let w = inst.world[t.pos as usize];
            let def = &self.tube_defs[t.def as usize];
            let color = f.units.get(t.unit as usize).map_or(def.color, |u| u.color);
            let mut parts = 0;
            // _disableRenderersOnZeroAlpha: box, sprite and line off while a <= 0.01
            if inst.visible[t.pos as usize]
                && def.enabled
                && !(def.disable_on_zero_alpha && color[3] <= 0.01)
            {
                parts = PART_LINE;
                // the box / sprite renderers draw while their own GameObjects are active
                if t.box_pos.is_none_or(|p| inst.visible[p as usize]) {
                    parts |= PART_BODY;
                }
                if t.sprite_pos.is_none_or(|p| inst.visible[p as usize]) {
                    parts |= PART_SPRITE;
                }
            }
            let (l, lf, wm) = def.multipliers(color[3], w.w_axis.z);
            // Chroma's TubeBloomLightCustomizer / AnimateComponent multipliers
            let mut ovr = match f.tube_multipliers.binary_search_by_key(&t.unit, |x| x.0) {
                Ok(i) => self.tube_statics[ti].ovr_with(
                    self.tube_fake[ti],
                    f.tube_multipliers[i].1.unwrap_or(f32::NAN),
                    f.tube_multipliers[i].2.unwrap_or(f32::NAN),
                ),
                Err(_) => self.tube_statics[ti].default_ovr(),
            };
            ovr[3] = self.tube_end_width.get(ti).copied().unwrap_or(-1.0);
            let td = TubeDyn {
                world: w.to_cols_array_2d(),
                color,
                dyn_: [l, lf, wm, parts as f32],
                ovr,
                coll: self.tube_coll.get(ti).copied().unwrap_or([0.0; 4]),
            };
            if bytemuck::bytes_of(&self.tube_dyn[ti]) != bytemuck::bytes_of(&td) {
                self.tube_dyn[ti] = td;
                self.tube_dirty.mark(ti as u32);
            }
        }
        self.apply_geometry(queue, rig, f);
        self.sync_inst_twins();
        self.update_mirrored_culling();
        if std::mem::take(&mut self.full_upload) {
            queue.write_buffer(&self.draw_buffer, 0, bytemuck::cast_slice(&self.draw_data));
            queue.write_buffer(
                &self.tube_dyn_buffer,
                0,
                bytemuck::cast_slice(&self.tube_dyn),
            );
            self.dirty.clear();
            self.tube_dirty.clear();
        } else {
            self.dirty.upload(queue, &self.draw_buffer, &self.draw_data);
            self.tube_dirty
                .upload(queue, &self.tube_dyn_buffer, &self.tube_dyn);
        }
    }
}
