use super::*;

impl Renderer {
    pub(super) fn render_side_views(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        main: &FrameUniforms,
    ) {
        if self.bundles.as_ref().is_none_or(|b| !b.side) || self.frame_groups.len() <= GROUP_SIDE {
            return;
        }
        let trail_queue = self.objects.trail_kind().queue();
        let mut beat_effects_cleared = false;
        let order = self.side_views.order();
        let last = order.last().copied();
        for index in order {
            let Some(cam) = self.side_views.camera(index, width, height) else {
                continue;
            };
            let editor = self
                .side_views
                .editor
                .get(index)
                .copied()
                .unwrap_or_default();
            let objects_only = index == crate::side_views::FREE_VIEW
                && self.side_views.free.is_some_and(|v| v.objects_only);
            if editor.hide_spawn_glow != beat_effects_cleared {
                if let Some(env) = &mut self.env {
                    let lights: &[_] = if editor.hide_spawn_glow {
                        &[]
                    } else {
                        self.objects.beat_effect_lights()
                    };
                    env.write_beat_effects(queue, lights);
                }
                beat_effects_cleared = editor.hide_spawn_glow;
            }
            let (w, h) = (cam.rect[2], cam.rect[3]);
            // no clip plane, no soft depth, fog texture ratio 1 (black)
            let mut f = *main;
            let vp = cam.proj * cam.view;
            f.view_proj = vp.to_cols_array_2d();
            f.view = cam.view.to_cols_array_2d();
            f.camera_pos = cam.position.extend(1.0).to_array();
            f.eye = cam.position.extend(1.0).to_array();
            f.inv_view_proj = vp.inverse().to_cols_array_2d();
            f.screen = [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32];
            f.noise = [
                w as f32 / self.noise_size as f32,
                h as f32 / self.noise_size as f32,
                main.noise[2],
                0.0,
            ];
            f.fog_tex = [1.0, 1.0, main.fog_tex[2], 0.0];
            f.misc[0] = 0.0;
            f.proj = [cam.proj.x_axis.x, cam.proj.y_axis.y, cam.near, cam.far];
            f.soft = [0.0; 4];
            let [fade_from, fade_to] = editor.fade.unwrap_or_default();
            f.editor = [
                fade_from,
                fade_to,
                if editor.hide_spawn_glow { 1.0 } else { 0.0 },
                0.0,
            ];
            // orthographic: every point's view direction is the camera's backward axis
            f.ortho = cam.backward().extend(1.0).to_array();
            queue.write_buffer(
                &self.frame_uniforms,
                SLOT_SIDE as u64 * FRAME_STRIDE,
                bytemuck::bytes_of(&f),
            );
            self.overlay
                .prepare_side(queue, index, vp, cam.position, cam.backward(), [w, h]);
            self.cinema.prepare_side(device, queue, vp);
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("side view"),
            });
            let half = [1.0 / cam.proj.x_axis.x, 1.0 / cam.proj.y_axis.y];
            let vivify_order = match self.vivify.as_mut() {
                Some(v) => v.prepare_side(
                    device,
                    queue,
                    &mut encoder,
                    cam.view,
                    half,
                    cam.near,
                    cam.far,
                    cam.position,
                    [w, h],
                ),
                None => Vec::new(),
            };
            let custom_order: Vec<Vec<usize>> = self
                .custom
                .iter_mut()
                .map(|c| match c {
                    Some(v) => v.prepare_side(
                        device,
                        queue,
                        &mut encoder,
                        cam.view,
                        half,
                        cam.near,
                        cam.far,
                        cam.position,
                        [w, h],
                    ),
                    None => Vec::new(),
                })
                .collect();
            {
                let (msaa, color, depth) = self.side_views.targets(
                    device,
                    index,
                    [w, h],
                    self.samples,
                    SCENE_FORMAT,
                    self.depth_format,
                    self.format,
                );
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("side view"),
                    color_attachments: &[Some(color_attachment(
                        msaa,
                        color,
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        wgpu::StoreOp::Discard,
                    ))],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    ..Default::default()
                });
                for k in 0..MAIN_SEGMENTS.len() {
                    if MAIN_SEGMENTS[k].0 == GRAB_QUEUE {
                        // Cinema at the screens' queue (3000)
                        self.cinema.encode_side(&mut pass);
                    }
                    if !objects_only {
                        self.draw_segment(&mut pass, 2, k);
                    }
                    pass.set_bind_group(0, &self.frame_groups[GROUP_SIDE][VARIANT_OBJECTS], &[]);
                    let (lo, hi) = MAIN_SEGMENTS[k];
                    self.objects.encode_queues_no_grab(&mut pass, lo..hi);
                    if (lo..hi).contains(&trail_queue) {
                        self.overlay.encode_side_trails(&mut pass, index);
                    }
                    if let Some(v) = &self.vivify {
                        v.encode_side_queues(&mut pass, lo..hi, &vivify_order);
                    }
                    for (v, order) in self.custom.iter().zip(&custom_order) {
                        if let Some(v) = v {
                            v.encode_side_queues(&mut pass, lo..hi, order);
                        }
                    }
                    if let (Some(x), Some(view)) = (self.ext_drawn(), self.ext_side[index]) {
                        x.encode_view(
                            &mut pass,
                            ext_queues(lo, hi),
                            ALL_SORTING_ORDERS,
                            view,
                            &self.frame_groups[GROUP_SIDE][VARIANT_OBJECTS],
                        );
                    }
                }
                self.overlay.encode_side_strokes(&mut pass, index);
            }
            self.side_views
                .composite(&mut encoder, target, index, cam.rect, self.post_process);
            if Some(index) == last {
                if let Some(rect) = self.cached_preview_rect.take() {
                    self.side_views
                        .composite_preview(&mut encoder, target, rect, false);
                }
            }
            queue.submit(Some(encoder.finish()));
        }
        if let Some(rect) = self.cached_preview_rect.take() {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("timeline preview composite"),
            });
            self.side_views
                .composite_preview(&mut encoder, target, rect, false);
            queue.submit(Some(encoder.finish()));
        }
    }

    /// Renders only the 3D gameplay objects and the 3D editor grid on a pure black background into
    /// `cam.rect` on `target`, using a perspective camera with distance fade-in and no environment.
    pub fn render_objects_preview(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        cam: crate::side_views::PreviewCamera,
        time: f32,
    ) {
        if self.frame_groups.len() <= GROUP_SIDE || width == 0 || height == 0 {
            return;
        }
        let x0 = cam.rect[0].min(width);
        let y0 = cam.rect[1].min(height);
        let x1 = cam.rect[0].saturating_add(cam.rect[2]).min(width);
        let y1 = cam.rect[1].saturating_add(cam.rect[3]).min(height);
        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        if w < 2 || h < 2 {
            return;
        }
        let rect = [x0, y0, w, h];
        let max = device.limits().max_texture_dimension_2d;
        let [w, h] = [w, h].map(|v| ((v as f32 * cam.resolution).round() as u32).clamp(2, max));

        if let Some(env) = &mut self.env {
            env.write_beat_effects(queue, &[]);
        }

        let vp = cam.proj * cam.view;
        let f = FrameUniforms {
            view_proj: vp.to_cols_array_2d(),
            view: cam.view.to_cols_array_2d(),
            camera_pos: cam.position.extend(1.0).to_array(),
            time: [time, time, 0.0, 0.0],
            screen: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            fog: [0.0; 4],
            fog_tex: [1.0, 1.0, 0.0, 0.0],
            noise: [
                w as f32 / self.noise_size as f32,
                h as f32 / self.noise_size as f32,
                0.0,
                0.0,
            ],
            clip_plane: [0.0; 4],
            misc: [0.0, 0.0, 0.0, 0.02 * w as f32],
            eye: cam.position.extend(1.0).to_array(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            proj: [cam.proj.x_axis.x, cam.proj.y_axis.y, cam.near, cam.far],
            soft: [0.0; 4],
            ortho: [0.0; 4],
            editor: [cam.fade[0], cam.fade[1], 1.0, 0.0],
        };
        queue.write_buffer(
            &self.frame_uniforms,
            SLOT_SIDE as u64 * FRAME_STRIDE,
            bytemuck::bytes_of(&f),
        );

        self.overlay.prepare(
            device,
            queue,
            (SCENE_FORMAT, self.depth_format, self.samples),
            vp,
            cam.position,
            [w, h],
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("timeline preview"),
        });
        {
            let (msaa, color, depth) = self.side_views.preview_targets(
                device,
                [w, h],
                self.samples,
                SCENE_FORMAT,
                self.depth_format,
                self.format,
            );
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("timeline preview"),
                color_attachments: &[Some(color_attachment(
                    msaa,
                    color,
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    wgpu::StoreOp::Discard,
                ))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                ..Default::default()
            });
            for k in 0..MAIN_SEGMENTS.len() {
                let (lo, hi) = MAIN_SEGMENTS[k];
                if lo == TRANSPARENT_QUEUE {
                    self.overlay.encode_editor_grid_mask(&mut pass);
                }
                pass.set_bind_group(0, &self.frame_groups[GROUP_SIDE][VARIANT_OBJECTS], &[]);
                self.objects.encode_queues_no_grab(&mut pass, lo..hi);
            }
            self.overlay.encode_editor_grid(&mut pass);
        }
        self.side_views
            .composite_preview(&mut encoder, target, rect, false);
        queue.submit(Some(encoder.finish()));
    }
}

