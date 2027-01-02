use super::*;

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> Renderer {
        Self::new_with_samples(device, queue, format, MAIN_SAMPLES)
    }

    pub fn new_with_samples(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        samples: u32,
    ) -> Renderer {
        let frame_layouts: Vec<wgpu::BindGroupLayout> = FRAME_VARIANTS
            .iter()
            .map(|&m| {
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("frame"),
                    entries: &frame_entries(m),
                })
            })
            .collect();
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &material_entries(),
        });
        let pipeline_layouts: Vec<wgpu::PipelineLayout> = frame_layouts
            .iter()
            .map(|f| {
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("env"),
                    bind_group_layouts: &[Some(f), Some(&material_layout)],
                    ..Default::default()
                })
            })
            .collect();
        let frame_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame uniforms"),
            size: FRAME_STRIDE * FRAME_SLOTS,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene uniforms"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // the game's D3D11 target: reversed D32 float depth with 8-bit stencil
        let depth_format = if device
            .features()
            .contains(wgpu::Features::DEPTH32FLOAT_STENCIL8)
        {
            wgpu::TextureFormat::Depth32FloatStencil8
        } else {
            wgpu::TextureFormat::Depth24PlusStencil8
        };
        // RGB111110Float where renderable, else half floats
        let bloom_format = if device
            .features()
            .contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
        {
            wgpu::TextureFormat::Rg11b10Ufloat
        } else {
            wgpu::TextureFormat::Rgba16Float
        };
        // _blackCubemap: an environment without a probe
        let black_cube = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("black cube"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 6,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            });
        // _blackTexture (the pre-pass's own fog texture, a skipped reflection)
        let black = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("black"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let probe_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("trilinear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let linear_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bilinear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Noise3DTexturesGenerator's global _CutoutTex
        let cutout = {
            let n = crate::objects::noise::SIZE as u32;
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("_CutoutTex"),
                size: wgpu::Extent3d {
                    width: n,
                    height: n,
                    depth_or_array_layers: n,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                tex.as_image_copy(),
                &crate::objects::noise::cutout_volume(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(n),
                    rows_per_image: Some(n),
                },
                tex.size(),
            );
            tex.create_view(&Default::default())
        };
        let repeat_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bilinear repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (blue_noise, noise_size) = post::blue_noise(device, queue);
        let line_mask = post::line_mask(device, queue);
        // the browser compiles the startup pipelines asynchronously: stand-ins until
        // `finish_startup`
        let async_pipelines = crate::async_pipelines::AsyncPipelines::new(device);
        if let Some(a) = &async_pipelines {
            a.prime(true);
        }
        let objects_layout = &frame_layouts[VARIANT_OBJECTS];
        let post_and_fogs = || {
            let post = PostPipelines::new(device, bloom_format, format);
            let fog_main = FogChain::new(
                device,
                queue,
                &post,
                FOG_SIZE,
                false,
                1000.0,
                false,
                &blue_noise,
            );
            let fog_mirror = FogChain::new(
                device,
                queue,
                &post,
                MIRROR_FOG_SIZE,
                true,
                1000.0,
                false,
                &blue_noise,
            );
            (post, fog_main, fog_mirror)
        };
        let objects_of = || {
            crate::objects::ObjectRenderer::new(
                device,
                queue,
                SCENE_FORMAT,
                depth_format,
                samples,
                SOFT_DEPTH_FORMAT,
                objects_layout,
                &material_layout,
            )
        };
        #[cfg(not(target_arch = "wasm32"))]
        let ((post, fog_main, fog_mirror), objects, stencil_ref_pipeline) =
            std::thread::scope(|s| {
                let objects = s.spawn(objects_of);
                let stencil = s.spawn(|| stencil_ref_pipeline(device, depth_format, samples));
                let pf = post_and_fogs();
                (
                    pf,
                    objects.join().expect("the objects' pipelines"),
                    stencil.join().expect("the stencil pipeline"),
                )
            });
        #[cfg(target_arch = "wasm32")]
        let ((post, fog_main, fog_mirror), objects, stencil_ref_pipeline) = (
            post_and_fogs(),
            objects_of(),
            stencil_ref_pipeline(device, depth_format, samples),
        );
        // the reflection shares the frame's formats and sample count (the objects draw it with the
        // same pipelines)
        let mirror_targets = MirrorTargets::new(
            device,
            crate::graphics::MirrorQuality::High.mono_size(),
            samples,
            depth_format,
        );
        let sky_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(a) = &async_pipelines {
            a.prime(false);
        }
        Renderer {
            startup_pending: async_pipelines.is_some(),
            async_pipelines,
            stats_draws: 0,
            warmed: std::collections::HashSet::new(),
            sky_warmed: false,
            objects_warmed: false,
            warm_pending: false,
            env_ready: false,
            spectrum: [[0.0; 4]; 16],
            particle_harness: false,
            particle_seed: 0x2545_f491,
            precise_particles: true,
            dummy_particles: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("no particles"),
                size: 512,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            dummy_depth: attachment(device, "no soft depth", 1, 1, SOFT_DEPTH_FORMAT, 1, true),
            soft_on: false,
            objects,
            overlay: crate::overlay::Overlay::default(),
            song_view: {
                let mut v = crate::song_view::SongView::default();
                v.set_texture_limit(device.limits().max_texture_dimension_2d);
                v
            },
            vivify: None,
            custom: std::array::from_fn(|_| None),
            ext: None,
            ext_paused: false,
            ext_game: Default::default(),
            ext_eye: bsr_ext::Eye::Hmd,
            ext_side: [None; crate::side_views::SLOTS],
            side_canvas: [0, 0],
            black_cube,
            black,
            probe_sampler,
            linear_clamp,
            cutout,
            repeat_linear,
            blue_noise,
            noise_size,
            line_mask,
            debug_probe_bake: None,
            debug_hide_env: false,
            flat_backdrop: None,
            format,
            stencil_ref_pipeline,
            depth_format,
            bloom_format,
            camera: Camera::default(),
            random_value: None,
            anim_clock: crate::env::legacy_anim::AnimClock::default(),
            mirror_quality: crate::graphics::MirrorQuality::High,
            post_process: true,
            hidden_env_parts: HashMap::new(),
            samples,
            side_views: crate::side_views::SideViews::default(),
            cached_preview_rect: None,
            cinema: Default::default(),
            backdrop: None,
            shader_clock_offset: 0.0,
            frame_layouts,
            material_layout,
            pipeline_layouts,
            frame_uniforms,
            scene_uniforms,
            frame_groups: Vec::new(),
            modules: HashMap::new(),
            pipeline_cache: HashMap::new(),
            pipeline_ids: HashMap::new(),
            primed: std::collections::HashSet::new(),
            env_primed: false,
            classic_objects_pending: false,
            env_pipelines: Vec::new(),
            targets: None,
            target_pool: Vec::new(),
            target_pool_limit: 0,
            post,
            fog_main,
            fog_mirror,
            mirror_targets,
            sky_params,
            sky_group: None,
            sky_pipelines: None,
            bundles: None,
            direct_draws: false,
            background: None,
            background_tint: None,
            scheme: None,
            local_player: None,
            fog_params: [0.0, 0.0, -300.0, 10.0],
            env_fog: [0.0, 0.0, -300.0, 10.0],
            env_exposure: (1000.0, false),
            env: None,
            pack_tables: None,
            rng: 0x9e37_79b9,
        }
    }
}
