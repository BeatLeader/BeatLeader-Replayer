use super::*;

mod line_trails;
mod pools;
mod spawn;
mod tracks;

pub(in crate::vivify) use line_trails::LineTrail;
pub use line_trails::SaberHistory;
pub use spawn::SpawnFrames;

pub(super) struct Instance {
    pub(super) nodes: Vec<bsr_vivify::pack::Node>,
    pub(super) start: f32,
    /// An event's spawn frame's deltaTime: its Animators and synced systems run that far ahead.
    pub(super) lead: Option<f32>,
    /// an AssignObjectPrefab object's transform and MaterialPropertyBlock (below the Animators'
    /// values)
    pub(super) parent: Mat4,
    pub(super) mpb: Vec<Override>,
    pub(super) values: Vec<Override>,
    pub(super) local: Vec<(Vec3, Quat, Vec3)>,
    pub(super) active: Vec<bool>,
    pub(super) world: Vec<Mat4>,
    /// Transform.rotation: the local rotations' product, without the parents' scale
    pub(super) rotation: Vec<Quat>,
    pub(super) overrides: Vec<Vec<Override>>,
    pub(super) slots: Vec<Vec<(usize, usize)>>,
    pub(super) animators: Vec<(usize, usize, HashMap<u32, usize>)>,
    pub(super) particles: Option<bsr_particles::ParticleScene>,
    pub(super) machines: Vec<Option<std::sync::Arc<bsr_vivify::runtime::animator::Plan>>>,
    pub(super) root_now: (Vec3, Quat, Vec3),
    pub(super) moving: Vec<bool>,
    pub(super) camera_values: Vec<[Option<f32>; 4]>,
    pub(super) renderer_enabled: Vec<Option<bool>>,
    pub(super) light_values: Vec<anim::LightValues>,
    pub(super) graphics: Vec<GraphicValues>,
}

impl Instance {
    /// A node's light with the Animators' values.
    pub(super) fn light(&self, ni: usize, li: usize) -> bsr_vivify::pack::Light {
        anim::light_with(&self.nodes[ni].lights[li], self.light_values.get(ni))
    }

    pub(super) fn world_rotation(&self, ni: usize) -> Quat {
        self.rotation.get(ni).copied().unwrap_or(Quat::IDENTITY)
    }
}

type SlotMaterials = HashMap<(usize, usize), Vec<usize>>;

type NodeSet = std::collections::HashSet<usize>;

#[derive(Clone, Copy)]
struct DrawSource {
    instance: usize,
    node: usize,
    renderer: usize,
    mesh: usize,
    submesh: usize,
    slot: usize,
    skin: Option<usize>,
    sorting_order: i16,
}

impl VivifyRenderer {
    pub(super) fn build_instance(&mut self, device: &wgpu::Device, ei: usize) {
        let ev = self.show.prefabs[ei].clone();
        self.building_span = (ev.time, ev.destroyed.unwrap_or(f32::INFINITY));
        let ii = self.build_instance_of(device, &ev.asset, ev.time, Some(&ev.transform));
        let lit = self.vertex_light_reachable();
        self.light_tally[lit as usize] += 1;
        self.building_span = (f32::NEG_INFINITY, f32::INFINITY);
        debug_assert_eq!(ii, ei, "event instances come first");
        self.update_spawn_leads(None);
        if self.instances[ii].lead.is_none() {
            self.plan_event(ei);
        }
    }

    /// The SetAnimatorProperty writes on the Animators' clock (the spawn lead ahead of the song).
    pub(super) fn plan_event(&mut self, ei: usize) {
        let horizon = self.event_horizon(ei);
        let writes = self.show.animator_writes(ei, anim::PARAM_DT);
        if writes.is_empty() {
            self.particle_gates(ei, horizon);
            return;
        }
        self.plan_animators(ei, &writes, horizon);
    }

