//! The JS player's orthographic side views (Back, Right, Top), drawn as extra views over the composited frame. They
//! sit fixed at the play area, a quarter of the canvas wide in their corners (or one fullscreen, the main view then in
//! the top-left quarter).
//!
//! Each enabled view renders the environment and the beatmap objects into its own targets (no sky quad, no HUD, a black
//! fog texture and mirror, the wall cores' blend stand-in, no shockwave: the grab is the main view's), then a composite
//! lays it over the frame by its depth coverage: out = view + (1 − coverage) · frame. With the Bloom on the materials
//! leave their glow to the bloom-mask alpha, so the composite applies the MainEffect's local self-glow (`fs_glow`).
//!
//! The views' rays are parallel: the shaders' view direction is the camera's constant backward axis
//! ([`ViewCamera::backward`]).

use glam::{Mat4, Quat, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SideView {
    pub enabled: bool,
    /// The orthographic half width in metres (the "zoom").
    pub frustum: f32,
    /// The far plane in metres (the "render distance").
    pub far: f32,
    /// The viewer's pan: the camera moved along its own screen right and up, in metres.
    pub pan: [f32; 2],
}

impl SideView {
    /// The JS player's defaults.
    pub const BACK: SideView = SideView { enabled: false, frustum: 1.4, far: 25.0, pan: [0.0; 2] };
    pub const RIGHT: SideView = SideView { enabled: false, frustum: 2.0, far: 10.0, pan: [0.0; 2] };
    pub const TOP: SideView = SideView { enabled: false, frustum: 2.4, far: 10.0, pan: [0.0; 2] };
}

/// Back, Right, Top (also the draw order; their corners never overlap).
pub const VIEW_COUNT: usize = 3;
const ASPECT: f32 = 1.333;
const NEAR: f32 = 0.005;

/// Per view: (position, rotation, viewport corner: 0 top left, 1 top right, 2 bottom right, 3 bottom left), in Unity
/// space.
fn placement(view: usize) -> (Vec3, Quat, u32) {
    match view {
        // looking +Z
        0 => (Vec3::new(0.0, 1.4, -4.0), Quat::IDENTITY, 2),
        // looking -X, screen right toward +Z
        1 => (Vec3::new(2.0, 1.4, 0.0), Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2), 1),
        // looking down, screen up toward +Z
        _ => (Vec3::new(0.0, 4.0, 0.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 3),
    }
}

/// A side view's camera this frame.
pub struct ViewCamera {
    pub view: Mat4,
    pub proj: Mat4,
    pub position: Vec3,
    pub near: f32,
    pub far: f32,
    /// The viewport in output pixels: x, y (from the top), width, height.
    pub rect: [u32; 4],
}

impl ViewCamera {
    /// The unit world direction toward the camera, the same for every point (Unity's UNITY_MATRIX_V[2].xyz while
    /// unity_OrthoParams.w is 1; this engine's view space looks down +Z, hence the negation).
    pub fn backward(&self) -> Vec3 {
        -Vec3::new(self.view.x_axis.z, self.view.y_axis.z, self.view.z_axis.z).normalize()
    }
}

/// The orthographic projection in reversed Z (near -> 1, far -> 0).
pub fn ortho_projection(half_w: f32, half_h: f32, near: f32, far: f32) -> Mat4 {
    let r = 1.0 / (far - near).max(1e-6);
    Mat4::from_cols(Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0), Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0), Vec4::new(0.0, 0.0, -r, 0.0), Vec4::new(0.0, 0.0, far * r, 1.0))
}

struct ViewTargets {
    size: [u32; 2],
    samples: u32,
    color_msaa: Option<wgpu::TextureView>,
    color: wgpu::TextureView,
    /// The depth-stencil attachment and its depth aspect (the composite's coverage).
    depth: wgpu::TextureView,
    _depth_only: wgpu::TextureView,
    group: wgpu::BindGroup,
}

