use super::*;

pub(super) fn uniform_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn storage_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn texture_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    dim: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: dim,
            multisampled: false,
        },
        count: None,
    }
}

/// shaders/common.wgsl group 0
pub(super) fn frame_entry(b: u32) -> wgpu::BindGroupLayoutEntry {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let d2 = wgpu::TextureViewDimension::D2;
    let sampler = wgpu::BindGroupLayoutEntry {
        binding: b,
        visibility: vf,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    match b {
        // the frame uniforms, the scene uniforms
        0 | 2 => uniform_entry(b, vf),
        // the draw data, the tubes' static and per-frame data
        1 | 9 | 12 => storage_entry(b, vf),
        // the reflection probe's two cubemaps
        3 | 4 => texture_entry(b, vf, wgpu::TextureViewDimension::Cube),
        // trilinear clamp, _BloomPrePassTexture's bilinear clamp, the cutout volume's repeat
        5 | 7 | 19 => sampler,
        // _BloomPrePassTexture, _GlobalBlueNoiseTex, _ReflectionTex, the BloomPrePassLine profile,
        // _LightMap1 / _LightMap2
        6 | 8 | 10 | 11 | 13 | 14 => texture_entry(b, vf, d2),
        // the particle systems' head and records
        15 | 16 => storage_entry(b, wgpu::ShaderStages::VERTEX),
        // _CameraDepthTexture
        17 => wgpu::BindGroupLayoutEntry {
            binding: 17,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: d2,
                multisampled: false,
            },
            count: None,
        },
        // the global _CutoutTex volume
        18 => texture_entry(b, vf, wgpu::TextureViewDimension::D3),
        _ => panic!("frame binding {b}"),
    }
}

/// A pipeline layout holds only the set its programs read, to stay within the WebGPU default of 16
/// sampled textures per stage.
pub const FRAME_VARIANTS: [u32; 5] = [
    crate::material::FRAME_SCENE,
    crate::material::FRAME_MIRROR,
    crate::material::FRAME_PARTICLES,
    crate::material::FRAME_LINES,
    crate::objects::FRAME_OBJECTS,
];

pub(super) const VARIANT_OBJECTS: usize = 4;

pub(super) fn frame_variant(mask: u32) -> usize {
    FRAME_VARIANTS
        .iter()
        .position(|&m| m == mask)
        .unwrap_or_else(|| panic!("frame binding set {mask:#x} is not in FRAME_VARIANTS"))
}

pub(super) fn env_variants(env: &EnvScene) -> Vec<u8> {
    env.pipelines
        .iter()
        .map(|k| frame_variant(k.family.frame_bindings()) as u8)
        .collect()
}

pub fn frame_entries(mask: u32) -> Vec<wgpu::BindGroupLayoutEntry> {
    (0..32)
        .filter(|b| mask & (1 << b) != 0)
        .map(frame_entry)
        .collect()
}

pub fn material_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let mut entries = vec![uniform_entry(0, vf)];
    for s in 0..TEXTURE_SLOTS {
        entries.push(texture_entry(1 + 2 * s, vf, wgpu::TextureViewDimension::D2));
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 2 + 2 * s,
            visibility: vf,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
    }
    entries
}

impl Renderer {
    pub(super) fn rebuild_frame_groups(&mut self, device: &wgpu::Device) {
        let Some(env) = &self.env else { return };
        let probe1 = env.probe_views[0].as_ref().unwrap_or(&self.black_cube);
        let probe2 = env.probe_views[1].as_ref().unwrap_or(&self.black_cube);
        let lightmap1 = env.lightmap_views[0].as_ref().unwrap_or(&self.black);
        let lightmap2 = env.lightmap_views[1].as_ref().unwrap_or(&self.black);
        let (pbuf, phead) = match &env.particles {
            Some(p) => (&p.buffer, p.head_bytes),
            None => (&self.dummy_particles, 256),
        };
        let main_soft = self
            .targets
            .as_ref()
            .map_or(&self.dummy_depth, |t| &t.soft_depth);
        let make = |slot: usize,
                    fog: &wgpu::TextureView,
                    reflection: &wgpu::TextureView,
                    soft: &wgpu::TextureView|
         -> Vec<wgpu::BindGroup> {
            let all = [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.frame_uniforms,
                        offset: slot as u64 * FRAME_STRIDE,
                        size: wgpu::BufferSize::new(std::mem::size_of::<FrameUniforms>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: env.draw_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.scene_uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(probe1),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(probe2),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.probe_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(fog),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.linear_clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&self.blue_noise),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: env.tube_static_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(reflection),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&self.line_mask),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: env.tube_dyn_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::TextureView(lightmap1),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: wgpu::BindingResource::TextureView(lightmap2),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: pbuf,
                        offset: 0,
                        size: wgpu::BufferSize::new(phead),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: pbuf,
                        offset: phead,
                        size: None,
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 17,
                    resource: wgpu::BindingResource::TextureView(soft),
                },
                wgpu::BindGroupEntry {
                    binding: 18,
                    resource: wgpu::BindingResource::TextureView(&self.cutout),
                },
                wgpu::BindGroupEntry {
                    binding: 19,
                    resource: wgpu::BindingResource::Sampler(&self.repeat_linear),
                },
            ];
            FRAME_VARIANTS
                .iter()
                .zip(&self.frame_layouts)
                .map(|(&mask, layout)| {
                    let entries: Vec<wgpu::BindGroupEntry> = all
                        .iter()
                        .filter(|e| mask & (1 << e.binding) != 0)
                        .cloned()
                        .collect();
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("frame"),
                        layout,
                        entries: &entries,
                    })
                })
                .collect()
        };
        self.frame_groups = vec![
            make(
                SLOT_MAIN,
                &self.fog_main.published,
                &self.mirror_targets.resolved,
                main_soft,
            ),
            make(SLOT_PREPASS, &self.black, &self.black, &self.dummy_depth),
            make(
                SLOT_MIRROR,
                &self.fog_mirror.published,
                &self.black,
                &self.dummy_depth,
            ),
            make(
                SLOT_MIRROR_PREPASS,
                &self.black,
                &self.black,
                &self.dummy_depth,
            ),
            make(SLOT_MAIN, &self.black, &self.black, &self.dummy_depth),
            make(SLOT_SIDE, &self.black, &self.black, &self.dummy_depth),
            make(SLOT_CAMERA, &self.black, &self.black, &self.dummy_depth),
            make(
                SLOT_CAMERA,
                &self.fog_main.published,
                &self.black,
                &self.dummy_depth,
            ),
        ];
        if let Some(material) = env.track_mirror_group() {
            self.objects.set_track_mirror(
                device,
                material.clone(),
                &self.mirror_targets.resolved,
                &self.black,
                &self.linear_clamp,
                &self.blue_noise,
            );
        }
        self.rebuild_bundles(device);
    }
}
