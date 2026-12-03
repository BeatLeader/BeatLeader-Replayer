//! ui.css's `backdrop-filter: blur(18px) saturate(150%)` behind the panels, the bar, the cards and the popovers. As
//! Chrome draws it: the backdrop (the scene's encoded bytes) inside the element's box only, a Gaussian of 18 CSS px with
//! the edges mirrored at the box (nothing outside bleeds in), saturated by Filter Effects' matrix on the encoded values,
//! clipped to the rounded box and faded with the element's opacity, under the panel's own fill.
//!
//! Each glass rect is an egui-wgpu paint callback added before the panel's fill. The first callback's `finish_prepare`
//! blurs every rect's region at half size: a 2 x 2 downsample, then Kawase passes whose variances add up to the
//! Gaussian's; `paint` composites the rect in egui's own pass. The textures are freed after 5 s without glass.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use egui::{Color32, Rect};

/// `--no-glass`: the panels without the blur.
pub static DISABLED: AtomicBool = AtomicBool::new(false);
/// `--glass-bench`: the first glass frame's blur timed (a "glassBench" event).
pub static BENCH: AtomicBool = AtomicBool::new(false);

/// The start page's glass backdrop for this frame (None: the scene's blur): the colour behind, and the card picture
/// over it (its texture, its place on the screen, its opacity).
#[derive(Clone, Copy)]
pub struct Backdrop {
    pub base: Color32,
    pub image: Option<(egui::TextureId, Rect, f32)>,
}

thread_local! {
    pub static BACKDROP: std::cell::Cell<Option<Backdrop>> = const { std::cell::Cell::new(None) };
}

/// ui.css --blur: blur(18px) saturate(150%).
const SIGMA_PT: f32 = 18.0;
const SATURATE: f32 = 1.5;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The uniform slots' stride (min_uniform_buffer_offset_alignment's usual 256).
const SLOT: u64 = 256;
const MAX_PASSES: usize = 16;

/// A glass rect behind what is drawn next (a panel's fill); none under an opaque fill.
pub fn add(ui: &egui::Ui, rect: Rect, radius: f32, fill: Color32) {
    if fill.a() == 255 || DISABLED.load(Ordering::Relaxed) || !rect.is_positive() {
        return;
    }
    let opacity = ui.opacity();
    if opacity <= 0.0 {
        return;
    }
    // On the start page the environment picture's filtered copy lies behind, not the scene.
    if let Some(b) = BACKDROP.with(|c| c.get()) {
        ui.painter()
            .rect_filled(rect, radius, b.base.gamma_multiply(opacity));
        if let Some((tex, place, a)) = b.image {
            let f = |p: egui::Pos2| {
                egui::pos2(
                    (p.x - place.left()) / place.width(),
                    (p.y - place.top()) / place.height(),
                )
            };
            let uv = Rect::from_min_max(f(rect.min), f(rect.max));
            let g = (a * opacity * 255.0).round() as u8;
            ui.painter().add(
                egui::epaint::RectShape::filled(
                    rect,
                    radius,
                    Color32::from_rgba_premultiplied(g, g, g, g),
                )
                .with_texture(tex, uv),
            );
        }
        return;
    }
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        Glass {
            rect,
            radius,
            opacity,
            slot: AtomicU32::new(u32::MAX),
        },
    ));
}

/// The Kawase offsets (half-size texels) for a Gaussian of `sigma` (full-size px): d = i + 0.5 while their variances
/// (i^2 + i + 0.5 per axis) fit, then one fractional step for the rest (d = n + f: n^2 + f (2n + 1)).
pub fn kawase_offsets(sigma: f32) -> Vec<f32> {
    let half = f64::from(sigma) / 2.0;
    // Less the 2 x 2 downsample's variance (1/16) and the bilinear upsample's (1/6), in half-size texels.
    let mut rest = half * half - 1.0 / 16.0 - 1.0 / 6.0;
    let mut out = Vec::new();
    let mut i = 0.0f64;
    while out.len() < MAX_PASSES - 1 {
        let v = i * i + i + 0.5;
        if v > rest {
            break;
        }
        out.push((i + 0.5) as f32);
        rest -= v;
        i += 1.0;
    }
    if rest > 0.05 && out.len() < MAX_PASSES {
        let n = rest.sqrt().floor();
        let f = (rest - n * n) / (2.0 * n + 1.0);
        out.push((n + f) as f32);
    }
    out
}

