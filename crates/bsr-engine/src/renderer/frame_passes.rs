use super::*;

impl Renderer {
    pub(super) fn encode_prepass_and_mirror(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        mirror: bool,
    ) {
        if let (Some(env), true) = (&self.env, self.bundles.is_some()) {
            // 1. the bloom pre-pass of the main view (Cinema's glow after its AfterBlur passes)
            self.prepass(encoder, env, &self.fog_main, false);
            self.cinema.encode_glow(encoder, &self.fog_main.published);
            // 2. the mirror
            let refl = &self.mirror_targets;
            if mirror {
                self.prepass(encoder, env, &self.fog_mirror, true);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror"),
                    // alpha cleared to 0: the reflected scene's bloom mask
                    color_attachments: &[Some(color_attachment(
                        refl.color_msaa.as_ref(),
                        &refl.resolved,
                        wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.0,
                        }),
                        wgpu::StoreOp::Discard,
                    ))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &refl.depth,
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
                // Cinema's bodies first and its screens at the main view's split
                self.cinema.encode_mirror_body(&mut pass);
                let split = MAIN_SEGMENTS
                    .iter()
                    .position(|s| s.0 == GRAB_QUEUE)
                    .unwrap();
                for k in 0..MAIN_SEGMENTS.len() {
                    if k == split {
                        self.cinema.encode_mirror(&mut pass);
                    }
                    let (lo, hi) = MAIN_SEGMENTS[k];
                    if lo == TRANSPARENT_QUEUE {
                        self.overlay.encode_mirror_hud(&mut pass);
                    }
                    self.draw_segment(&mut pass, 1, k);
                    if !self.frame_groups.is_empty() {
                        pass.set_bind_group(
                            0,
                            &self.frame_groups[SLOT_MIRROR][VARIANT_OBJECTS],
                            &[],
                        );
                        self.objects.encode_mirror_queues(&mut pass, lo..hi);
                    }
                    let last_segment = k + 1 == MAIN_SEGMENTS.len();
                    let ext = self.ext.as_ref().filter(|_| !self.frame_groups.is_empty());
                    if let Some(x) = ext {
                        x.encode_scene(
                            &mut pass,
                            ext_queues(lo, hi),
                            if last_segment {
                                BEFORE_FLYING_SCORES
                            } else {
                                ALL_SORTING_ORDERS
                            },
                            bsr_ext::ViewKind::Mirror,
                            &self.frame_groups[SLOT_MIRROR][VARIANT_OBJECTS],
                        );
                    }
                    if last_segment {
                        self.overlay.encode_mirror(&mut pass);
                        if let Some(x) = ext {
                            x.encode_scene(
                                &mut pass,
                                ext_queues(lo, hi),
                                AFTER_FLYING_SCORES,
                                bsr_ext::ViewKind::Mirror,
                                &self.frame_groups[SLOT_MIRROR][VARIANT_OBJECTS],
                            );
                        }
                    }
                }
            } else if env.mirror_plane().is_some() {
                // a skipped reflection shows black (RenderMirrorTexture returns null)
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mirror skipped"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &refl.resolved,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
        }
    }

