use super::*;

/// The BeatEffect prefabs' TubeBloomPrePassLight as its line sees it; `fog_mul`:
/// _bloomFogIntensityMultiplier.
pub(super) fn beat_effect_static(fog_mul: f32) -> TubeStatic {
    use bsr_game::objects::beat_effects::{LIGHT_CENTER, LIGHT_LENGTH, LIGHT_WIDTH};
    let id = Mat4::IDENTITY.to_cols_array_2d();
    TubeStatic {
        box_local: id,
        sprite_local: id,
        geom: [LIGHT_LENGTH, LIGHT_CENTER, LIGHT_WIDTH, LIGHT_LENGTH],
        line_a: [1.0; 4],
        line_b: [fog_mul, 1.0, 0.0, 0.0],
        box_a: [1.0; 4],
        box_b: [1.0, 0.0, 0.0, 0.0],
        spr_a: [1.0; 4],
        spr_b: [1.0, 0.0, 0.1, 0.25],
        spr_c: [LIGHT_LENGTH, LIGHT_CENTER, 1.0, 1.0],
    }
}

impl EnvScene {
    /// Their order in the tube buffers = the pre-pass line order.
    pub(super) fn bind_tubes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
        main: &mut Vec<Draw>,
        mirror: &mut Vec<Draw>,
        statics: &mut Vec<TubeStatic>,
    ) {
        use bsr_game::lights::UnitKind;
        let mut found: Vec<TubeInst> = Vec::new();
        for (u, unit) in rig.units.iter().enumerate() {
            if !matches!(unit.kind, UnitKind::Tube | UnitKind::StaticTube) {
                continue;
            }
            let Some(inst) = self.instances.get(unit.target.instance as usize) else {
                continue;
            };
            let Some(&pos) = inst.pos.get(&unit.target.node) else {
                continue;
            };
            let Some(defs) = self.tube_defs_of.get(&unit.target.node) else {
                continue;
            };
            let def = defs
                .iter()
                .copied()
                .find(|&d| self.tube_defs[d as usize].reg == unit.reg)
                .unwrap_or(defs[0]);
            found.push(TubeInst {
                def,
                unit: u as u32,
                instance: unit.target.instance,
                pos,
                box_pos: None,
                sprite_pos: None,
            });
        }
        // the Add lines' order: registered scene tubes by descending tubeRef, the menu slots, then
        // the ring clones in descending ring id, ring by ring, hierarchy order inside a clone
        let registered = |s: &EnvScene, t: &TubeInst| -> bool {
            let def = &s.tube_defs[t.def as usize];
            if !def.enabled {
                return false;
            }
            let inst = &s.instances[t.instance as usize];
            // activeInHierarchy at load (the clone root's prefab-source tag excluded)
            let mut nd = Some(inst.order[t.pos as usize]);
            while let Some(i) = nd {
                let info = &s.nodes[i as usize];
                if info.inactive {
                    return false;
                }
                if t.instance != 0 && inst.order[0] == i {
                    break;
                }
                nd = info.parent;
            }
            true
        };
        let mut scene: Vec<(u32, i64)> = Vec::new();
        let mut rings: Vec<u32> = Vec::new();
        let mut managers: Vec<&bsr_game::lights::RingManagerInfo> =
            rig.ring_managers.iter().collect();
        managers.sort_by(|a, b| b.id.cmp(&a.id));
        for (i, t) in found.iter().enumerate() {
            if t.instance == 0 && !self.tube_defs[t.def as usize].max_line && registered(self, t) {
                scene.push((i as u32, self.tube_defs[t.def as usize].tube_ref));
            }
        }
        for m in &managers {
            for &ri in &m.instances {
                let mut in_clone: Vec<(u32, u32)> = found
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        t.instance == ri
                            && !self.tube_defs[t.def as usize].max_line
                            && registered(self, t)
                    })
                    .map(|(i, t)| (i as u32, t.pos))
                    .collect();
                in_clone.sort_by_key(|x| x.1);
                rings.extend(in_clone.into_iter().map(|x| x.0));
            }
        }
        let mut order = tubes::prepass_add_order(&scene, &rings);
        for (i, t) in found.iter().enumerate() {
            if !self.tube_defs[t.def as usize].max_line && !order.contains(&(i as u32)) {
                order.push(i as u32);
            }
        }
        let add_count = order.len() as u32;
        for (i, t) in found.iter().enumerate() {
            if self.tube_defs[t.def as usize].max_line {
                order.push(i as u32);
            }
        }
        let mut slots: Vec<Option<TubeInst>> = found.into_iter().map(Some).collect();
        let mut tubes: Vec<TubeInst> = order
            .iter()
            .map(|&i| slots[i as usize].take().unwrap())
            .collect();

        let mut parts = 0;
        let mut part_pos: Vec<(Option<u32>, Option<u32>)> = Vec::with_capacity(tubes.len());
        for (ti, t) in tubes.iter().enumerate() {
            part_pos.push((None, None));
            let mut def = self.tube_defs[t.def as usize].clone();
            // TubeBloomPrePassLight.Refresh: the 3-slice sprite draws when
            // !_mainEffectPostProcessEnabled || _forceUseBakedGlow
            if !self.post_process && def.sprite.is_none() {
                def.sprite = def.baked_sprite.clone();
            }
            let inst = &self.instances[t.instance as usize];
            let tube_node = inst.order[t.pos as usize];
            let tube_world = inst.world[t.pos as usize];
            let find = |s: &EnvScene, path: &Option<String>| -> Option<(u32, bool, Mat4)> {
                let path = path.as_ref()?;
                let mut n = tube_node;
                let mut inactive = false;
                let mut rel = Mat4::IDENTITY;
                for part in path.split('/') {
                    n = *s.nodes[n as usize]
                        .children
                        .iter()
                        .find(|&&c| s.nodes[c as usize].name == part)?;
                    inactive |= s.nodes[n as usize].inactive;
                    rel *= s.nodes[n as usize].rest;
                }
                Some((n, inactive, rel))
            };
            let tube_layer = self.nodes[tube_node as usize].layer;
            let mut box_rotation = Quat::IDENTITY;
            let mut sprite_local = Mat4::IDENTITY;
            let mut bloom_mul = 1.0;
            if let Some(bx) = &def.box_part {
                let box_node = find(self, &bx.node);
                part_pos[ti].0 = box_node
                    .and_then(|b| self.instances[t.instance as usize].pos.get(&b.0).copied());
                let shown = !box_node.is_some_and(|b| b.1);
                if let (true, Some(mi)) = (shown, self.material_by_name.get(&bx.material).copied())
                {
                    if let Some(res) = &self.materials[mi as usize] {
                        if res.family == Family::Neon {
                            let (fam, defines, state, queue, group) = (
                                res.family,
                                res.fm.defines.clone(),
                                res.fm.state,
                                res.queue,
                                res.group,
                            );
                            if let Some((n, _, _)) = box_node {
                                box_rotation =
                                    Quat::from_mat4(&self.nodes[n as usize].rest).normalize();
                            }
                            // the controller node's own mesh, else the game's ParametricBox
                            let geom: Vec<(u32, u32, i32)> =
                                match box_node.and_then(|b| self.nodes[b.0 as usize].mesh) {
                                    Some(mesh) => self.prims[mesh as usize]
                                        .iter()
                                        .map(|p| (p.1, p.2, p.3))
                                        .collect(),
                                    None => vec![(self.box_mesh.1, 36, self.box_mesh.0)],
                                };
                            let layer =
                                box_node.map_or(tube_layer, |b| self.nodes[b.0 as usize].layer);
                            for (first_index, index_count, base_vertex) in geom {
                                let d = |pipeline| Draw {
                                    pipeline,
                                    material: group,
                                    queue,
                                    first_index,
                                    index_count,
                                    base_vertex,
                                    instance: ti as u32,
                                    count: 1,
                                    center: tube_world.transform_point3(Vec3::ZERO),
                                    rank: (0, 0),
                                    indirect: None,
                                    layer: layer.min(31) as u8,
                                };
                                main.push(d(self.pipeline_id(
                                    fam,
                                    &defines,
                                    state,
                                    PassKind::Main,
                                )));
                                if self.mirror_quality.reflects(layer) {
                                    mirror.push(d(self.pipeline_id(
                                        fam,
                                        &defines,
                                        state,
                                        PassKind::Mirror,
                                    )));
                                }
                                parts += 1;
                            }
                        }
                    }
                }
            }
            if let Some(sp) = &def.sprite {
                let glow_node = find(self, &sp.node);
                part_pos[ti].1 = glow_node
                    .and_then(|g| self.instances[t.instance as usize].pos.get(&g.0).copied());
                let shown = !glow_node.is_some_and(|g| g.1);
                if let Some((_, _, rel)) = glow_node {
                    sprite_local = rel;
                }
                if let (true, Some(mi)) = (shown, self.material_by_name.get(&sp.material).copied())
                {
                    if let Some(res) = &self.materials[mi as usize] {
                        if res.family == Family::Sprite3 {
                            let (fam, defines, state, render_queue) =
                                (res.family, res.fm.defines.clone(), res.fm.state, res.queue);
                            let params = res.fm.params.clone();
                            bloom_mul = self.material_param(mi, "_BloomMultiplier", 1.0);
                            let glow = sp
                                .glow_tex
                                .as_ref()
                                .and_then(|f| self.tex_by_file.get(f).copied());
                            let group = match self.sprite_groups.get(&(mi, glow)) {
                                Some(&g) => g,
                                None => {
                                    let g = self.make_group_raw(
                                        device,
                                        queue,
                                        &sp.material,
                                        &params,
                                        glow,
                                    );
                                    self.sprite_groups.insert((mi, glow), g);
                                    g
                                }
                            };
                            let layer =
                                glow_node.map_or(tube_layer, |g| self.nodes[g.0 as usize].layer);
                            let (sprite_base, sprite_first) = self.sprite_mesh;
                            let d = |pipeline| Draw {
                                pipeline,
                                material: group,
                                queue: render_queue,
                                first_index: sprite_first,
                                index_count: 18,
                                base_vertex: sprite_base,
                                instance: ti as u32,
                                count: 1,
                                center: tube_world.transform_point3(Vec3::ZERO),
                                rank: (0, 0),
                                indirect: None,
                                layer: layer.min(31) as u8,
                            };
                            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                            if self.mirror_quality.reflects(layer) {
                                mirror.push(d(self.pipeline_id(
                                    fam,
                                    &defines,
                                    state,
                                    PassKind::Mirror,
                                )));
                            }
                            parts += 1;
                        }
                    }
                }
            }
            statics.push(def.gpu_static(box_rotation, sprite_local, bloom_mul));
            self.tube_fake
                .push(def.sprite.as_ref().map_or(1.0, |s| s.fake_bloom));
        }
        for (t, (b, s)) in tubes.iter_mut().zip(part_pos) {
            t.box_pos = b;
            t.sprite_pos = s;
        }
        self.stats.tube_parts = parts;
        self.unit_tube = vec![u32::MAX; rig.units.len()];
        for (ti, t) in tubes.iter().enumerate() {
            self.unit_tube[t.unit as usize] = ti as u32;
        }
        // GeometryFactory's fresh TubeBloomPrePassLight (the type of Resources' first one: Max)
        let n_scene = tubes.len() as u32;
        let geo_static = {
            let def = TubeDef::parse(
                &serde_json::json!({"tubeLength": 1.0, "tubeCenter": 0.5, "tubeWidth": 0.5, "lightType": "max", "boxBody": true}),
            );
            def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0)
        };
        let mut next = n_scene;
        for gi in 0..self.geo.groups.len() {
            if !self.geo.groups[gi].by_tube {
                continue;
            }
            let count = self.geo.groups[gi].members.len() as u32;
            self.geo.groups[gi].slots = (next..next + count).collect();
            for (i, &m) in self.geo.groups[gi].members.clone().iter().enumerate() {
                self.geo.objects[m as usize].tube = next + i as u32;
            }
            let (shape, mi, members) = (
                self.geo.groups[gi].shape,
                self.geo.groups[gi].material,
                self.geo.groups[gi].members.clone(),
            );
            let Some(gm) = self.geo.materials[mi as usize].as_ref() else {
                continue;
            };
            let (fam, defines, state, queue, group) =
                (gm.family, gm.defines.clone(), gm.state, gm.queue, gm.group);
            let (base_vertex, first_index, index_count) = self.chroma_meshes[shape];
            let center = members
                .iter()
                .map(|&m| rig.geometry[m as usize].transform.translation)
                .sum::<Vec3>()
                / count.max(1) as f32;
            let d = |pipeline| Draw {
                pipeline,
                material: group,
                queue,
                first_index,
                index_count,
                base_vertex,
                instance: next,
                count,
                center,
                rank: (0, 0),
                indirect: None,
                layer: 14,
            };
            main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
            // GeometryFactory: layer 14
            if self.mirror_quality.reflects(14) {
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
            self.geo.draws += 1;
            next += count;
        }
        // BillieWater lights: their line only, the body is their WaterLit renderer
        for k in 0..self.geo.objects.len() {
            if self.geo.objects[k].water_light {
                self.geo.objects[k].tube = next;
                self.geo.water_tubes.push(next);
                next += 1;
            }
        }
        for _ in n_scene..next {
            statics.push(geo_static);
            self.tube_fake.push(1.0);
        }
        for o in &self.geo.objects {
            if o.unit != u32::MAX && o.tube != u32::MAX {
                self.unit_tube[o.unit as usize] = o.tube;
            }
        }
        // Max does not depend on the set order
        let n = next;
        let short = self.lighting["environmentSizeData"]["ceilingType"].as_i64() == Some(1);
        let fog_mul = if short {
            bsr_game::objects::beat_effects::SHORT_BEAT_EFFECT
        } else {
            bsr_game::objects::beat_effects::BEAT_EFFECT
        }
        .bloom_fog_intensity_multiplier;
        for _ in 0..BEAT_EFFECT_SLOTS {
            statics.push(beat_effect_static(fog_mul));
        }
        self.beat_effect_slots = (n, BEAT_EFFECT_SLOTS);
        self.beat_effects_lit = 0;
        // BeatLineManager's lines (90 / 360 levels)
        let first_line = n + BEAT_EFFECT_SLOTS;
        self.beat_line_slots = (first_line, 0);
        self.beat_lines_lit = 0;
        let line_rec = &self.lighting["spawnRotation"]["beatLines"]["tube"];
        if line_rec.is_object() {
            let def = TubeDef::parse(line_rec);
            for _ in 0..BEAT_LINE_SLOTS {
                statics.push(def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0));
            }
            self.beat_line_slots = (first_line, BEAT_LINE_SLOTS);
            let body = def
                .box_part
                .as_ref()
                .and_then(|bx| self.material_by_name.get(&bx.material).copied())
                .and_then(|mi| self.materials[mi as usize].as_ref());
            if let Some(res) = body.filter(|r| r.family == Family::Neon) {
                let (fam, defines, state, queue, group) = (
                    res.family,
                    res.fm.defines.clone(),
                    res.fm.state,
                    res.queue,
                    res.group,
                );
                let (base_vertex, first_index) = self.box_mesh;
                // the BeatLine prefab's layer is not exported: NeonLight 13, reflected by both
                // presets
                let d = |pipeline| Draw {
                    pipeline,
                    material: group,
                    queue,
                    first_index,
                    index_count: 36,
                    base_vertex,
                    instance: first_line,
                    count: BEAT_LINE_SLOTS,
                    center: Vec3::ZERO,
                    rank: (0, 0),
                    indirect: None,
                    layer: 13,
                };
                main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
        }
        let first_tile = first_line + self.beat_line_slots.1;
        let tile_def = self
            .floor_tiles
            .as_ref()
            .and_then(|r| r.bloom_node)
            .map(|b| TubeDef::parse(&self.extras[b as usize]));
        if let (Some(def), Some(rig)) = (&tile_def, &mut self.floor_tiles) {
            rig.tubes = (first_tile, FLOOR_TILE_SLOTS);
            for _ in 0..FLOOR_TILE_SLOTS {
                statics.push(def.gpu_static(Quat::IDENTITY, Mat4::IDENTITY, 1.0));
            }
        }
        if let (Some(def), Some((first, count))) =
            (&tile_def, self.floor_tiles.as_ref().map(|r| r.tubes))
        {
            let body = def
                .box_part
                .as_ref()
                .and_then(|bx| self.material_by_name.get(&bx.material).copied())
                .and_then(|mi| self.materials[mi as usize].as_ref());
            if let Some(res) = body.filter(|r| r.family == Family::Neon) {
                let (fam, defines, state, queue, group) = (
                    res.family,
                    res.fm.defines.clone(),
                    res.fm.state,
                    res.queue,
                    res.group,
                );
                let (base_vertex, first_index) = self.box_mesh;
                let layer = self
                    .floor_tiles
                    .as_ref()
                    .and_then(|r| r.bloom_node)
                    .map_or(0, |b| self.nodes[b as usize].layer.min(31) as u8);
                let d = |pipeline| Draw {
                    pipeline,
                    material: group,
                    queue,
                    first_index,
                    index_count: 36,
                    base_vertex,
                    instance: first,
                    count,
                    center: Vec3::ZERO,
                    rank: (0, 0),
                    indirect: None,
                    layer,
                };
                main.push(d(self.pipeline_id(fam, &defines, state, PassKind::Main)));
                mirror.push(d(self.pipeline_id(fam, &defines, state, PassKind::Mirror)));
            }
        }
        // Add (the scene's, then the BeatLines', registered at their spawn), then Max
        self.lines.clear();
        let none = BTreeSet::new();
        if add_count > 0 {
            let p = self.pipeline_id(
                Family::PrepassLine,
                &none,
                RenderState::additive(wgpu::BlendOperation::Add),
                PassKind::Prepass,
            );
            self.lines.push((p, 0, add_count));
        }
        if self.beat_line_slots.1 > 0 {
            let p = self.pipeline_id(
                Family::PrepassLine,
                &none,
                RenderState::additive(wgpu::BlendOperation::Add),
                PassKind::Prepass,
            );
            self.lines
                .push((p, self.beat_line_slots.0, self.beat_line_slots.1));
        }
        if let (Some(def), Some((first, count))) = (
            &tile_def,
            self.floor_tiles
                .as_ref()
                .map(|r| r.tubes)
                .filter(|t| t.1 > 0),
        ) {
            let op = if def.max_line {
                wgpu::BlendOperation::Max
            } else {
                wgpu::BlendOperation::Add
            };
            let p = self.pipeline_id(
                Family::PrepassLine,
                &none,
                RenderState::additive(op),
                PassKind::Prepass,
            );
            self.lines.push((p, first, count));
        }
        let p = self.pipeline_id(
            Family::PrepassLine,
            &none,
            RenderState::additive(wgpu::BlendOperation::Max),
            PassKind::Prepass,
        );
        self.lines
            .push((p, add_count, n - add_count + BEAT_EFFECT_SLOTS));
        self.tubes = tubes;
    }

    /// TubeBloomPrePassLight.enabledRenderers: !_disableRenderersOnZeroAlpha || _color.a > 0.01.
    pub(super) fn tube_renderers_enabled(&self, ti: u32, f: &bsr_game::LightFrame) -> bool {
        let t = &self.tubes[ti as usize];
        let def = &self.tube_defs[t.def as usize];
        !def.disable_on_zero_alpha
            || f.units
                .get(t.unit as usize)
                .is_some_and(|u| u.color[3] > 0.01)
    }

    pub fn tube_debug(&self) -> Vec<(String, Vec3, Vec3, [f32; 4], u32, [f32; 4])> {
        let mut out = Vec::new();
        for (ti, td) in self.tube_dyn.iter().enumerate() {
            let name = match self.tubes.get(ti) {
                Some(t) => self.nodes
                    [self.instances[t.instance as usize].order[t.pos as usize] as usize]
                    .name
                    .clone(),
                None => format!("#{ti}"),
            };
            let w = Mat4::from_cols_array_2d(&td.world);
            let axes = Vec3::new(
                w.x_axis.truncate().length(),
                w.y_axis.truncate().length(),
                w.z_axis.truncate().length(),
            );
            out.push((
                name,
                w.transform_point3(Vec3::ZERO),
                axes,
                td.color,
                td.dyn_[3] as u32,
                td.ovr,
            ));
        }
        out
    }
}
