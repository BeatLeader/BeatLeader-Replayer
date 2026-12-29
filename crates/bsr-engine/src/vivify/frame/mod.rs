use super::*;

mod encode;
mod visibility;

pub(in crate::vivify) use visibility::variant_shows;

#[derive(Clone, Copy)]
pub(super) struct FrameInputs {
    pub(super) view_rh: Mat4,
    pub(super) proj_gl: Mat4,
    pub(super) eye: Vec3,
    /// Unity's `_Time.y` (Time.timeSinceLevelLoad)
    pub(super) shader_time: f32,
    pub(super) dt: f32,
    pub(super) near: f32,
    pub(super) far: f32,
    /// unity_OrthoParams: (half width, half height, 0, 1) for an orthographic camera, zero for a
    /// perspective one
    pub(super) ortho: [f32; 4],
}

/// The frame [`VivifyRenderer::prepare_samples`] staged for [`VivifyRenderer::finish_samples`].
#[derive(Clone, Copy)]
pub(super) struct StagedFrame {
    pub(super) dt: f32,
    pub(super) size: [u32; 2],
}

impl VivifyRenderer {
    /// Everything up to the cameras: the instances posed, lit and animated
    /// ([`Self::game_cameras`] are this frame's), then [`Self::finish_samples`].
    /// `shader_clock`: Beat Saber's `_Time.y + _TimeHelperOffset.y`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_samples(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        time: f32,
        shader_clock: f32,
        view: Mat4,
        eye: Vec3,
        fov_y: f32,
        near: f32,
        far: f32,
        width: u32,
        height: u32,
        samples: u32,
        objects: &[SkinnedObject],
        trails: &[SkinnedTrail],
        history: Option<SaberHistory>,
    ) {
        self.samples = samples;
        self.upload_audio_theme(queue);
        let dt = self.advance_clock(time);
        let aspect = width as f32 / height.max(1) as f32;
        let fy = 1.0 / (fov_y.to_radians() * 0.5).tan();
        let proj_gl = gl_perspective(fy / aspect, fy, near, far);
        // Unity's worldToCameraMatrix: the camera's view with z negated (right-handed, looking down
        // -Z)
        let view_rh = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0)) * view;
        let inp = FrameInputs {
            view_rh,
            proj_gl,
            eye,
            shader_time: shader_clock - self.time_helper_offset,
            dt,
            near,
            far,
            ortho: [0.0; 4],
        };
        self.inputs = Some(inp);
        let mut cost: Vec<(&'static str, f64)> = Vec::with_capacity(10);
        let mut lap = {
            let mut last = clock_ms();
            move |cost: &mut Vec<(&'static str, f64)>, name: &'static str| {
                let now = clock_ms();
                cost.push((name, now - last));
                last = now;
            }
        };
        queue.write_buffer(
            &self.frame_main,
            0,
            bytemuck::cast_slice(&[height as f32, 1.0, 0.0, 0.0]),
        );
        self.blit_pool.cursor = 0;
        self.ensure_screen(device, width, height);
        self.ensure_named(device, width, height, time);
        self.ensure_layer_cams(device, width, height, time);
        self.update_textures(device, time);
        let mut active = vec![false; self.instances.len()];
        if self.instantiated {
            for i in self.show.active_prefabs(time) {
                active[i] = true;
            }
        }
        self.assign_objects(device, objects, &mut active);
        self.assign_trails(device, queue, trails, &mut active);
        self.active = active;
        self.free_geometry_records(device, time);
        lap(&mut cost, "assign");
        self.animate(time);
        lap(&mut cost, "animate");
        self.light = self.main_light();
        // before update_switches: SHADOWS_SCREEN and VERTEXLIGHT_ON follow the shadows and the
        // vertex lights
        self.shadow = self.shadow_frame(
            time,
            &inp,
            fov_y,
            aspect,
            width.max(height),
            device.limits().max_texture_dimension_2d,
        );
        self.ambient = self.ambient_at(time);
        self.fog = self.fog_at(time);
        self.update_game_globals(time);
        self.vertex_lights = self.vertex_lights_at(time);
        self.update_switches(time);
        lap(&mut cost, "light");
        self.update_particles(device, queue, time, view, eye, fy / aspect);
        let instances = self
            .instances
            .iter()
            .zip(&self.active)
            .filter(|(_, &on)| on)
            .map(|(i, _)| (i.nodes.as_slice(), i.start, i.active.as_slice()));
        crate::vivify::video::frames(
            instances,
            &self.pack.tables.videos,
            time,
            &mut self.video_frames,
        );
        lap(&mut cost, "particles");
        self.update_line_trails(device, queue, history);
        self.update_skins(device, queue);
        self.update_graphic_meshes(queue);
        lap(&mut cost, "skin");
        // after the particles: their bounds
        self.update_object_lights(&inp);
        self.update_add_lights();
        lap(&mut cost, "object lights");
        cost.push(("particles.sim", self.particle_cost.0));
        cost.push(("particles.expand", self.particle_cost.1));
        self.update_visibility(time, dt);
        self.update_mirrors();
        lap(&mut cost, "visible");
        self.evaluate_dynamic_values(time);
        self.update_probe_bindings(device, time);
        self.geo_frame.set((0, 0));
        self.frame_cost = cost;
        self.staged = Some(StagedFrame {
            dt,
            size: [width, height],
        });
    }

    /// After [`Self::prepare_samples`]: the cameras (`game`: the game's layers for those seeing
    /// them), probes and shadows, then the main view's draws.
    pub(crate) fn finish_samples(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        game: Option<&dyn GameLayers>,
    ) {
        let (Some(inp), Some(StagedFrame { dt, size })) = (self.inputs, self.staged.take()) else {
            return;
        };
        let [width, height] = size;
        let (time, eye) = (self.last_time, inp.eye);
        let mut cost = std::mem::take(&mut self.frame_cost);
        let mut lap = {
            let mut last = clock_ms();
            move |cost: &mut Vec<(&'static str, f64)>, name: &'static str| {
                let now = clock_ms();
                cost.push((name, now - last));
                last = now;
            }
        };
        self.render_cameras(device, queue, &inp, time, height, game);
        lap(&mut cost, "cameras");
        self.render_probes(device, queue, &inp, time, height);
        lap(&mut cost, "probes");
        self.render_shadows(device, queue, &inp, time, height);
        self.render_local_shadows(device, queue, &inp, time, [width, height], height);
        lap(&mut cost, "shadows");
        self.prepare_halos(device, queue, &inp, time);
        let sel: Vec<usize> = (0..self.draws.len())
            .filter(|&di| self.visible[di])
            .collect();
        self.fill_draws(queue, &sel, &inp, [width, height]);
        self.prepare_main_sky(device, queue, &inp, time, [width, height]);
        self.fill_add_lights(device, queue, &inp, [width, height]);
        self.resolve_draw_pipelines(device, time);
        lap(&mut cost, "pipelines");
        self.prepare_geometry_draws(device, queue);
        lap(&mut cost, "geometry");
        let mut order = std::mem::take(&mut self.order);
        self.sort_by_queue(&mut order, |i| (self.draw_origin(i) - eye).length_squared());
        self.order = order;
        self.plan_grabs();
        lap(&mut cost, "sort");
        self.plan_blit_steps(time, dt);
        self.resolve_blit_pipelines(device, time);
        lap(&mut cost, "blits");
        self.frame_cost = cost;
        self.encode_ms.set(0.0);
    }

    fn advance_clock(&mut self, time: f32) -> f32 {
        // Unity's stopped clock: unity_DeltaTime.x 0.0001; a seek (back, or 0.5 s on) steps a 60 Hz
        // frame
        let dt = if time > self.last_time && time - self.last_time < 0.5 {
            time - self.last_time
        } else if time == self.last_time {
            1.0e-4
        } else {
            1.0 / 60.0
        };
        self.last_time = time;
        dt
    }

    fn resolve_draw_pipelines(&mut self, device: &wgpu::Device, time: f32) {
        if self.pipe_samples != self.samples {
            self.pipe_samples = self.samples;
            for d in self.draws.iter_mut() {
                d.pipe = None;
            }
        }
        self.pump_pipelines(device);
        for di in 0..self.draws.len() {
            if self.visible[di] && self.draws[di].pipe.is_none() {
                let k = self.draws[di].pipe_key(self.samples);
                if !self.pipelines.contains_key(&k) {
                    self.note_late(&k, time);
                }
                self.draws[di].pipe = self.pipeline_for(device, &k);
            }
        }
    }
}
