use super::*;

impl VivifyRenderer {
    pub fn run_before(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::TextureView,
        scene_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) {
        if self.steps[0].is_empty() {
            return;
        }
        let t0 = clock_ms();
        self.run_before_inner(device, queue, encoder, scene, scene_format, width, height);
        self.frame_cost.push(("blits.before", clock_ms() - t0));
    }

    #[allow(clippy::too_many_arguments)]
    fn run_before_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        scene: &wgpu::TextureView,
        scene_format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) {
        self.after_input(device, width, height);
        self.chain_pipelines(device, self.out_format);
        self.chain_pipelines(device, scene_format);
        let a = self.chain.as_ref().unwrap().view[0].clone();
        self.screen_pass(
            device,
            encoder,
            &self.chain_pipes[&self.out_format].0,
            scene,
            &a,
        );
        let cur = self.run_steps(device, queue, encoder, 0, 0);
        let src = self.chain.as_ref().unwrap().view[cur].clone();
        if self.dump_before {
            let size = self.chain.as_ref().unwrap().size;
            let t = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vivify before-main dump"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.out_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let copy = self.chain_pipes[&self.out_format].1.clone();
            self.screen_pass(
                device,
                encoder,
                &copy,
                &src,
                &t.create_view(&Default::default()),
            );
            self.before_dump = Some(t);
        }
        // alpha kept: the MainEffect's bloom mask
        self.screen_pass(
            device,
            encoder,
            &self.chain_pipes[&scene_format].0,
            &src,
            scene,
        );
    }

    pub fn run_after(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        if self.chain.is_none() {
            return;
        }
        let t0 = clock_ms();
        self.run_after_inner(device, queue, encoder, target);
        self.frame_cost.push(("blits.after", clock_ms() - t0));
    }

    fn run_after_inner(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        self.chain_pipelines(device, self.out_format);
        let (b, a) = {
            let c = self.chain.as_ref().unwrap();
            (c.view[1].clone(), c.view[0].clone())
        };
        self.screen_pass(device, encoder, &self.flip_pipeline, &b, &a);
        let cur = self.run_steps(device, queue, encoder, 1, 0);
        let src = self.chain.as_ref().unwrap().view[cur].clone();
        self.screen_pass(device, encoder, &self.flip_opaque, &src, target);
    }

    /// PostProcessingController.RenderImage.
    fn run_steps(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        order: usize,
        mut cur: usize,
    ) -> usize {
        let Some(inp) = self.inputs else { return cur };
        let steps = self.steps[order].clone();
        let size = self.chain.as_ref().unwrap().size;
        queue.write_buffer(
            &self.frame_blit,
            0,
            bytemuck::cast_slice(&[size[1] as f32, -1.0, 0.0, 0.0]),
        );
        let time = self.last_time;
        for s in &steps {
            for target in &s.targets {
                let (src_view, src_size) = if s.source == "_Main" {
                    (self.chain.as_ref().unwrap().view[cur].clone(), size)
                } else {
                    match self
                        .named
                        .iter()
                        .find(|n| self.show.screen_textures[n.event].id == s.source)
                    {
                        Some(n) => (n.view.clone(), n.size),
                        // a CreateCamera's texture, an unknown name: Vivify logs and skips
                        None => continue,
                    }
                };
                if target == "_Main" {
                    if s.source == "_Main" && s.copy {
                        continue;
                    }
                    let dst = 1 - cur;
                    let dst_view = self.chain.as_ref().unwrap().view[dst].clone();
                    if self.blit_into(
                        device,
                        queue,
                        encoder,
                        s,
                        &src_view,
                        src_size,
                        &dst_view,
                        size,
                        self.out_format,
                        inp,
                        true,
                    ) {
                        cur = dst;
                    }
                    continue;
                }
                let Some(k) = self
                    .named
                    .iter()
                    .position(|n| self.show.screen_textures[n.event].id == *target)
                else {
                    continue;
                };
                let (dst_view, dst_size, dst_format) = (
                    self.named[k].view.clone(),
                    self.named[k].size,
                    self.named[k].format,
                );
                if s.source == *target {
                    // into itself: through the scratch copy (Vivify: a temporary texture, then a
                    // plain copy back)
                    if s.copy {
                        continue;
                    }
                    if self.named[k].scratch.is_none() {
                        let t = device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("vivify screen texture scratch"),
                            size: wgpu::Extent3d {
                                width: dst_size[0],
                                height: dst_size[1],
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: dst_format,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING
                                | wgpu::TextureUsages::RENDER_ATTACHMENT,
                            view_formats: &[],
                        });
                        let v = t.create_view(&Default::default());
                        self.named[k].scratch = Some((t, v));
                    }
                    let scratch = self.named[k].scratch.as_ref().unwrap().1.clone();
                    if !self.blit_into(
                        device, queue, encoder, s, &src_view, src_size, &scratch, dst_size,
                        dst_format, inp, true,
                    ) {
                        continue;
                    }
                    let copy = self.chain_pipes[&dst_format].1.clone();
                    self.screen_pass(device, encoder, &copy, &scratch, &dst_view);
                } else if !self.blit_into(
                    device, queue, encoder, s, &src_view, src_size, &dst_view, dst_size,
                    dst_format, inp, false,
                ) {
                    continue;
                }
                self.named[k].content = time;
            }
        }
        cur
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_into(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        s: &BlitStep,
        src: &wgpu::TextureView,
        src_size: [u32; 2],
        dst: &wgpu::TextureView,
        dst_size: [u32; 2],
        format: wgpu::TextureFormat,
        inp: FrameInputs,
        fresh: bool,
    ) -> bool {
        if s.copy {
            self.chain_pipelines(device, format);
            let copy = self.chain_pipes[&format].1.clone();
            self.screen_pass(device, encoder, &copy, src, dst);
            return true;
        }
        let mut drawn = 0usize;
        // Graphics.Blit's quad: GL.LoadOrtho (x, y in [0, 1] -> clip [-1, 1]), identity model and
        // view
        let ortho = Mat4::from_cols(
            Vec4::new(2.0, 0.0, 0.0, 0.0),
            Vec4::new(0.0, 2.0, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 0.0, 0.0),
            Vec4::new(-1.0, -1.0, 0.0, 1.0),
        );
        let blit_inp = FrameInputs {
            view_rh: Mat4::IDENTITY,
            proj_gl: ortho,
            ..inp
        };
        let fv = FrameValues::new(&blit_inp).with_camera(&inp);
        let lighting = Lighting {
            light: self.light,
            ambient: self.ambient,
            vertex: self.vertex_lights,
            named: self.named_texels(),
            shadow: self.shadow_values(),
            world_to_light: Mat4::IDENTITY,
        };
        for &bd in &s.draws {
            let (program, material) = (self.blit_draws[bd].program, self.blit_draws[bd].material);
            // a geometry program's pass in a Blit is not drawn (its pre-pass runs on renderers'
            // meshes only)
            if self.pack.tables.programs[program]
                .reflection
                .geometry
                .is_some()
            {
                continue;
            }
            let key = self.blit_draws[bd].key(format);
            let Some(pi) = self.pipeline_for(device, &key) else {
                continue;
            };
            let n_blocks = self.pack.tables.programs[program].reflection.blocks.len();
            let d3d = self.pack.tables.programs[program].reflection.d3d;
            let mut buffers: Vec<(u32, usize)> = Vec::with_capacity(n_blocks);
            for k in 0..n_blocks {
                let blk = &self.pack.tables.programs[program].reflection.blocks[k];
                let plan = &self.plans[self.blit_draws[bd].plans[k]];
                let mut bytes = vec![0u8; plan.size];
                fill_plan(
                    plan,
                    &mut bytes,
                    &fv,
                    &blit_inp,
                    d3d,
                    dst_size,
                    Mat4::IDENTITY,
                    &mut None,
                    &lighting,
                    &self.dynamic_values,
                    &[],
                    &SPEC_DEFAULT,
                );
                write_main_tex_values(&mut bytes, blk, src_size);
                let binding = blk.binding;
                let size = bytes.len().max(16) as u64;
                let slot = self.blit_pool.take(device, size);
                queue.write_buffer(&self.blit_pool.buffers[slot], 0, &bytes);
                buffers.push((binding, slot));
            }
            let res: Vec<(u32, wgpu::BindingResource)> = buffers
                .iter()
                .map(|&(b, slot)| (b, self.blit_pool.buffers[slot].as_entire_binding()))
                .collect();
            let group = self.make_group_with(
                device,
                program,
                Some(material),
                res,
                &self.frame_blit,
                Some(src),
                None,
                None,
                None,
                false,
            );
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vivify blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: dst,
                    depth_slice: None,
                    resolve_target: None,
                    // Graphics.Blit pass -1: each pass in turn; a temporary texture is cleared
                    // first, a CreateScreenTexture texture drawn over
                    ops: wgpu::Operations {
                        load: if drawn == 0 && fresh {
                            wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline_list[pi]);
            pass.set_bind_group(0, &group, &[]);
            pass.set_vertex_buffer(0, self.quad.vertex_buffer.slice(..));
            pass.set_index_buffer(self.quad.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..6, 0, 0..1);
            drawn += 1;
        }
        drawn > 0
    }
}

fn write_main_tex_values(bytes: &mut [u8], blk: &pack::Block, src_size: [u32; 2]) {
    for m in &blk.members {
        let v: Option<[f32; 4]> = match m.name.as_str() {
            "_MainTex_TexelSize" => Some([
                1.0 / src_size[0] as f32,
                1.0 / src_size[1] as f32,
                src_size[0] as f32,
                src_size[1] as f32,
            ]),
            "_MainTex_ST" => Some([1.0, 1.0, 0.0, 0.0]),
            _ => None,
        };
        if let Some(v) = v {
            write_values(
                bytes,
                m.offset as usize,
                &v[..m.components.clamp(1, 4) as usize],
                'f',
            );
        }
    }
}
