use super::*;

impl VivifyRenderer {
    /// Unity's probe per renderer; no blend with a second probe.
    pub(in crate::vivify) fn update_probe_bindings(&mut self, device: &wgpu::Device, t: f32) {
        if self.cube_draws.is_empty() {
            return;
        }
        let mut live: Vec<(usize, Vec3, Vec3, i64, f32)> = Vec::new();
        for k in 0..self.probes.len() {
            if !self.probe_live(k, t) {
                continue;
            }
            let g = &self.probes[k];
            let inst = &self.instances[g.instance];
            let Some(p) = inst.nodes[g.node].probe.as_ref() else {
                continue;
            };
            let c = inst.world[g.node].w_axis.truncate() + Vec3::from(p.box_offset);
            let h = Vec3::from(p.box_size).abs() * 0.5;
            live.push((k, c - h, c + h, p.importance, 8.0 * h.x * h.y * h.z));
        }
        for n in 0..self.cube_draws.len() {
            let di = self.cube_draws[n];
            if !self.visible.get(di).copied().unwrap_or(false) {
                continue;
            }
            let d = &self.draws[di];
            let pos = self.instances[d.instance]
                .world
                .get(d.node)
                .map_or(Vec3::ZERO, |w| w.w_axis.truncate());
            let pick = pick_probe(pos, &live);
            if pick != d.probe {
                self.draws[di].probe = pick;
                self.regroup(device, di);
            }
        }
    }