struct Composite {
    key: (u32, wgpu::TextureFormat),
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    /// The same with the MainEffect's local self-glow (the Bloom on: `fs_glow`).
    glow: wgpu::RenderPipeline,
}

/// The main view's frame under a fullscreen side view (its output size) and the blit that places it.
struct MainQuarter {
    size: [u32; 2],
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

struct Blit {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

#[derive(Default)]
pub struct SideViews {
    pub views: [Option<SideView>; VIEW_COUNT],
    /// The view shown fullscreen; None: the main view.
    pub fullscreen: Option<usize>,
    targets: [Option<ViewTargets>; VIEW_COUNT],
    composite: Option<Composite>,
    main_quarter: Option<MainQuarter>,
    blit: Option<Blit>,
}

impl SideViews {
    /// Sets view `index` (0 Back, 1 Right, 2 Top); None or disabled: not drawn.
    pub fn set(&mut self, index: usize, view: SideView) {
        if index < VIEW_COUNT {
            self.views[index] = Some(view).filter(|v| v.enabled && v.frustum > 0.0 && v.far > NEAR);
            if self.views[index].is_none() {
                self.targets[index] = None;
            }
        }
    }

    pub fn any(&self) -> bool {
        self.views.iter().any(Option::is_some)
    }

    /// The view shown fullscreen, when it is drawn.
    pub fn fullscreen_view(&self) -> Option<usize> {
        self.fullscreen.filter(|&i| self.views.get(i).is_some_and(Option::is_some))
    }

    /// Under a fullscreen side view, the main view's viewport (the top-left quarter); None while the main view is
    /// fullscreen.
    pub fn main_rect(&self, width: u32, height: u32) -> Option<[u32; 4]> {
        self.fullscreen_view()?;
        Some([0, 0, ((width as f32 / 4.0).round() as u32).max(1), ((height as f32 / 4.0).round() as u32).max(1)])
    }

    /// The draw order: the fullscreen view first, then the corner views over it.
    pub fn order(&self) -> Vec<usize> {
        let full = self.fullscreen_view();
        full.into_iter().chain((0..VIEW_COUNT).filter(|&i| Some(i) != full)).collect()
    }

    /// View `index`'s camera for an output of `width` x `height` pixels (None: off or too small).
    pub fn camera(&self, index: usize, width: u32, height: u32) -> Option<ViewCamera> {
        let v = self.views.get(index).copied().flatten()?;
        let (mut position, rotation, corner) = placement(index);
        if v.pan != [0.0; 2] {
            // along the camera's own right (+X) and up (+Y)
            position += rotation * Vec3::new(v.pan[0], v.pan[1], 0.0);
        }
        let view = Mat4::from_rotation_translation(rotation, position).inverse();
        if self.fullscreen_view() == Some(index) {
            // a centred viewport of the aspect covering the canvas (landscape: height x aspect wide, cut at the sides)
            let (cw, ch) = (width as f32, height as f32);
            let (vx, vy, vw, vh) = if cw > ch { (-(ch * ASPECT - cw) / 2.0, 0.0, ch * ASPECT, ch) } else { (0.0, -(cw / ASPECT - ch) / 2.0, cw, cw / ASPECT) };
            // the part inside the canvas, with the matching share of the frustum
            let (x0, y0) = (vx.max(0.0).round(), vy.max(0.0).round());
            let (x1, y1) = ((vx + vw).min(cw).round(), (vy + vh).min(ch).round());
            let (w, h) = (x1 - x0, y1 - y0);
            if w < 2.0 || h < 2.0 {
                return None;
            }
            let proj = ortho_projection(v.frustum * w / vw, v.frustum / ASPECT * h / vh, NEAR, v.far);
            return Some(ViewCamera { view, proj, position, near: NEAR, far: v.far, rect: [x0 as u32, y0 as u32, w as u32, h as u32] });
        }
        let w = (width as f32 / 4.0).round();
        let h = (w / ASPECT).round();
        if w < 2.0 || h < 2.0 {
            return None;
        }
        let (x, y) = match corner {
            0 => (0.0, 0.0),
            1 => (width as f32 - w, 0.0),
            2 => (width as f32 - w, height as f32 - h),
            _ => (0.0, height as f32 - h),
        };
        let proj = ortho_projection(v.frustum, v.frustum / ASPECT, NEAR, v.far);
        Some(ViewCamera { view, proj, position, near: NEAR, far: v.far, rect: [x.max(0.0) as u32, y.max(0.0) as u32, w as u32, h as u32] })
    }