struct Glass {
    rect: Rect,
    radius: f32,
    opacity: f32,
    slot: AtomicU32,
}

#[derive(Clone, Copy)]
struct Region {
    px: [f32; 4],
    radius: f32,
    opacity: f32,
    /// Half-size texels, [lo, hi).
    half: [u32; 4],
}

struct Targets {
    size: [u32; 2],
    views: [wgpu::TextureView; 2],
}

/// The glass's GPU state in egui-wgpu's callback resources.
pub struct GlassRes {
    down: wgpu::RenderPipeline,
    kawase: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    pass_layout: wgpu::BindGroupLayout,
    comp_layout: wgpu::BindGroupLayout,
    linear: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    uniform_slots: u64,
    params: wgpu::Buffer,
    param_slots: u64,
    targets: Option<Targets>,
    /// This frame's source: the scene's raw Bgra8Unorm view.
    scene: Option<wgpu::TextureView>,
    screen: [u32; 2],
    ppp: f32,
    regions: Vec<Region>,
    done: bool,
    comp_group: Option<wgpu::BindGroup>,
    /// Which target holds the blurred regions.
    last: usize,
    used: Instant,
    /// The last blur's passes (for the bench).
    pub passes: usize,
}

const SHADER: &str = r#"
struct P { bounds: vec4f, inv: vec2f, offset: f32, _pad: f32 };
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> u: P;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

// The 2 x 2 box of the scene under a half-size texel: one bilinear tap at their shared corner.
@fragment fn down(@builtin(position) p: vec4f) -> @location(0) vec4f {
    return vec4f(textureSampleLevel(src, samp, p.xy * u.inv, 0.0).rgb, 1.0);
}

// A tap mirrored at the region's edges, kept on its texels (the bilinear tap never reads outside).
fn mirror(q0: vec2f) -> vec2f {
    let lo = u.bounds.xy;
    let hi = u.bounds.zw;
    var q = select(q0, 2.0 * lo - q0, q0 < lo);
    q = select(q, 2.0 * hi - q, q > hi);
    return clamp(q, lo + 0.5, hi - 0.5);
}

@fragment fn kawase(@builtin(position) p: vec4f) -> @location(0) vec4f {
    let d = u.offset;
    var c = textureSampleLevel(src, samp, mirror(p.xy + vec2f(d, d)) * u.inv, 0.0);
    c += textureSampleLevel(src, samp, mirror(p.xy + vec2f(-d, d)) * u.inv, 0.0);
    c += textureSampleLevel(src, samp, mirror(p.xy + vec2f(d, -d)) * u.inv, 0.0);
    c += textureSampleLevel(src, samp, mirror(p.xy + vec2f(-d, -d)) * u.inv, 0.0);
    return c * 0.25;
}

struct G { inv_half: vec2f, saturate: f32, _pad: f32 };
struct Q { rect: vec4f, half: vec4f, misc: vec4f };
@group(0) @binding(0) var blurred: texture_2d<f32>;
@group(0) @binding(1) var bsamp: sampler;
@group(0) @binding(2) var<uniform> g: G;
@group(0) @binding(3) var<storage, read> qs: array<Q>;

struct CV { @builtin(position) p: vec4f, @location(0) @interpolate(flat) i: u32 };

@vertex fn cvs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> CV {
    let uv = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: CV;
    o.p = vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.i = ii;
    return o;
}

