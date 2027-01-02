use super::track_mirror::TrackMirrorLayouts;
use super::*;

pub(super) const MESH_NAMES: [(MeshId, &str); 13] = [
    (MeshId::NoteCube, "note_cube"),
    (MeshId::ChainHead, "chain_head"),
    (MeshId::ChainLink, "chain_link"),
    (MeshId::Bomb, "bomb"),
    (MeshId::BombDebris, "bomb_debris"),
    (MeshId::Arrow, "arrow"),
    (MeshId::Quad, "quad"),
    (MeshId::SaberBlade, "saber_blade"),
    (MeshId::SaberEdges, "saber_edges"),
    (MeshId::SaberHandle, "saber_handle"),
    (MeshId::WallFrame, "wall_frame"),
    (MeshId::WallCore, "wall_core"),
    (MeshId::WallFakeGlow, "wall_fake_glow"),
];

/// 20-22 are the trails'.
pub(super) const TEXTURE_NAMES: [&str; 12] = [
    "notes_reflection",
    "cutout_noise",
    "arrow_glow",
    "circle_glow",
    "mist_noise",
    "displacement_noise",
    "fake_glow",
    "saber_noise",
    "gradient_stripe",
    "distortion_wave",
    "saber_glow",
    "sparkle",
];

/// headset.wgsl `headset_vertices`
pub(super) const HEADSET_BINDING: u32 = 40;

pub(super) fn texture_bindings(k: usize) -> (u32, u32) {
    match k {
        0..8 => (2 + k as u32, 10 + k as u32),
        8 => (18, 19),
        _ => (23 + 2 * (k as u32 - 9), 24 + 2 * (k as u32 - 9)),
    }
}

/// [`bsr_vivify::pack::MeshRef::Game`]
pub(super) const GAME_MESHES: [&str; 2] = ["wall_core", "wall_frame"];

/// The Vivify vertex layout (46 floats: position, normal, tangent, white color, uv0, uv1-7 (0, 0,
/// 0, 1)) with u32 indices.
pub(super) fn vivify_mesh(
    vertices: &[u8],
    indices: &[u8],
    m: &asset::MeshRecord,
) -> (Vec<u8>, Vec<u8>) {
    let mut out: Vec<f32> = Vec::with_capacity(m.vertex_count as usize * 46);
    for k in 0..m.vertex_count as usize {
        let at = (m.base_vertex as usize + k) * asset::VERTEX_STRIDE;
        let v: asset::Vertex =
            bytemuck::pod_read_unaligned(&vertices[at..at + asset::VERTEX_STRIDE]);
        out.extend_from_slice(&v.position);
        out.extend_from_slice(&v.normal);
        out.extend_from_slice(&v.tangent);
        out.extend_from_slice(&[1.0; 4]);
        out.extend_from_slice(&[v.uv[0], v.uv[1], 0.0, 1.0]);
        for _ in 1..8 {
            out.extend_from_slice(&[0.0, 0.0, 0.0, 1.0]);
        }
    }
    let idx: Vec<u32> = (0..m.index_count as usize)
        .map(|k| (m.first_index as usize + k) * 2)
        .map(|at| u16::from_le_bytes([indices[at], indices[at + 1]]) as u32)
        .collect();
    (
        bytemuck::cast_slice(&out).to_vec(),
        bytemuck::cast_slice(&idx).to_vec(),
    )
}

pub(super) fn sampler_for(device: &wgpu::Device, t: &TextureRecord) -> wgpu::Sampler {
    let wrap = |w: u32| match w {
        0 => wgpu::AddressMode::Repeat,
        1 => wgpu::AddressMode::ClampToEdge,
        _ => wgpu::AddressMode::MirrorRepeat,
    };
    let mipped = t.levels.len() > 1;
    let (mag, min, mip) = match t.filter {
        0 => (
            wgpu::FilterMode::Nearest,
            wgpu::FilterMode::Nearest,
            wgpu::MipmapFilterMode::Nearest,
        ),
        // Unity Bilinear: the nearest mip
        1 => (
            wgpu::FilterMode::Linear,
            wgpu::FilterMode::Linear,
            wgpu::MipmapFilterMode::Nearest,
        ),
        _ => (
            wgpu::FilterMode::Linear,
            wgpu::FilterMode::Linear,
            wgpu::MipmapFilterMode::Linear,
        ),
    };
    let aniso = if t.filter == 2 && mipped && t.aniso > 1 {
        t.aniso.min(16) as u16
    } else {
        1
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(&t.name),
        address_mode_u: wrap(t.wrap_u),
        address_mode_v: wrap(t.wrap_v),
        address_mode_w: wrap(t.wrap_w),
        mag_filter: mag,
        min_filter: min,
        mipmap_filter: mip,
        anisotropy_clamp: aniso,
        ..Default::default()
    })
}

