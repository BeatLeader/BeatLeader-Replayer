use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Globals {
    pub(super) view_proj: [[f32; 4]; 4],
    pub(super) eye: [f32; 4],
    pub(super) viewport: [f32; 4],
    /// An orthographic view's backward axis, w = 1; zero for a perspective view.
    pub(super) ortho: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct TrailUniforms {
    /// Per saber its linear blade color; params: the style kind, the left strip's vertex count, the
    /// cover, the tip trail (1 / 0).
    pub(super) blade: [[f32; 4]; 2],
    pub(super) good: [f32; 4],
    pub(super) bad: [f32; 4],
    pub(super) params: [f32; 4],
}

pub(super) struct Gpu {
    pub(super) globals: wgpu::Buffer,
    pub(super) group: wgpu::BindGroup,
    pub(super) side_globals: Vec<wgpu::Buffer>,
    pub(super) side_groups: Vec<wgpu::BindGroup>,
    pub(super) mirror_globals: wgpu::Buffer,
    pub(super) mirror_group: wgpu::BindGroup,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) sampler: wgpu::Sampler,
    pub(super) atlas_view: wgpu::TextureView,
    pub(super) atlas_size: (u32, u32),
    pub(super) line_pipeline: wgpu::RenderPipeline,
    pub(super) tri_opaque: wgpu::RenderPipeline,
    pub(super) tri_blend: wgpu::RenderPipeline,
    pub(super) editor_tri_mask: wgpu::RenderPipeline,
    pub(super) editor_tri_draw: wgpu::RenderPipeline,
    pub(super) editor_line_mask: wgpu::RenderPipeline,
    pub(super) editor_line_draw: wgpu::RenderPipeline,
    pub(super) quad_pipeline: wgpu::RenderPipeline,
    pub(super) trail_pipeline: wgpu::RenderPipeline,
    pub(super) trail_uniforms: wgpu::Buffer,
    pub(super) trail_group: wgpu::BindGroup,
    pub(super) lines: Grow,
    pub(super) tris: Grow,
    pub(super) editor_lines: Grow,
    pub(super) editor_tris: Grow,
    pub(super) quads: Grow,
    pub(super) score_quads: Grow,
    pub(super) song_quads: Grow,
    /// Their sprites left out.
    pub(super) mirror_scores: Grow,
    pub(super) trails: Grow,
    pub(super) formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
}

#[derive(Default)]
pub(super) struct Grow {
    pub(super) buffer: Option<wgpu::Buffer>,
    pub(super) capacity: u64,
    pub(super) count: u32,
}

impl Grow {
    pub(super) fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        bytes: &[u8],
        count: usize,
    ) {
        self.count = count as u32;
        if bytes.is_empty() {
            return;
        }
        if self.buffer.is_none() || self.capacity < bytes.len() as u64 {
            let capacity = (bytes.len() as u64).next_power_of_two().max(1024);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: capacity,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.capacity = capacity;
        }
        queue.write_buffer(self.buffer.as_ref().unwrap(), 0, bytes);
    }
}

impl Gpu {
    pub(super) fn globals(
        &self,
        view_proj: Mat4,
        eye: Vec3,
        viewport: [f32; 2],
        ortho: [f32; 4],
    ) -> Globals {
        Globals {
            view_proj: view_proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            viewport: [
                viewport[0],
                viewport[1],
                self.atlas_size.0 as f32,
                self.atlas_size.1 as f32,
            ],
            ortho,
        }
    }

