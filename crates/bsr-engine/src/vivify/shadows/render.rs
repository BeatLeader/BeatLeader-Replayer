use super::*;

/// AutoLight.cginc's shadow mask.
pub(in crate::vivify) const SHADOW_MASK_NAME: &str = "_ShadowMapTexture";

pub(in crate::vivify) const SHADOW_FACE: u8 = 16;

impl VivifyRenderer {
    pub(in crate::vivify) fn casts_shadows(&self, di: usize) -> bool {
        let d = &self.draws[di];
        d.caster
            && d.renderer != usize::MAX
            && self.instances[d.instance].nodes[d.node]
                .renderers
                .get(d.renderer)
                .is_some_and(|r| r.cast_shadows != 0)
    }

    pub(in crate::vivify) fn shadow_key(&self, di: usize) -> PipeKey {
        let d = &self.draws[di];
        let mut state = d.key_state();
        if self.instances[d.instance].nodes[d.node]
            .renderers
            .get(d.renderer)
            .is_some_and(|r| r.cast_shadows == 2)
        {
            state[9] &= !0xff;
        }
        PipeKey {
            program: d.program,
            state,
            target: TargetKind::Shadow,
            samples: 1,
        }
    }

    /// The main camera's culling is not applied.
    pub(in crate::vivify) fn render_shadows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        main: &FrameInputs,
        time: f32,
        main_height: u32,
    ) {
        let t0 = clock_ms();
        let Some(sf) = self.shadow.clone() else {
            self.shadow_stats = (0, 0.0);
            return;
        };
        if self.shadow_map.as_ref().is_none_or(|m| m.2 != sf.atlas) {
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify shadow map"),
                size: wgpu::Extent3d {
                    width: sf.atlas[0],
                    height: sf.atlas[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: shadows::SHADOW_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let v = t.create_view(&Default::default());
            self.shadow_map = Some((t, v, sf.atlas));
        }
        let sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| {
                let d = &self.draws[di];
                let layer = self.instances[d.instance].nodes[d.node].layer.min(31);
                self.casts_shadows(di)
                    && !self.local_shadows.cube_casters.contains(&di)
                    && (sf.mask >> layer) & 1 != 0
                    && self.draw_live(di, &[], true)
            })
            .collect();
        let mut pipes: Vec<(usize, usize)> = Vec::with_capacity(sel.len());
        for &di in &sel {
            let key = self.shadow_key(di);
            if !self.pipelines.contains_key(&key) {
                self.note_late(&key, time);
            }
            if let Some(pi) = self.pipeline_for(device, &key) {
                pipes.push((di, pi));
            }
        }
        let drawn: Vec<usize> = pipes.iter().map(|&(di, _)| di).collect();
        let n = sf.cascades.len().min(4);
        for &di in &drawn {
            for c in 0..n {
                self.ensure_probe_group(device, di, SHADOW_FACE + c as u8);
            }
        }
        let inps: Vec<FrameInputs> = sf
            .cascades
            .iter()
            .map(|c| FrameInputs {
                view_rh: c.view_rh,
                proj_gl: c.proj_gl,
                eye: c.eye,
                near: c.near,
                far: c.far,
                ..*main
            })
            .collect();
        let bias: Vec<[f32; 4]> = sf.cascades.iter().map(|c| c.bias).collect();
        let light = self.light;
        let face_lighting = |l: &mut Lighting, k: usize| {
            l.light = light;
            l.shadow[0] = bias[k];
        };
        self.fill_probe_faces(
            queue,
            &drawn,
            &inps,
            [sf.tile, sf.tile],
            SHADOW_FACE,
            &face_lighting,
        );
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[sf.tile as f32, 1.0, 0.0, 0.0]),
        );
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vivify shadow map"),
        });
        {
            let map = &self.shadow_map.as_ref().unwrap().1;
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: map,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            for (c, cas) in sf.cascades.iter().enumerate().take(n) {
                let (x, y, s) = (cas.tile[0], cas.tile[1], sf.tile);
                pass.set_viewport(x as f32, y as f32, s as f32, s as f32, 0.0, 1.0);
                // two or four cascades: each tile scissored one texel in (UnityPlayer
                // RenderShadowMaps)
                if n > 1 && s > 2 {
                    pass.set_scissor_rect(x + 1, y + 1, s - 2, s - 2);
                } else {
                    pass.set_scissor_rect(x, y, s, s);
                }
                let mut last = (usize::MAX, usize::MAX);
                for &(di, pi) in &pipes {
                    let group = &self.probe_groups[&(di, SHADOW_FACE + c as u8)].1;
                    self.encode_draw_with(&mut pass, di, pi, &mut last, group);
                }
            }
        }
        queue.submit(Some(enc.finish()));
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[main_height as f32, 1.0, 0.0, 0.0]),
        );
        let vp: Vec<Mat4> = sf
            .cascades
            .iter()
            .map(|c| d3d_projection(c.proj_gl) * c.view_rh)
            .collect();
        let view = shadows::View {
            view_rh: main.view_rh,
            eye: main.eye,
            tan: [1.0 / main.proj_gl.x_axis.x, 1.0 / main.proj_gl.y_axis.y],
            near: main.near,
            far: main.far,
        };
        let params = shadows::CollectParams::new(&sf, &view, &vp);
        let collect = self
            .shadow_collect
            .get_or_insert_with(|| shadows::Collect::new(device));
        queue.write_buffer(&collect.params, 0, bytemuck::bytes_of(&params));
        self.shadow_stats = (pipes.len(), clock_ms() - t0);
    }

    pub fn encode_shadow_collect(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder) {
        let (Some(_), Some(collect), Some(map), Some(screen)) = (
            &self.shadow,
            &self.shadow_collect,
            &self.shadow_map,
            &self.screen,
        ) else {
            return;
        };
        let (Some((_, depth)), Some((_, mask))) = (&screen.depth, &screen.shadow) else {
            return;
        };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify shadow collect"),
            layout: &collect.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: collect.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&map.1),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&collect.sampler),
                },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify shadow collect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: mask,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&collect.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(in crate::vivify) fn shadow_frame(
        &self,
        t: f32,
        inp: &FrameInputs,
        fov: f32,
        aspect: f32,
        max_dim: u32,
        device_max: u32,
    ) -> Option<shadows::ShadowFrame> {
        if !self.shadows_used || self.shadows_off {
            return None;
        }
        let (ii, ni, li) = self.main_light_node()?;
        let l = &self.instances[ii].light(ni, li);
        let q = self.shadow_quality(t);
        if l.shadows == 0 || q.shadows == 0 || q.distance <= 0.0 || l.shadow_strength <= 0.0 {
            return None;
        }
        let tan_y = 1.0 / inp.proj_gl.y_axis.y;
        let view = shadows::View {
            view_rh: inp.view_rh,
            eye: inp.eye,
            tan: [tan_y * aspect, tan_y],
            near: inp.near,
            far: inp.far,
        };
        let size = shadows::map_size(
            max_dim,
            q.resolution,
            l.shadow_custom_resolution,
            device_max,
        );
        shadows::fit(
            &view,
            fov,
            aspect,
            Mat4::from_quat(self.instances[ii].world_rotation(ni)),
            l,
            &q,
            size,
        )
    }

    pub(in crate::vivify) fn shadow_quality(&self, t: f32) -> shadows::Quality {
        let g = shadows::GAME_QUALITY;
        let qv = |name: &str, def: f32| match self.show.value(&Target::QualitySettings, name, t) {
            Some(PropValue::V(v)) => v[0],
            _ => def,
        };
        shadows::Quality {
            shadows: qv("shadows", g.shadows as f32) as i64,
            resolution: qv("shadowResolution", g.resolution as f32) as i64,
            projection: qv("shadowProjection", g.projection as f32) as i64,
            cascades: qv("shadowCascades", g.cascades as f32).max(1.0) as usize,
            distance: qv("shadowDistance", g.distance),
            near_offset: qv("shadowNearPlaneOffset", g.near_offset),
            split2: qv("shadowCascade2Split", g.split2),
            split4: g.split4,
        }
    }

    pub(in crate::vivify) fn shadow_values(&self) -> [[f32; 4]; 5] {
        match &self.shadow {
            Some(f) => [[0.0; 4], f.data, f.fade, [0.0; 4], [0.0; 4]],
            None => [[0.0; 4]; 5],
        }
    }
}
