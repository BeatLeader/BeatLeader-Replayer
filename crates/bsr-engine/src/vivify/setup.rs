use super::*;

impl VivifyRenderer {
    pub(super) fn make_expanders(&mut self, device: &wgpu::Device) {
        if !self.particle_slots.is_empty() {
            self.particle_expander = Some(
                crate::vivify::particles::expander::ParticleExpander::new(device),
            );
        }
        if !self.skinned.is_empty() {
            self.skin_expander = Some(crate::vivify::skinning::SkinExpander::new(device));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        show: VivifyShow,
        pack: Pack,
        scene_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        samples: u32,
        out_format: wgpu::TextureFormat,
    ) -> VivifyRenderer {
        let (defaults, clamp_sampler) = default_resources(device, queue);
        let quad = unit_quad(device, queue);
        let frame_buf = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let frame_main = frame_buf("vivify frame main");
        let frame_blit = frame_buf("vivify frame blit");
        let (flip_bgl, flip_pipeline, flip_opaque) = flip_pipelines(device, out_format);
        let material_asset = Vec::new();
        let (report, log) = load_summary(&show, &pack);
        VivifyRenderer {
            show,
            pack,
            material_asset,
            meshes: Vec::new(),
            builtin: HashMap::new(),
            game_meshes: HashMap::new(),
            game_mesh_data: Vec::new(),
            bound: Vec::new(),
            tints: HashMap::new(),
            textures: Vec::new(),
            texture_arrays: Vec::new(),
            array_slots: HashMap::new(),
            defaults,
            programs: Vec::new(),
            pipelines: HashMap::new(),
            pipeline_list: Vec::new(),
            pipeline_ids: HashMap::new(),
            failed_pipelines: std::collections::HashSet::new(),
            pipe_samples: samples,
            plans: Vec::new(),
            plan_index: HashMap::new(),
            arena: Arena::default(),
            shared_blocks: Vec::new(),
            shared_index: HashMap::new(),
            dynamic_keys: Vec::new(),
            dynamic_index: HashMap::new(),
            dynamic_values: Vec::new(),
            inline_samplers: HashMap::new(),
            prop_index: None,
            instances: Vec::new(),
            clip_keys: Vec::new(),
            draws: Vec::new(),
            blit_draws: Vec::new(),
            blit_of_material: HashMap::new(),
            frame_main,
            frame_blit,
            quad,
            chain: None,
            flip_pipeline,
            flip_opaque,
            flip_bgl,
            clamp_sampler,
            scene_format,
            depth_format,
            samples,
            out_format,
            active: Vec::new(),
            visible: Vec::new(),
            order: Vec::new(),
            steps: [Vec::new(), Vec::new()],
            named: Vec::new(),
            chain_pipes: HashMap::new(),
            captures: (f32::NAN, Vec::new()),
            texture_events: Vec::new(),
            texture_overrides: HashMap::new(),
            clamped: HashMap::new(),
            inputs: None,
            staged: None,
            last_time: f32::NEG_INFINITY,
            log,
            limit_skipped: Vec::new(),
            report,
            load_report: serde_json::Value::Null,
            time_helper_offset: 0.0,
            skins: None,
            pools: Vec::new(),
            light: None,
            ambient: Ambient::default(),
            fog: Default::default(),
            main_effect: true,
            game: Default::default(),
            particle_slots: Vec::new(),
            precise_particles: true,
            field_nodes: Vec::new(),
            collider_nodes: Vec::new(),
            collider_geoms: HashMap::new(),
            collision_world: None,
            collisions_off: false,
            dump_before: false,
            before_dump: None,
            screen_base: None,
            particle_debug: None,
            particle_anchored: Vec::new(),
            video_frames: Vec::new(),
            particle_expander: None,
            frame_cost: Vec::new(),
            encode_ms: std::cell::Cell::new(0.0),
            particle_cost: (0.0, 0.0),
            only_shader: None,
            mpb_override: Vec::new(),
            ambient_override: None,
            light_order: None,
            track_ids: None,
            track_roots: (f32::NAN, Vec::new()),
            screen_names: Vec::new(),
            screen: None,
            scene_flip: None,
            grabs: Vec::new(),
            skinned: Vec::new(),
            game_slots: Vec::new(),
            mirror_view: Default::default(),
            skin_expander: None,
            trail_slots: HashMap::new(),
            graphic_meshes: Vec::new(),
            line_trails: Vec::new(),
            follow: Vec::new(),
            sort_origins: HashMap::new(),
            depth_used: false,
            depth_now: false,
            env_depth: false,
            instantiated: true,
            main_layers: u32::MAX,
            depth_copy: None,
            depth_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vivify depth texture"),
                ..Default::default()
            }),
            vertex_lights: VertexLights::default(),
            object_lights: Vec::new(),
            material_masks: Vec::new(),
            vertex_bits: Vec::new(),
            light_spans: None,
            light_notes: Vec::new(),
            light_tally: [0; 2],
            building_span: (f32::NEG_INFINITY, f32::INFINITY),
            spawn_frames: None,
            replay_frames: None,
            background: None,
            pipe_events: PipelineEvents::default(),
            cameras: Vec::new(),
            camera_frames: Vec::new(),
            camera_content: HashMap::new(),
            camera_spans: HashMap::new(),
            rt_reads: None,
            camera_depth_copy: None,
            blit_pool: BlitPool::default(),
            probes: Vec::new(),
            probe_conv: None,
            cube_draws: Vec::new(),
            probe_frames: Vec::new(),
            probe_groups: HashMap::new(),
            probe_own: HashMap::new(),
            skies: Vec::new(),
            main_skies: Default::default(),
            probes_off: false,
            stencil_off: false,
            hide_materials: Vec::new(),
            debug_hide: DebugHide::default(),
            hold_last: f32::NAN,
            hold_keys: None,
            geo_pipes: HashMap::new(),
            geo_primed: Default::default(),
            geo_out: HashMap::new(),
            geo_faces: HashMap::new(),
            geo_placeholder: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify geometry stand-in"),
                size: 16,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            geo_bytes: 0,
            tess_check: Default::default(),
            last_active: Vec::new(),
            geo_frame: Default::default(),
            geo_list: (0, Vec::new()),
            geo_main: Vec::new(),
            shadows_used: false,
            shadow_bits: Vec::new(),
            shadow: None,
            shadow_map: None,
            shadow_collect: None,
            shadow_stats: (0, 0.0),
            shadows_off: false,
            add_draws: Default::default(),
            vertex_lit_draws: Default::default(),
            vertex_lit_now: Default::default(),
            add_lit: HashMap::new(),
            adds: AddDraws::default(),
            local_shadows: Default::default(),
            particle_max_sizes: Vec::new(),
            falloff: None,
            audio_link: None,
            audio_theme: [[0.0; 4]; 4],
            audio_theme_dirty: false,
            audio_string: audio_link_string(UNKNOWN_USER),
            audio_link_read: None,
            layer_cams: Vec::new(),
            layer_depth_copy: None,
            game_targets: HashMap::new(),
            game_copy: HashMap::new(),
            mirror_keys: Vec::new(),
            halos: Default::default(),
        }
    }
}