    pub(super) fn build_instance_of(
        &mut self,
        device: &wgpu::Device,
        asset: &str,
        start: f32,
        transform: Option<&bsr_game::vivify::TransformData>,
    ) -> usize {
        let Some(mut nodes) = self.pack.tables.prefabs.get(asset).cloned() else {
            self.instances.push(Instance {
                nodes: Vec::new(),
                start,
                lead: None,
                parent: Mat4::IDENTITY,
                mpb: Vec::new(),
                values: Vec::new(),
                local: Vec::new(),
                active: Vec::new(),
                world: Vec::new(),
                rotation: Vec::new(),
                overrides: Vec::new(),
                slots: Vec::new(),
                animators: Vec::new(),
                particles: None,
                machines: Vec::new(),
                root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
                moving: Vec::new(),
                camera_values: Vec::new(),
                renderer_enabled: Vec::new(),
                light_values: Vec::new(),
                graphics: Vec::new(),
            });
            return self.instances.len() - 1;
        };
        // InstantiatePrefab.Callback SetActive(true)s the clone, whatever its prefab root saved
        if let (Some(_), Some(root)) = (transform, nodes.first_mut()) {
            root.active = true;
        }
        let mut local = Vec::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let (mut p, mut r, mut s) = (
                Vec3::from(n.position),
                Quat::from_array(n.rotation).normalize(),
                Vec3::from(n.scale),
            );
            if let (0, Some(td)) = (i, transform) {
                // TransformData.Apply on the root (no parent: world = local)
                if let Some(v) = td.local_position.or(td.position) {
                    p = Vec3::from(v);
                }
                if let Some(v) = td.local_rotation.or(td.rotation) {
                    r = euler(v);
                }
                if let Some(v) = td.scale {
                    s = Vec3::from(v);
                }
            }
            local.push((p, r, s));
        }
        let animators: Vec<(usize, usize, HashMap<u32, usize>)> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let a = n.animator.as_ref()?;
                Some((i, a.controller?, a.paths.iter().copied().collect()))
            })
            .filter(|(i, _, _)| nodes[*i].animator.as_ref().is_some_and(|a| a.enabled))
            .collect();
        let (slot_materials, rend_nodes, color_nodes) = self.clip_driven_renderers(&animators);
        let instance = self.instances.len();
        self.build_renderer_draws(
            device,
            instance,
            &nodes,
            &slot_materials,
            &rend_nodes,
            &color_nodes,
        );
        let psys = self.build_particles(
            device,
            instance,
            &nodes,
            asset,
            &slot_materials,
            &rend_nodes,
        );
        self.add_particle_physics(instance, &nodes, asset);
        let count = nodes.len();
        self.instances.push(Instance {
            active: nodes.iter().map(|n| n.active).collect(),
            nodes,
            start,
            lead: None,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local,
            world: vec![Mat4::IDENTITY; count],
            rotation: vec![Quat::IDENTITY; count],
            overrides: vec![Vec::new(); count],
            slots: vec![Vec::new(); count],
            animators,
            particles: psys,
            machines: Vec::new(),
            root_now: (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
            moving: Vec::new(),
            camera_values: Vec::new(),
            renderer_enabled: Vec::new(),
            light_values: Vec::new(),
            graphics: Vec::new(),
        });
        self.plan_animators(instance, &[], bsr_vivify::runtime::animator::MAX_HORIZON);
        self.register_cameras_and_probes(device, instance);
        instance
    }

    fn clip_driven_renderers(
        &self,
        animators: &[(usize, usize, HashMap<u32, usize>)],
    ) -> (SlotMaterials, NodeSet, NodeSet) {
        let mut slot_materials: SlotMaterials = HashMap::new();
        let mut rend_nodes = NodeSet::new();
        let mut color_nodes = NodeSet::new();
        for (_, ci, paths) in animators {
            for layer in &self.pack.tables.controllers[*ci].layers {
                for st in &layer.states {
                    let Some(clip) = st.clip.map(|c| &self.pack.tables.clips[c]) else {
                        continue;
                    };
                    for cv in clip
                        .curves
                        .iter()
                        .filter(|c| c.target == AnimTarget::MaterialSlot)
                    {
                        let Some(&node) = paths.get(&cv.path) else {
                            continue;
                        };
                        let e = slot_materials.entry((node, cv.comp as usize)).or_default();
                        e.extend(clip.pptr.iter().flatten().copied());
                    }
                    rend_nodes.extend(
                        clip.curves
                            .iter()
                            .filter(|c| c.target == AnimTarget::RendererEnabled)
                            .filter_map(|c| paths.get(&c.path).copied()),
                    );
                    color_nodes.extend(
                        clip.curves
                            .iter()
                            .filter(|c| c.target == AnimTarget::GraphicColor)
                            .filter_map(|c| paths.get(&c.path).copied()),
                    );
                }
            }
        }
        (slot_materials, rend_nodes, color_nodes)
    }

    fn build_renderer_draws(
        &mut self,
        device: &wgpu::Device,
        instance: usize,
        nodes: &[pack::Node],
        slot_materials: &SlotMaterials,
        rend_nodes: &NodeSet,
        color_nodes: &NodeSet,
    ) {
        for (ni, n) in nodes.iter().enumerate() {
            for (ri, r) in n.renderers.iter().enumerate() {
                if r.kind == "particles" || (!r.enabled && !rend_nodes.contains(&ni)) {
                    continue;
                }
                if let Some(settings) = r.trail.as_ref().filter(|_| r.kind == "trail") {
                    self.line_trails
                        .push(LineTrail::new(instance, ni, ri, settings));
                    continue;
                }
                let mesh = match (&r.mesh, &r.skinned) {
                    (Some(MeshRef::Bundle(m)), _) => Some(*m),
                    (Some(MeshRef::Builtin(b)), _) => self.builtin.get(b).copied(),
                    (Some(MeshRef::Game(g)), _) => self.game_meshes.get(g).copied(),
                    (None, Some(s)) => Some(s.mesh),
                    _ => None,
                };
                let Some(mesh) = mesh else {
                    self.log.push(format!(
                        "renderer on {:?}: no mesh drawn ({:?}, skinned {})",
                        n.name,
                        r.mesh,
                        r.skinned.is_some()
                    ));
                    continue;
                };
                let subs = self.meshes[mesh].submeshes.len();
                if subs == 0 {
                    self.log.push(format!(
                        "renderer on {:?}: mesh {mesh} has no submesh",
                        n.name
                    ));
                    continue;
                }
                let mesh = match &r.mesh {
                    Some(MeshRef::Bundle(m))
                        if r.graphic.is_some() && color_nodes.contains(&ni) =>
                    {
                        self.graphic_mesh(device, instance, ni, ri, *m)
                    }
                    _ => mesh,
                };
                // a SkinnedMeshRenderer whose mesh has no bone weights draws it unskinned, at its
                // own transform
                let skin = match (&r.mesh, &r.skinned) {
                    (None, Some(s))
                        if self
                            .pack
                            .tables
                            .meshes
                            .get(s.mesh)
                            .is_some_and(|m| m.skin.is_some()) =>
                    {
                        self.skinned.push(SkinnedSlot {
                            instance,
                            node: ni,
                            mesh,
                            bones: s.bones.clone(),
                            root: s.root,
                            base: None,
                        });
                        Some(self.skinned.len() - 1)
                    }
                    _ => None,
                };
                let faces: Vec<(usize, &[Option<usize>])> = if r.frames.is_empty() {
                    vec![(mesh, r.materials.as_slice())]
                } else {
                    r.frames
                        .iter()
                        .map(|f| (f.mesh, f.materials.as_slice()))
                        .collect()
                };
                for (mesh, materials) in faces {
                    let face = DrawSource {
                        instance,
                        node: ni,
                        renderer: ri,
                        mesh,
                        submesh: 0,
                        slot: 0,
                        skin,
                        sorting_order: r.sorting_order,
                    };
                    self.build_slot_draws(device, face, n, r, materials, slot_materials);
                }
            }
        }
    }

    fn build_slot_draws(
        &mut self,
        device: &wgpu::Device,
        face: DrawSource,
        n: &pack::Node,
        r: &pack::Renderer,
        materials: &[Option<usize>],
        slot_materials: &SlotMaterials,
    ) {
        let mesh = face.mesh;
        let subs = self.meshes[mesh].submeshes.len();
        if subs == 0 {
            return;
        }
        for (si, mat) in materials.iter().enumerate() {
            let mut options: Vec<usize> = mat.iter().copied().collect();
            if let Some(extra) = slot_materials.get(&(face.node, si)) {
                options.extend(extra.iter().copied());
            }
            if let (0, Some(g)) = (si, &r.graphic) {
                options.extend(g.sprites.iter().map(|&(_, m)| m));
            }
            options.sort();
            options.dedup();
            // extra materials past the submeshes draw the last submesh again (Unity)
            let submesh = si.min(subs - 1);
            // one draw reading past its index buffer makes WebGPU reject the frame's
            // command buffer
            let (first, count, _) = self.meshes[mesh].submeshes[submesh];
            let have = self.meshes[mesh].index_count;
            if first as u64 + count as u64 > have as u64 {
                let line = format!("mesh {mesh} ({:?}): submesh {submesh} reads indices {first}..{} of {have}: not drawn", self.pack.tables.meshes.get(mesh).map_or("built-in", |m| m.name.as_str()), first as u64 + count as u64);
                let tag = format!("mesh {mesh} (");
                if !self.log.iter().any(|l| l.starts_with(&tag)) {
                    log::warn!("Vivify: {line}");
                    self.log.push(line);
                }
                continue;
            }
            // a point-list submesh draws only through a point-input geometry program
            let points = self
                .pack
                .tables
                .meshes
                .get(mesh)
                .and_then(|m| m.points.get(submesh))
                .copied()
                .unwrap_or(false);
            let source = DrawSource {
                submesh,
                slot: si,
                ..face
            };
            for mat in options {
                self.build_material_draws(device, &source, &n.name, mat, points);
            }
        }
    }

    fn build_material_draws(
        &mut self,
        device: &wgpu::Device,
        source: &DrawSource,
        name: &str,
        mat: usize,
        points: bool,
    ) {
        if let Some(game) = self.game_material(mat) {
            self.game_slots.push(GameSlot {
                instance: source.instance,
                node: source.node,
                renderer: source.renderer,
                mesh: source.mesh,
                submesh: source.submesh,
                slot: source.slot,
                skin: source.skin,
                material: mat,
                game,
            });
            return;
        }
        let point_ok = |r: &Self, program: usize| {
            !points
                || r.pack.tables.programs[program]
                    .reflection
                    .geometry
                    .as_ref()
                    .is_some_and(|g| g.primitive_vertices == 1 && g.tess.is_none())
        };
        let (passes, queue) = (
            self.pack.tables.materials[mat].passes.clone(),
            self.pack.tables.materials[mat].queue,
        );
        for (pi, pass) in passes.into_iter().enumerate() {
            let vl = !pass.variants.is_empty() && self.vertex_light_reachable();
            for (program, variant) in self.pass_programs(mat, &pass, vl) {
                if self.programs.get(program).is_none_or(|p| p.is_none()) {
                    self.log.push(format!(
                        "renderer on {:?}: material {:?} pass {pi} program {program} not created",
                        name, self.pack.tables.materials[mat].name
                    ));
                    continue;
                }
                if !point_ok(self, program) {
                    self.log.push(format!("renderer on {:?}: material {:?} pass {pi} on a point list without a point-input geometry program: not drawn", name, self.pack.tables.materials[mat].name));
                    continue;
                }
                let draw = self.mesh_draw(device, source, mat, queue, program, pass.state.clone());
                self.draws.push(Draw {
                    pass: pi,
                    variant,
                    ..draw
                });
            }
        }
        let flat = |r: &Self, program: usize| {
            r.programs.get(program).is_some_and(|p| p.is_some())
                && r.pack.tables.programs[program]
                    .reflection
                    .geometry
                    .is_none()
        };
        let m = &self.pack.tables.materials[mat];
        let casters = [
            m.caster
                .clone()
                .filter(|_| self.depth_used || self.local_shadows.used),
            m.cube_caster
                .clone()
                .filter(|_| self.local_shadows.cube_used),
        ];
        for (k, c) in casters.into_iter().enumerate() {
            let Some(c) = c.filter(|c| !points && flat(self, c.program)) else {
                continue;
            };
            let draw = self.mesh_draw(device, source, mat, queue, c.program, c.state);
            self.draws.push(Draw {
                pass: usize::MAX,
                caster: true,
                ..draw
            });
            if k == 1 {
                self.local_shadows.cube_casters.insert(self.draws.len() - 1);
            }
        }
        let adds = self.pack.tables.materials[mat].add.clone();
        for a in adds.into_iter().filter(|_| !points) {
            for (program, variant) in self.pass_programs(mat, &a.pass, false) {
                if !flat(self, program) {
                    continue;
                }
                let state = a.pass.state.clone();
                let draw = self.mesh_draw(device, source, mat, queue, program, state);
                let pass = self.pack.tables.materials[mat].passes.len();
                self.draws.push(Draw {
                    pass,
                    variant,
                    ..draw
                });
                self.add_draws.insert(self.draws.len() - 1);
                self.adds
                    .kinds
                    .insert(self.draws.len() - 1, (a.light, a.shadow));
            }
        }
        for (k, v) in self.pack.tables.materials[mat]
            .vertex_lit
            .clone()
            .into_iter()
            .enumerate()
        {
            if self.programs.get(v.program).is_some_and(|p| p.is_some())
                && point_ok(self, v.program)
            {
                let draw = self.mesh_draw(device, source, mat, queue, v.program, v.state);
                let pass = self.pack.tables.materials[mat].passes.len() + 1 + k;
                self.draws.push(Draw { pass, ..draw });
                self.vertex_lit_draws.insert(self.draws.len() - 1);
            }
        }
    }

    fn mesh_draw(
        &mut self,
        device: &wgpu::Device,
        source: &DrawSource,
        material: usize,
        queue: i64,
        program: usize,
        state: RenderStateDesc,
    ) -> Draw {
        let (blocks, group) = self.make_draw(device, program, material, Some(source.mesh));
        let key = state_key(&state);
        let screen = self.uses_screen(program);
        Draw {
            instance: source.instance,
            node: source.node,
            renderer: source.renderer,
            mesh: source.mesh,
            submesh: source.submesh,
            slot: source.slot,
            material,
            program,
            state,
            state_key: key,
            queue,
            sorting_order: source.sorting_order,
            blocks,
            group,
            particle: None,
            pipe: None,
            pass: 0,
            screen,
            skin: source.skin,
            caster: false,
            variant: None,
            probe: None,
            mirror: false,
        }
    }

    fn add_particle_physics(&mut self, instance: usize, nodes: &[pack::Node], asset: &str) {
        for (ni, n) in nodes.iter().enumerate() {
            let Some(ff) = n.force_field.as_ref().filter(|f| f.enabled) else {
                continue;
            };
            let params = std::rc::Rc::new(bsr_particles::field::FieldParams::parse(&ff.params));
            let line = format!(
                "force field {:?} of {asset}: {} not modelled",
                n.name,
                params.unported.join(", ")
            );
            if !params.unported.is_empty() && !self.log.contains(&line) {
                self.log.push(line);
            }
            self.field_nodes.push((instance, ni, params));
        }
        for n in nodes.iter() {
            let Some(c) = n.particle.as_ref().and_then(|p| {
                bsr_particles::collide::CollisionParams::parse(&p.tag["modules"]["CollisionModule"])
            }) else {
                continue;
            };
            let un = c.unported();
            let line = format!(
                "particle collisions of {asset}: {} not modelled",
                un.join(", ")
            );
            if !un.is_empty() && !self.log.contains(&line) {
                self.log.push(line);
            }
        }
        // ParticleIntersect skips triggers
        if self.pack.tables.prefabs.values().flatten().any(|n| {
            n.particle
                .as_ref()
                .is_some_and(|p| p.tag["modules"]["CollisionModule"]["type"].as_i64() == Some(1))
        }) {
            for (ni, n) in nodes.iter().enumerate() {
                for (ci, c) in n
                    .colliders
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.enabled && !c.trigger)
                {
                    if let Some(g) = self.collider_geom(c, asset) {
                        self.collider_nodes.push((instance, ni, ci, g));
                    }
                }
            }
        }
    }

    fn register_cameras_and_probes(&mut self, device: &wgpu::Device, instance: usize) {
        for (ni, n) in self.instances[instance].nodes.iter().enumerate() {
            if n.camera.as_ref().is_some_and(|c| c.target.is_some()) {
                self.cameras.push((instance, ni));
            }
        }
        let probes: Vec<(usize, pack::ReflectionProbe)> = self.instances[instance]
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(ni, n)| n.probe.clone().map(|p| (ni, p)))
            .collect();
        for (ni, p) in probes {
            self.add_probe(device, instance, ni, &p);
        }
        for di in 0..self.draws.len() {
            if self.draws[di].instance == instance
                && !self.draws[di].caster
                && self.pack.tables.programs[self.draws[di].program]
                    .reflection
                    .textures
                    .iter()
                    .any(|t| t.name == "unity_SpecCube0" && matches!(t.dim, TextureDimension::Cube))
            {
                self.cube_draws.push(di);
            }
        }
    }
}
