use super::*;

impl VivifyRenderer {
    pub fn encode_queues<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: std::ops::Range<i32>,
    ) {
        self.encode_queues_range(pass, queues, 0, usize::MAX);
    }

    pub fn encode_geometry(&self, encoder: &mut wgpu::CommandEncoder) {
        let t0 = clock_ms();
        self.encode_geo(encoder, &self.geo_main, None);
        self.encode_ms.set(self.encode_ms.get() + clock_ms() - t0);
    }

    pub fn encode_queues_range<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: std::ops::Range<i32>,
        from: usize,
        to: usize,
    ) {
        let t0 = clock_ms();
        let to = to.min(self.order.len());
        if from < to {
            self.encode_queues_inner(pass, queues, &self.order[from..to], false);
        }
        self.encode_ms.set(self.encode_ms.get() + clock_ms() - t0);
    }

    /// Unshadowed: the shadow mask is the main camera's.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_side(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: Mat4,
        half: [f32; 2],
        near: f32,
        far: f32,
        eye: Vec3,
        size: [u32; 2],
    ) -> Vec<usize> {
        let Some(main) = self.inputs else {
            return Vec::new();
        };
        let t0 = clock_ms();
        let time = self.last_time;
        let shadow = self.shadow.take();
        if shadow.is_some() {
            self.update_switches(time);
        }
        let culled = self.culled_prefabs(time);
        let mut sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                !self.draws[di].caster
                    && !self.draws[di].screen
                    && self.draw_shows(di, &culled, true)
                    && self.on_main_layers(di)
                    && !self.reads_depth_texture(self.draws[di].program)
            })
            .collect();
        let fwd = Vec3::new(view.x_axis.z, view.y_axis.z, view.z_axis.z);
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - eye).dot(fwd));
        for &di in &sel {
            if self.draws[di].pipe.is_none() {
                let k = self.draws[di].pipe_key(self.samples);
                if !self.pipelines.contains_key(&k) {
                    self.note_late(&k, time);
                }
                self.draws[di].pipe = self.pipeline_for(device, &k);
            }
        }
        sel.retain(|&di| self.draws[di].pipe.is_some());
        let (n, f) = (near, far.max(near * 1.001));
        let proj_gl = gl_ortho(half[0], half[1], n, f);
        let inp = FrameInputs {
            view_rh: Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view,
            proj_gl,
            eye,
            near: n,
            far: f,
            ortho: [half[0], half[1], 0.0, 1.0],
            ..main
        };
        self.fill_draws(queue, &sel, &inp, size);
        if let Some(psys) = self.particle_expander.as_mut() {
            let right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
            let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
            psys.run_view(device, queue, right, up, fwd, eye, half[0]);
        }
        let geo_sel: Vec<usize> = sel
            .iter()
            .copied()
            .filter(|&di| {
                self.pack.tables.programs[self.draws[di].program]
                    .reflection
                    .geometry
                    .is_some()
            })
            .collect();
        let geo = self.geo_ready(device, queue, &geo_sel);
        self.encode_geo(encoder, &geo, None);
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[size[1] as f32, 1.0, 0.0, 0.0]),
        );
        self.shadow = shadow;
        if self.shadow.is_some() {
            self.update_switches(time);
        }
        self.frame_cost.push(("side view", clock_ms() - t0));
        sel
    }

    pub fn encode_side_queues<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: std::ops::Range<i32>,
        order: &[usize],
    ) {
        let mut last = (usize::MAX, usize::MAX);
        for &i in order {
            let d = &self.draws[i];
            if (d.queue as i32) < queues.start || (d.queue as i32) >= queues.end {
                continue;
            }
            let Some(pi) = d.pipe else { continue };
            self.encode_draw(pass, i, pi, &mut last);
        }
    }

    pub(in crate::vivify) fn encode_queues_inner<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        queues: std::ops::Range<i32>,
        order: &[usize],
        casters: bool,
    ) {
        let mut last = (usize::MAX, usize::MAX);
        for &i in order {
            let d = &self.draws[i];
            if d.caster != casters
                || (d.queue as i32) < queues.start
                || (d.queue as i32) >= queues.end
                || !self.visible.get(i).copied().unwrap_or(false)
            {
                continue;
            }
            let Some(pi) = d.pipe else { continue };
            // a ForwardAdd draw: once per per-pixel light reaching it, each with its regions
            if let Some(ks) = self.add_lit.get(&i) {
                for &k in ks {
                    if let Some((_, g)) = self.probe_groups.get(&(i, ADD_FACE + k)) {
                        self.encode_draw_with(pass, i, pi, &mut last, g);
                    }
                }
                continue;
            }
            self.encode_draw(pass, i, pi, &mut last);
        }
    }

    pub(in crate::vivify) fn encode_draw<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        i: usize,
        pi: usize,
        last: &mut (usize, usize),
    ) {
        self.encode_draw_with(pass, i, pi, last, &self.draws[i].group);
    }

    pub(in crate::vivify) fn encode_draw_with<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        i: usize,
        pi: usize,
        last: &mut (usize, usize),
        group: &'p wgpu::BindGroup,
    ) {
        let d = &self.draws[i];
        let (vb, ib, first, count, base, geometry) = match (d.particle, d.skin) {
            (Some(p), _) => {
                let Some((Some(vb), Some(ib))) = self
                    .particle_expander
                    .as_ref()
                    .map(|x| (&x.vertices, &x.indices))
                else {
                    return;
                };
                let (first, count) = self.particle_slots[p].range;
                (vb, ib, first, count, 0, usize::MAX - 1)
            }
            (None, Some(s)) => {
                let (Some(vb), Some(b)) = (
                    self.skin_expander
                        .as_ref()
                        .and_then(|x| x.vertices.as_ref()),
                    self.skinned[s].base,
                ) else {
                    return;
                };
                let mesh = &self.meshes[d.mesh];
                let Some(&(first, count, sub_base)) = mesh.submeshes.get(d.submesh) else {
                    return;
                };
                (
                    vb,
                    &mesh.index_buffer,
                    first,
                    count,
                    sub_base + b as i32,
                    usize::MAX - 2 - s,
                )
            }
            (None, None) => {
                let mesh = &self.meshes[d.mesh];
                let Some(&(first, count, base)) = mesh.submeshes.get(d.submesh) else {
                    return;
                };
                (
                    &mesh.vertex_buffer,
                    &mesh.index_buffer,
                    first,
                    count,
                    base,
                    d.mesh,
                )
            }
        };
        // Dawn warns of empty draws
        if count == 0 {
            return;
        }
        let geometry_records = match &self.pack.tables.programs[d.program].reflection.geometry {
            Some(g) => match self.geo_out.get(&i) {
                Some(o) if o.prims > 0 && o.sizing.is_none() => Some((
                    o.prims * g.vertices_per_triangle,
                    g.tess
                        .filter(|t| t.header_words >= 12 && o.tess)
                        .map(|t| (&o.buf, (t.header_words as u64 - 4) * 4)),
                )),
                _ => return,
            },
            None => None,
        };
        if pi != last.0 {
            pass.set_pipeline(&self.pipeline_list[pi]);
            last.0 = pi;
        }
        if let Some(st) = &d.state.stencil {
            pass.set_stencil_reference(st.reference as u32 & 0xff);
        }
        pass.set_bind_group(0, group, &[]);
        if let Some((vertices, indirect)) = geometry_records {
            match indirect {
                Some((buf, offset)) => pass.draw_indirect(buf, offset),
                None => pass.draw(0..vertices, 0..1),
            }
            last.1 = usize::MAX - 3;
            return;
        }
        if geometry != last.1 {
            pass.set_vertex_buffer(0, vb.slice(..));
            pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
            last.1 = geometry;
        }
        pass.draw_indexed(first..first + count, base, 0..1);
    }

    pub(in crate::vivify) fn fill_draws(
        &mut self,
        queue: &wgpu::Queue,
        sel: &[usize],
        inp: &FrameInputs,
        size: [u32; 2],
    ) {
        let fv = FrameValues::new(inp);
        let mut lighting = Lighting {
            light: self.light,
            ambient: self.ambient,
            vertex: self.vertex_lights,
            named: self.named_texels(),
            shadow: self.shadow_values(),
            world_to_light: Mat4::IDENTITY,
        };
        let mut arena = std::mem::take(&mut self.arena);
        let mut shared_done = vec![false; self.shared_blocks.len()];
        let mut overrides: Vec<&Override> = Vec::new();
        for &di in sel {
            if self.add_draws.contains(&di) {
                continue;
            }
            self.light_object(di, &mut lighting);
            let d = &self.draws[di];
            let inst = &self.instances[d.instance];
            // a particle renderer's geometry is world space; a skinned mesh's in its root bone's
            // space
            let object = match (d.particle, d.skin) {
                (Some(_), _) => Mat4::IDENTITY,
                (None, Some(s)) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                (None, None) => inst.world[d.node],
            };
            let d3d = self.pack.tables.programs[d.program].reflection.d3d;
            // the Animator's values above the object's MaterialPropertyBlock (the first match wins)
            overrides.clear();
            self.object_values(d, &mut overrides);
            let mut object_inv = None;
            let spec = self.spec_boxes(di);
            for b in &d.blocks {
                if let Some(si) = b.shared {
                    if std::mem::replace(&mut shared_done[si], true) {
                        continue;
                    }
                }
                fill_plan(
                    &self.plans[b.plan],
                    arena.bytes(b.region),
                    &fv,
                    inp,
                    d3d,
                    size,
                    object,
                    &mut object_inv,
                    &lighting,
                    &self.dynamic_values,
                    if b.shared.is_some() { &[] } else { &overrides },
                    &spec,
                );
            }
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }
}