    pub(super) fn encode_vivify_cameras(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        main: FrameUniforms,
        random: f32,
    ) {
        let t = self.targets.as_ref().unwrap();
        // Vivify CreateCamera: each live camera's notes with the main view's camera into the main
        // pass's targets (cleared again by the main pass), its MainEffect into its texture, the
        // notes' depth into its depth pass
        if let (Some(v), false) = (&self.vivify, self.frame_groups.is_empty()) {
            // a secondary camera renders before the main one (SecondaryCameraController), outside
            // the BloomPrePass that enables the fog
            let cams = v.layer_cameras();
            if !cams.is_empty() {
                let mut f = main;
                f.fog_tex = [1.0, 1.0, 0.0, 0.0];
                queue.write_buffer(
                    &self.frame_uniforms,
                    SLOT_CAMERA as u64 * FRAME_STRIDE,
                    bytemuck::bytes_of(&f),
                );
            }
            for (k, clear, out, depth) in cams {
                {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("vivify camera layer"),
                        color_attachments: &[Some(color_attachment(
                            t.scene_msaa.as_ref(),
                            &t.scene,
                            wgpu::LoadOp::Clear(clear),
                            wgpu::StoreOp::Discard,
                        ))],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &t.depth,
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
                    pass.set_bind_group(0, &self.frame_groups[GROUP_CAMERA][VARIANT_OBJECTS], &[]);
                    self.objects.encode_layer(&mut pass, k);
                }
                if let Some(cs) = &t.camera_screen {
                    if self.post_process {
                        cs.run(
                            encoder,
                            queue,
                            &self.post,
                            out,
                            &CompositeFrame { random },
                            self.noise_size,
                            true,
                        );
                    } else {
                        cs.run_no_post(encoder, queue, &self.post, out, true);
                    }
                }
                if let Some(d) = depth {
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("vivify camera layer depth"),
                        color_attachments: &[],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: d,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(0.0),
                                store: wgpu::StoreOp::Store,
                            }),
                            stencil_ops: None,
                        }),
                        ..Default::default()
                    });
                    pass.set_bind_group(
                        0,
                        &self.frame_groups[GROUP_SOFT_DEPTH][VARIANT_OBJECTS],
                        &[],
                    );
                    self.objects.encode_layer_depth(&mut pass, k);
                }
                v.finish_layer(device, encoder, k);
            }
        }
    }

    pub(super) fn encode_soft_depth(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        soft_on: bool,
    ) {
        let t = self.targets.as_ref().unwrap();
        // _CameraDepthTexture: before the camera's frame (DepthTextureMode.Depth)
        if soft_on {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("soft depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.soft_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.draw_soft(&mut pass);
            pass.set_bind_group(
                0,
                &self.frame_groups[GROUP_SOFT_DEPTH][VARIANT_OBJECTS],
                &[],
            );
            self.objects.encode_soft_depth(&mut pass);
            for v in self.vivify.iter().chain(self.custom.iter().flatten()) {
                v.encode_depth(&mut pass);
            }
        }
        // the depth into the Vivify programs' `_CameraDepthTexture`, and the main light's
        // screen-space shadows from it
        for v in self
            .vivify
            .iter()
            .chain(self.custom.iter().flatten())
            .filter(|v| soft_on && v.depth_now())
        {
            if v.depth_now() {
                v.copy_depth(device, encoder, &t.soft_depth);
                v.encode_shadow_collect(device, encoder);
            }
        }
    }

    pub(super) fn encode_ext_screen(&self, encoder: &mut wgpu::CommandEncoder) {
        let t = self.targets.as_ref().unwrap();
        let ext_screen = match (
            self.ext.as_ref().filter(|x| x.has_screen_pass()),
            &t.ext_screen,
            self.frame_groups.is_empty(),
        ) {
            (Some(x), Some(s), false) => Some((x, s)),
            _ => None,
        };
        // the extension module's screen pass (CameraEvent.BeforeImageEffects)
        if let Some((x, s)) = ext_screen {
            encoder.copy_texture_to_texture(
                t.scene_tex.as_image_copy(),
                t.grab.as_image_copy(),
                t.scene_tex.size(),
            );
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ext screen pass"),
                    color_attachments: &[Some(color_attachment(
                        t.scene_msaa.as_ref(),
                        &s.pass,
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        wgpu::StoreOp::Discard,
                    ))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &t.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    ..Default::default()
                });
                x.encode_screen_draws(&mut pass, &self.frame_groups[SLOT_MAIN][VARIANT_OBJECTS]);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ext screen composite"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.scene,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            x.encode_screen_composite(&mut pass, &s.group);
        }
    }
}
