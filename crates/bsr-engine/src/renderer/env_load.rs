use super::*;

impl Renderer {
    pub fn load_env(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> Result<EnvStats, String> {
        // one blocking call: no asynchronous compiles (their promises resolve only when the page's
        // task ends)
        let async_pipelines = self.async_pipelines.take();
        // startup pipelines still compiling: created synchronously now
        self.finish_startup(device);
        let result = self.begin_env(device, queue, bytes).and_then(|()| loop {
            if let Some(stats) = self.step_env(device, queue, usize::MAX)? {
                break Ok(stats);
            }
        });
        self.async_pipelines = async_pipelines;
        result
    }

    /// `step_env` then creates the pipelines and finishes (frames draw nothing meanwhile). Bind a
    /// light show only once `step_env` returned the stats.
    pub fn begin_env(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> Result<(), String> {
        let pack = bsr_pack::Pack::read(bytes).map_err(|e| e.to_string())?;
        self.begin_env_pack(device, queue, pack)
    }

    /// The pack may still be arriving (`Pack::read_partial`): the rest of its levels come through
    /// `env_texels`.
    pub fn begin_env_pack(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mut pack: bsr_pack::Pack<'_>,
    ) -> Result<(), String> {
        if let Some(t) = crate::env::unsupported_texture(&pack, crate::gpu::texel_features(device))
        {
            return Err(format!(
                "environment texture {} is {}: this device lacks {:?}",
                t.file,
                t.format.webgpu_name(),
                t.format.feature()
            ));
        }
        let mut env = EnvScene::load(
            device,
            queue,
            &mut pack,
            &self.material_layout,
            self.camera.position,
        );
        let mut texels = crate::env::TexelUpload::default();
        let texels_next = env.upload_texels(device, queue, &mut texels, pack.texels, 0);
        let light_id_table = pack
            .env_data
            .get_mut("lightIdTable")
            .map(serde_json::Value::take);
        self.pack_tables = Some(PackTables {
            nodes: pack.nodes,
            meshes: pack.meshes,
            materials: pack.materials,
            light_id_table,
            texels,
            texels_next,
        });
        env.setup_particles(
            device,
            queue,
            self.particle_harness,
            self.particle_seed,
            self.precise_particles,
        );
        // BloomFogEnvironmentParams (lighting.json fog) and the fog chains' auto exposure
        let fog = &env.lighting["fog"];
        let g = |k: &str, d: f64| fog[k].as_f64().unwrap_or(d) as f32;
        self.fog_params = if fog.is_object() {
            [
                g("attenuation", 0.0),
                g("offset", 0.0),
                g("heightFogStartY", -300.0),
                g("heightFogHeight", 10.0),
            ]
        } else {
            [0.0, 0.0, -300.0, 10.0]
        };
        self.env_fog = self.fog_params;
        let limit = g("autoExposureLimit", 1000.0);
        let legacy = fog["legacyAutoExposure"].as_bool().unwrap_or(false);
        self.env_exposure = (limit, legacy);
        self.fog_main = FogChain::new(
            device,
            queue,
            &self.post,
            FOG_SIZE,
            false,
            limit,
            legacy,
            &self.blue_noise,
        );
        self.fog_mirror = FogChain::new(
            device,
            queue,
            &self.post,
            MIRROR_FOG_SIZE,
            true,
            limit,
            legacy,
            &self.blue_noise,
        );
        self.background = parse_background(&env.lighting);
        if let Some(bg) = &mut self.background {
            bg.node_index = bg.node.as_deref().and_then(|p| env.find_path(p));
        }
        self.objects.set_beat_effect_environment(&env.lighting);
        self.objects.set_debris_environment(&env.name);
        self.objects.set_floor_tiles(env.floor_tile_params());
        // with asynchronous compiles the classic style's pipelines start with the environment's
        let classic = env.lighting["objectStyle"].as_str() == Some("classic");
        self.classic_objects_pending = false;
        match self.async_pipelines.take() {
            Some(a) if classic => {
                self.objects.set_classic(device, false);
                a.prime(true);
                self.objects.prime_classic(device);
                a.prime(false);
                self.classic_objects_pending = true;
                self.async_pipelines = Some(a);
            }
            a => {
                self.async_pipelines = a;
                self.objects.set_classic(device, classic);
            }
        }
        self.background_tint = None;
        self.scheme =
            bsr_game::lights::LightColorScheme::from_lighting(&env.lighting["colorScheme"]);
        // the AudioLink stand-in's theme colours
        if let (Some(v), Some(s)) = (self.vivify.as_mut(), self.scheme.as_ref()) {
            v.set_audio_link_scheme(s);
        }
        self.objects.light_scheme = self.scheme;
        self.env = Some(env);
        self.env_pipelines.clear();
        self.bundles = None;
        self.env_ready = false;
        self.env_primed = false;
        // the steps' warm-up draws through them
        self.build_sky(device, queue)?;
        if self.async_pipelines.is_none() {
            self.ensure_sky_pipelines(device)?;
        }
        if let Some(env) = &mut self.env {
            env.upload(queue);
        }
        self.write_scene(queue);
        self.rebuild_frame_groups(device);
        Ok(())
    }

    /// From section offset `base` (at most the offset the previous call returned). Returns the
    /// offset of the first level still to write, None once every level is written.
    pub fn env_texels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texels: &[u8],
        base: u64,
    ) -> Result<Option<u64>, String> {
        let (Some(env), Some(t)) = (&self.env, &mut self.pack_tables) else {
            return Err("no environment loading".into());
        };
        if t.texels_next.is_some() {
            t.texels_next = env.upload_texels(device, queue, &mut t.texels, texels, base);
        }
        Ok(t.texels_next)
    }

    pub fn env_tables(&self) -> Option<bsr_game::lights::EnvTables<'_>> {
        let (env, t) = (self.env.as_ref()?, self.pack_tables.as_ref()?);
        Some(bsr_game::lights::EnvTables {
            nodes: &t.nodes,
            extras: Some(env.extras()),
            meshes: &t.meshes,
            materials: &t.materials,
            lighting: &env.lighting,
            light_id_table: t.light_id_table.as_ref(),
        })
    }