    /// The main view's frame target under a fullscreen side view.
    pub fn main_target(&mut self, device: &wgpu::Device, size: [u32; 2], format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.ensure_blit(device, format);
        if self.main_quarter.as_ref().is_none_or(|m| m.size != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("main view (side view fullscreen)"),
                    size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let b = self.blit.as_ref().unwrap();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("main view blit"),
                layout: &b.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }],
            });
            self.main_quarter = Some(MainQuarter { size, view, group });
        }
        self.main_quarter.as_ref().unwrap().view.clone()
    }

    /// Clears `output` to black and places the main view's frame (`main_target`) in `rect`.
    pub fn place_main(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView, rect: [u32; 4]) {
        let (Some(b), Some(m)) = (&self.blit, &self.main_quarter) else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("main view placement"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: output, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
            ..Default::default()
        });
        pass.set_viewport(rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32, 0.0, 1.0);
        pass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
        pass.set_pipeline(&b.pipeline);
        pass.set_bind_group(0, &m.group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn ensure_blit(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        if self.blit.as_ref().is_some_and(|b| b.format == format) {
            return;
        }
        self.main_quarter = None;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("main view blit"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let src = "@group(0) @binding(0) var src: texture_2d<f32>;\n\
                   struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };\n\
                   @vertex fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {\n    let q = vec2(f32((vi << 1u) & 2u), f32(vi & 2u));\n    var o: VsOut;\n    o.pos = vec4(q * 2.0 - 1.0, 0.0, 1.0);\n    o.uv = vec2(q.x, 1.0 - q.y);\n    return o;\n}\n\
                   // the frame's texel under each pixel of the viewport (the texture has the viewport's size)\n\
                   @fragment fn fs_main(i: VsOut) -> @location(0) vec4<f32> {\n    let p = vec2<i32>(floor(i.uv * vec2<f32>(textureDimensions(src))));\n    return vec4(textureLoad(src, p, 0).rgb, 1.0);\n}\n";
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("main view blit"), source: wgpu::ShaderSource::Wgsl(src.into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("main view blit"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("main view blit"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.blit = Some(Blit { format, layout, pipeline });
    }

    /// View `index`'s render targets (MSAA color, resolved color, depth), created or resized.
    pub fn targets(&mut self, device: &wgpu::Device, index: usize, size: [u32; 2], samples: u32, color_format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat, output_format: wgpu::TextureFormat) -> (Option<&wgpu::TextureView>, &wgpu::TextureView, &wgpu::TextureView) {
        self.ensure_composite(device, samples, output_format);
        let ok = self.targets[index].as_ref().is_some_and(|t| t.size == size && t.samples == samples);
        if !ok {
            let tex = |label: &str, format: wgpu::TextureFormat, n: u32, sampled: bool| {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size[0].max(1), height: size[1].max(1), depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: n,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: if sampled { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::RENDER_ATTACHMENT },
                    view_formats: &[],
                })
            };
            let color_msaa = (samples > 1).then(|| tex("side view msaa", color_format, samples, false).create_view(&Default::default()));
            let color = tex("side view", color_format, 1, true).create_view(&Default::default());
            let depth_tex = tex("side view depth", depth_format, samples, true);
            let depth = depth_tex.create_view(&Default::default());
            let depth_only = depth_tex.create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
            let c = self.composite.as_ref().unwrap();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("side view composite"),
                layout: &c.layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&depth_only) }],
            });
            self.targets[index] = Some(ViewTargets { size, samples, color_msaa, color, depth, _depth_only: depth_only, group });
        }
        let t = self.targets[index].as_ref().unwrap();
        (t.color_msaa.as_ref(), &t.color, &t.depth)
    }

    fn ensure_composite(&mut self, device: &wgpu::Device, samples: u32, output_format: wgpu::TextureFormat) {
        if self.composite.as_ref().is_some_and(|c| c.key == (samples, output_format)) {
            return;
        }
        // every view's bind group refers to the old layout
        self.targets = Default::default();
        let multisampled = samples > 1;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("side view composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled },
                    count: None,
                },
            ],
        });
        let (depth_ty, coverage) = if multisampled {
            ("texture_depth_multisampled_2d", "var n = 0.0;\n    for (var s = 0; s < 4; s++) { n += select(0.0, 1.0, textureLoad(depth, p, s) > 0.0); }\n    let cov = n * 0.25;")
        } else {
            ("texture_depth_2d", "let cov = select(0.0, 1.0, textureLoad(depth, p, 0) > 0.0);")
        };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("side view composite"), source: wgpu::ShaderSource::Wgsl(composite_source(depth_ty, coverage).into()) });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("side view composite"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let make = |label: &str, entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    // view + (1 - coverage) x frame, the alpha too (the view is black where nothing drew)
                    targets: &[Some(wgpu::ColorTargetState {
                        format: output_format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
                            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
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
        self.composite = Some(Composite { key: (samples, output_format), layout, pipeline, glow });
    }

    /// Lays view `index` over `output` in its rect; `main_effect`: apply the MainEffect's local self-glow (the Bloom on).
    pub fn composite(&self, encoder: &mut wgpu::CommandEncoder, output: &wgpu::TextureView, index: usize, rect: [u32; 4], main_effect: bool) {
        let (Some(c), Some(t)) = (&self.composite, &self.targets[index]) else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("side view composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: output, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            ..Default::default()
        });
        pass.set_viewport(rect[0] as f32, rect[1] as f32, rect[2] as f32, rect[3] as f32, 0.0, 1.0);
        pass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
        pass.set_pipeline(if main_effect { &c.glow } else { &c.pipeline });
        pass.set_bind_group(0, &t.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The composite's WGSL: a fullscreen triangle over the rect's viewport, the view's texel under each pixel.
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
         @fragment fn fs_glow(i: VsOut) -> @location(0) vec4<f32> {{\n    let p = vec2<i32>(floor(i.uv * vec2<f32>(textureDimensions(color))));\n    {coverage}\n    let c = textureLoad(color, p, 0);\n    let a1 = 0.25 * (mask(p + vec2(-1, -1)) + mask(p + vec2(0, -1)) + mask(p + vec2(-1, 0)) + c.a);\n    let a2 = 0.25 * (mask(p + vec2(0, -1)) + mask(p + vec2(1, -1)) + c.a + mask(p + vec2(1, 0)));\n    let a3 = 0.5 * (c.a + mask(p + vec2(0, 1)));\n    let a = 0.25 * (c.a + a1 + a2 + a3);\n    let glow = a * a * 1.0 - 0.0;\n    return vec4(clamp(c.rgb + vec3(glow), vec3(0.0), vec3(1.0)), cov);\n}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ndc(c: &ViewCamera, p: Vec3) -> Vec3 {
        let v = c.proj * c.view * p.extend(1.0);
        v.truncate() / v.w
    }

    #[test]
    fn views_sit_where_master_puts_them() {
        let mut s = SideViews::default();
        for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP].into_iter().enumerate() {
            s.set(i, SideView { enabled: true, ..v });
        }
        // 1920 x 1080: width / 4 = 480, height 480 / 1.333 = 360; Back bottom right, Right top right, Top bottom left
        assert_eq!(s.camera(0, 1920, 1080).unwrap().rect, [1440, 720, 480, 360]);
        assert_eq!(s.camera(1, 1920, 1080).unwrap().rect, [1440, 0, 480, 360]);
        assert_eq!(s.camera(2, 1920, 1080).unwrap().rect, [0, 720, 480, 360]);
        // Back: from z -4 toward +Z; the player's head (0, 1.4, 0) in the centre, +X to the right, depth inside (0, 1)
        let back = s.camera(0, 1920, 1080).unwrap();
        let head = ndc(&back, Vec3::new(0.0, 1.4, 0.0));
        assert!(head.x.abs() < 1e-5 && head.y.abs() < 1e-5 && head.z > 0.0 && head.z < 1.0);
        assert!(ndc(&back, Vec3::new(0.5, 1.4, 0.0)).x > 0.0);
        // frustum 1.4: the half width in metres
        assert!((ndc(&back, Vec3::new(1.4, 1.4, 0.0)).x - 1.0).abs() < 1e-5);
        // the far plane (25 m from the camera) at depth 0, the near at 1 (reversed Z)
        assert!(ndc(&back, Vec3::new(0.0, 1.4, 21.0)).z.abs() < 1e-4);
        // Right: from x 2 looking -X, the track ahead (+Z) on the screen's right
        let right = s.camera(1, 1920, 1080).unwrap();
        assert!(ndc(&right, Vec3::new(0.0, 1.4, 1.0)).x > 0.0);
        // Top: looking down from y 4, the track ahead (+Z) up on the screen, +X right
        let top = s.camera(2, 1920, 1080).unwrap();
        assert!(ndc(&top, Vec3::new(0.0, 0.0, 1.0)).y > 0.0);
        assert!(ndc(&top, Vec3::new(1.0, 0.0, 0.0)).x > 0.0);
        // fullscreen Back at 1920 x 1080: 1080 x 1.333 = 1439.6 wide, centred; the main view in the top-left quarter
        s.fullscreen = Some(0);
        assert_eq!(s.main_rect(1920, 1080), Some([0, 0, 480, 270]));
        let full = s.camera(0, 1920, 1080).unwrap();
        assert_eq!(full.rect, [240, 0, 1440, 1080]);
        assert!((ndc(&full, Vec3::new(1.4, 1.4, 0.0)).x - 1.0).abs() < 1e-3);
        assert_eq!(s.order(), [0, 1, 2]);
        // portrait 1000 x 1600: the view is the canvas width, 750 high, centred
        let tall = s.camera(0, 1000, 1600).unwrap();
        assert_eq!(tall.rect, [0, 425, 1000, 750]);
        // narrower than 1.333 the other way (2000 x 1000: 1333 wide inside 2000; 1000 x 900: cut to the canvas width)
        let cut = s.camera(0, 1000, 900).unwrap();
        assert_eq!((cut.rect[0], cut.rect[2]), (0, 1000));
        // the cut sides: the canvas width shows 1000 / 1199.7 of the frustum
        assert!((ndc(&cut, Vec3::new(1.4 * 1000.0 / 1199.7, 1.4, 0.0)).x - 1.0).abs() < 1e-3);
        // Top fullscreen while Back is not: corner views keep their corners
        s.fullscreen = Some(2);
        assert_eq!(s.camera(0, 1920, 1080).unwrap().rect, [1440, 720, 480, 360]);
        assert_eq!(s.order(), [2, 0, 1]);
        // off: no camera, and a fullscreen view that turns off gives the canvas back to the main view
        s.set(2, SideView::TOP);
        assert!(s.main_rect(1920, 1080).is_none() && s.fullscreen_view().is_none());
        s.set(1, SideView::RIGHT);
        assert!(s.camera(1, 1920, 1080).is_none() && !s.views[1].is_some());
    }

    #[test]
    fn pan_moves_each_view_along_its_screen() {
        let mut s = SideViews::default();
        for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP].into_iter().enumerate() {
            s.set(i, SideView { enabled: true, ..v });
        }
        let still: Vec<Mat4> = (0..3).map(|i| s.camera(i, 1920, 1080).unwrap().view).collect();
        // (0, 0) is the unpanned placement exactly
        for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP].into_iter().enumerate() {
            s.set(i, SideView { enabled: true, pan: [0.0, 0.0], ..v });
            assert_eq!(s.camera(i, 1920, 1080).unwrap().view, still[i]);
        }
        // Back panned (0.5 right, 0.3 up): the point that was at (0.5, 1.7, 0) is now in the centre
        s.set(0, SideView { enabled: true, pan: [0.5, 0.3], ..SideView::BACK });
        let c = ndc(&s.camera(0, 1920, 1080).unwrap(), Vec3::new(0.5, 1.7, 0.0));
        assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
        // Right: its screen right is the track ahead (+Z), up is +Y
        s.set(1, SideView { enabled: true, pan: [1.0, -0.4], ..SideView::RIGHT });
        let c = ndc(&s.camera(1, 1920, 1080).unwrap(), Vec3::new(0.0, 1.0, 1.0));
        assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
        // Top: its screen right is +X, up is the track ahead (+Z); the rect stays in its corner
        s.set(2, SideView { enabled: true, pan: [-0.6, 2.0], ..SideView::TOP });
        let top = s.camera(2, 1920, 1080).unwrap();
        let c = ndc(&top, Vec3::new(-0.6, 0.0, 2.0));
        assert!(c.x.abs() < 1e-5 && c.y.abs() < 1e-5);
        assert_eq!(top.rect, [0, 720, 480, 360]);
    }

    #[test]
    fn backward_is_each_views_axis_toward_the_camera() {
        let mut s = SideViews::default();
        for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP].into_iter().enumerate() {
            s.set(i, SideView { enabled: true, pan: [0.3, -0.2], ..v });
        }
        // Back looks +Z (toward it: -Z), Right looks -X (+X), Top looks down (+Y); the pan moves no axis
        for (i, want) in [Vec3::NEG_Z, Vec3::X, Vec3::Y].into_iter().enumerate() {
            let c = s.camera(i, 1920, 1080).unwrap();
            assert!((c.backward() - want).length() < 1e-5, "view {i}: {:?}", c.backward());
            // a point moved along it stays on the same pixel (parallel rays) and comes nearer (reversed Z: larger)
            let p = Vec3::new(0.2, 1.1, 0.5);
            let (a, b) = (ndc(&c, p), ndc(&c, p + want * 0.7));
            assert!((a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && b.z > a.z);
        }
    }

    fn packs() -> Option<(Vec<u8>, Vec<u8>)> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let gz = |p: std::path::PathBuf| -> Option<Vec<u8>> {
            let bytes = std::fs::read(p).ok()?;
            let mut raw = Vec::new();
            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
            Some(raw)
        };
        Some((gz(root.join("web/objects.bsobj.gz"))?, gz(root.join("web/envs/bigmirror.bsenv.gz"))?))
    }

    /// The side views render at the WebGPU default limits without validation errors (corners and fullscreen, 4x and 1x
    /// MSAA, the Bloom on and off). Skipped without an adapter or the packs (web/envs, web/objects.bsobj.gz).
    #[test]
    fn side_views_render_at_the_default_limits() {
        use std::sync::{Arc, Mutex};
        let Some((objects, pack)) = packs() else {
            eprintln!("no packs: skipped");
            return;
        };
        let Ok(gpu) = pollster::block_on(crate::Gpu::with_limits(crate::gpu::instance(), None, crate::gpu::LimitsChoice::SpecDefault)) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = errors.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| sink.lock().unwrap().push(e.to_string())));
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let mut r = crate::Renderer::new(&gpu.device, &gpu.queue, format);
        r.objects.load_assets(&gpu.device, &gpu.queue, &objects).expect("objects");
        for (i, v) in [SideView::BACK, SideView::RIGHT, SideView::TOP].into_iter().enumerate() {
            r.side_views.set(i, SideView { enabled: true, ..v });
        }
        r.load_env(&gpu.device, &gpu.queue, &pack).expect("bigmirror");
        let (w, h) = (192, 108);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let mut frames = 0;
        for samples in [4, 1] {
            r.set_samples(&gpu.device, samples);
            for post in [true, false] {
                r.set_post_process(post);
                for full in [None, Some(0), Some(2)] {
                    r.side_views.fullscreen = full;
                    r.render(&gpu.device, &gpu.queue, &view, w, h, 10.0);
                    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
                    frames += 1;
                }
            }
        }
        let errors = errors.lock().unwrap();
        assert!(errors.is_empty(), "{} validation errors, the first: {}", errors.len(), errors[0]);
        eprintln!("{frames} frames with the side views");
    }

    /// The composite's GPU cost, plain vs glow, on a fullscreen view's rect (`cargo test --release -p bsr-engine
    /// composite_cost -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn composite_cost() {
        // its own device: crate::Gpu doesn't request timestamp queries
        let instance = crate::gpu::instance();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, ..Default::default() })) else {
            eprintln!("no adapter: skipped");
            return;
        };
        if !adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            eprintln!("no timestamp queries: skipped");
            return;
        }
        let features = wgpu::Features::TIMESTAMP_QUERY | (adapter.features() & wgpu::Features::DEPTH32FLOAT_STENCIL8);
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("composite cost"), required_features: features, ..Default::default() })) else {
            eprintln!("no device: skipped");
            return;
        };
        let (device, queue) = (&device, &queue);
        println!("{:?}", adapter.get_info());
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let depth = if device.features().contains(wgpu::Features::DEPTH32FLOAT_STENCIL8) { wgpu::TextureFormat::Depth32FloatStencil8 } else { wgpu::TextureFormat::Depth24PlusStencil8 };
        let out = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("canvas"),
                size: wgpu::Extent3d { width: 1920, height: 1080, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let n = 200u32;
        let bytes = 2 * n as u64 * 8;
        let qs = device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("composite cost"), ty: wgpu::QueryType::Timestamp, count: 2 * n });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes, usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
        let mut s = SideViews::default();
        for samples in [4, 1] {
            s.targets(device, 0, [1440, 1080], samples, crate::renderer::SCENE_FORMAT, depth, format);
            for (name, glow) in [("plain", false), ("glow", true), ("plain", false), ("glow", true)] {
                let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: bytes, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let mut enc = device.create_command_encoder(&Default::default());
                let (c, t) = (s.composite.as_ref().unwrap(), s.targets[0].as_ref().unwrap());
                for k in 0..n {
                    let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("composite cost"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &out, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
                        timestamp_writes: Some(wgpu::RenderPassTimestampWrites { query_set: &qs, beginning_of_pass_write_index: Some(2 * k), end_of_pass_write_index: Some(2 * k + 1) }),
                        ..Default::default()
                    });
                    pass.set_viewport(240.0, 0.0, 1440.0, 1080.0, 0.0, 1.0);
                    pass.set_pipeline(if glow { &c.glow } else { &c.pipeline });
                    pass.set_bind_group(0, &t.group, &[]);
                    pass.draw(0..3, 0..1);
                }
                enc.resolve_query_set(&qs, 0..2 * n, &resolve, 0);
                enc.copy_buffer_to_buffer(&resolve, 0, &read, 0, bytes);
                queue.submit(Some(enc.finish()));
                read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                let ticks: Vec<u64> = bytemuck::cast_slice(&read.slice(..).get_mapped_range().expect("mapped")).to_vec();
                let period = queue.get_timestamp_period() as f64;
                let mut ms: Vec<f64> = (0..n as usize).map(|k| ticks[2 * k + 1].saturating_sub(ticks[2 * k]) as f64 * period / 1e6).collect();
                ms.sort_by(|a, b| a.total_cmp(b));
                let q = |f: f64| ms[((ms.len() - 1) as f64 * f) as usize];
                println!("{samples}x MSAA, {name}: median {:.4} ms, p10 {:.4}, p90 {:.4}", q(0.5), q(0.1), q(0.9));
            }
        }
    }
}
