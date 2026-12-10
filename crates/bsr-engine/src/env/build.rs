use super::*;

impl EnvScene {
    /// `clones`: (template root, parent node, parent instance).
    pub(super) fn build(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        clones: &[(u32, Option<u32>, u32)],
        rig: Option<&bsr_game::LightRig>,
    ) {
        let n = self.nodes.len();
        let mut instances = Vec::with_capacity(1 + clones.len());
        let roots: Vec<u32> = (0..n as u32)
            .filter(|&i| self.nodes[i as usize].parent.is_none())
            .collect();
        instances.push(self.instance(&roots, None));
        for (k, &(template, parent, parent_inst)) in clones.iter().enumerate() {
            debug_assert!(
                (parent_inst as usize) <= k,
                "clone {} parented to a later instance {parent_inst}",
                k + 1
            );
            let mut inst = self.instance(&[template], parent);
            inst.parent_inst = parent_inst;
            instances.push(inst);
        }
        // FireEffect.Start: the flipbook and bloom renderers are off until the effect's first light
        // color event
        let fire_start = fire_start_values(&self.extras);
        for inst in instances.iter_mut() {
            for (p, &node) in inst.order.iter().enumerate() {
                if fire_roles(&self.extras[node as usize])
                    .any(|(_, role)| role == "flipbook" || role == "bloom")
                {
                    inst.renderer_on[p] = false;
                }
            }
        }
        let mut draw_data = Vec::new();
        let mut base_props = Vec::new();
        let mut inst_twins = Vec::new();
        let mut video_slots = Vec::new();
        // culled renderers under a light-show transform target follow their transform's mirroring
        // per frame
        let mut driven: Vec<Vec<bool>> = instances
            .iter()
            .map(|i| vec![false; i.order.len()])
            .collect();
        for t in rig.map_or(&[][..], |r| &r.transforms[..]) {
            if let Some(&p) = instances
                .get(t.instance as usize)
                .and_then(|i| i.pos.get(&t.node))
            {
                let end = instances[t.instance as usize].end[p as usize];
                driven[t.instance as usize][p as usize..end as usize].fill(true);
            }
        }
        let mut cull_dynamic = Vec::new();
        let (mut main, mut mirror, mut pre_b, mut pre_a) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut st = self.stats;
        st.simple_lit_draws = 0;
        st.particle_draws = 0;
        st.debug_draws = 0;
        st.skipped_unported = 0;
        for (k, inst) in instances.iter_mut().enumerate() {
            for (p, &node) in inst.order.iter().enumerate() {
                let Some(mesh) = self.nodes[node as usize].mesh else {
                    continue;
                };
                let slot = draw_data.len() as u32;
                inst.slot[p] = Some(slot);
                let mut dd = DrawData::zeroed();
                let ex = &self.extras[node as usize];
                // RectangleFakeGlow.Refresh: _SizeParams = (_size.x/2, _size.y/2, 1, _edgeSize/2)
                let fg = &ex["fakeGlow"];
                if fg.is_object() {
                    let s =
                        |i: usize| fg["_size"].get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32;
                    dd.params = [
                        s(0) * 0.5,
                        s(1) * 0.5,
                        1.0,
                        fg["_edgeSize"].as_f64().unwrap_or(0.1) as f32 * 0.5,
                    ];
                    if let Some(c) = fg["_color"].as_array() {
                        let c4 = [0, 1, 2, 3]
                            .map(|i| c.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32);
                        dd.color = linear4(c4);
                        dd.extra[1] = PROP_COLOR;
                    }
                } else if let Some(st) = ex["lightmapST"].as_array().filter(|a| a.len() == 4) {
                    // unity_LightmapST (m_LightmapTilingOffset): the LIGHTMAP variants' uv1
                    // transform
                    dd.params = [0, 1, 2, 3].map(|i| st[i].as_f64().unwrap_or(0.0) as f32);
                } else {
                    // MaterialPropertyValuesSetter's _MeshPackingId (-1 without one); a
                    // ColorArrayLightWithIds renderer's array and its _ColorsArrayOffset
                    let (base, count, offset) = self
                        .color_array_of
                        .get(&node)
                        .copied()
                        .unwrap_or((0, 0, 0.0));
                    dd.params = [
                        ex["matProps"]["_MeshPackingId"]
                            .as_f64()
                            .map_or(-1.0, |v| v as f32),
                        base as f32,
                        offset,
                        count as f32,
                    ];
                    // _SPECTROGRAM_FULL: _UV3Scale / _UV3Offset in params.yz, the block's or the
                    // material's
                    if count == 0 {
                        let mat = self.prims[mesh as usize].iter().find_map(|pr| {
                            self.materials[pr.0 as usize]
                                .as_ref()
                                .filter(|r| r.fm.defines.contains("CP_SPECTROGRAM_FULL"))
                                .map(|r| &r.entry)
                        });
                        if let Some(e) = mat {
                            let mp = &ex["matProps"];
                            dd.params[1] = mp["_UV3Scale"]
                                .as_f64()
                                .map_or(material::param(e, "_UV3Scale", 1.0), |v| v as f32);
                            dd.params[2] = mp["_UV3Offset"]
                                .as_f64()
                                .map_or(material::param(e, "_UV3Offset", 0.0), |v| v as f32);
                        }
                    }
                }
                // FireEffect.Start: the fixture block's _PrivatePointLightColor or
                // (_useEmissionColor) _EmissionTexColor; a light sharing that block writes after,
                // at its first ColorWasSet
                for (id, role) in fire_roles(ex) {
                    let code = match role {
                        "pointLight" => PROP_PPL_COLOR,
                        "emissionColor" => PROP_EMISSION_TEX_COLOR,
                        _ => continue,
                    };
                    let Some(c) = fire_start.get(&id) else {
                        continue;
                    };
                    if dd.extra[1] == 0.0 || dd.extra[1] == code {
                        dd.color = linear4(*c);
                        dd.extra[1] = code;
                    } else {
                        dd.color2 = linear4(*c);
                        dd.extra[2] = code;
                    }
                }
                // SongTimeSyncedVideoPlayer.LateUpdate: _Color = _color every frame (white until
                // the first ColorWasSet)
                let is_video = ex["video"].is_object();
                if is_video {
                    dd.color = [1.0; 4];
                    dd.extra[1] = PROP_COLOR;
                    video_slots.push(slot);
                }
                base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                draw_data.push(dd);
                let info = &self.nodes[node as usize];
                if info.tube_baked {
                    continue;
                }
                let bg = &ex["bgNonLight"];
                let exec = bg["exec"].as_i64();
                let keep = bg["keep"].as_bool().unwrap_or(true);
                let in_main = exec.is_none() || keep;
                let reflected = self.mirror_quality.reflects(info.layer) && !info.mirror;
                let layer = info.layer.min(31) as u8;
                let rank = (
                    bg["reg"].as_i64().unwrap_or(-1),
                    bg["regIdx"].as_i64().unwrap_or(0),
                );
                let twin_material = bg["mat"]
                    .as_str()
                    .and_then(|name| self.material_by_name.get(name).copied());
                let pre_slot = match bg["inst"]["props"]
                    .as_array()
                    .filter(|_| matches!(exec, Some(1) | Some(2)))
                {
                    Some(props) => {
                        let twin = draw_data.len() as u32;
                        draw_data.push(draw_data[slot as usize]);
                        base_props.push(base_props[slot as usize]);
                        let (mut colors, mut float_bits) = (Vec::new(), 0u32);
                        for p in props {
                            let name = p[1].as_str().unwrap_or("");
                            match p[0].as_i64() {
                                Some(2) => colors.push(prop_code(name)),
                                Some(0) => float_bits |= float_bit(name),
                                // a supported Vector (GetVector into SetVectorArray)
                                Some(1) if name == "_DisplacementAxisMultiplier" => {
                                    float_bits |= FX_DISPLACEMENT_AXES
                                }
                                _ => {}
                            }
                        }
                        inst_twins.push(InstTwin {
                            main: slot,
                            twin,
                            colors,
                            float_bits,
                        });
                        twin
                    }
                    None => slot,
                };
                let prims = self.prims[mesh as usize].clone();
                // an odd number of negative scales up the hierarchy (at rest): Unity reverses the
                // winding
                let mirrored = !material::engine_ab(material::AB_MIRRORED_WINDING) && {
                    let mut m = false;
                    let mut q = p as u32;
                    while q != u32::MAX {
                        m ^= inst.local[q as usize].determinant() < 0.0;
                        q = inst.parent_pos[q as usize];
                    }
                    let (mut h, mut hk) = (inst.parent, inst.parent_inst as usize);
                    while let Some(c) = h {
                        m ^= self.nodes[c as usize].rest.determinant() < 0.0;
                        match clones.get(hk.wrapping_sub(1)).filter(|cl| cl.0 == c) {
                            Some(&(_, up, up_inst)) => (h, hk) = (up, up_inst as usize),
                            None => h = self.nodes[c as usize].parent,
                        }
                    }
                    m
                };
                // Mirror.UpdateMaterials: _mirrorMaterial while the mirror renders,
                // _noMirrorMaterial otherwise
                let mirror_key = if self.mirror_quality.renders() {
                    "mat"
                } else {
                    "noMat"
                };
                let mirror_material = ex["mirror"][mirror_key]
                    .as_str()
                    .and_then(|name| self.material_by_name.get(name).copied());
                for (mi, first_index, index_count, base_vertex, center) in prims {
                    let mi = mirror_material.unwrap_or(mi);
                    let Some(res) = &self.materials[mi as usize] else {
                        st.skipped_unported += 1;
                        continue;
                    };
                    let (family, mut defines, state, queue, mut group) = (
                        res.family,
                        res.fm.defines.clone(),
                        res.fm.state,
                        res.queue,
                        res.group,
                    );
                    if state.cull.is_some()
                        && driven[k][p]
                        && !material::engine_ab(material::AB_MIRRORED_WINDING)
                        && cull_dynamic
                            .last()
                            .is_none_or(|c: &CullDyn| c.slots[0] != slot)
                    {
                        cull_dynamic.push(CullDyn {
                            inst: k as u32,
                            pos: p as u32,
                            mirrored,
                            slots: [slot, pre_slot],
                        });
                    }
                    let state = if mirrored {
                        state.winding_flipped()
                    } else {
                        state
                    };
                    if is_video {
                        if let Some(&(_, cover)) = self
                            .video
                            .as_ref()
                            .and_then(|v| v.groups.iter().find(|g| g.0 == group))
                        {
                            group = cover;
                        }
                    }
                    if matches!(family, Family::Neon | Family::Sprite3) {
                        // an OpaqueNeonLight mesh outside any tube draws from its slot; the tubes'
                        // parts are bind_tubes'
                        if family == Family::Neon
                            && defines.contains("NEON_OPAQUE")
                            && !self.nodes[node as usize].in_tube
                        {
                            defines.insert("NEON_MESH".to_string());
                        } else {
                            st.skipped_unported += 1;
                            continue;
                        }
                    }
                    match family {
                        Family::SimpleLit => st.simple_lit_draws += 1,
                        Family::CustomParticles => st.particle_draws += 1,
                        Family::Debug => st.debug_draws += 1,
                        _ => {}
                    }
                    let draw = |pipeline: u32, material: u32| Draw {
                        pipeline,
                        material,
                        queue,
                        first_index,
                        index_count,
                        base_vertex,
                        instance: slot,
                        count: 1,
                        center,
                        rank,
                        indirect: None,
                        layer,
                    };
                    if in_main {
                        main.push(draw(
                            self.pipeline_id(family, &defines, state, PassKind::Main),
                            group,
                        ));
                        if reflected {
                            mirror.push(draw(
                                self.pipeline_id(family, &defines, state, PassKind::Mirror),
                                group,
                            ));
                        }
                    }
                    if matches!(exec, Some(1) | Some(2)) {
                        // the custom material (bgNonLight.mat), else the renderer's own
                        let twin = twin_material.and_then(|i| self.materials[i as usize].as_ref());
                        let (tf, td, ts, tg) = match twin {
                            Some(t) => (
                                t.family,
                                t.fm.defines.clone(),
                                if mirrored {
                                    t.fm.state.winding_flipped()
                                } else {
                                    t.fm.state
                                },
                                t.group,
                            ),
                            None => (family, defines.clone(), state, group),
                        };
                        if !matches!(tf, Family::Neon | Family::Sprite3 | Family::Debug) {
                            let d = Draw {
                                instance: pre_slot,
                                ..draw(self.pipeline_id(tf, &td, ts, PassKind::Prepass), tg)
                            };
                            if exec == Some(1) {
                                pre_b.push(d);
                            } else {
                                pre_a.push(d);
                            }
                        }
                    }
                }
            }
        }
        let mut particle_draws: Vec<(u32, u32)> = Vec::new();
        if let Some(p) = &mut self.particles {
            let inst = &mut instances[0];
            for (di, d) in p.draws.iter_mut().enumerate() {
                let Some(&pos) = inst.pos.get(&d.node) else {
                    continue;
                };
                let slot = match inst.slot[pos as usize] {
                    Some(s) => s,
                    None => {
                        let s = draw_data.len() as u32;
                        inst.slot[pos as usize] = Some(s);
                        let mut dd = DrawData::zeroed();
                        dd.params[0] = -1.0;
                        base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
                        draw_data.push(dd);
                        s
                    }
                };
                d.slot = slot;
                particle_draws.push((di as u32, slot));
            }
        }
        for &(di, slot) in &particle_draws {
            let (group, defines, state, queue, geo, reflected, layer) = {
                let d = &self.particles.as_ref().unwrap().draws[di as usize];
                (
                    d.group,
                    d.defines.clone(),
                    d.state,
                    d.queue,
                    (d.base_vertex, d.first_index, d.index_count),
                    d.reflected && self.mirror_quality.reflects(d.layer),
                    d.layer.min(31) as u8,
                )
            };
            let draw = |pipeline: u32| Draw {
                pipeline,
                material: group,
                queue,
                first_index: geo.1,
                index_count: geo.2,
                base_vertex: geo.0,
                instance: slot,
                count: 1,
                center: Vec3::ZERO,
                rank: (0, 0),
                indirect: Some(di),
                layer,
            };
            main.push(draw(self.pipeline_id(
                Family::CustomParticles,
                &defines,
                state,
                PassKind::Main,
            )));
            if reflected {
                mirror.push(draw(self.pipeline_id(
                    Family::CustomParticles,
                    &defines,
                    state,
                    PassKind::Mirror,
                )));
            }
            st.particle_draws += 1;
        }
        self.geo = GeoScene::default();
        // the "chroma" part is always the last part: no node has it
        if self.parts.last().is_some_and(|p| p.key == "chroma") {
            self.parts.pop();
        }
        if let Some(rig) = rig {
            self.build_geometry(
                device,
                queue,
                rig,
                &mut draw_data,
                &mut base_props,
                &mut main,
                &mut mirror,
            );
        }
        let drawn = self
            .geo
            .objects
            .iter()
            .filter(|o| o.group != u32::MAX)
            .count() as u32;
        if drawn > 0 {
            self.parts.push(parts::EnvPart {
                key: "chroma".into(),
                name: "Chroma objects".into(),
                group: "objects",
                count: drawn,
            });
        }
        let keys = std::mem::take(&mut self.hidden_keys);
        self.set_hidden_parts(&keys);
        self.floor_tiles =
            self.build_floor_tiles(&mut draw_data, &mut base_props, &mut main, &mut mirror);
        if draw_data.is_empty() {
            draw_data.push(DrawData::zeroed());
            base_props.push(([0.0; 4], [0.0; 4], 0.0, 0.0));
        }
        for k in 1..instances.len() {
            let pk = instances[k].parent_inst as usize;
            let at = instances[k]
                .parent
                .and_then(|par| instances[pk].pos.get(&par).copied());
            instances[k].parent_at = at.map(|p| (pk as u32, p));
            if at.is_some() {
                instances[pk].child_instances.push(k as u32);
            }
        }
        self.instances = instances;
        self.cull_dynamic = cull_dynamic;
        self.draw_data = draw_data;
        self.base_props = base_props;
        self.inst_twins = inst_twins;
        if !video_slots.is_empty() {
            let tag = self
                .extras
                .iter()
                .map(|e| &e["video"])
                .find(|v| v.is_object());
            let num = |k: &str| tag.and_then(|t| t[k].as_i64()).unwrap_or(-1) as i32;
            let (light_id, event_type) = (num("lightId"), num("eventType"));
            let groups = self.video.take().map_or_else(Vec::new, |v| v.groups);
            self.video = Some(VideoScreen {
                light_id,
                event_type,
                slots: video_slots,
                groups,
                alpha: f32::NAN,
            });
        }
        self.slot_hidden = vec![false; self.draw_data.len()];
        self.slot_pos.clear();
        self.dirty = DirtySet::new(self.draw_data.len());
        self.full_upload = true;

        self.tubes.clear();
        self.tube_fake.clear();
        self.unit_tube.clear();
        let mut statics: Vec<TubeStatic> = Vec::new();
        if let Some(rig) = rig {
            self.bind_tubes(device, queue, rig, &mut main, &mut mirror, &mut statics);
        }
        st.tubes = self.tubes.len();
        st.geometry_objects = self
            .geo
            .objects
            .iter()
            .filter(|o| o.group != u32::MAX)
            .count();
        st.geometry_draws = self.geo.draws;
        self.tube_statics = statics.clone();
        self.tube_fake.resize(statics.len(), 1.0);
        if statics.is_empty() {
            statics.push(TubeStatic::zeroed());
        }
        self.tube_dyn = vec![TubeDyn::zeroed(); statics.len()];
        self.tube_static_buffer = crate::gpu::create_buffer_init(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("tube static"),
                contents: bytemuck::cast_slice(&statics),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        self.tube_dyn_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tube dyn"),
            size: (self.tube_dyn.len() * std::mem::size_of::<TubeDyn>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.draw_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("env draw data"),
            size: (self.draw_data.len() * std::mem::size_of::<DrawData>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sources: HashMap<i64, u32> = self
            .extras
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((e["tpSource"].as_i64()?, i as u32)))
            .collect();
        self.target_points.clear();
        let scene0 = &self.instances[0];
        for (p, &node) in scene0.order.iter().enumerate() {
            let tp = &self.extras[node as usize]["targetPoint"];
            let Some(id) = tp["id"].as_i64().or(tp.as_i64()) else {
                continue;
            };
            let (Some(slot), Some(src)) = (
                scene0.slot[p],
                sources.get(&id).and_then(|s| scene0.pos.get(s)),
            ) else {
                continue;
            };
            self.target_points.push((slot, p as u32, *src));
        }
        self.update_worlds();
        self.update_target_points();
        self.bind_grid_elements();
        self.sync_inst_twins();
        let slot_world: HashMap<u32, Mat4> = self
            .instances
            .iter()
            .flat_map(|i| {
                i.slot
                    .iter()
                    .zip(&i.world)
                    .filter_map(|(s, w)| s.map(|s| (s, *w)))
            })
            .collect();
        for d in main
            .iter_mut()
            .chain(mirror.iter_mut())
            .chain(pre_b.iter_mut())
            .chain(pre_a.iter_mut())
        {
            if d.base_vertex < self.box_mesh.0 || d.indirect.is_some() {
                // a particle system sorts at its transform
                if let Some(w) = slot_world.get(&d.instance) {
                    d.center = w.transform_point3(d.center);
                }
            }
        }
        let infos: Vec<bool> = self.pipelines.iter().map(|k| k.state.blended()).collect();
        let eye = self.eye;
        let sort = |list: &mut Vec<Draw>| {
            // inside a queue: the unblended draws by state, then the blended ones back to front
            let transparent = |d: &Draw| d.queue >= 2500 || infos[d.pipeline as usize];
            list.sort_by(|a, b| {
                a.queue.cmp(&b.queue).then_with(|| {
                    let (ta, tb) = (transparent(a), transparent(b));
                    ta.cmp(&tb).then_with(|| {
                        if ta {
                            b.center
                                .distance_squared(eye)
                                .total_cmp(&a.center.distance_squared(eye))
                        } else {
                            (a.pipeline, a.material).cmp(&(b.pipeline, b.material))
                        }
                    })
                })
            })
        };
        sort(&mut main);
        sort(&mut mirror);
        // _CameraDepthTexture's casters: queues <= 2500 through their shader's ShadowCaster pass
        // (SimpleLit, Spectrogram, Mirror via VertexLit; CloudsLitTransparent's is not ported)
        let casters: Vec<Draw> = main
            .iter()
            .filter(|d| {
                d.queue <= 2500
                    && matches!(
                        self.pipelines[d.pipeline as usize].family,
                        Family::SimpleLit | Family::Spectrogram | Family::Mirror
                    )
            })
            .copied()
            .collect();
        let mut soft_depth = Vec::with_capacity(casters.len());
        for d in casters {
            let key = self.pipelines[d.pipeline as usize].clone();
            let mut s = key.state;
            s.blend = None;
            s.depth_write = true;
            s.depth_compare = wgpu::CompareFunction::GreaterEqual;
            s.stencil = None;
            s.color_write = false;
            soft_depth.push(Draw {
                pipeline: self.pipeline_id(key.family, &key.defines, s, PassKind::SoftDepth),
                ..d
            });
        }
        self.soft_depth = soft_depth;
        // BloomPrePassNonLightPass: OnEnable order (descending registering PathID), group instances
        // in order
        pre_b.sort_by(|a, b| b.rank.0.cmp(&a.rank.0).then(a.rank.1.cmp(&b.rank.1)));
        pre_a.sort_by(|a, b| b.rank.0.cmp(&a.rank.0).then(a.rank.1.cmp(&b.rank.1)));
        st.tube_parts = self.stats.tube_parts;
        st.draws = main.len();
        st.mirror_draws = mirror.len();
        st.prepass_draws = pre_b.len() + pre_a.len();
        st.pipelines = self.pipelines.len();
        self.mirror_slots = main
            .iter()
            .filter(|d| self.pipelines[d.pipeline as usize].family == Family::Mirror)
            .map(|d| d.instance)
            .collect();
        self.tube_dirty = DirtySet::new(self.tube_dyn.len());
        self.main = main;
        self.mirror = mirror;
        self.prepass_before = pre_b;
        self.prepass_after = pre_a;
        self.stats = st;
    }
}
