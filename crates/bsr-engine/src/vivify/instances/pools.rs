use super::*;

impl VivifyRenderer {
    pub(in crate::vivify) fn culled_prefabs(&self, time: f32) -> Vec<bool> {
        match self.skins.as_ref() {
            Some(s) => self
                .show
                .prefabs
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    self.active.get(i).copied().unwrap_or(false)
                        && !p.tracks.is_empty()
                        && s.main_culls(p.tracks.iter().map(String::as_str), time)
                })
                .collect(),
            None => Vec::new(),
        }
    }

    pub(in crate::vivify) fn pooled_from(&self) -> Vec<Option<f32>> {
        let mut from: Vec<Option<f32>> = vec![None; self.instances.len()];
        if let Some(skins) = self.skins.clone() {
            for (k, pool) in self.pools.iter().enumerate() {
                let asset = &skins.prefabs[k];
                let start = if skins.custom_object_prefab(k) {
                    f32::MIN
                } else {
                    f32::INFINITY
                };
                let t = skins
                    .show
                    .assigns
                    .iter()
                    .filter(|a| {
                        a.asset.as_deref() == Some(asset.as_str())
                            && !matches!(a.slot, PrefabSlot::TrailA | PrefabSlot::TrailB)
                    })
                    .map(|a| a.time)
                    .fold(start, f32::min);
                for &ii in pool {
                    from[ii] = t.is_finite().then_some(t);
                }
            }
            for (&(hand, _, material, _), &(ii, _)) in &self.trail_slots {
                let slot = if hand == 0 {
                    PrefabSlot::TrailA
                } else {
                    PrefabSlot::TrailB
                };
                let t = skins
                    .show
                    .assigns
                    .iter()
                    .filter(|a| {
                        a.slot == slot
                            && a.asset.as_ref().and_then(|x| skins.trail_materials.get(x))
                                == Some(&material)
                    })
                    .map(|a| a.time)
                    .fold(f32::INFINITY, f32::min);
                from[ii] = t.is_finite().then_some(t);
            }
        }
        from
    }

    pub(in crate::vivify) fn assign_objects(
        &mut self,
        device: &wgpu::Device,
        objects: &[SkinnedObject],
        active: &mut Vec<bool>,
    ) {
        let Some(skins) = self.skins.clone() else {
            return;
        };
        let mut used = vec![0usize; self.pools.len()];
        self.follow.clear();
        for o in objects {
            let Some(asset) = skins.prefabs.get(o.prefab) else {
                continue;
            };
            let k = used[o.prefab];
            used[o.prefab] += 1;
            if k >= self.pools[o.prefab].len() {
                let draws_before = self.draws.len();
                let ii = self.build_instance_of(device, asset, o.start, None);
                self.order.extend(draws_before..self.draws.len());
                self.pools[o.prefab].push(ii);
                active.resize(self.instances.len(), false);
            }
            let ii = self.pools[o.prefab][k];
            if self.follow.len() <= ii {
                self.follow.resize(ii + 1, None);
            }
            self.follow[ii] = o.follow;
            let inst = &mut self.instances[ii];
            inst.parent = o.parent;
            inst.start = o.start;
            inst.mpb.clear();
            inst.mpb
                .extend(o.mpb.iter().map(|(n, v)| (n.to_string(), *v, 0xf, false)));
            inst.values.clear();
            inst.values.extend(
                o.values
                    .iter()
                    .map(|(n, v)| (n.to_string(), *v, 0xf, false)),
            );
            for (n, v) in &self.mpb_override {
                for e in inst
                    .mpb
                    .iter_mut()
                    .chain(inst.values.iter_mut())
                    .filter(|e| e.0 == *n)
                {
                    e.1 = *v;
                }
            }
            active[ii] = true;
        }
    }

    /// Vivify prewarms its pools.
    pub(in crate::vivify) fn prewarm_pools(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(skins) = self.skins.clone() else {
            return;
        };
        self.pools = vec![Vec::new(); skins.prefabs.len()];
        for (k, asset) in skins.prefabs.iter().enumerate() {
            let ii = self.build_instance_of(device, asset, 0.0, None);
            self.pools[k].push(ii);
        }
        let mut trails: Vec<(usize, usize, usize, usize)> = Vec::new();
        for a in &skins.show.assigns {
            let hand = match a.slot {
                PrefabSlot::TrailA => 0,
                PrefabSlot::TrailB => 1,
                _ => continue,
            };
            let (Some(asset), Some(p)) = (&a.asset, &a.trail) else {
                continue;
            };
            if let Some(&m) = skins.trail_materials.get(asset) {
                trails.push((hand, 0, m, p.granularity.max(0) as usize));
            }
        }
        for (hand, list) in skins
            .custom_trails
            .iter()
            .flat_map(|c| c.iter().enumerate())
        {
            for (slot, t) in list.iter().enumerate() {
                if let Some(m) = t.material {
                    trails.push((hand, slot, m, bsr_game::objects::saber_trail::GRANULARITY));
                }
            }
        }
        trails.sort();
        trails.dedup();
        for (hand, slot, material, granularity) in trails {
            self.trail_slot(device, queue, hand, slot, material, granularity);
        }
    }

    fn trail_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hand: usize,
        slot: usize,
        material: usize,
        granularity: usize,
    ) -> (usize, usize) {
        if let Some(&s) = self.trail_slots.get(&(hand, slot, material, granularity)) {
            return s;
        }
        let rows = granularity.max(2);
        let vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vivify saber trail"),
            size: (rows * 3) as u64 * STRIDE,
            usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let indices = bsr_game::objects::saber_trail::trail_indices_for(rows);
        let ib = crate::gpu::create_buffer_init(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("vivify saber trail"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE,
            },
        );
        self.meshes.push(GpuMesh {
            vertex_buffer: vb,
            index_buffer: ib,
            submeshes: vec![(0, indices.len() as u32, 0)],
            bounds: (Vec3::ZERO, Vec3::ZERO),
            index_count: indices.len() as u32,
        });
        let mesh = self.meshes.len() - 1;
        // the SaberTrailRenderer's mesh is world space
        let node: bsr_vivify::pack::Node = serde_json::from_value(serde_json::json!({
            "name": format!("FollowedSaberTrail {hand}"), "parent": null, "active": true, "position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0, 1.0],
            "scale": [1.0, 1.0, 1.0], "renderers": [], "animator": null, "other": []
        }))
        .expect("a trail node");
        let instance = self.instances.len();
        self.instances.push(Instance {
            nodes: vec![node],
            start: 0.0,
            lead: None,
            parent: Mat4::IDENTITY,
            mpb: Vec::new(),
            values: Vec::new(),
            local: vec![(Vec3::ZERO, Quat::IDENTITY, Vec3::ONE)],
            active: vec![true],
            world: vec![Mat4::IDENTITY],
            rotation: vec![Quat::IDENTITY],
            overrides: vec![Vec::new()],
            slots: vec![Vec::new()],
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
        let (passes, queue) = (
            self.pack.tables.materials[material].passes.clone(),
            self.pack.tables.materials[material].queue,
        );
        let first = self.draws.len();
        for (pi, pass) in passes.into_iter().enumerate() {
            if self.programs.get(pass.program).is_none_or(|p| p.is_none()) {
                continue;
            }
            let (blocks, group) = self.make_draw(device, pass.program, material, Some(mesh));
            let sk = state_key(&pass.state);
            let screen = self.uses_screen(pass.program);
            self.draws.push(Draw {
                instance,
                node: 0,
                renderer: usize::MAX,
                mesh,
                submesh: 0,
                slot: 0,
                material,
                program: pass.program,
                state: pass.state.clone(),
                state_key: sk,
                queue,
                sorting_order: 0,
                blocks,
                group,
                particle: None,
                pipe: None,
                pass: pi,
                screen,
                skin: None,
                caster: false,
                variant: None,
                probe: None,
                mirror: false,
            });
        }
        self.order.extend(first..self.draws.len());
        self.trail_slots
            .insert((hand, slot, material, granularity), (instance, mesh));
        (instance, mesh)
    }

    /// MaterialColorer.SetColor for every colorer of a .saber2.
    pub(crate) fn set_tints(&mut self, scheme: &crate::objects::colors::SchemeColors) {
        let Some(info) = self.pack.tables.saber.as_ref() else {
            return;
        };
        for (material, tint) in &info.tints {
            let value = (tint.property.clone(), scheme.tint(tint), 0xf, false);
            let list = self.tints.entry(*material).or_default();
            match list.iter_mut().find(|o| o.0 == tint.property) {
                Some(slot) => *slot = value,
                None => list.push(value),
            }
        }
    }

    pub(crate) fn set_trail_clamp(&mut self, device: &wgpu::Device, on: bool) {
        let want: Vec<usize> = match self.skins.as_ref().filter(|_| on) {
            Some(skins) => skins
                .custom_trails
                .iter()
                .flatten()
                .flatten()
                .filter_map(|t| t.material)
                .filter_map(|m| {
                    self.pack.tables.materials[m]
                        .textures
                        .iter()
                        .find(|t| t.name == "_MainTex")
                        .and_then(|t| t.texture)
                })
                .collect(),
            None => Vec::new(),
        };
        if want.iter().all(|t| self.clamped.contains_key(t))
            && self.clamped.keys().all(|t| want.contains(t))
        {
            return;
        }
        let changed: Vec<usize> = self.clamped.keys().copied().chain(want.clone()).collect();
        self.clamped = want
            .into_iter()
            .filter_map(|t| {
                let texture = self.pack.tables.textures.get(t)?;
                Some((
                    t,
                    crate::vivify::resources::sampler_with_wrap(device, texture, [1; 3]),
                ))
            })
            .collect();
        for i in 0..self.draws.len() {
            let m = self.draws[i].material;
            if self.pack.tables.materials[m]
                .textures
                .iter()
                .any(|t| t.texture.is_some_and(|t| changed.contains(&t)))
            {
                self.regroup(device, i);
            }
        }
    }

    pub(in crate::vivify) fn assign_trails(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        trails: &[SkinnedTrail],
        active: &mut Vec<bool>,
    ) {
        for tr in trails {
            let (ii, mesh) =
                self.trail_slot(device, queue, tr.hand, tr.slot, tr.material, tr.granularity);
            active.resize(self.instances.len(), false);
            let mut v = vec![0f32; tr.rows.len() * 46];
            for (k, r) in tr.rows.iter().enumerate() {
                let x = &mut v[k * 46..k * 46 + 46];
                x[0..3].copy_from_slice(&r.position.to_array());
                x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
                x[10..14].copy_from_slice(&r.color.to_array());
                x[14..18].copy_from_slice(&[r.uv.x, r.uv.y, 0.0, 1.0]);
                for j in 1..8 {
                    x[14 + 4 * j + 3] = 1.0;
                }
            }
            let cap = (self.meshes[mesh].vertex_buffer.size() / STRIDE) as usize;
            let n = tr.rows.len().min(cap);
            queue.write_buffer(
                &self.meshes[mesh].vertex_buffer,
                0,
                bytemuck::cast_slice(&v[..n * 46]),
            );
            let inst = &mut self.instances[ii];
            inst.mpb.clear();
            inst.mpb.extend(
                tr.mpb
                    .iter()
                    .map(|(name, value)| (name.to_string(), *value, 0xf, false)),
            );
            active[ii] = true;
        }
    }
}
