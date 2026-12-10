use super::*;

impl Renderer {
    /// Call after `bind_light_show`.
    pub fn set_fire_events(
        &mut self,
        events: &[(i32, Vec<bsr_game::lights::FireColorEvent>)],
        song_end: f32,
    ) {
        if let Some(env) = &mut self.env {
            env.set_fire_events(events, song_end);
        }
    }

    pub fn set_anim_clock(&mut self, clock: crate::env::legacy_anim::AnimClock) {
        if let Some(env) = &mut self.env {
            env.legacy.clock = clock.clone();
        }
        self.anim_clock = clock;
    }

    /// None: no screen. A map without such an event shows its cover.
    pub fn video_event_type(&self) -> Option<i32> {
        self.env.as_ref().and_then(|e| e.video_event_type())
    }

    /// VideoProjectionEffect without a video event: RGBA8 as stored (rows top first); None clears
    /// it. A later light-show bind keeps it.
    pub fn set_video_cover(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        image: Option<(&[u8], u32, u32)>,
    ) {
        if let Some(env) = &mut self.env {
            env.set_video_cover(device, queue, image);
        }
    }

    /// BasicSpectrogramData.ProcessedSamples (64 bands in 0..1; missing bands are 0). Call once per
    /// frame before `render`.
    pub fn set_spectrum(&mut self, queue: &wgpu::Queue, bands: &[f32]) {
        let mut s = [[0.0f32; 4]; 16];
        for (i, v) in bands.iter().take(64).enumerate() {
            s[i / 4][i % 4] = *v;
        }
        self.spectrum = s;
        if let Some(env) = &mut self.env {
            // the spectrogram rows' property blocks follow with the next light frame
            env.set_spectrum(bands);
            queue.write_buffer(
                &self.scene_uniforms,
                std::mem::offset_of!(SceneUniforms, spectrum) as u64,
                bytemuck::cast_slice(&s),
            );
        }
    }

    pub(super) fn write_scene(&self, queue: &wgpu::Queue) {
        let Some(env) = &self.env else { return };
        let mut scene = env.scene;
        scene.spectrum = self.spectrum;
        if let Some(v) = self.debug_probe_bake {
            scene.probe_bake = [[v; 4]; 6];
        }
        // Theater's screen light in the first LightManager slot the light show leaves free
        if let (Some(l), false) = (self.cinema.light(), env.part_is_hidden("lighting")) {
            if let Some(k) = (0..5).find(|&k| !env.dir_used[k]) {
                scene.dir_direction[k] = [l.direction.x, l.direction.y, l.direction.z, 0.0];
                scene.dir_color[k] = [l.color[0], l.color[1], l.color[2], 1.0];
                scene.dir_pos_radius[k] = [l.position.x, l.position.y, l.position.z, l.radius];
            }
        }
        // _ColorsArray only as far as the environment's arrays reach
        let used = std::mem::offset_of!(SceneUniforms, color_arrays) + env.color_array_used() * 16;
        queue.write_buffer(&self.scene_uniforms, 0, &bytemuck::bytes_of(&scene)[..used]);
    }

    pub fn bind_light_show(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
    ) {
        if let Some(env) = &mut self.env {
            env.mirror_quality = self.mirror_quality;
            env.post_process = self.post_process;
            env.set_main_effect(device, queue, self.post_process);
            env.set_hidden_parts(
                self.hidden_env_parts
                    .get(&env.name)
                    .map_or(&[][..], Vec::as_slice),
            );
            self.objects.mirror_layers = self.mirror_quality.reflect_layers();
            env.bind_rig(device, queue, rig);
            env.legacy.clock = self.anim_clock.clone();
        }
        if let Err(e) = self.build_pipelines(device) {
            log::error!("pipelines: {e}");
        }
        self.rebuild_frame_groups(device);
        if let Some(env) = &self.env {
            self.stats_draws = env.stats.draws;
        }
        // pipelines this bind added (normally none) warm up at the next render
        self.warm_pending = true;
    }

    pub fn particles_mut(&mut self) -> Option<&mut bsr_particles::ParticleScene> {
        self.env
            .as_mut()
            .and_then(|e| e.particles.as_mut())
            .map(|p| &mut p.scene)
    }

    /// Call after `load_env` (seek-pure). `scheme`: the light show's resolved scheme.
    pub fn set_particle_events(
        &mut self,
        events: &bsr_particles::BasicEvents,
        scheme: &bsr_game::lights::LightColorScheme,
    ) {
        if let Some(env) = &mut self.env {
            env.set_particle_events(events, &|name| scheme.slot(name));
        }
    }

    /// Call before `render`.
    pub fn apply_light_frame(
        &mut self,
        queue: &wgpu::Queue,
        rig: &bsr_game::LightRig,
        frame: &bsr_game::LightFrame,
    ) {
        if let Some(env) = &mut self.env {
            env.apply(queue, rig, frame);
        }
        // _SpawnRotation and the BeatLines' light id color, read by the next objects update
        self.objects.light_frame(frame);
        if self.objects.ext_on {
            self.objects.ext_light_layers = bsr_game::lights::light_layers(rig, frame);
        }
        self.cinema.set_copies(&frame.cinema_screens);
        self.background_tint = frame.background_tint;
        // BloomFogSO's parameters with Chroma's customizations: BloomPrePassRendererSO calls
        // UpdateShaderParams every frame
        let fog = &frame.fog;
        self.fog_params = [0, 1, 2, 3].map(|i| fog.params[i].unwrap_or(self.env_fog[i]));
        let exposure = if fog.transition {
            (1000.0, false)
        } else {
            self.env_exposure
        };
        self.fog_main
            .set_auto_exposure(queue, exposure.0, exposure.1);
        self.fog_mirror
            .set_auto_exposure(queue, exposure.0, exposure.1);
        self.write_scene(queue);
    }
}