    pub(super) fn new(
        device: &wgpu::Device,
        formats: (wgpu::TextureFormat, wgpu::TextureFormat, u32),
    ) -> Gpu {
        let (color_format, depth_format, samples) = formats;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay"),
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
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let trail_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay trails"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniform = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = uniform("overlay globals", std::mem::size_of::<Globals>());
        let trail_uniforms = uniform(
            "overlay trail uniforms",
            std::mem::size_of::<TrailUniforms>(),
        );
        let trail_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("overlay trails"),
            layout: &trail_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: trail_uniforms.as_entire_binding(),
            }],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("overlay atlas"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (atlas_view, atlas_size) = atlas_texture(device, None, 1, 1);
        let group = bind_group(device, &layout, &globals, &atlas_view, &sampler);
        let side_globals: Vec<wgpu::Buffer> = (0..crate::side_views::VIEW_COUNT)
            .map(|_| uniform("overlay side globals", std::mem::size_of::<Globals>()))
            .collect();
        let side_groups = side_globals
            .iter()
            .map(|b| bind_group(device, &layout, b, &atlas_view, &sampler))
            .collect();
        let mirror_globals = uniform("overlay mirror globals", std::mem::size_of::<Globals>());
        let mirror_group = bind_group(device, &layout, &mirror_globals, &atlas_view, &sampler);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let trail_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("overlay trails"),
                bind_group_layouts: &[Some(&layout), Some(&trail_layout)],
                ..Default::default()
            });
        // over the scene: color by alpha, the bloom mask cleared under it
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
        // three.js AdditiveBlending (SrcAlpha, One), the bloom mask kept
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let depth = |write: bool| wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(write),
            // reversed Z
            depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let attrs = |list: &'static [wgpu::VertexAttribute],
                     stride: usize,
                     step: wgpu::VertexStepMode| wgpu::VertexBufferLayout {
            array_stride: stride as u64,
            step_mode: step,
            attributes: list,
        };
        const LINE_ATTRS: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        const TRI_ATTRS: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
        const QUAD_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
        const TRAIL_ATTRS: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2];
        let make = |label: &str,
                    layout: &wgpu::PipelineLayout,
                    vs: &str,
                    fs: &str,
                    buffer: wgpu::VertexBufferLayout,
                    topology: wgpu::PrimitiveTopology,
                    blend: wgpu::BlendState,
                    depth_write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(buffer)],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(depth(depth_write)),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let line_pipeline = make(
            "overlay lines",
            &pipeline_layout,
            "vs_line",
            "fs_line",
            attrs(&LINE_ATTRS, 28, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::LineList,
            over,
            false,
        );
        let tri_opaque = make(
            "overlay tris",
            &pipeline_layout,
            "vs_tri",
            "fs_tri",
            attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::TriangleList,
            over,
            true,
        );
        let tri_blend = make(
            "overlay tris blended",
            &pipeline_layout,
            "vs_tri",
            "fs_tri",
            attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::TriangleList,
            over,
            false,
        );
        let make_editor = |label: &str,
                           vs: &str,
                           fs: &str,
                           buffer: wgpu::VertexBufferLayout,
                           topology: wgpu::PrimitiveTopology,
                           mask_pass: bool| {
            let stencil_face = if mask_pass {
                wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Replace,
                }
            } else {
                wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                }
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[Some(buffer)],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: if mask_pass { None } else { Some(over) },
                        write_mask: if mask_pass {
                            wgpu::ColorWrites::empty()
                        } else {
                            wgpu::ColorWrites::ALL
                        },
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(if mask_pass {
                        wgpu::CompareFunction::GreaterEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: wgpu::StencilState {
                        front: stencil_face,
                        back: stencil_face,
                        read_mask: if mask_pass { 0 } else { 0x80 },
                        write_mask: if mask_pass { 0x80 } else { 0 },
                    },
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
        let editor_tri_mask = make_editor(
            "overlay editor tris mask",
            "vs_tri",
            "fs_tri",
            attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::TriangleList,
            true,
        );
        let editor_tri_draw = make_editor(
            "overlay editor tris draw",
            "vs_tri",
            "fs_tri",
            attrs(&TRI_ATTRS, 40, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::TriangleList,
            false,
        );
        let editor_line_mask = make_editor(
            "overlay editor lines mask",
            "vs_line",
            "fs_line",
            attrs(&LINE_ATTRS, 28, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::LineList,
            true,
        );
        let editor_line_draw = make_editor(
            "overlay editor lines draw",
            "vs_line",
            "fs_line",
            attrs(&LINE_ATTRS, 28, wgpu::VertexStepMode::Vertex),
            wgpu::PrimitiveTopology::LineList,
            false,
        );
        let quad_pipeline = make(
            "overlay hud",
            &pipeline_layout,
            "vs_quad",
            "fs_quad",
            attrs(
                &QUAD_ATTRS,
                std::mem::size_of::<HudQuad>(),
                wgpu::VertexStepMode::Instance,
            ),
            wgpu::PrimitiveTopology::TriangleList,
            over,
            false,
        );
        let trail_pipeline = make(
            "overlay trails",
            &trail_pipeline_layout,
            "vs_trail",
            "fs_trail",
            attrs(
                &TRAIL_ATTRS,
                std::mem::size_of::<TrailVertex>(),
                wgpu::VertexStepMode::Vertex,
            ),
            wgpu::PrimitiveTopology::TriangleList,
            additive,
            false,
        );
        Gpu {
            globals,
            group,
            side_globals,
            side_groups,
            mirror_globals,
            mirror_group,
            layout,
            sampler,
            atlas_view,
            atlas_size,
            line_pipeline,
            tri_opaque,
            tri_blend,
            editor_tri_mask,
            editor_tri_draw,
            editor_line_mask,
            editor_line_draw,
            quad_pipeline,
            trail_pipeline,
            trail_uniforms,
            trail_group,
            lines: Grow::default(),
            tris: Grow::default(),
            editor_lines: Grow::default(),
            editor_tris: Grow::default(),
            quads: Grow::default(),
            score_quads: Grow::default(),
            song_quads: Grow::default(),
            mirror_scores: Grow::default(),
            trails: Grow::default(),
            formats,
        }
    }

    pub(super) fn set_atlas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        w: u32,
        h: u32,
        rgba: &[u8],
    ) {
        let (view, size) = atlas_texture(device, Some((queue, rgba)), w, h);
        self.atlas_view = view;
        self.atlas_size = size;
        self.group = bind_group(
            device,
            &self.layout,
            &self.globals,
            &self.atlas_view,
            &self.sampler,
        );
        self.side_groups = self
            .side_globals
            .iter()
            .map(|b| bind_group(device, &self.layout, b, &self.atlas_view, &self.sampler))
            .collect();
        self.mirror_group = bind_group(
            device,
            &self.layout,
            &self.mirror_globals,
            &self.atlas_view,
            &self.sampler,
        );
    }
}

pub(super) fn atlas_texture(
    device: &wgpu::Device,
    data: Option<(&wgpu::Queue, &[u8])>,
    w: u32,
    h: u32,
) -> (wgpu::TextureView, (u32, u32)) {
    let size = wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("overlay atlas"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    if let Some((queue, rgba)) = data {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            size,
        );
    }
    (
        texture.create_view(&wgpu::TextureViewDescriptor::default()),
        (w, h),
    )
}

pub(super) fn bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    atlas: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("overlay"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(atlas),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