pub(super) fn texture_format(name: &str) -> Result<wgpu::TextureFormat, String> {
    Ok(match name {
        "rgba8unorm" => wgpu::TextureFormat::Rgba8Unorm,
        "rgba8unorm-srgb" => wgpu::TextureFormat::Rgba8UnormSrgb,
        "r8unorm" => wgpu::TextureFormat::R8Unorm,
        f => return Err(format!("objects asset: texture format {f}")),
    })
}

impl ObjectRenderer {
    /// `frame_layout`: the frame group's FRAME_OBJECTS layout; `material_layout`: the environment
    /// materials'.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        samples: u32,
        soft_depth_format: wgpu::TextureFormat,
        frame_layout: &wgpu::BindGroupLayout,
        material_layout: &wgpu::BindGroupLayout,
    ) -> ObjectRenderer {
        let (entries, grab_entries) = ObjectRenderer::layout_entries();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("objects"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            ..Default::default()
        });
        let grab_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("objects grab"),
            entries: &grab_entries,
        });
        let grab_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("objects grab"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&grab_layout)],
            ..Default::default()
        });
        let grab_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("grab"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut modules: HashMap<(usize, Vec<&'static str>), wgpu::ShaderModule> = HashMap::new();
        for kind in ALL_KINDS {
            let (src, defines, ..) = pipeline_desc(kind);
            modules
                .entry((src.as_ptr() as usize, defines.to_vec()))
                .or_insert_with(|| shader_module(device, kind, src, defines, ""));
        }
        let track_mirror_layouts = TrackMirrorLayouts::new(device, queue);
        let source = PipelineSource {
            modules,
            pipeline_layout,
            grab_pipeline_layout,
            track_mirror_layout: track_mirror_layouts.pipeline_layout(
                device,
                frame_layout,
                material_layout,
            ),
            color_format,
            depth_format,
            samples,
            soft_depth_format,
        };
        let (pipelines, mirror_pipelines, soft_pipelines) = source.pipelines(device);
        let instance_capacity = 256;
        // a dozen long (300-segment) arcs without a regrow
        let point_capacity = 4096 * 4;
        let trail_texels: Vec<u8> = FULL_TRAIL
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let trail_texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("FullTrail"),
                size: wgpu::Extent3d {
                    width: FULL_TRAIL_SIZE,
                    height: FULL_TRAIL_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &trail_texels,
        );
        let trail_view = trail_texture.create_view(&Default::default());
        let trail_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("FullTrail"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        ObjectRenderer {
            layout,
            grab_layout,
            grab_sampler,
            grab_group: None,
            pipelines,
            mirror_pipelines,
            soft_pipelines,
            classic: None,
            editor: EditorObjects::default(),
            editor_pipelines: None,
            ghost_draws: Vec::new(),
            ghost_wall: None,
            passed_scratch: Default::default(),
            passed_draws: Vec::new(),
            pipeline_source: source,
            hidden: Vec::new(),
            hide_beat_lines: false,
            only_walls: None,
            ab: 0,
            shockwaves: None,
            ring: None,
            capture_freezes: Vec::new(),
            capture_fixed_steps: None,
            capture_debris_seed: None,
            shot_freeze: None,
            gpu: None,
            instance_buffer: Self::buffer(
                device,
                "object instances",
                instance_capacity * std::mem::size_of::<Instance>(),
            ),
            instance_capacity,
            point_buffer: Self::buffer(
                device,
                "arc points",
                point_capacity * std::mem::size_of::<ArcPointGpu>(),
            ),
            point_capacity,
            group: None,
            instances: Vec::new(),
            scratch: Default::default(),
            draws: Vec::new(),
            layer_scratch: Vec::new(),
            layer_draws: Vec::new(),
            colors: ObjectColors::default(),
            arc_paths: Vec::new(),
            arc_cache: HashMap::new(),
            live_arcs: Vec::new(),
            arc_offsets: Vec::new(),
            arc_mesh: ArcMesh::default(),
            arc_scratch: Vec::new(),
            track_lane_y: 0.0,
            light_scheme: None,
            color_boost: false,
            saber_colors: Default::default(),
            noodle_features: false,
            post_process_enabled: true,
            headset: None,
            headset_buffer: Self::buffer(device, "headset", 32),
            headset_vertices: 0,
            screen_displacement: true,
            mirror_layers: crate::graphics::MirrorQuality::High.reflect_layers(),
            camera_layers: u32::MAX,
            viewer: crate::viewer::ObjectViewer::default(),
            hidden_objects: 0,
            preview: false,
            spawn_rotation: 0.0,
            debris_freeze: None,
            debris_environment: String::new(),
            fixed_random: None,
            vivify: None,
            vivify_objects: Vec::new(),
            custom: Default::default(),
            custom_objects: Default::default(),
            custom_saber_trails: Default::default(),
            ext_hide: Default::default(),
            ext_on: false,
            ext_frame: None,
            ext_time_scale: 1.0,
            ext_light_layers: [[0.0; 4]; 4],
            ext_events: Vec::new(),
            vivify_trails: Vec::new(),
            wall_range: 0..0,
            wall_spawn: Vec::new(),
            core_order: Vec::new(),
            stats: ObjectStats::default(),
            beat_effects: None,
            effect_clock: None,
            effect_states: Vec::new(),
            effect_lights: Vec::new(),
            note_spawn_intensity: 1.0,
            short_beat_effect: false,
            fx_chroma: Vec::new(),
            beat_lines: None,
            beat_line_params: None,
            beat_line_states: Vec::new(),
            beat_line_lights: Vec::new(),
            beat_line_color: [0.0; 4],
            floor_tile_params: None,
            floor_tiles: None,
            floor_tile_states: Vec::new(),
            floor_tile_lights: Vec::new(),
            effect_frames_complete: false,
            debris: None,
            cut_infos: Vec::new(),
            debris_states: Vec::new(),
            cut_sparks: None,
            spark_states: Default::default(),
            debris_pieces: Vec::new(),
            trails: None,
            line_trails_shown: [false; 2],
            line_trail_time: 0.0,
            trail_rows: Vec::with_capacity(TRAIL_VERTICES),
            trail_staging: Vec::with_capacity(TRAIL_BUFFER_VERTICES),
            trail_buffer: Self::buffer(device, "saber trails", TRAIL_BUFFER_VERTICES * 32),
            _trail_texture: trail_texture,
            trail_view,
            trail_sampler,
            custom_meshes: Vec::new(),
            custom_base: (0, 0),
            custom_pipelines: false,
            track_mirror_layouts,
            track_mirror: None,
            track_mirror_live: false,
            game_draws: Vec::new(),
        }
    }

    pub(super) fn buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: size as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn load_assets(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> Result<AssetStats, String> {
        let revision = crate::shared_assets::content_revision(device, bytes);
        let (assets, blob) = ObjectAssets::read(bytes).map_err(|e| e.to_string())?;
        let mut stats = AssetStats {
            meshes: assets.meshes.len(),
            textures: assets.textures.len(),
            ..Default::default()
        };
        let vr = assets.vertex_range;
        let ir = assets.index_range;
        let vertices = &blob[vr.0 as usize..(vr.0 + vr.1) as usize];
        // index data padded to 4 bytes for the buffer copy
        let mut indices = blob[ir.0 as usize..(ir.0 + ir.1) as usize].to_vec();
        indices.resize(indices.len().div_ceil(4) * 4, 0);
        stats.vertex_bytes = vertices.len();
        let vertex_buffer = crate::shared_assets::buffer(
            device,
            queue,
            "object vertices",
            vertices,
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = crate::shared_assets::buffer(
            device,
            queue,
            "object indices",
            &indices,
            wgpu::BufferUsages::INDEX,
        );
        let mut meshes = HashMap::new();
        for (id, name) in MESH_NAMES {
            let m = assets
                .mesh(name)
                .ok_or_else(|| format!("objects asset: no mesh {name}"))?;
            meshes.insert(
                id,
                MeshRange {
                    base_vertex: m.base_vertex as i32,
                    first_index: m.first_index,
                    index_count: m.index_count,
                },
            );
        }
        let mut game_meshes = Vec::new();
        for name in GAME_MESHES {
            let m = assets
                .mesh(name)
                .ok_or_else(|| format!("objects asset: no mesh {name}"))?;
            let (v, i) = vivify_mesh(vertices, &indices, m);
            game_meshes.push((name, v, i));
        }
        let mut textures = Vec::new();
        let mut views = Vec::new();
        let mut samplers = Vec::new();
        for name in TEXTURE_NAMES {
            let t = assets
                .texture(name)
                .ok_or_else(|| format!("objects asset: no texture {name}"))?;
            let format = texture_format(&t.format)?;
            let l0 = &t.levels[0];
            let (dimension, layers) = match t.dimension {
                Dimension::D3 => (wgpu::TextureDimension::D3, l0.layers),
                Dimension::Cube => (wgpu::TextureDimension::D2, 6),
                Dimension::D2 => (wgpu::TextureDimension::D2, 1),
            };
            let tex = crate::shared_assets::texture(
                device,
                revision,
                name,
                t.levels.iter().map(|l| l.size as usize).sum(),
                || {
                    let tex = device.create_texture(&wgpu::TextureDescriptor {
                        label: Some(name),
                        size: wgpu::Extent3d {
                            width: l0.width,
                            height: l0.height,
                            depth_or_array_layers: layers,
                        },
                        mip_level_count: t.levels.len() as u32,
                        sample_count: 1,
                        dimension,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    for (mip, l) in t.levels.iter().enumerate() {
                        let data = &blob[l.offset as usize..(l.offset + l.size) as usize];
                        stats.texture_bytes += data.len();
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &tex,
                                mip_level: mip as u32,
                                origin: wgpu::Origin3d::ZERO,
                                aspect: wgpu::TextureAspect::All,
                            },
                            data,
                            wgpu::TexelCopyBufferLayout {
                                offset: 0,
                                bytes_per_row: Some(l.width * t.bytes_per_texel()),
                                rows_per_image: Some(l.height),
                            },
                            wgpu::Extent3d {
                                width: l.width,
                                height: l.height,
                                depth_or_array_layers: l.layers,
                            },
                        );
                        crate::gpu::staged(queue, data.len());
                    }
                    tex
                },
            );
            let view_dim = match t.dimension {
                Dimension::D3 => wgpu::TextureViewDimension::D3,
                Dimension::Cube => wgpu::TextureViewDimension::Cube,
                Dimension::D2 => wgpu::TextureViewDimension::D2,
            };
            views.push(tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(view_dim),
                ..Default::default()
            }));
            samplers.push(sampler_for(device, t));
            textures.push(tex);
        }
        self.gpu = Some(Gpu {
            vertex_buffer,
            index_buffer,
            meshes,
            _textures: textures,
            views,
            samplers,
            game_meshes,
        });
        self.rebuild_group(device);
        Ok(stats)
    }

    pub fn game_meshes(&self) -> &[(&'static str, Vec<u8>, Vec<u8>)] {
        self.gpu.as_ref().map_or(&[], |g| &g.game_meshes)
    }

    pub(super) fn rebuild_group(&mut self, device: &wgpu::Device) {
        let Some(gpu) = &self.gpu else { return };
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self.instance_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: self.point_buffer.as_entire_binding(),
            },
        ];
        for (k, (v, s)) in gpu.views.iter().zip(&gpu.samplers).enumerate() {
            let (tb, sb) = texture_bindings(k);
            entries.push(wgpu::BindGroupEntry {
                binding: tb,
                resource: wgpu::BindingResource::TextureView(v),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: sb,
                resource: wgpu::BindingResource::Sampler(s),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 20,
            resource: self.trail_buffer.as_entire_binding(),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 21,
            resource: wgpu::BindingResource::TextureView(&self.trail_view),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 22,
            resource: wgpu::BindingResource::Sampler(&self.trail_sampler),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: HEADSET_BINDING,
            resource: self.headset_buffer.as_entire_binding(),
        });
        self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("objects"),
            layout: &self.layout,
            entries: &entries,
        }));
        self.rebuild_instances_group(device);
    }

    /// Unity axes; each position xyz 1 and face normal xyz 0.
    pub fn set_headset_mesh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        vertices: &[[f32; 8]],
    ) {
        if vertices.is_empty() {
            self.headset_vertices = 0;
            return;
        }
        self.headset_buffer = crate::gpu::create_buffer_init(
            device,
            queue,
            &wgpu::util::BufferInitDescriptor {
                label: Some("headset"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        self.headset_vertices = vertices.len() as u32;
        self.rebuild_group(device);
    }
}
