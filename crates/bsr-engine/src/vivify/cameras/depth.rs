use super::*;

/// Unity's `_LastCameraDepthTexture` is the last camera's: the main one.
pub(in crate::vivify) const DEPTH_TEXTURES: [&str; 2] =
    ["_CameraDepthTexture", "_LastCameraDepthTexture"];

/// Unity's D3D11 depth texture is reversed-Z too: values as they are, rows bottom-up.
pub(super) const DEPTH_COPY_WGSL: &str = "
@group(0) @binding(0) var depth: texture_depth_2d;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(depth));
    let src = vec2<i32>(i32(p.x), size.y - 1 - i32(p.y));
    return vec4<f32>(textureLoad(depth, src, 0), 0.0, 0.0, 1.0);
}
// (Vivify 9) a depth-only RenderTexture's depth as its colour, rows as they are (the camera drew it GL-oriented)
@fragment fn fs_same(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(depth, vec2<i32>(p.xy), 0), 0.0, 0.0, 1.0);
}
";

pub(in crate::vivify) fn depth_copy_pipeline(
    device: &wgpu::Device,
    label: &str,
    fs: &str,
    format: wgpu::TextureFormat,
) -> (wgpu::RenderPipeline, wgpu::BindGroupLayout) {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(DEPTH_COPY_WGSL.into()),
    });
    let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&bgl)],
        ..Default::default()
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(format.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    (pipeline, bgl)
}

pub(in crate::vivify) fn depth_copy_pass(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    (pipeline, bgl): &(wgpu::RenderPipeline, wgpu::BindGroupLayout),
    src: &wgpu::TextureView,
    dst: &wgpu::TextureView,
) {
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout: bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(src),
        }],
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: dst,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..3, 0..1);
}

impl VivifyRenderer {
    pub(in crate::vivify) fn reads_depth_texture(&self, program: usize) -> bool {
        self.pack.tables.programs[program]
            .reflection
            .textures
            .iter()
            .any(|t| is_depth_texture(&t.name))
    }

    pub fn depth_now(&self) -> bool {
        self.depth_now
    }

    pub fn encode_depth<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        if self.depth_used {
            self.encode_queues_inner(pass, i32::MIN..2501, &self.order, true);
        }
    }

    pub fn copy_depth(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        depth: &wgpu::TextureView,
    ) {
        let (Some(screen), Some(copy)) = (self.screen.as_ref(), self.depth_copy.as_ref()) else {
            return;
        };
        let Some((_, dst)) = screen.depth.as_ref() else {
            return;
        };
        depth_copy_pass(device, encoder, "vivify depth copy", copy, depth, dst);
    }
}
