use super::*;

pub(super) struct ViewTargets {
    pub(super) size: [u32; 2],
    pub(super) samples: u32,
    pub(super) color_msaa: Option<wgpu::TextureView>,
    pub(super) color: wgpu::TextureView,
    pub(super) depth: wgpu::TextureView,
    pub(super) _depth_only: wgpu::TextureView,
    pub(super) group: wgpu::BindGroup,
}

pub(super) struct MainQuarter {
    pub(super) size: [u32; 2],
    pub(super) view: wgpu::TextureView,
    pub(super) group: wgpu::BindGroup,
}

pub(super) struct Blit {
    pub(super) format: wgpu::TextureFormat,
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::RenderPipeline,
}

impl SideViews {
    pub fn main_target(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
        format: wgpu::TextureFormat,
    ) -> wgpu::TextureView {
        self.ensure_blit(device, format);
        if self.main_quarter.as_ref().is_none_or(|m| m.size != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("main view (side view fullscreen)"),
                    size: wgpu::Extent3d {
                        width: size[0].max(1),
                        height: size[1].max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let b = self.blit.as_ref().unwrap();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("main view blit"),
                layout: &b.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            self.main_quarter = Some(MainQuarter { size, view, group });
        }
        self.main_quarter.as_ref().unwrap().view.clone()
    }

    /// The free view covers the canvas: only its black ground is drawn then.
    pub fn place_main(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        rect: [u32; 4],
    ) {
        let (Some(b), Some(m)) = (&self.blit, &self.main_quarter) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main view placement"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if self.free.is_some() {
            return;
        }
        pass.set_viewport(
            rect[0] as f32,
            rect[1] as f32,
            rect[2] as f32,
            rect[3] as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
        pass.set_pipeline(&b.pipeline);
        pass.set_bind_group(0, &m.group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(super) fn ensure_blit(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if self.blit.as_ref().is_some_and(|b| b.format == format) {
            return;
        }
        self.main_quarter = None;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("main view blit"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let src = "@group(0) @binding(0) var src: texture_2d<f32>;\n\
                   struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };\n\
                   @vertex fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {\n    let q = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));\n    var o: VsOut;\n    o.pos = vec4(q * 2.0 - 1.0, 0.0, 1.0);\n    o.uv = vec2(q.x, 1.0 - q.y);\n    return o;\n}\n\
                   // the frame's texel under each pixel of the viewport (the texture has the viewport's size)\n\
                   @fragment fn fs_main(i: VsOut) -> @location(0) vec4<f32> {\n    let p = vec2<i32>(floor(i.uv * vec2<f32>(textureDimensions(src))));\n    return vec4(textureLoad(src, p, 0).rgb, 1.0);\n}\n";
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("main view blit"),
            source: wgpu::ShaderSource::Wgsl(src.into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main view blit"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("main view blit"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.blit = Some(Blit {
            format,
            layout,
            pipeline,
        });
    }

    fn alloc_targets(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        size: [u32; 2],
        samples: u32,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> ViewTargets {
        let tex = |label: &str, format: wgpu::TextureFormat, n: u32, sampled: bool| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0].max(1),
                    height: size[1].max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: n,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: if sampled {
                    wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING
                } else {
                    wgpu::TextureUsages::RENDER_ATTACHMENT
                },
                view_formats: &[],
            })
        };
        let color_msaa = (samples > 1).then(|| {
            tex("side view msaa", color_format, samples, false).create_view(&Default::default())
        });
        let color = tex("side view", color_format, 1, true).create_view(&Default::default());
        let depth_tex = tex("side view depth", depth_format, samples, true);
        let depth = depth_tex.create_view(&Default::default());
        let depth_only = depth_tex.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("side view composite"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&color),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&depth_only),
                },
            ],
        });
        ViewTargets {
            size,
            samples,
            color_msaa,
            color,
            depth,
            _depth_only: depth_only,
            group,
        }
    }

    pub fn targets(
        &mut self,
        device: &wgpu::Device,
        index: usize,
        size: [u32; 2],
        samples: u32,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        output_format: wgpu::TextureFormat,
    ) -> (
        Option<&wgpu::TextureView>,
        &wgpu::TextureView,
        &wgpu::TextureView,
    ) {
        self.ensure_composite(device, samples, output_format);
        let ok = self.targets[index]
            .as_ref()
            .is_some_and(|t| t.size == size && t.samples == samples);
        if !ok {
            let layout = &self.composite.as_ref().unwrap().layout;
            self.targets[index] = Some(Self::alloc_targets(
                device,
                layout,
                size,
                samples,
                color_format,
                depth_format,
            ));
        }
        let t = self.targets[index].as_ref().unwrap();
        (t.color_msaa.as_ref(), &t.color, &t.depth)
    }

    pub fn preview_targets(
        &mut self,
        device: &wgpu::Device,
        size: [u32; 2],
        samples: u32,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        output_format: wgpu::TextureFormat,
    ) -> (
        Option<&wgpu::TextureView>,
        &wgpu::TextureView,
        &wgpu::TextureView,
    ) {
        self.ensure_composite(device, samples, output_format);
        let ok = self
            .preview_target
            .as_ref()
            .is_some_and(|t| t.size == size && t.samples == samples);
        if !ok {
            let layout = &self.composite.as_ref().unwrap().layout;
            self.preview_target = Some(Self::alloc_targets(
                device,
                layout,
                size,
                samples,
                color_format,
                depth_format,
            ));
        }
        let t = self.preview_target.as_ref().unwrap();
        (t.color_msaa.as_ref(), &t.color, &t.depth)
    }
}
