//! Lines and dots with a width on the screen, also in the orthographic views: what lies behind
//! something else is drawn dimmed instead of being lost.

use super::*;

/// A round-capped line; both ends in one place: a dot. The drawn width is the larger of `width` and
/// what `radius` covers.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Stroke {
    pub from: [f32; 3],
    /// Pixels on a 1080 pixels high canvas.
    pub width: f32,
    pub to: [f32; 3],
    /// Metres.
    pub radius: f32,
    /// sRGB rgb, alpha.
    pub from_color: [f32; 4],
    pub to_color: [f32; 4],
    /// The part of the alpha kept behind other things; the dark outline's pixels; -; -.
    pub style: [f32; 4],
}

impl Stroke {
    pub fn line(from: Vec3, to: Vec3, width: f32, color: [f32; 4]) -> Stroke {
        Stroke {
            from: from.to_array(),
            to: to.to_array(),
            width,
            radius: 0.0,
            from_color: color,
            to_color: color,
            style: [0.35, 0.0, 0.0, 0.0],
        }
    }

    pub fn dot(at: Vec3, width: f32, color: [f32; 4]) -> Stroke {
        Stroke {
            style: [0.6, 1.5, 0.0, 0.0],
            ..Stroke::line(at, at, width, color)
        }
    }

    pub fn radius(self, radius: f32) -> Stroke {
        Stroke { radius, ..self }
    }

    pub fn fading_to(self, alpha: f32) -> Stroke {
        let [r, g, b, _] = self.to_color;
        Stroke {
            to_color: [r, g, b, alpha],
            ..self
        }
    }

    /// `hidden`: the part of the alpha kept behind other things.
    pub fn behind(mut self, hidden: f32) -> Stroke {
        self.style[0] = hidden;
        self
    }

    pub fn outlined(mut self, pixels: f32) -> Stroke {
        self.style[1] = pixels;
        self
    }
}

pub(super) struct StrokePipelines {
    visible: wgpu::RenderPipeline,
    behind: wgpu::RenderPipeline,
}

impl StrokePipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        module: &wgpu::ShaderModule,
        (color_format, depth_format, samples): (wgpu::TextureFormat, wgpu::TextureFormat, u32),
        blend: wgpu::BlendState,
    ) -> StrokePipelines {
        const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let make = |label: &str, entry: &str, compare: wgpu::CompareFunction, write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_stroke"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Stroke>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(compare),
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
        StrokePipelines {
            behind: make(
                "overlay strokes behind",
                "fs_stroke_behind",
                wgpu::CompareFunction::Less,
                false,
            ),
            // the side views take their coverage from the depth
            visible: make(
                "overlay strokes",
                "fs_stroke",
                wgpu::CompareFunction::GreaterEqual,
                true,
            ),
        }
    }
}

impl Overlay {
    pub(super) fn draw_strokes<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, gpu: &'a Gpu) {
        let (Some(buffer), 1..) = (&gpu.strokes.buffer, gpu.strokes.count) else {
            return;
        };
        pass.set_vertex_buffer(0, buffer.slice(..));
        for pipeline in [&gpu.stroke_pipelines.behind, &gpu.stroke_pipelines.visible] {
            pass.set_pipeline(pipeline);
            pass.draw(0..6, 0..gpu.strokes.count);
        }
    }

    /// After everything else in side view `index`.
    pub fn encode_side_strokes<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, index: usize) {
        let (true, Some(gpu)) = (self.active, &self.gpu) else {
            return;
        };
        let Some(group) = gpu.side_groups.get(index) else {
            return;
        };
        pass.set_bind_group(0, group, &[]);
        self.draw_strokes(pass, gpu);
    }
}