@fragment fn cfs(v: CV) -> @location(0) vec4f {
    let q = qs[v.i];
    // The rounded box's coverage, 1 px of antialiasing at its edge.
    let c = (q.rect.xy + q.rect.zw) * 0.5;
    let h = (q.rect.zw - q.rect.xy) * 0.5;
    let r = min(q.misc.x, min(h.x, h.y));
    let d = length(max(abs(v.p.xy - c) - h + r, vec2f(0.0))) - r;
    let a = clamp(0.5 - d, 0.0, 1.0) * q.misc.y;
    let hp = clamp(v.p.xy * 0.5, q.half.xy + 0.5, q.half.zw - 0.5);
    let s = textureSampleLevel(blurred, bsamp, hp * g.inv_half, 0.0).rgb;
    // saturate(): Filter Effects' matrix, on the encoded values.
    let k = g.saturate;
    let m = mat3x3f(
        vec3f(0.213 + 0.787 * k, 0.213 - 0.213 * k, 0.213 - 0.213 * k),
        vec3f(0.715 - 0.715 * k, 0.715 + 0.285 * k, 0.715 - 0.715 * k),
        vec3f(0.072 - 0.072 * k, 0.072 - 0.072 * k, 0.072 + 0.928 * k));
    return vec4f(clamp(m * s, vec3f(0.0), vec3f(1.0)), a);
}
"#;

fn layout_entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty,
        count: None,
    }
}