    /// Creates and warms up to `max_pipelines` new pipelines; after the last, the draw bundles.
    /// None: call again next frame.
    pub fn step_env(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        max_pipelines: usize,
    ) -> Result<Option<EnvStats>, String> {
        let Some(env) = &self.env else {
            return Err("no environment loading".into());
        };
        if self.env_ready {
            return Ok(Some(env.stats));
        }
        let mut max_pipelines = max_pipelines;
        if self.async_pipelines.is_some() {
            // every pipeline starts compiling in the first step; the steps wait until all resolved,
            // then create them
            if !self.env_primed {
                let mut keys = env.pipelines.clone();
                keys.extend(self.sky_keys());
                let before = self.primed.len();
                self.prime_pipelines(device, &keys)?;
                self.env_primed = true;
                let started = self.primed.len() - before;
                if let Some(env) = &mut self.env {
                    env.stats.async_compiles = started;
                }
            }
            let a = self.async_pipelines.as_ref().unwrap();
            let failures = a.take_failures();
            if !failures.is_empty() {
                log::warn!(
                    "asynchronous pipeline compiles failed (created synchronously): {failures}"
                );
            }
            if a.pending() > 0 || !self.finish_startup(device) {
                return Ok(None);
            }
            self.ensure_sky_pipelines(device)?;
            if std::mem::take(&mut self.classic_objects_pending) {
                self.objects.set_classic(device, true);
            }
            max_pipelines = usize::MAX;
        }
        // a pack still streaming in waits for its last level
        if self
            .pack_tables
            .as_ref()
            .is_none_or(|t| t.texels_next.is_some())
        {
            return Ok(None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.async_pipelines.is_none() && !self.env_primed {
            let mut keys = self
                .env
                .as_ref()
                .map(|e| e.pipelines.clone())
                .unwrap_or_default();
            keys.extend(self.sky_keys());
            self.create_pipelines_parallel(device, &keys)?;
            self.env_primed = true;
        }
        let done = self.build_pipelines_step(device, max_pipelines)?;
        self.warm_up(device, queue);
        if !done {
            return Ok(None);
        }
        self.rebuild_bundles(device);
        self.env_ready = true;
        let modules = self.modules.len();
        let env = self.env.as_mut().unwrap();
        env.stats.shader_modules = modules;
        Ok(Some(env.stats))
    }

    pub fn env_ready(&self) -> bool {
        self.env.is_some() && self.env_ready
    }
}