fn default_resources(device: &wgpu::Device, queue: &wgpu::Queue) -> (Defaults, wgpu::Sampler) {
    let default_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify default"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify clamp"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify shadow"),
        compare: Some(wgpu::CompareFunction::LessEqual),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let depth_view = default_depth(device, queue, 1);
    let depth_cube = default_depth(device, queue, 6);
    // builtintex::GenerateBuiltinTextures in a linear color space player: white, black, red
    // and grey are sRGB, so grey samples as 0.212 (unity_ColorSpaceDouble detail math)
    let (unorm, srgb) = (
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    );
    let d2 = |rgba, format| {
        texture_1x1(
            device,
            queue,
            rgba,
            format,
            TextureDimension::D2,
            &default_sampler,
        )
    };
    let defaults = Defaults {
        white: d2([255; 4], srgb),
        black: d2([0; 4], srgb),
        red: d2([255, 0, 0, 0], srgb),
        gray: d2([127; 4], srgb),
        linear_gray: d2([127; 4], unorm),
        bump: d2([127, 127, 255, 255], unorm),
        black_cube: texture_1x1(
            device,
            queue,
            [0, 0, 0, 0],
            unorm,
            TextureDimension::Cube,
            &default_sampler,
        ),
        gray_cube: texture_1x1(
            device,
            queue,
            [128; 4],
            srgb,
            TextureDimension::Cube,
            &default_sampler,
        ),
        d3: texture_1x1(
            device,
            queue,
            [255; 4],
            unorm,
            TextureDimension::D3,
            &default_sampler,
        ),
        array: texture_1x1(
            device,
            queue,
            [255; 4],
            unorm,
            TextureDimension::D2Array,
            &default_sampler,
        ),
        cutout: cutout_texture(device, queue),
        depth: depth_view,
        depth_cube,
        shadow_sampler,
    };
    (defaults, clamp_sampler)
}