impl GlassRes {
    pub fn new(device: &wgpu::Device, target: wgpu::TextureFormat) -> GlassRes {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let samp = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let pass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass pass"),
            entries: &[
                layout_entry(0, tex),
                layout_entry(1, samp),
                layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                ),
            ],
        });
        let comp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glass composite"),
            entries: &[
                layout_entry(0, tex),
                layout_entry(1, samp),
                layout_entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(16),
                    },
                ),
                layout_entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(48),
                    },
                ),
            ],
        });
        let pipeline = |layout: &wgpu::BindGroupLayout,
                        vs: &str,
                        fs: &str,
                        format: wgpu::TextureFormat,
                        blend: Option<wgpu::BlendState>| {
            let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("glass"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let down = pipeline(&pass_layout, "vs", "down", FORMAT, None);
        let kawase = pipeline(&pass_layout, "vs", "kawase", FORMAT, None);
        let composite = pipeline(
            &comp_layout,
            "cvs",
            "cfs",
            target,
            Some(wgpu::BlendState::ALPHA_BLENDING),
        );
        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass passes"),
            size: SLOT * 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass rects"),
            size: 256 + 48 * 8,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::UNIFORM
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        GlassRes {
            down,
            kawase,
            composite,
            pass_layout,
            comp_layout,
            linear,
            uniforms,
            uniform_slots: 64,
            params,
            param_slots: 8,
            targets: None,
            scene: None,
            screen: [1, 1],
            ppp: 1.0,
            regions: Vec::new(),
            done: false,
            comp_group: None,
            last: 0,
            used: Instant::now(),
            passes: 0,
        }
    }

    /// A frame with glass; the rects follow from the callbacks.
    pub fn begin(&mut self, scene: wgpu::TextureView, screen: [u32; 2], ppp: f32) {
        self.scene = Some(scene);
        self.screen = screen;
        self.ppp = ppp;
        self.regions.clear();
        self.done = false;
        self.comp_group = None;
        self.used = Instant::now();
    }

    /// A frame without glass: the textures go after 5 s of none.
    pub fn idle(&mut self) {
        self.scene = None;
        self.regions.clear();
        if self.targets.is_some() && self.used.elapsed().as_secs_f32() > 5.0 {
            self.targets = None;
        }
    }

    fn targets(&mut self, device: &wgpu::Device) -> [u32; 2] {
        let size = [
            self.screen[0].div_ceil(2).max(1),
            self.screen[1].div_ceil(2).max(1),
        ];
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let make = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("glass blur"),
                        size: wgpu::Extent3d {
                            width: size[0],
                            height: size[1],
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: FORMAT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.targets = Some(Targets {
                size,
                views: [make(), make()],
            });
        }
        size
    }

    /// Every region's blur into `enc`.
    fn blur(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder) {
        let Some(scene) = self.scene.clone() else {
            return;
        };
        if self.regions.is_empty() {
            return;
        }
        let half = self.targets(device);
        let offsets = kawase_offsets(SIGMA_PT * self.ppp);
        self.passes = offsets.len() + 1;
        let slots = (self.regions.len() * (offsets.len() + 1)) as u64;
        if slots > self.uniform_slots {
            self.uniform_slots = slots.next_power_of_two();
            self.uniforms = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass passes"),
                size: SLOT * self.uniform_slots,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let inv = [1.0 / half[0] as f32, 1.0 / half[1] as f32];
        let mut data = vec![0u8; (SLOT * slots) as usize];
        let mut slot = 0usize;
        let mut put = |bounds: [u32; 4], offset: f32| {
            let v: [f32; 8] = [
                bounds[0] as f32,
                bounds[1] as f32,
                bounds[2] as f32,
                bounds[3] as f32,
                inv[0],
                inv[1],
                offset,
                0.0,
            ];
            let at = slot * SLOT as usize;
            for (k, x) in v.iter().enumerate() {
                data[at + 4 * k..at + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
            }
            slot += 1;
            (slot - 1) as u32 * SLOT as u32
        };
        let steps = offsets.len() + 1;
        let mut slots_of: Vec<Vec<u32>> = Vec::with_capacity(self.regions.len());
        for r in &self.regions {
            let mut v = vec![put(r.half, 0.0)];
            for d in &offsets {
                v.push(put(r.half, *d));
            }
            slots_of.push(v);
        }
        queue.write_buffer(&self.uniforms, 0, &data);
        let t = self.targets.as_ref().unwrap();
        let group = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glass pass"),
                layout: &self.pass_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.linear),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.uniforms,
                            offset: 0,
                            size: wgpu::BufferSize::new(32),
                        }),
                    },
                ],
            })
        };
        let from_scene = group(&scene);
        let from = [group(&t.views[0]), group(&t.views[1])];
        // Step k (0: the downsample) writes target k % 2 and reads the other: one render pass per step, every region in
        // it under its own scissor and mirror bounds.
        for k in 0..steps {
            let dst = k % 2;
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.views[dst],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(if k == 0 { &self.down } else { &self.kawase });
            for (r, slots) in self.regions.iter().zip(&slots_of) {
                let b = r.half;
                pass.set_scissor_rect(b[0], b[1], b[2] - b[0], b[3] - b[1]);
                pass.set_bind_group(
                    0,
                    if k == 0 { &from_scene } else { &from[1 - dst] },
                    &[slots[k]],
                );
                pass.draw(0..3, 0..1);
            }
        }
        self.last = offsets.len() % 2;
        // The composite's globals at 0, the rects from 256 (a storage binding's offset alignment).
        let n = self.regions.len() as u64;
        if n > self.param_slots {
            self.param_slots = n.next_power_of_two();
            self.params = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glass rects"),
                size: 256 + 48 * self.param_slots,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::UNIFORM
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let mut p: Vec<f32> = vec![0.0; 64];
        p[..4].copy_from_slice(&[1.0 / half[0] as f32, 1.0 / half[1] as f32, SATURATE, 0.0]);
        for r in &self.regions {
            p.extend_from_slice(&r.px);
            p.extend_from_slice(&[
                r.half[0] as f32,
                r.half[1] as f32,
                r.half[2] as f32,
                r.half[3] as f32,
            ]);
            p.extend_from_slice(&[r.radius, r.opacity, 0.0, 0.0]);
        }
        let bytes: Vec<u8> = p.iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.params, 0, &bytes);
        self.comp_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass composite"),
            layout: &self.comp_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&t.views[self.last]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.linear),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 0,
                        size: wgpu::BufferSize::new(16),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.params,
                        offset: 256,
                        size: wgpu::BufferSize::new(48 * n),
                    }),
                },
            ],
        }));
    }

    /// `--glass-bench`: `batches` times, 20 blurs of this frame in one command buffer, submitted and waited for. Returns
    /// the medians per blur (CPU encoding ms, GPU ms = the wait less an empty submission's) and the regions.
    pub fn bench(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batches: usize,
    ) -> (f64, f64, usize) {
        const N: usize = 20;
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let mut empty = Vec::new();
        for _ in 0..batches {
            let t0 = Instant::now();
            queue.submit(Some(
                device.create_command_encoder(&Default::default()).finish(),
            ));
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            empty.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let empty = median(empty);
        let (mut cpu, mut gpu) = (Vec::new(), Vec::new());
        for _ in 0..batches {
            let t0 = Instant::now();
            let mut enc = device.create_command_encoder(&Default::default());
            for _ in 0..N {
                self.blur(device, queue, &mut enc);
            }
            let cb = enc.finish();
            let encoded = t0.elapsed().as_secs_f64() * 1000.0;
            let t1 = Instant::now();
            queue.submit(Some(cb));
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let waited = t1.elapsed().as_secs_f64() * 1000.0;
            cpu.push(encoded / N as f64);
            gpu.push((waited - empty).max(0.0) / N as f64);
        }
        (median(cpu), median(gpu), self.regions.len())
    }
}

