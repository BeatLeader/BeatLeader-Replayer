use super::*;

pub(super) struct Gpu {
    pub(super) samples: u32,
    pub(super) depth_format: wgpu::TextureFormat,
    pub(super) body_pipeline: wgpu::RenderPipeline,
    pub(super) screen_pipeline: wgpu::RenderPipeline,
    pub(super) video_layout: wgpu::BindGroupLayout,
    pub(super) video_sampler: wgpu::Sampler,
    pub(super) fog_layout: wgpu::BindGroupLayout,
    pub(super) fog_sampler: wgpu::Sampler,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) uniforms: wgpu::Buffer,
    pub(super) group: wgpu::BindGroup,
    pub(super) slots: u64,
    pub(super) side_uniforms: wgpu::Buffer,
    pub(super) side_group: wgpu::BindGroup,
    pub(super) side_slots: u64,
}

impl Gpu {
    pub(super) fn uniforms(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        slots: u64,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cinema uniforms"),
            size: slots * UNIFORM_SLOT,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cinema"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniforms,
                    offset: 0,
                    size: wgpu::BufferSize::new(UNIFORM_SIZE),
                }),
            }],
        });
        (uniforms, group)
    }

    pub(super) fn grow(&mut self, device: &wgpu::Device, slots: u64) {
        let (uniforms, group) = Gpu::uniforms(device, &self.layout, slots);
        self.uniforms = uniforms;
        self.group = group;
        self.slots = slots;
    }

    pub(super) fn grow_side(&mut self, device: &wgpu::Device, slots: u64) {
        let (uniforms, group) = Gpu::uniforms(device, &self.layout, slots);
        self.side_uniforms = uniforms;
        self.side_group = group;
        self.side_slots = slots;
    }
}

pub(super) struct FogGroup {
    pub(super) view: wgpu::TextureView,
    pub(super) group: wgpu::BindGroup,
}

pub(super) fn texture_sampler_entries(
    texture: u32,
    sampler: u32,
) -> [wgpu::BindGroupLayoutEntry; 2] {
    [
        wgpu::BindGroupLayoutEntry {
            binding: texture,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: sampler,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        },
    ]
}

pub(super) fn texture_sampler_group(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    at: (u32, u32),
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: at.0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: at.1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

pub(super) const SCREEN_ATTRS: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 12,
        shader_location: 1,
    },
];

pub(super) const SCREEN_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: 20,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &SCREEN_ATTRS,
};

impl Cinema {
    pub(super) fn create_gpu(
        device: &wgpu::Device,
        samples: u32,
        depth_format: wgpu::TextureFormat,
    ) -> Gpu {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cinema"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/cinema.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(UNIFORM_SIZE),
                },
                count: None,
            }],
        });
        let video_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema video"),
            entries: &texture_sampler_entries(1, 2),
        });
        // CustomVideoPlayer's render texture: bilinear, TextureWrapMode.Mirror
        let video_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema video"),
            address_mode_u: wgpu::AddressMode::MirrorRepeat,
            address_mode_v: wgpu::AddressMode::MirrorRepeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pl_screen = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema screen"),
            bind_group_layouts: &[Some(&layout), Some(&video_layout)],
            ..Default::default()
        });
        let fog_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema body fog"),
            entries: &texture_sampler_entries(3, 4),
        });
        let fog_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema body fog"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pl_body = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema body"),
            bind_group_layouts: &[Some(&layout), Some(&fog_layout)],
            ..Default::default()
        });
        let buffers = [Some(SCREEN_LAYOUT)];
        let make = |label: &str,
                    layout: &wgpu::PipelineLayout,
                    entry: &str,
                    blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                // VideoShader ZWrite On, ZTest LEqual on a reversed-Z target
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: crate::renderer::SCENE_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let body_pipeline = make("cinema body", &pl_body, "fs_body", None);
        // VideoShader's soft additive (ColorBlendingEnabled): OneMinusDstColor One; alpha 0 keeps
        // the target's
        let soft = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let soft_alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let screen_pipeline = make(
            "cinema screen",
            &pl_screen,
            "fs_screen",
            Some(wgpu::BlendState {
                color: soft,
                alpha: soft_alpha,
            }),
        );
        let (uniforms, group) = Gpu::uniforms(device, &layout, SLOTS);
        let (side_uniforms, side_group) = Gpu::uniforms(device, &layout, SIDE_SLOTS);
        Gpu {
            samples,
            depth_format,
            body_pipeline,
            screen_pipeline,
            video_layout,
            video_sampler,
            fog_layout,
            fog_sampler,
            layout,
            uniforms,
            group,
            slots: SLOTS,
            side_uniforms,
            side_group,
            side_slots: SIDE_SLOTS,
        }
    }
}
