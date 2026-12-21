use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Uniforms {
    pub(super) view_proj: [[f32; 4]; 4],
    pub(super) viewport: [f32; 4],
    pub(super) window: [f32; 4],
    pub(super) grid: [f32; 4],
    pub(super) fade: [f32; 4],
    pub(super) spec: [f32; 4],
    pub(super) spec_shape: [f32; 4],
    pub(super) spec_layout: [u32; 4],
    pub(super) spec_levels: [u32; 4],
    pub(super) counts: [u32; 4],
    pub(super) knots: [[f32; 4]; MAX_KNOTS],
}

#[derive(Default)]
pub(super) struct Grow {
    pub(super) buffer: Option<wgpu::Buffer>,
    capacity: u64,
}

impl Grow {
    pub(super) fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if self.buffer.is_none() || self.capacity < bytes.len() as u64 {
            let capacity = (bytes.len() as u64).next_power_of_two().max(1024);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("song view lines"),
                size: capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity = capacity;
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }
}

pub(super) struct Gpu {
    pub(super) formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
    pub(super) uniforms: wgpu::Buffer,
    layout: wgpu::BindGroupLayout,
    pub(super) group: wgpu::BindGroup,
    pub(super) wave_group: wgpu::BindGroup,
    pub(super) line: wgpu::RenderPipeline,
    pub(super) flat: wgpu::RenderPipeline,
    pub(super) relief: wgpu::RenderPipeline,
    pub(super) waveform: wgpu::RenderPipeline,
    pub(super) lines: [Grow; LAYERS],
    texture: Option<wgpu::Texture>,
    wave_texture: Option<wgpu::Texture>,
}

fn texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("song view spectrogram"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn empty_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let t = texture(device, 1, 1);
    queue.write_texture(
        t.as_image_copy(),
        &[0],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(1),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    t
}

impl Gpu {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
    ) -> Gpu {
        let (color_format, depth_format, samples) = formats;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("song view"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("song view"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("song view uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let empty = empty_texture(device, queue);
        let group = bind_group(device, &layout, &uniforms, &empty);
        let wave_group = bind_group(device, &layout, &uniforms, &empty);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("song view"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // over the scene, the bloom mask cleared under it (as the overlay's)
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        const LINE_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32, 4 => Float32, 5 => Float32, 6 => Float32];
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    buffers: &[Option<wgpu::VertexBufferLayout>],
                    topology: wgpu::PrimitiveTopology,
                    depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(over),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(depth_write),
                    // reversed Z
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let line = make(
            "song view lines",
            "vs_line",
            "fs_line",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SongLine>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &LINE_ATTRS,
            })],
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );
        let flat = make(
            "song view spectrogram",
            "vs_flat",
            "fs_flat",
            &[],
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );
        let relief = make(
            "song view spectrogram relief",
            "vs_relief",
            "fs_relief",
            &[],
            wgpu::PrimitiveTopology::TriangleStrip,
            true,
        );
        let waveform = make(
            "song view waveform",
            "vs_flat",
            "fs_waveform",
            &[],
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );
        Gpu {
            formats,
            uniforms,
            layout,
            group,
            wave_group,
            line,
            flat,
            relief,
            waveform,
            lines: Default::default(),
            texture: None,
            wave_texture: None,
        }
    }

    /// Zero until uploaded; None: an empty one.
    pub(super) fn set_spectrogram(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        store: Option<&store::Store>,
    ) {
        let made = match store {
            Some(s) => texture(device, s.width(), s.rows),
            None => empty_texture(device, queue),
        };
        self.group = bind_group(device, &self.layout, &self.uniforms, &made);
        self.texture = store.map(|_| made);
    }

    pub(super) fn upload_spectrogram(&mut self, queue: &wgpu::Queue, store: &mut store::Store) {
        if let Some(texture) = &self.texture {
            upload_store(queue, texture, store);
        }
    }

    pub(super) fn set_waveform(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        store: Option<&store::Store>,
    ) {
        let made = match store {
            Some(s) => texture(device, s.width(), s.rows),
            None => empty_texture(device, queue),
        };
        self.wave_group = bind_group(device, &self.layout, &self.uniforms, &made);
        self.wave_texture = store.map(|_| made);
    }

    pub(super) fn upload_waveform(&mut self, queue: &wgpu::Queue, store: &mut store::Store) {
        if let Some(texture) = &self.wave_texture {
            upload_store(queue, texture, store);
        }
    }
}

fn upload_store(queue: &wgpu::Queue, texture: &wgpu::Texture, store: &mut store::Store) {
    let width = store.width();
    for rows in store.take_dirty_rows() {
        let (from, to) = ((rows.start * width) as usize, (rows.end * width) as usize);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: rows.start,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &store.data[from..to],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(rows.len() as u32),
            },
            wgpu::Extent3d {
                width,
                height: rows.len() as u32,
                depth_or_array_layers: 1,
            },
        );
    }
}

fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    spectrogram: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = spectrogram.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("song view"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
        ],
    })
}
