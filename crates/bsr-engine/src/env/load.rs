use super::materials::resolve_material;
use super::*;

/// Prefab source assets serialized next to the scene, the in-game HUD, serialized-inactive
/// GameObjects.
pub(super) fn hidden_by_tags(extras: &Value) -> bool {
    hidden_by_fixed_tags(extras) || extras["inactive"].as_bool() == Some(true)
}

/// The serialized-inactive state is left out: a GameObject toggle overrides it.
pub(super) fn hidden_by_fixed_tags(extras: &Value) -> bool {
    extras["prefabRoot"].as_bool() == Some(true) || extras["gameHud"].as_bool() == Some(true)
}

/// ParametricBoxController's box (24 vertices, ±1, clockwise front faces from outside) and the
/// 3-slice sprite (x = side, y = row).
pub(super) fn generated_meshes() -> (Vec<u8>, Vec<u16>, Vec<u8>, Vec<u16>) {
    let vertex = |out: &mut Vec<u8>, p: [f32; 3], n: [f32; 3]| {
        for f in p.iter().chain(&n).chain(&[1.0f32, 0.0, 0.0, 1.0]) {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&[255; 4]);
        for f in [0.0f32; 6] {
            out.extend_from_slice(&f.to_le_bytes());
        }
    };
    let mut bv = Vec::new();
    let mut bi = Vec::new();
    // per face: outward normal n and axes (u, v) with u x v = -n
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
    ];
    for (k, (n, u, v)) in faces.iter().enumerate() {
        for (su, sv) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            let p = [0, 1, 2].map(|i| n[i] + su * u[i] + sv * v[i]);
            vertex(&mut bv, p, *n);
        }
        let b = (k * 4) as u16;
        bi.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    let mut sv = Vec::new();
    let mut si = Vec::new();
    for row in 0..4 {
        for side in [-1.0f32, 1.0] {
            vertex(&mut sv, [side, row as f32, 0.0], [0.0, 0.0, -1.0]);
        }
    }
    // Parametric3SliceSpriteController.CreateMesh
    for r in 0..3u16 {
        let (a, b, c, d) = (r * 2, r * 2 + 1, r * 2 + 2, r * 2 + 3);
        si.extend_from_slice(&[a, c, b, b, c, d]);
    }
    (bv, bi, sv, si)
}