/// GL depth 1 = far: an unshadowed shadow map / an empty depth texture; six layers: a cube.
fn default_depth(device: &wgpu::Device, queue: &wgpu::Queue, layers: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify default depth"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let mut enc = device.create_command_encoder(&Default::default());
    for layer in 0..layers {
        let face = tex.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let _ = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vivify default depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &face,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    queue.submit(Some(enc.finish()));
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(if layers == 6 {
            wgpu::TextureViewDimension::Cube
        } else {
            wgpu::TextureViewDimension::D2
        }),
        ..Default::default()
    })
}

fn unit_quad(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuMesh {
    let quad = upload_mesh(
        device,
        queue,
        &{
            let mut v = Vec::new();
            for (p, uv) in [
                ([0.0f32, 0.0, 0.1], [0.0f32, 0.0]),
                ([1.0, 0.0, 0.1], [1.0, 0.0]),
                ([1.0, 1.0, 0.1], [1.0, 1.0]),
                ([0.0, 1.0, 0.1], [0.0, 1.0]),
            ] {
                let mut x = [0f32; 46];
                x[0..3].copy_from_slice(&p);
                x[3..6].copy_from_slice(&[0.0, 0.0, 1.0]);
                x[6..10].copy_from_slice(&[1.0, 0.0, 0.0, 1.0]);
                x[10..14].copy_from_slice(&[1.0; 4]);
                x[14..18].copy_from_slice(&[uv[0], uv[1], 0.0, 1.0]);
                for k in 1..8 {
                    x[14 + 4 * k + 3] = 1.0;
                }
                v.extend_from_slice(bytemuck::cast_slice(&x));
            }
            v
        },
        // clockwise as seen (Unity's front faces): image effects with Cull Back keep it
        bytemuck::cast_slice(&[0u32, 2, 1, 0, 3, 2]),
        vec![(0, 6, 0)],
    );
    quad
}

fn flip_pipelines(
    device: &wgpu::Device,
    out_format: wgpu::TextureFormat,
) -> (
    wgpu::BindGroupLayout,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
) {
    let flip_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vivify flip"),
        source: wgpu::ShaderSource::Wgsl(FLIP_WGSL.into()),
    });
    let flip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vivify flip"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let flip_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vivify flip"),
        bind_group_layouts: &[Some(&flip_bgl)],
        ..Default::default()
    });
    let flip_with = |entry: &str| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vivify flip"),
            layout: Some(&flip_layout),
            vertex: wgpu::VertexState {
                module: &flip_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &flip_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(out_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let (flip_pipeline, flip_opaque) = (flip_with("fs"), flip_with("fs_opaque"));
    (flip_bgl, flip_pipeline, flip_opaque)
}

fn load_summary(show: &VivifyShow, pack: &Pack) -> (String, Vec<String>) {
    let t = &pack.tables;
    let report = format!(
        "{} prefab / {} property / {} blit events; {} programs ({} DXBC, {} GLSL; {} failed), {} materials ({} drawn), {} meshes, {} textures, {} clips; unsupported {:?}",
        show.prefabs.len(),
        show.props.len(),
        show.blits.len(),
        t.stats.programs_ok,
        t.stats.programs_dxbc,
        t.stats.programs_glsl,
        t.stats.programs_failed,
        t.stats.materials,
        t.stats.materials_drawn,
        t.stats.meshes,
        t.stats.textures,
        t.stats.clips,
        show.unsupported
    );
    let mut log = t.log.clone();
    log.extend(
        t.stats
            .glsl_fallbacks
            .iter()
            .map(|f| format!("GLSL program (DXBC failed): {f}")),
    );
    (report, log)
}