/// A Vivify prefab camera that sees the game's layers: the main list through GROUP_CAMERA filtered by its
/// culling mask, then the objects of its layers; no BloomSkyboxQuad.
pub(super) struct CameraLayers<'a> {
    pub(super) env: Option<&'a EnvScene>,
    pub(super) pipelines: &'a [wgpu::RenderPipeline],
    pub(super) frame: &'a [wgpu::BindGroup],
    pub(super) variants: &'a [u8],
    pub(super) objects: &'a crate::objects::ObjectRenderer,
    pub(super) frame_uniforms: &'a wgpu::Buffer,
    pub(super) main: FrameUniforms,
    pub(super) noise_size: u32,
    pub(super) ext: Option<&'a crate::ext::ExtRenderer>,
    /// (camera, its view's position in the module's frame)
    pub(super) ext_cameras: &'a [((usize, usize), usize)],
}

impl crate::vivify::GameLayers for CameraLayers<'_> {
    fn write_frame(
        &self,
        queue: &wgpu::Queue,
        view: Mat4,
        proj: Mat4,
        eye: Vec3,
        size: [u32; 2],
        near: f32,
        far: f32,
        backward: Option<Vec3>,
    ) {
        let mut f = self.main;
        let vp = proj * view;
        let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
        f.view_proj = vp.to_cols_array_2d();
        f.view = view.to_cols_array_2d();
        f.camera_pos = eye.extend(1.0).to_array();
        f.eye = eye.extend(1.0).to_array();
        f.inv_view_proj = vp.inverse().to_cols_array_2d();
        f.screen = [w, h, 1.0 / w, 1.0 / h];
        f.noise = [
            w / self.noise_size as f32,
            h / self.noise_size as f32,
            self.main.noise[2],
            0.0,
        ];
        // ENABLE_BLOOM_FOG off (BloomPrePass.OnPostRender disables it after the main camera)
        f.fog_tex = [1.0, 1.0, 0.0, 0.0];
        f.misc[0] = 0.0;
        f.proj = [proj.x_axis.x, proj.y_axis.y, near, far];
        f.soft = [0.0; 4];
        f.ortho = backward.map_or([0.0; 4], |b| b.extend(1.0).to_array());
        queue.write_buffer(
            self.frame_uniforms,
            SLOT_CAMERA as u64 * FRAME_STRIDE,
            bytemuck::bytes_of(&f),
        );
    }

    fn segments(&self) -> &[(i32, i32)] {
        &MAIN_SEGMENTS
    }

    fn encode_segment<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>, k: usize, mask: u32) {
        let (lo, hi) = MAIN_SEGMENTS[k];
        if let Some(env) = self.env {
            let a = env.main.partition_point(|d| d.queue < lo);
            let b = env.main.partition_point(|d| d.queue < hi);
            if b > a {
                env.encode_masked(
                    pass,
                    &env.main[a..b],
                    self.pipelines,
                    self.frame,
                    self.variants,
                    mask,
                );
            }
        }
        pass.set_bind_group(0, &self.frame[VARIANT_OBJECTS], &[]);
        self.objects.encode_queues_layers(pass, lo..hi, mask);
    }

    fn encode_module<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        k: usize,
        camera: (usize, usize),
    ) {
        let (Some(x), Some(&(_, index))) = (
            self.ext,
            self.ext_cameras.iter().find(|(id, _)| *id == camera),
        ) else {
            return;
        };
        let (lo, hi) = MAIN_SEGMENTS[k];
        x.encode_view(
            pass,
            ext_queues(lo, hi),
            ALL_SORTING_ORDERS,
            index,
            &self.frame[VARIANT_OBJECTS],
        );
    }
}
