use super::*;

pub(super) struct Composite {
    pub(super) key: (u32, wgpu::TextureFormat),
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) glow: wgpu::RenderPipeline,
    pub(super) opaque: wgpu::RenderPipeline,
    pub(super) opaque_glow: wgpu::RenderPipeline,
}

impl SideViews {
    pub(super) fn ensure_composite(
        &mut self,
        device: &wgpu::Device,
        samples: u32,
        output_format: wgpu::TextureFormat,
    ) {
        if self
            .composite
            .as_ref()
            .is_some_and(|c| c.key == (samples, output_format))
        {
            return;
        }
        self.targets = Default::default();
        self.preview_target = None;
        let multisampled = samples > 1;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("side view composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled,
                    },
                    count: None,
                },
            ],
        });
        let (depth_ty, coverage) = if multisampled {
            ("texture_depth_multisampled_2d", "var n = 0.0;\n    for (var s = 0; s < 4; s++) { n += select(0.0, 1.0, textureLoad(depth, p, s) > 0.0); }\n    let cov = n * 0.25;")
        } else {
            (
                "texture_depth_2d",
                "let cov = select(0.0, 1.0, textureLoad(depth, p, 0) > 0.0);",
            )
        };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("side view composite"),
            source: wgpu::ShaderSource::Wgsl(composite_source(depth_ty, coverage).into()),
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("side view composite"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let make = |label: &str, entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    // view + (1 - coverage) x frame, the alpha too (the view is black where nothing
                    // drew)
                    targets: &[Some(wgpu::ColorTargetState {
                        format: output_format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make("side view composite", "fs_main");
        let glow = make("side view composite (main effect glow)", "fs_glow");
        let opaque = make("preview composite", "fs_opaque");
        let opaque_glow = make("preview composite (main effect glow)", "fs_opaque_glow");
        self.composite = Some(Composite {
            key: (samples, output_format),
            layout,
            pipeline,
            glow,
            opaque,
            opaque_glow,
        });
    }

    /// `main_effect`: the MainEffect's local self-glow (the Bloom on).
    pub fn composite(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        index: usize,
        rect: [u32; 4],
        main_effect: bool,
    ) {
        let (Some(c), Some(t)) = (&self.composite, &self.targets[index]) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("side view composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_viewport(
            rect[0] as f32,
            rect[1] as f32,
            rect[2] as f32,
            rect[3] as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
        pass.set_pipeline(if main_effect { &c.glow } else { &c.pipeline });
        pass.set_bind_group(0, &t.group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn composite_preview(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        rect: [u32; 4],
        main_effect: bool,
    ) {
        let (Some(c), Some(t)) = (&self.composite, &self.preview_target) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("timeline preview composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_viewport(
            rect[0] as f32,
            rect[1] as f32,
            rect[2] as f32,
            rect[3] as f32,
            0.0,
            1.0,
        );
        pass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
        pass.set_pipeline(if main_effect {
            &c.opaque_glow
        } else {
            &c.opaque
        });
        pass.set_bind_group(0, &t.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

pub(crate) fn composite_source(depth_ty: &str, coverage: &str) -> String {
    format!(
        "@group(0) @binding(0) var color: texture_2d<f32>;\n@group(0) @binding(1) var depth: {depth_ty};\n\
         struct VsOut {{ @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }};\n\
         @vertex fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {{\n    let q = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));\n    var o: VsOut;\n    o.pos = vec4(q * 2.0 - 1.0, 0.0, 1.0);\n    o.uv = vec2(q.x, 1.0 - q.y);\n    return o;\n}}\n\
         // the view's resolved color (black where nothing drew: already weighted by the coverage) and the share of the\n\
         // pixel's samples that took depth\n\
         @fragment fn fs_main(i: VsOut) -> @location(0) vec4<f32> {{\n    let p = vec2<i32>(floor(i.uv * vec2<f32>(textureDimensions(color))));\n    {coverage}\n    return vec4(textureLoad(color, p, 0).rgb, cov);\n}}\n\
         // the view's bloom-mask alpha at texel `p`, clamped to the view's edge (the MainEffect's clamp sampler)\n\
         fn mask(p: vec2<i32>) -> f32 {{\n    return textureLoad(color, clamp(p, vec2(0), vec2<i32>(textureDimensions(color)) - 1), 0).a;\n}}\n\
         // With the Bloom on: Hidden/MainEffect's local self-glow (post.wgsl composite_color), saturate(rgb + a² ·\n\
         // _BaseColorBoost − _BaseColorBoostThreshold) with the MainEffect asset's 1 and 0 (post.rs composite_params), a =\n\
         // the mean of the pixel's alpha and its three bilinear taps half a texel off, (−½, −½), (½, −½), (0, ½) (each the\n\
         // mean of the texels it falls between); no screen bloom (the blur pyramid is the main view's only)\n\
         @fragment fn fs_glow(i: VsOut) -> @location(0) vec4<f32> {{\n    let p = vec2<i32>(floor(i.uv * vec2<f32>(textureDimensions(color))));\n    {coverage}\n    let c = textureLoad(color, p, 0);\n    let a1 = 0.25 * (mask(p + vec2(-1, -1)) + mask(p + vec2(0, -1)) + mask(p + vec2(-1, 0)) + c.a);\n    let a2 = 0.25 * (mask(p + vec2(0, -1)) + mask(p + vec2(1, -1)) + c.a + mask(p + vec2(1, 0)));\n    let a3 = 0.5 * (c.a + mask(p + vec2(0, 1)));\n    let a = 0.25 * (c.a + a1 + a2 + a3);\n    let glow = a * a * 1.0 - 0.0;\n    return vec4(clamp(c.rgb + vec3(glow), vec3(0.0), vec3(1.0)), cov);\n}}\n\
         fn rounded_alpha(uv: vec2<f32>, dim: vec2<f32>) -> f32 {{\n    let r = min(dim.x, dim.y) * 0.058;\n    let half_sz = dim * 0.5;\n    let p = abs(uv * dim - half_sz) - (half_sz - vec2(r));\n    let d = length(max(p, vec2(0.0))) + min(max(p.x, p.y), 0.0) - r;\n    return clamp(0.5 - d, 0.0, 1.0);\n}}\n\
         // bilinear between the texels: the preview has its own resolution (at the output's, each texel as it is)\n\
         fn preview_rgb(uv: vec2<f32>) -> vec3<f32> {{\n    let last = vec2<i32>(textureDimensions(color)) - 1;\n    let at = uv * vec2<f32>(last + 1) - 0.5;\n    let p = vec2<i32>(floor(at));\n    let f = fract(at);\n    let q = clamp(p, vec2(0), last);\n    let r = clamp(p + 1, vec2(0), last);\n    let top = mix(textureLoad(color, q, 0).rgb, textureLoad(color, vec2(r.x, q.y), 0).rgb, f.x);\n    let bottom = mix(textureLoad(color, vec2(q.x, r.y), 0).rgb, textureLoad(color, r, 0).rgb, f.x);\n    return mix(top, bottom, f.y);\n}}\n\
         @fragment fn fs_opaque(i: VsOut) -> @location(0) vec4<f32> {{\n    let output = 1.0 / abs(vec2(dpdx(i.uv.x), dpdy(i.uv.y)));\n    let a = rounded_alpha(i.uv, output);\n    return vec4(preview_rgb(i.uv) * a, a);\n}}\n\
         @fragment fn fs_opaque_glow(i: VsOut) -> @location(0) vec4<f32> {{\n    let dim = vec2<f32>(textureDimensions(color));\n    let p = vec2<i32>(floor(i.uv * dim));\n    let c = textureLoad(color, p, 0);\n    let a1 = 0.25 * (mask(p + vec2(-1, -1)) + mask(p + vec2(0, -1)) + mask(p + vec2(-1, 0)) + c.a);\n    let a2 = 0.25 * (mask(p + vec2(0, -1)) + mask(p + vec2(1, -1)) + c.a + mask(p + vec2(1, 0)));\n    let a3 = 0.5 * (c.a + mask(p + vec2(0, 1)));\n    let ma = 0.25 * (c.a + a1 + a2 + a3);\n    let glow = ma * ma * 1.0 - 0.0;\n    let a = rounded_alpha(i.uv, dim);\n    return vec4(clamp(c.rgb + vec3(glow), vec3(0.0), vec3(1.0)) * a, a);\n}}\n"
    )
}