impl EnvScene {
    /// The nodes' extras and the lighting data move out of `pack`.
    pub fn load(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &mut Pack,
        material_layout: &wgpu::BindGroupLayout,
        eye: Vec3,
    ) -> EnvScene {
        let (bv, bi, sv, si) = generated_meshes();
        let base = (pack.vertices.len() / VERTEX_STRIDE) as i32;
        let mut vertices = pack.vertices.to_vec();
        vertices.extend_from_slice(&bv);
        vertices.extend_from_slice(&sv);
        let mut indices = pack.indices.to_vec();
        while indices.len() % 2 != 0 {
            indices.push(0);
        }
        let box_first = (indices.len() / 2) as u32;
        indices.extend(bi.iter().flat_map(|i| i.to_le_bytes()));
        let sprite_first = (indices.len() / 2) as u32;
        indices.extend(si.iter().flat_map(|i| i.to_le_bytes()));
        let pgeo = particles::geometry(&pack.env_data["lighting"]);
        let pbase = (vertices.len() / VERTEX_STRIDE) as i32;
        let pfirst = (indices.len() / 2) as u32;
        vertices.extend_from_slice(&pgeo.vertices);
        indices.extend(pgeo.indices.iter().flat_map(|i| i.to_le_bytes()));
        let shift = |m: (i32, u32, u32)| (m.0 + pbase, m.1 + pfirst, m.2);
        let particle_quad = shift(pgeo.quad);
        let particle_meshes: HashMap<String, (i32, u32, u32)> = pgeo
            .meshes
            .iter()
            .map(|(k, &m)| (k.clone(), shift(m)))
            .collect();
        let prims = primitives::primitives();
        let cbase = (vertices.len() / VERTEX_STRIDE) as i32;
        let cfirst = (indices.len() / 2) as u32;
        vertices.extend_from_slice(&prims.vertices);
        indices.extend(prims.indices.iter().flat_map(|i| i.to_le_bytes()));
        let chroma_meshes = prims
            .ranges
            .map(|(v, i, n)| (cbase + v as i32, cfirst + i, n));
        while indices.len() % 4 != 0 {
            indices.push(0);
        }
        let vertex_buffer = crate::shared_assets::buffer(
            device,
            queue,
            "env vertices",
            &vertices,
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = crate::shared_assets::buffer(
            device,
            queue,
            "env indices",
            &indices,
            wgpu::BufferUsages::INDEX,
        );
        let mut stats = EnvStats {
            nodes: pack.nodes.len(),
            ..Default::default()
        };

        let features = crate::gpu::texel_features(device);
        let mut textures = Vec::with_capacity(pack.textures.len() + 1);
        let mut views = Vec::with_capacity(pack.textures.len());
        for t in &pack.textures {
            let l0 = &t.levels[0];
            let fallback = texel_fallback(t, features);
            let format = if fallback {
                t.format.fallback()
            } else {
                t.format
            };
            if fallback {
                stats.fallback_textures += 1;
            }
            stats.texture_bytes += t.levels.iter().map(|l| l.size as usize).sum::<usize>();
            let make = || {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(&t.file),
                    size: wgpu::Extent3d {
                        width: l0.width,
                        height: l0.height,
                        depth_or_array_layers: t.faces.max(1),
                    },
                    mip_level_count: t.levels.len() as u32,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: texture_format(format),
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            };
            let tex = match crate::shared_assets::revision(device) {
                Some(revision) => crate::shared_assets::texture(
                    device,
                    revision,
                    &t.file,
                    t.levels.iter().map(|l| l.size as usize).sum(),
                    make,
                ),
                None => make(),
            };
            views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(if t.faces == 6 {
                    wgpu::TextureViewDimension::Cube
                } else {
                    wgpu::TextureViewDimension::D2
                }),
                ..Default::default()
            }));
            textures.push(tex);
        }
        stats.textures = pack.textures.len();
        let probe_views = [0, 1].map(|k| {
            pack.env_data["probeTextures"]
                .get(k)
                .and_then(|v| v.as_u64())
                .map(|i| views[i as usize].clone())
        });
        let lightmap_views = [0, 1].map(|k| {
            pack.env_data["lightmapTextures"]
                .get(k)
                .and_then(|v| v.as_u64())
                .map(|i| views[i as usize].clone())
        });
        let white = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let white_view = white.create_view(&Default::default());
        textures.push(white);
        let tex_by_file: HashMap<String, u32> = pack
            .textures
            .iter()
            .enumerate()
            .filter(|(_, t)| t.faces <= 1)
            .map(|(i, t)| (t.file.clone(), i as u32))
            .collect();

        let mut nodes: Vec<NodeInfo> = pack
            .nodes
            .iter()
            .map(|n| NodeInfo {
                parent: n.parent,
                children: n.children.clone(),
                name: n.name.clone(),
                rest: Mat4::from_scale_rotation_translation(
                    Vec3::from(n.scale),
                    Quat::from_array(n.rotation),
                    Vec3::from(n.translation),
                ),
                mesh: n.mesh,
                hidden: hidden_by_tags(&n.extras),
                hidden_fixed: hidden_by_fixed_tags(&n.extras),
                prefab_root: n.extras["prefabRoot"].as_bool() == Some(true),
                inactive: n.extras["inactive"].as_bool() == Some(true),
                layer: n.extras["layer"].as_u64().unwrap_or(0) as u32,
                tube_baked: false,
                in_tube: false,
                mirror: !n.extras["mirror"].is_null() && n.extras["mirror"] != Value::Bool(false),
                light_id: n.extras["lightId"].as_i64().is_some_and(|i| i >= 0),
                disable_when_mirror: n.extras["disableWhenMirror"].as_bool() == Some(true),
                part: parts::NO_PART,
            })
            .collect();
        let classified = parts::classify(&pack.nodes, &pack.env_data["lighting"]);
        for (n, &part) in nodes.iter_mut().zip(&classified.node_part) {
            n.part = part;
        }
        let mut tube_defs = Vec::new();
        let mut tube_defs_of: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, n) in pack.nodes.iter().enumerate() {
            let ex = &n.extras;
            let class = ex["class"].as_str().unwrap_or("");
            let mut recs: Vec<&Value> = Vec::new();
            if class == "TubeBloomPrePassLightWithId" || class == "TubeBloomPrePassLight" {
                recs.push(ex);
            }
            for m in ex["lights2"].as_array().into_iter().flatten() {
                if m["class"].as_str() == Some("TubeBloomPrePassLightWithId")
                    && !recs.iter().any(|r| r["tubeRef"] == m["tubeRef"])
                {
                    recs.push(m);
                }
            }
            for r in recs {
                tube_defs_of
                    .entry(i as u32)
                    .or_default()
                    .push(tube_defs.len() as u32);
                tube_defs.push(TubeDef::parse(r));
            }
        }
        // the tubes' controller meshes are undriven duplicates of the generated parts: hidden,
        // unless a light of their own drives them (a side laser's hit-point quad)
        for &t in tube_defs_of.keys() {
            let mut sub = vec![t];
            while let Some(c) = sub.pop() {
                nodes[c as usize].in_tube = true;
                sub.extend(nodes[c as usize].children.iter().copied());
            }
            let mut stack: Vec<(u32, bool)> = nodes[t as usize]
                .children
                .iter()
                .map(|&c| (c, false))
                .collect();
            while let Some((c, driven)) = stack.pop() {
                let driven = driven || nodes[c as usize].light_id;
                if nodes[c as usize].mesh.is_some() && !driven {
                    nodes[c as usize].tube_baked = true;
                }
                stack.extend(nodes[c as usize].children.iter().map(|&k| (k, driven)));
            }
        }

        let mut env = EnvScene {
            nodes,
            extras: pack
                .nodes
                .iter_mut()
                .map(|n| std::mem::take(&mut n.extras))
                .collect(),
            materials: Vec::new(),
            material_by_name: HashMap::new(),
            prims: pack
                .meshes
                .iter()
                .map(|m| {
                    m.primitives
                        .iter()
                        .filter_map(|p| {
                            let mi = p.material?;
                            Some((
                                mi,
                                p.first_index,
                                p.index_count,
                                p.base_vertex as i32,
                                (Vec3::from(p.bounds_min) + Vec3::from(p.bounds_max)) * 0.5,
                            ))
                        })
                        .collect()
                })
                .collect(),
            instances: Vec::new(),
            draw_data: Vec::new(),
            base_props: Vec::new(),
            binding: RigBinding::default(),
            eye,
            name: pack.meta.env.clone(),
            vertex_buffer,
            index_buffer,
            draw_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("env draw data"),
                size: 256,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            tube_static_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tube static"),
                size: 256,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            tube_dyn_buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tube dyn"),
                size: 256,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            scene: SceneUniforms::zeroed(),
            probe_views,
            lightmap_views,
            pipelines: Vec::new(),
            pipeline_index: HashMap::new(),
            material_groups: Vec::new(),
            track_mirror_fallback: None,
            main: Vec::new(),
            mirror: Vec::new(),
            prepass_before: Vec::new(),
            prepass_after: Vec::new(),
            lines: Vec::new(),
            tube_defs,
            tube_defs_of,
            tubes: Vec::new(),
            tube_dyn: Vec::new(),
            beat_effect_slots: (0, 0),
            beat_effects_lit: 0,
            beat_line_slots: (0, 0),
            beat_lines_lit: 0,
            floor_tiles: None,
            dirty: DirtySet::default(),
            tube_dirty: DirtySet::default(),
            full_upload: true,
            slot_pos: Vec::new(),
            slot_hidden: Vec::new(),
            unit_prev: Vec::new(),
            unit_lin: Vec::new(),
            slot_unit_off: Vec::new(),
            slot_unit_list: Vec::new(),
            slot_flag: Vec::new(),
            recompute: Vec::new(),
            ranges: Vec::new(),
            mirror_slots: Vec::new(),
            mirror_quality: crate::graphics::MirrorQuality::High,
            post_process: true,
            main_effect_materials: true,
            part_hidden: vec![false; classified.parts.len()],
            parts: classified.parts,
            hidden_keys: Vec::new(),
            dir_used: [false; 5],
            box_mesh: (base, box_first),
            sprite_mesh: (base + 24, sprite_first),
            sprite_groups: HashMap::new(),
            tex_by_file,
            views,
            texture_records: pack.textures.clone(),
            samplers: HashMap::new(),
            default_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            white_view,
            material_layout: material_layout.clone(),
            mirror_rig: MirrorRig { plane_node: None },
            lighting: pack.env_data["lighting"].take(),
            _textures: textures,
            stats,
            particles: None,
            particle_quad,
            particle_meshes,
            soft_depth: Vec::new(),
            chroma_meshes,
            chroma_sources: pack
                .env_data
                .get_mut("chromaMaterials")
                .map_or(Value::Null, Value::take),
            geo: GeoScene::default(),
            tube_statics: Vec::new(),
            tube_fake: Vec::new(),
            unit_tube: Vec::new(),
            color_array_of: HashMap::new(),
            target_points: Vec::new(),
            fx_prev: Vec::new(),
            tube_end_width: Vec::new(),
            spec_rows: Vec::new(),
            spectrum: [0.0; 64],
            tex_switch_draws: Vec::new(),
            fires: Vec::new(),
            inst_twins: Vec::new(),
            lookup: None,
            sdf_nodes: Vec::new(),
            sdf_radius: [0.0; SDF_POINTS],
            collision: None,
            tube_coll: Vec::new(),
            tube_hit: Vec::new(),
            collisions_enabled: true,
            unit_override: Vec::new(),
            bundles_dirty: false,
            video: None,
            legacy: LegacyRig::default(),
            cull_dynamic: Vec::new(),
            pipelines_added: false,
        };
        let mut next = 0u32;
        for (i, ex) in env.extras.iter().enumerate() {
            let ca = &ex["colorArray"];
            let Some(count) = ca["count"].as_u64().filter(|&c| c > 0) else {
                continue;
            };
            if next as usize + count as usize > COLOR_ARRAY_CAPACITY {
                log::warn!("colorArray of node {i}: {count} entries past the store's {COLOR_ARRAY_CAPACITY}");
                continue;
            }
            env.color_array_of.insert(
                i as u32,
                (
                    next,
                    count as u32,
                    ca["offset"].as_f64().unwrap_or(0.0) as f32,
                ),
            );
            next += count as u32;
        }
        // TextureProcessor3D's rows x cols x depth volume (x fastest, then y, then z)
        if let Some(tp) = env
            .extras
            .iter()
            .map(|ex| &ex["tp3d"])
            .find(|t| t.is_object())
        {
            let dim = |k: &str| tp[k].as_u64().unwrap_or(0) as u32;
            let (rows, cols, depth) = (dim("rows"), dim("cols"), dim("depth"));
            if (next + rows * cols * depth) as usize <= COLOR_ARRAY_CAPACITY {
                env.lookup = Some((next, rows, cols, depth));
            } else {
                log::warn!("tp3d volume {rows}x{cols}x{depth} past the store's {COLOR_ARRAY_CAPACITY} entries");
            }
        }

        for (mi, m) in pack.materials.iter().enumerate() {
            env.material_by_name
                .entry(m.name.clone())
                .or_insert(mi as u32);
            let res = resolve_material(m).map(|(family, fm, q)| {
                // _MainTex: a SpriteRenderer's sprite (its property block replaces the material's),
                // else the material's
                let textures: Vec<Option<u32>> = fm
                    .slots
                    .iter()
                    .map(|s| {
                        if *s == "_MainTex" {
                            m.main_texture.or_else(|| m.textures.get(*s).copied())
                        } else {
                            m.textures.get(*s).copied()
                        }
                    })
                    .collect();
                let group = env.make_group(device, queue, &m.name, &fm.params, &textures);
                MaterialRes {
                    fm,
                    family,
                    queue: q,
                    group,
                    entry: m.entry.clone().unwrap_or(Value::Null),
                    textures,
                }
            });
            env.materials.push(res);
        }
        if env.track_mirror_group().is_none() {
            let maincore = serde_json::json!({
                "params": { "_ReflectionIntensity": 0.5, "_BumpIntensity": 0.05 }
            });
            let fm = material::mirror(&maincore, |_| false);
            env.track_mirror_fallback =
                Some(env.make_group(device, queue, "TrackMirror", &fm.params, &[None, None]));
        }
        env.mirror_rig.plane_node = (0..env.nodes.len() as u32).find(|&i| {
            env.extras[i as usize]["mirrorPlane"].as_bool() == Some(true)
                || env.extras[i as usize]["mirrorPlane"].is_object()
        });

        // registered now so a later bind_light_show compiles nothing
        for mi in 0..env.materials.len() {
            let Some(res) = &env.materials[mi] else {
                continue;
            };
            if matches!(res.family, Family::Neon | Family::Sprite3) {
                let (fam, defines, state) = (res.family, res.fm.defines.clone(), res.fm.state);
                env.pipeline_id(fam, &defines, state, PassKind::Main);
                env.pipeline_id(fam, &defines, state, PassKind::Mirror);
            }
        }
        let none = BTreeSet::new();
        env.pipeline_id(
            Family::PrepassLine,
            &none,
            RenderState::additive(wgpu::BlendOperation::Add),
            PassKind::Prepass,
        );
        env.pipeline_id(
            Family::PrepassLine,
            &none,
            RenderState::additive(wgpu::BlendOperation::Max),
            PassKind::Prepass,
        );
        env.build(device, queue, &[], None);
        let world0: Vec<Mat4> = (0..env.nodes.len())
            .map(|n| env.world_of(0, n as u32).unwrap_or(Mat4::IDENTITY))
            .collect();
        let visible0: Vec<bool> = (0..env.nodes.len())
            .map(|n| {
                env.instances[0]
                    .pos
                    .get(&(n as u32))
                    .is_some_and(|&p| env.instances[0].visible[p as usize])
            })
            .collect();
        env.stats.hidden_nodes = visible0.iter().filter(|v| !**v).count();
        let mut stats = env.stats;
        env.scene = dir_light_rig(&env.lighting, &env.extras, &world0, &visible0, &mut stats);
        env.stats = stats;
        env
    }
}