impl egui_wgpu::CallbackTrait for Glass {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _enc: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(g) = res.get_mut::<GlassRes>() else {
            return Vec::new();
        };
        if g.scene.is_none() {
            return Vec::new();
        }
        let k = screen.pixels_per_point;
        let px = [
            self.rect.left() * k,
            self.rect.top() * k,
            self.rect.right() * k,
            self.rect.bottom() * k,
        ];
        let half_w = screen.size_in_pixels[0].div_ceil(2);
        let half_h = screen.size_in_pixels[1].div_ceil(2);
        let lo_x = ((px[0] / 2.0).floor().max(0.0) as u32).min(half_w);
        let lo_y = ((px[1] / 2.0).floor().max(0.0) as u32).min(half_h);
        let hi_x = ((px[2] / 2.0).ceil().max(0.0) as u32).min(half_w);
        let hi_y = ((px[3] / 2.0).ceil().max(0.0) as u32).min(half_h);
        if hi_x <= lo_x || hi_y <= lo_y {
            return Vec::new();
        }
        self.slot.store(g.regions.len() as u32, Ordering::Relaxed);
        g.regions.push(Region {
            px,
            radius: self.radius * k,
            opacity: self.opacity,
            half: [lo_x, lo_y, hi_x, hi_y],
        });
        Vec::new()
    }

    fn finish_prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        res: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(g) = res.get_mut::<GlassRes>() {
            if !g.done {
                g.done = true;
                g.blur(device, queue, enc);
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        res: &egui_wgpu::CallbackResources,
    ) {
        let slot = self.slot.load(Ordering::Relaxed);
        let Some(g) = res.get::<GlassRes>() else {
            return;
        };
        let Some(group) = &g.comp_group else { return };
        if slot == u32::MAX || slot as usize >= g.regions.len() {
            return;
        }
        pass.set_pipeline(&g.composite);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, slot..slot + 1);
    }
}

#[cfg(test)]
mod tests {
    /// The passes' variances add up to the Gaussian's at the half size (less the sampling's own), for the points scales
    /// the app meets.
    #[test]
    fn kawase_matches_the_gaussian() {
        for scale in [1.0f32, 1.25, 1.5, 2.0, 3.0] {
            let sigma = 18.0 * scale;
            let offsets = super::kawase_offsets(sigma);
            let var: f64 = offsets
                .iter()
                .map(|&d| {
                    let d = f64::from(d);
                    let n = d.floor();
                    let f = d - n;
                    n * n + f * (2.0 * n + 1.0)
                })
                .sum();
            let want = (f64::from(sigma) / 2.0).powi(2) - 1.0 / 16.0 - 1.0 / 6.0;
            assert!(
                (var - want).abs() < 0.06,
                "scale {scale}: {var} vs {want} ({offsets:?})"
            );
            assert!(offsets.len() <= 16);
            // Each step stays within the blur so far: no visible taps.
            let mut acc = 0.0f64;
            for &d in &offsets {
                assert!(
                    f64::from(d) <= acc.sqrt() + 1.0,
                    "scale {scale}: step {d} over sigma {}",
                    acc.sqrt()
                );
                let n = f64::from(d).floor();
                acc += n * n + (f64::from(d) - n) * (2.0 * n + 1.0);
            }
        }
    }
}
