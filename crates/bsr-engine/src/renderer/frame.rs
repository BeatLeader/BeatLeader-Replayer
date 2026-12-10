use super::passes::{fog_projection, main_pass, view_column3};
use super::*;

impl Renderer {
    /// Returns its frame uniforms (the side views start from them); None while the startup
    /// pipelines compile.
    pub(super) fn render_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        time: f32,
    ) -> Option<FrameUniforms> {
        if !self.finish_startup(device) {
            return None;
        }
        if self.warm_pending || (!self.objects_warmed && self.objects.ready()) {
            // a light show bound since, or the objects' assets came in after the environment
            self.warm_pending = false;
            self.warm_up(device, queue);
        }
        self.ensure_targets(device, queue, width, height);
        // a mirrored renderer's draws moved to a pipeline key registered after the load: created
        // before the bundles
        if self
            .env
            .as_mut()
            .is_some_and(|e| std::mem::take(&mut e.pipelines_added))
        {
            if let Err(e) = self.build_pipelines(device) {
                log::error!("pipelines: {e}");
            }
        }
        // a TextureIntSwitchEventEffect swapped a draw's material group, or a side view turned on
        let side_missing = self.side_views.any() && self.bundles.as_ref().is_some_and(|b| !b.side);
        if self
            .env
            .as_mut()
            .is_some_and(|e| std::mem::take(&mut e.bundles_dirty))
            || side_missing
        {
            self.rebuild_bundles(device);
        }
        if let Some(env) = &mut self.env {
            env.update_particles(queue, time as f64);
        }
        // DepthTextureController: drawn when a soft particle system or the note-cut ring reads it
        // this frame
        let soft_particles = self
            .env
            .as_ref()
            .and_then(|e| e.particles.as_ref())
            .is_some_and(|p| p.soft_visible)
            && self.bundles.as_ref().is_some_and(|b| b.soft);
        let mut soft_on =
            soft_particles || (self.objects.needs_depth_texture() && self.bundles.is_some());
        self.soft_on = soft_on;
        let random = self.next_random();
        let aspect = width as f32 / height.max(1) as f32;
        let view = self.camera.view();
        let proj = self.camera.projection(aspect);
        let (fog_proj, ratio) = fog_projection(proj);
        let eye = self.camera.position;
        let clock = time + self.shader_clock_offset;
        // the MainEffect's PreRender _BaseColorBoost
        let base_color_boost = if self.post_process {
            1.0
        } else {
            crate::graphics::NO_POST_PROCESS_BASE_COLOR_BOOST
        };
        let mirror_size = self.mirror_targets.size;
        let noise_px = |w: u32, h: u32| {
            [
                w as f32 / self.noise_size as f32,
                h as f32 / self.noise_size as f32,
            ]
        };
        let frame = |vp: Mat4,
                     view: Mat4,
                     cam: Vec3,
                     screen: [u32; 2],
                     prepass: bool,
                     noise: [f32; 2],
                     clip: Option<Vec4>,
                     eye: Vec3| FrameUniforms {
            view_proj: vp.to_cols_array_2d(),
            view: view.to_cols_array_2d(),
            camera_pos: cam.extend(1.0).to_array(),
            time: [clock, time, 0.0, 0.0],
            screen: [
                screen[0] as f32,
                screen[1] as f32,
                1.0 / screen[0] as f32,
                1.0 / screen[1] as f32,
            ],
            fog: self.fog_params,
            // BloomPrePass enables ENABLE_BLOOM_FOG for every frame it renders, whatever the fog
            // params
            fog_tex: [
                if prepass { 1.0 } else { ratio[0] },
                if prepass { 1.0 } else { ratio[1] },
                1.0,
                if prepass { 1.0 } else { 0.0 },
            ],
            noise: [noise[0], noise[1], random, 0.0],
            clip_plane: clip.unwrap_or(Vec4::ZERO).to_array(),
            // _BaseColorBoost, _BaseColorBoostThreshold 0; the line half width: _LineWidth 0.02 of
            // the buffer
            misc: [
                if clip.is_some() { 1.0 } else { 0.0 },
                base_color_boost,
                0.0,
                0.02 * screen[0] as f32,
            ],
            eye: eye.extend(1.0).to_array(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            proj: [
                proj.x_axis.x,
                proj.y_axis.y,
                self.camera.near,
                self.camera.far,
            ],
            soft: [0.0; 4],
            ortho: [0.0; 4],
        };
        let mut frames = [FrameUniforms::zeroed(); 4];
        frames[SLOT_MAIN] = frame(
            proj * view,
            view,
            eye,
            [width, height],
            false,
            noise_px(width, height),
            None,
            eye,
        );
        if soft_on {
            // LinearEyeDepth of the reversed-Z depth: ndc z = A + B / eye
            let (n, f) = (self.camera.near, self.camera.far);
            frames[SLOT_MAIN].soft = [1.0, -n / (f - n), n * f / (f - n), 0.0];
        }
        frames[SLOT_PREPASS] = frame(
            fog_proj * view,
            view,
            view_column3(view),
            [FOG_SIZE, FOG_SIZE],
            true,
            noise_px(width, height),
            None,
            eye,
        );
        // the reflection, when the camera is above the plane and a Mirror renderer draws
        let mirror = self
            .env
            .as_ref()
            .filter(|e| e.mirrors_drawn())
            .and_then(|e| e.mirror_plane())
            .filter(|(p, up)| (eye - *p).dot(*up) > 0.0001);
        if let Some((p, up)) = mirror {
            let d = -up.dot(p);
            // MirrorRendererSO: the reflection matrix about (n, d), worldToCamera · reflection
            let r = Mat4::from_cols(
                Vec4::new(
                    1.0 - 2.0 * up.x * up.x,
                    -2.0 * up.y * up.x,
                    -2.0 * up.z * up.x,
                    0.0,
                ),
                Vec4::new(
                    -2.0 * up.x * up.y,
                    1.0 - 2.0 * up.y * up.y,
                    -2.0 * up.z * up.y,
                    0.0,
                ),
                Vec4::new(
                    -2.0 * up.x * up.z,
                    -2.0 * up.y * up.z,
                    1.0 - 2.0 * up.z * up.z,
                    0.0,
                ),
                Vec4::new(-2.0 * d * up.x, -2.0 * d * up.y, -2.0 * d * up.z, 1.0),
            );
            let view_m = view * r;
            let eye_m = r.transform_point3(eye);
            frames[SLOT_MIRROR] = frame(
                proj * view_m,
                view_m,
                eye_m,
                [mirror_size, mirror_size],
                false,
                noise_px(mirror_size, mirror_size),
                Some(up.extend(d)),
                eye_m,
            );
            frames[SLOT_MIRROR_PREPASS] = frame(
                fog_proj * view_m,
                view_m,
                view_column3(view_m),
                [MIRROR_FOG_SIZE, MIRROR_FOG_SIZE],
                true,
                noise_px(mirror_size, mirror_size),
                None,
                eye_m,
            );
        }
        let mut bytes = vec![0u8; FRAME_STRIDE as usize * 4];
        for (i, f) in frames.iter().enumerate() {
            bytes[i * FRAME_STRIDE as usize
                ..i * FRAME_STRIDE as usize + std::mem::size_of::<FrameUniforms>()]
                .copy_from_slice(bytemuck::bytes_of(f));
        }
        queue.write_buffer(&self.frame_uniforms, 0, &bytes);
        self.objects.camera_layers = ext_camera_layers(self.ext_eye, self.objects.viewer.debris);
        // before the module's frame: its views include this frame's prefab cameras
        let game_cameras = self.bundles.is_some() && self.frame_groups.len() > GROUP_CAMERA;
        if let Some(v) = &mut self.vivify {
            // the map's ShadowCaster draws join the depth pass; a program sampling
            // `_CameraDepthTexture` turns it on
            v.env_depth = soft_on;
            v.main_layers = debris_layers(self.objects.viewer.debris);
            v.prepare_samples(
                device,
                queue,
                time,
                time + self.shader_clock_offset,
                view,
                eye,
                self.camera.fov_y,
                self.camera.near,
                self.camera.far,
                width,
                height,
                self.samples,
                &self.objects.vivify_objects,
                &self.objects.vivify_trails,
            );
            if v.depth_now() && self.bundles.is_some() {
                soft_on = true;
                self.soft_on = true;
            }
        }
        let mut ext_cameras: Vec<((usize, usize), usize)> = Vec::new();
        if let (Some(x), Some(mut input)) = (self.ext.as_mut(), self.objects.ext_frame.take()) {
            input.game = self.ext_game;
            input.main_effect = self.post_process;
            let eye = self.ext_eye;
            let view_of = |kind, f: &FrameUniforms, layers| bsr_ext::View {
                kind,
                index: 0,
                view: f.view,
                view_proj: f.view_proj,
                position: [f.camera_pos[0], f.camera_pos[1], f.camera_pos[2]],
                size: [f.screen[0] as u32, f.screen[1] as u32],
                layers,
                eye,
            };
            let camera = self.objects.camera_layers;
            input
                .views
                .push(view_of(bsr_ext::ViewKind::Main, &frames[SLOT_MAIN], camera));
            // the mirror's layers decide what of the module it shows (CameraUtils'
            // SetupMirrorCamera)
            if mirror.is_some() {
                input.views.push(view_of(
                    bsr_ext::ViewKind::Mirror,
                    &frames[SLOT_MIRROR],
                    bsr_ext::layer::mirror(self.mirror_quality.reflect_layers(), camera),
                ));
            }
            // a prefab camera's own culling mask (CameraUtils leaves it alone, reducedDebris too)
            let cameras = match &self.vivify {
                Some(v) if game_cameras => v.game_cameras(),
                _ => Vec::new(),
            };
            let room = bsr_ext::MAX_VIEWS.saturating_sub(input.views.len());
            for c in cameras.iter().take(room) {
                ext_cameras.push((c.id, input.views.len()));
                input.views.push(bsr_ext::View {
                    kind: bsr_ext::ViewKind::Camera,
                    index: 0,
                    view: c.view.to_cols_array_2d(),
                    view_proj: c.view_proj.to_cols_array_2d(),
                    position: c.position.to_array(),
                    size: c.size,
                    layers: c.culling_mask,
                    eye,
                });
            }
            // each side view a camera of its own (the blur blades' per-camera reduction), with
            // the main view's layers
            self.ext_side = [None; crate::side_views::VIEW_COUNT];
            let [w, h] = self.side_canvas;
            for index in self.side_views.order() {
                let Some(cam) = self.side_views.camera(index, w, h) else {
                    continue;
                };
                if input.views.len() >= bsr_ext::MAX_VIEWS {
                    break;
                }
                self.ext_side[index] = Some(input.views.len());
                input.views.push(bsr_ext::View {
                    kind: bsr_ext::ViewKind::Side,
                    index: 0,
                    view: cam.view.to_cols_array_2d(),
                    view_proj: (cam.proj * cam.view).to_cols_array_2d(),
                    position: cam.position.to_array(),
                    size: [cam.rect[2], cam.rect[3]],
                    layers: camera,
                    eye,
                });
            }
            // its work at once: the prefab cameras draw it before the frame's encoder
            x.time_scale = self.objects.ext_time_scale;
            x.advance(device, queue, input, &self.objects.ext_events);
            self.objects.ext_hide = x.hide();
        }
        // _Color = tintColor through SetColor (rgb sRGB -> linear)
        if let Some(bg) = &self.background {
            let t = self.background_tint.unwrap_or(bg.tint);
            // a BloomPrePassNonLightPass draws while its GameObject is active (Chroma can
            // deactivate it)
            let on = match (bg.node_index, &self.env) {
                (Some(n), Some(env)) => env.node_active(n),
                _ => true,
            } && !self.env.as_ref().is_some_and(|e| e.part_is_hidden("sky"));
            let t = if on { t } else { [0.0; 3] };
            let p = SkyParams {
                tint: [
                    crate::env::gamma_to_linear(t[0]),
                    crate::env::gamma_to_linear(t[1]),
                    crate::env::gamma_to_linear(t[2]),
                    if bg.exec == 2 { 1.0 } else { 0.0 },
                ],
            };
            queue.write_buffer(&self.sky_params, 0, bytemuck::bytes_of(&p));
        }

        // Chroma's blended geometry back to front from this camera
        if let Some(env) = &mut self.env {
            env.write_beat_effects(queue, self.objects.beat_effect_lights());
            env.write_beat_lines(queue, self.objects.beat_line_lights());
            env.write_floor_tiles(queue, self.objects.floor_tile_lights());
            env.order_geometry(queue, eye);
        }
        self.objects.batch_wall_cores(queue, eye, proj * view);
        self.overlay.prepare(
            device,
            queue,
            (SCENE_FORMAT, self.depth_format, self.samples),
            proj * view,
            eye,
            [width, height],
        );
        // the UI layer (5) the High preset reflects
        if mirror.is_some() && self.mirror_quality.reflects(5) {
            let m = &frames[SLOT_MIRROR];
            self.overlay.prepare_mirror(
                device,
                queue,
                Mat4::from_cols_array_2d(&m.view_proj),
                Vec3::new(m.camera_pos[0], m.camera_pos[1], m.camera_pos[2]),
                mirror_size,
                m.clip_plane,
            );
        }
        if let Some(v) = &mut self.vivify {
            let game = match (&self.bundles, self.frame_groups.get(GROUP_CAMERA)) {
                (Some(b), Some(frame)) => Some(CameraLayers {
                    env: self.env.as_ref(),
                    pipelines: &self.env_pipelines,
                    frame,
                    variants: &b.variants,
                    objects: &self.objects,
                    frame_uniforms: &self.frame_uniforms,
                    main: frames[SLOT_MAIN],
                    noise_size: self.noise_size,
                    ext: self.ext.as_ref(),
                    ext_cameras: &ext_cameras,
                }),
                _ => None,
            };
            v.finish_samples(
                device,
                queue,
                game.as_ref().map(|g| g as &dyn crate::vivify::GameLayers),
            );
        }
        for (k, slot) in self.custom.iter_mut().enumerate() {
            let Some(v) = slot else { continue };
            v.env_depth = soft_on;
            let trails: &[crate::vivify::SkinnedTrail] =
                if k == crate::vivify::CustomKind::Saber as usize {
                    &self.objects.custom_saber_trails
                } else {
                    &[]
                };
            v.prepare_samples(
                device,
                queue,
                time,
                time + self.shader_clock_offset,
                view,
                eye,
                self.camera.fov_y,
                self.camera.near,
                self.camera.far,
                width,
                height,
                self.samples,
                &self.objects.custom_objects[k],
                trails,
            );
            v.finish_samples(device, queue, None);
            if v.depth_now() && self.bundles.is_some() {
                soft_on = true;
                self.soft_on = true;
            }
        }
        // Theater's CustomBloomPrePass glow of a lone screen
        let mirror_vp = mirror
            .is_some()
            .then(|| Mat4::from_cols_array_2d(&frames[SLOT_MIRROR].view_proj));
        let body_fog = crate::cinema::BodyFog {
            texture: &self.fog_main.published,
            params: frames[SLOT_MAIN].fog,
            fog_tex: frames[SLOT_MAIN].fog_tex,
            eye,
        };
        let glow = crate::cinema::GlowView {
            view_proj: fog_proj * view,
            eye,
            forward: self.camera.rotation * Vec3::Z,
            fov_y: self.camera.fov_y,
            size: FOG_SIZE,
            format: self.bloom_format,
        };
        self.cinema.prepare(
            device,
            queue,
            proj * view,
            mirror_vp,
            self.samples,
            self.depth_format,
            body_fog,
            (width, height),
            Some(glow),
        );
        if let Some(b) = &mut self.backdrop {
            b.prepare(device, self.samples, self.depth_format);
        }
        if let Some(t) = self.targets.as_mut() {
            if t.camera_screen.is_none()
                && self
                    .vivify
                    .as_ref()
                    .is_some_and(|v| !v.layer_cameras().is_empty())
            {
                t.camera_screen = Some(ScreenChain::new(
                    device,
                    queue,
                    &self.post,
                    &t.scene,
                    t.width,
                    t.height,
                    &self.blue_noise,
                    self.noise_size,
                ));
            }
            if let (None, Some(x)) = (
                &t.ext_screen,
                self.ext.as_ref().filter(|x| x.has_screen_pass()),
            ) {
                t.ext_screen = Some(ExtScreen::new(
                    device,
                    x.screen_layout(),
                    &t.grab,
                    t.width,
                    t.height,
                    &self.linear_clamp,
                ));
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });
        // the Vivify geometry programs' compute pre-pass, first in the frame
        for v in self.vivify.iter().chain(self.custom.iter().flatten()) {
            v.encode_geometry(&mut encoder);
        }
        let t = self.targets.as_ref().unwrap();
        self.encode_prepass_and_mirror(&mut encoder, mirror.is_some());
        self.encode_vivify_cameras(device, queue, &mut encoder, frames[SLOT_MAIN], random);
        self.encode_soft_depth(device, &mut encoder, soft_on);
        // 3. the main pass, in render passes around the grabs: queues < 3003, the resolved frame
        // copied into the grab texture, then queues >= 3003 over the kept color and depth; a Vivify
        // GrabPass splits a part the same way
        let grab_at = MAIN_SEGMENTS
            .iter()
            .position(|s| s.0 == GRAB_QUEUE)
            .unwrap();
        let channels = [
            &self.vivify,
            &self.custom[0],
            &self.custom[1],
            &self.custom[2],
        ];
        let mut vgrabs: Vec<_> = channels
            .iter()
            .enumerate()
            .flat_map(|(channel, v)| {
                v.iter().flat_map(move |v| {
                    v.grab_points()
                        .into_iter()
                        .map(move |(q, pos, slot)| (q, pos, slot, channel))
                })
            })
            .collect();
        vgrabs.sort_by_key(|g| (g.0, g.3, g.1));
        let segment_of = |q: i32| {
            MAIN_SEGMENTS
                .iter()
                .position(|s| s.0 <= q && q < s.1)
                .unwrap_or(0)
        };
        // `env_done`: segment `k`'s environment and objects drawn already
        let (mut k, mut env_done, mut vfrom, mut gi) = (0usize, false, [0usize; 4], 0usize);
        // without a reader of the grab the main pass runs as one part (a tile GPU keeps the
        // multisampled targets on chip)
        let own_grab = self.objects.reads_grab();
        let trail_queue = self.objects.trail_kind().queue();
        let (mut first, mut own_done) = (true, !own_grab);
        // Cinema's screens at their queue (3000), once
        let mut screens_done = false;
        let ext_screen = match (
            self.ext.as_ref().filter(|x| x.has_screen_pass()),
            &t.ext_screen,
            self.frame_groups.is_empty(),
        ) {
            (Some(x), Some(s), false) => Some((x, s)),
            _ => None,
        };
        loop {
            let last = own_done && gi >= vgrabs.len();
            // 0: the frame's end, 1: the frame's own grab, 2: a Vivify grab
            let ending;
            {
                let mut pass = main_pass(&mut encoder, t, first, last, ext_screen.is_some());
                if first {
                    if let Some(b) = &self.backdrop {
                        b.encode(&mut pass);
                    }
                    self.cinema.encode_body(&mut pass);
                }
                loop {
                    if k == MAIN_SEGMENTS.len() {
                        ending = 0;
                        break;
                    }
                    if k == grab_at && !screens_done {
                        self.cinema.encode_before_grab(&mut pass);
                        screens_done = true;
                    }
                    if k == grab_at && !own_done {
                        ending = 1;
                        break;
                    }
                    let (lo, hi) = MAIN_SEGMENTS[k];
                    if !env_done {
                        if lo == TRANSPARENT_QUEUE {
                            self.overlay.encode_hud(&mut pass);
                        }
                        self.segment(&mut pass, k);
                        if (lo..hi).contains(&trail_queue) {
                            self.overlay.encode_trails(&mut pass);
                        }
                        env_done = true;
                    }
                    let next = vgrabs.get(gi).filter(|g| segment_of(g.0) == k);
                    if !self.frame_groups.is_empty() {
                        for (channel, v) in channels
                            .iter()
                            .enumerate()
                            .filter_map(|(i, v)| v.as_ref().map(|v| (i, v)))
                        {
                            let to = next.map_or(usize::MAX, |g| {
                                if g.3 == channel {
                                    return g.1;
                                }
                                let end = v.queue_end(g.0);
                                vgrabs[gi..]
                                    .iter()
                                    .find(|other| other.3 == channel)
                                    .map_or(end, |other| end.min(other.1))
                            });
                            v.encode_queues_range(&mut pass, lo..hi, vfrom[channel], to);
                            if next.is_some() {
                                vfrom[channel] = to;
                            }
                        }
                    }
                    if next.is_some() {
                        ending = 2;
                        break;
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
                            bsr_ext::ViewKind::Main,
                            &self.frame_groups[SLOT_MAIN][VARIANT_OBJECTS],
                        );
                    }
                    if last_segment {
                        self.overlay.encode(&mut pass);
                        if let Some(x) = ext {
                            x.encode_scene(
                                &mut pass,
                                ext_queues(lo, hi),
                                AFTER_FLYING_SCORES,
                                bsr_ext::ViewKind::Main,
                                &self.frame_groups[SLOT_MAIN][VARIANT_OBJECTS],
                            );
                        }
                    }
                    k += 1;
                    env_done = false;
                }
            }
            first = false;
            match ending {
                0 => break,
                1 => {
                    encoder.copy_texture_to_texture(
                        t.scene_tex.as_image_copy(),
                        t.grab.as_image_copy(),
                        t.scene_tex.size(),
                    );
                    own_done = true;
                }
                _ => {
                    if let Some((_, pos, _, channel)) = vgrabs.get(gi).copied() {
                        if let Some(v) = channels[channel] {
                            while gi < vgrabs.len()
                                && vgrabs[gi].1 == pos
                                && vgrabs[gi].3 == channel
                            {
                                v.grab(device, &mut encoder, vgrabs[gi].2, &t.scene);
                                gi += 1;
                            }
                        }
                    }
                }
            }
        }
        self.encode_ext_screen(&mut encoder);
        // 4. MainEffect: PyramidBloomMainEffectSO, or NoPostProcessMainEffectSO (its PostRender
        // fade quad draws nothing at fade 1); a Vivify map's BeforeMainEffect Blits run first, its
        // after-chain reads the composite
        if let Some(v) = self.vivify.as_mut() {
            if v.has_before_effects() {
                v.run_before(
                    device,
                    queue,
                    &mut encoder,
                    &t.scene,
                    SCENE_FORMAT,
                    width,
                    height,
                );
            }
        }
        let vivify_after = self.vivify.as_ref().is_some_and(|v| v.has_after_effects());
        {
            let output = match (vivify_after, self.vivify.as_mut()) {
                (true, Some(v)) => v.after_input(device, width, height),
                _ => target,
            };
            // the Blit chain reads the composite's alpha: the scene's bloom mask, as
            // Hidden/MainEffect writes it
            if self.post_process {
                t.screen.run(
                    &mut encoder,
                    queue,
                    &self.post,
                    output,
                    &CompositeFrame { random },
                    self.noise_size,
                    vivify_after,
                );
            } else {
                t.screen
                    .run_no_post(&mut encoder, queue, &self.post, output, vivify_after);
            }
        }
        if let (true, Some(v)) = (vivify_after, self.vivify.as_mut()) {
            v.run_after(device, queue, &mut encoder, target);
        }
        queue.submit(Some(encoder.finish()));
        Some(frames[SLOT_MAIN])
    }
}