    /// EveryFrame every frame, OnAwake once, ViaScripting never; time slicing not modelled
    pub(in crate::vivify) fn render_probes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        time: f32,
        main_height: u32,
    ) {
        self.probe_frames.clear();
        let mut any = false;
        for k in 0..self.probes.len() {
            if self.probes[k].cube.is_none() || !self.probe_live(k, time) {
                continue;
            }
            let g = &self.probes[k];
            let Some(p) = self.instances[g.instance].nodes[g.node].probe.clone() else {
                continue;
            };
            match p.refresh {
                1 => {}
                0 if g.rendered.is_nan() => {}
                _ => continue,
            }
            self.render_probe(device, queue, main, k, &p, time);
            any = true;
        }
        if any {
            queue.write_buffer(
                &self.frame_main,
                0,
                bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]),
            );
        }
    }

    /// GameCore has no skybox: cleared to the background colour; particles keep the main
    /// billboards.
    fn render_probe(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        k: usize,
        p: &pack::ReflectionProbe,
        time: f32,
    ) {
        let t0 = clock_ms();
        let (ii, ni, size, format) = (
            self.probes[k].instance,
            self.probes[k].node,
            self.probes[k].size,
            self.probes[k].format,
        );
        let pos = self.instances[ii].world[ni].w_axis.truncate();
        let mask = p.culling_mask;
        let mut sel: Vec<usize> = self.with_plain_camera(|| {
            (0..self.draws.len())
                .filter(|&di| {
                    let d = &self.draws[di];
                    let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                    // the probe camera keeps the global `_CameraDepthTexture`: the last camera's
                    !d.caster
                        && (!d.screen || self.screen_only_depth(d.program))
                        && (mask >> layer) & 1 != 0
                        && self.draw_shows(di, &[], true)
                })
                .collect()
        });
        self.sort_by_queue(&mut sel, |di| (self.draw_origin(di) - pos).length_squared());
        if p.clear == 1 {
            let sky = match self.show.value(&Target::RenderSettings, "skybox", time) {
                Some(PropValue::Texture(name)) => self
                    .pack
                    .tables
                    .material_names
                    .get(&name)
                    .and_then(|m| self.skies.iter().find(|s| s.0 == *m))
                    .cloned(),
                _ => None,
            };
            if let Some((_, ii, draws)) = sky {
                let r = 1.8 * p.far.max(p.near.max(1e-4) * 1.001);
                self.instances[ii].world[0] =
                    Mat4::from_scale_rotation_translation(Vec3::splat(r), Quat::IDENTITY, pos);
                sel.splice(0..0, draws);
            }
        }
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let key = PipeKey {
                program: self.draws[di].program,
                state: self.draws[di].key_state(),
                target: TargetKind::Probe(format),
                samples: 1,
            };
            if !self.pipelines.contains_key(&key) {
                self.note_late(&key, time);
            }
            if let Some(pi) = self.pipeline_for(device, &key) {
                pipes.push((di, pi));
            }
        }
        let near = p.near.max(1e-4);
        let far = p.far.max(near * 1.001);
        let proj_gl = gl_perspective(1.0, 1.0, near, far);
        let g = crate::env::gamma_to_linear;
        let bg = p.background;
        let clear = wgpu::Color {
            r: g(bg[0]) as f64,
            g: g(bg[1]) as f64,
            b: g(bg[2]) as f64,
            a: bg[3] as f64,
        };
        let drawn: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let geo = self.geo_ready(device, queue, &drawn);
        let (adds, drawn): (Vec<usize>, Vec<usize>) = drawn
            .into_iter()
            .partition(|di| self.add_draws.contains(di));
        for &di in &drawn {
            for face in 0..6u8 {
                self.ensure_probe_group(device, di, face);
            }
        }
        let add_jobs: Vec<Vec<(usize, u8, u8)>> = (0..6u8)
            .map(|face| {
                adds.iter()
                    .filter_map(|&di| Some((di, self.add_lit.get(&di)?)))
                    .flat_map(|(di, ks)| ks.iter().map(move |&k| (di, k)))
                    .map(|(di, k)| (di, k, PROBE_ADD_FACE + face * MAX_PIXEL_LIGHTS as u8 + k))
                    .collect()
            })
            .collect();
        for &(di, k, key) in add_jobs.iter().flatten() {
            self.rebind_add_face(device, di, k, key);
        }
        // a probe's own users sample the default reflection while it renders
        let own_adds: HashMap<(usize, u8), wgpu::BindGroup> = add_jobs
            .iter()
            .flatten()
            .filter(|&&(di, _, _)| self.draws[di].probe == Some(k))
            .map(|&(di, _, key)| {
                let regions = &self.probe_groups[&(di, key)].0;
                let group = self.probe_face_group_for(device, di, regions, key, false, None);
                ((di, key), group)
            })
            .collect();
        for &di in drawn.iter().filter(|&&di| self.draws[di].probe == Some(k)) {
            for face in 0..6u8 {
                if !self.probe_own.contains_key(&(di, face)) {
                    let regions = &self.probe_groups[&(di, face)].0;
                    let group = self.probe_face_group_for(device, di, regions, face, false, None);
                    self.probe_own.insert((di, face), group);
                }
            }
        }
        let inps: Vec<FrameInputs> = (0..6)
            .map(|face| FrameInputs {
                // kCubemapOrthoBases (UnityPlayer 1.44.1): each face's camera has the opposite up
                view_rh: Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0)) * cube_face_view(face, pos),
                proj_gl,
                eye: pos,
                near,
                far,
                ..*main
            })
            .collect();
        let f0 = clock_ms();
        self.fill_probe_faces(queue, &drawn, &inps, [size, size], 0, &|_, _| {});
        for (jobs, inp) in add_jobs.iter().zip(&inps) {
            self.fill_add_jobs(queue, jobs, inp, [size, size]);
        }
        let fill_ms = clock_ms() - f0;
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[size as f32, -1.0, 0.0, 0.0]),
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify reflection probe"),
        });
        for face in 0..6usize {
            self.encode_geo(&mut enc, &geo, Some(face as u8));
            let probe = &self.probes[k];
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify reflection probe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &probe.faces[face],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: probe.depth.as_ref().map(|v| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view: v,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }
                }),
                ..Default::default()
            });
            let mut last = (usize::MAX, usize::MAX);
            for &(di, pi) in &pipes {
                if self.add_draws.contains(&di) {
                    for &l in self.add_lit.get(&di).into_iter().flatten() {
                        let key = PROBE_ADD_FACE + face as u8 * MAX_PIXEL_LIGHTS as u8 + l;
                        let group = own_adds
                            .get(&(di, key))
                            .unwrap_or(&self.probe_groups[&(di, key)].1);
                        self.encode_draw_with(&mut pass, di, pi, &mut last, group);
                    }
                    continue;
                }
                let group = match self.draws[di].probe == Some(k) {
                    true => &self.probe_own[&(di, face as u8)],
                    false => &self.probe_groups[&(di, face as u8)].1,
                };
                self.encode_draw_with(&mut pass, di, pi, &mut last, group);
            }
        }
        self.convolve_probe(device, queue, &mut enc, k);
        queue.submit(Some(enc.finish()));
        self.probes[k].rendered = time;
        self.probe_frames
            .push((k, pipes.len(), clock_ms() - t0, fill_ms));
    }

    pub(in crate::vivify) fn ensure_probe_group(
        &mut self,
        device: &wgpu::Device,
        di: usize,
        face: u8,
    ) {
        if self.probe_groups.contains_key(&(di, face)) {
            return;
        }
        let sizes: Vec<usize> = self.draws[di]
            .blocks
            .iter()
            .map(|b| self.plans[b.plan].size)
            .collect();
        let regions: Vec<Region> = sizes.iter().map(|&s| self.arena.alloc(device, s)).collect();
        let group = self.probe_face_group(device, di, &regions, face, false);
        if self.geo_out.contains_key(&di) {
            let g = self.probe_face_group(device, di, &regions, face, true);
            self.geo_faces.insert((di, face), g);
        }
        self.probe_groups.insert((di, face), (regions, group));
    }

    pub(in crate::vivify) fn probe_face_group(
        &self,
        device: &wgpu::Device,
        di: usize,
        regions: &[Region],
        face: u8,
        compute: bool,
    ) -> wgpu::BindGroup {
        self.probe_face_group_for(device, di, regions, face, compute, self.draws[di].probe)
    }

    fn probe_face_group_for(
        &self,
        device: &wgpu::Device,
        di: usize,
        regions: &[Region],
        face: u8,
        compute: bool,
        probe: Option<usize>,
    ) -> wgpu::BindGroup {
        let d = &self.draws[di];
        let res: Vec<(u32, wgpu::BindingResource)> = d
            .blocks
            .iter()
            .zip(regions)
            .map(|(b, r)| (b.binding, self.arena.binding(*r)))
            .collect();
        self.make_group_with(
            device,
            d.program,
            Some(d.material),
            res,
            &self.frame_main,
            None,
            d.particle.is_none().then_some(d.mesh),
            probe,
            self.geo_out.get(&di).map(|g| &g.buf),
            compute,
            self.add_light_textures(di, face),
        )
    }

    pub(in crate::vivify) fn fill_probe_faces(
        &mut self,
        queue: &wgpu::Queue,
        sel: &[usize],
        inps: &[FrameInputs],
        size: [u32; 2],
        first_face: u8,
        face_lighting: &dyn Fn(&mut Lighting, usize),
    ) {
        let mut lighting = self.lighting();
        let mut arena = std::mem::take(&mut self.arena);
        let mut overrides: Vec<&Override> = Vec::new();
        for (k, inp) in inps.iter().enumerate() {
            let face = first_face as usize + k;
            face_lighting(&mut lighting, k);
            let fv = FrameValues::new(inp);
            for &di in sel {
                self.light_object(di, &mut lighting);
                let d = &self.draws[di];
                let inst = &self.instances[d.instance];
                let object = match (d.particle, d.skin) {
                    (Some(_), _) => Mat4::IDENTITY,
                    (None, Some(s)) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                    (None, None) => inst.world[d.node],
                };
                let d3d = self.pack.tables.programs[d.program].reflection.d3d;
                overrides.clear();
                self.object_values(d, &mut overrides);
                let mut object_inv = None;
                let Some((regions, _)) = self.probe_groups.get(&(di, face as u8)) else {
                    continue;
                };
                let spec = self.spec_boxes(di);
                for (b, r) in d.blocks.iter().zip(regions) {
                    fill_plan(
                        &self.plans[b.plan],
                        arena.bytes(*r),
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
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }
}
