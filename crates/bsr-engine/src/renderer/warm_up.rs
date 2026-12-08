use super::*;

impl Renderer {
    /// The browser compiles a pipeline at its first draw (up to a second's stall in Chrome
    /// mid-song).
    pub(super) fn warm_up(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.frame_groups.is_empty() {
            return;
        }
        let Some(env) = &self.env else { return };
        let (mut main, mut pre, mut soft) = (Vec::new(), Vec::new(), Vec::new());
        for (i, k) in env
            .pipelines
            .iter()
            .enumerate()
            .take(self.env_pipelines.len())
        {
            if !self.warmed.contains(k) {
                match k.pass {
                    PassKind::Prepass => pre.push(i),
                    PassKind::SoftDepth => soft.push(i),
                    _ => main.push(i),
                }
            }
        }
        let Some(sky_group) = &self.sky_group else {
            return;
        };
        let sky = !self.sky_warmed && self.sky_pipelines.is_some();
        let objects = !self.objects_warmed && self.objects.ready();
        if main.is_empty() && pre.is_empty() && soft.is_empty() && !sky && !objects {
            return;
        }
        let tex = |label: &str, format: wgpu::TextureFormat, samples: u32| {
            attachment(device, label, 8, 8, format, samples, false)
        };
        let color = tex("warm-up color", SCENE_FORMAT, self.samples);
        let depth = tex("warm-up depth", self.depth_format, self.samples);
        let bloom = tex("warm-up bloom", self.bloom_format, 1);
        let grab_view = attachment(device, "warm-up grab", 1, 1, SCENE_FORMAT, 1, true);
        let grab = self.objects.grab_group_for(device, &grab_view);
        let variants = env_variants(env);
        let sky_variant = frame_variant(Family::Sky.frame_bindings());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pipeline warm-up"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                ..Default::default()
            });
            env.warm_up(
                &mut pass,
                &self.env_pipelines,
                &main,
                sky_group,
                &self.frame_groups[SLOT_MAIN],
                &variants,
            );
            if let (true, Some((_, sky_main, sky_mirror))) = (sky, &self.sky_pipelines) {
                pass.set_bind_group(0, &self.frame_groups[SLOT_MAIN][sky_variant], &[]);
                pass.set_bind_group(1, sky_group, &[]);
                for p in [sky_main, sky_mirror] {
                    pass.set_pipeline(p);
                    pass.draw(0..3, 0..1);
                }
            }
            if objects {
                pass.set_bind_group(0, &self.frame_groups[SLOT_MAIN][VARIANT_OBJECTS], &[]);
                self.objects.warm_up(&mut pass, &grab);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up pre-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &bloom,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                ..Default::default()
            });
            env.warm_up(
                &mut pass,
                &self.env_pipelines,
                &pre,
                sky_group,
                &self.frame_groups[SLOT_PREPASS],
                &variants,
            );
            if let (true, Some((sky_gradient, _, _))) = (sky, &self.sky_pipelines) {
                pass.set_bind_group(0, &self.frame_groups[SLOT_PREPASS][sky_variant], &[]);
                pass.set_bind_group(1, sky_group, &[]);
                pass.set_pipeline(sky_gradient);
                pass.draw(0..3, 0..1);
            }
        }
        if !soft.is_empty() || objects {
            let depth = tex("warm-up soft depth", SOFT_DEPTH_FORMAT, 1);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up soft depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            env.warm_up(
                &mut pass,
                &self.env_pipelines,
                &soft,
                sky_group,
                &self.frame_groups[GROUP_SOFT_DEPTH],
                &variants,
            );
            if objects {
                pass.set_bind_group(
                    0,
                    &self.frame_groups[GROUP_SOFT_DEPTH][VARIANT_OBJECTS],
                    &[],
                );
                self.objects.warm_up_soft(&mut pass);
            }
        }
        queue.submit(Some(encoder.finish()));
        for &i in main.iter().chain(&pre).chain(&soft) {
            self.warmed.insert(env.pipelines[i].clone());
        }
        self.sky_warmed |= sky;
        self.objects_warmed |= objects;
    }
}
