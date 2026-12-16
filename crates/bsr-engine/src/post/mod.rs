//! PyramidBloomRendererSO over Hidden/PostProcessing/Bloom: [`FogChain`] blurs
//! BloomPrePassRendererSO's light buffer into `_BloomPrePassTexture`; [`ScreenChain`] is
//! PyramidBloomMainEffectSO's screen bloom and the Hidden/MainEffect composite.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

mod bloom_readback;
mod fog;
mod screen;
#[cfg(test)]
mod tests;
mod textures;

pub use bloom_readback::{decode_r11g11b10, read_bloom};
pub use fog::FogChain;
pub use screen::{CompositeFrame, ScreenChain};
pub use textures::{blue_noise, gradient_texture, line_mask};

/// post.wgsl `Pass`, at a 256-byte stride.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
struct PassParams {
    texel: [f32; 4],
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
    d: [f32; 4],
}

const STRIDE: u64 = 256;

/// PyramidBloomRendererSO.RenderBloom's level count and _SampleScale.
fn pyramid(b0w: u32, b0h: u32, radius: f32) -> (usize, f32) {
    let num = (b0w.max(b0h) as f32).log2() + radius.min(10.0) - 10.0;
    (
        (num.floor() as i32).clamp(1, 16) as usize,
        0.5 + (num - num.floor()),
    )
}

pub struct PostPipelines {
    pub layout: wgpu::BindGroupLayout,
    down4: wgpu::RenderPipeline,
    down13: wgpu::RenderPipeline,
    prefilter13: wgpu::RenderPipeline,
    up_tent: wgpu::RenderPipeline,
    up_box: wgpu::RenderPipeline,
    up_final: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    /// NoPostProcessMainEffectSO (the Bloom off)
    no_post: wgpu::RenderPipeline,
    pub sampler: wgpu::Sampler,
    pub bloom_format: wgpu::TextureFormat,
    output_format: wgpu::TextureFormat,
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    compute: ComputePipelines,
}

struct ComputePipelines {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    down4: wgpu::ComputePipeline,
    up_tent: wgpu::ComputePipeline,
    up_box: wgpu::ComputePipeline,
}

impl ComputePipelines {
    fn new(device: &wgpu::Device, module: &wgpu::ShaderModule) -> ComputePipelines {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post levels"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, tex),
                entry(2, tex),
                entry(3, tex),
                entry(
                    4,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(
                    6,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: LEVEL_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post levels"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let [down4, up_tent, up_box] = Self::pipelines(device, module, &pipeline_layout);
        ComputePipelines {
            layout,
            pipeline_layout,
            down4,
            up_tent,
            up_box,
        }
    }

    fn pipelines(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
    ) -> [wgpu::ComputePipeline; 3] {
        ["cs_down4", "cs_up_tent", "cs_up_box"].map(|entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(layout),
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        })
    }
}

/// The compute levels' format: rz11's values (RGB111110Float's) are all f16 values.
const LEVEL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

struct PassPipelines([wgpu::RenderPipeline; 8]);

impl PassPipelines {
    fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        pl: &wgpu::PipelineLayout,
        bloom_format: wgpu::TextureFormat,
        output_format: wgpu::TextureFormat,
    ) -> PassPipelines {
        let make = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(pl),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let entries = [
            ("fs_down4", bloom_format),
            ("fs_down13", bloom_format),
            ("fs_prefilter13", bloom_format),
            ("fs_up_tent", bloom_format),
            ("fs_up_box", bloom_format),
            ("fs_up_final", bloom_format),
            ("fs_composite", output_format),
            ("fs_no_post", output_format),
        ];
        let mut made = par_map(&entries, |&(e, f)| make(e, f)).into_iter();
        PassPipelines(std::array::from_fn(|_| made.next().unwrap()))
    }
}

/// Sequential on wasm, where the browser compiles asynchronously instead.
#[cfg(target_arch = "wasm32")]
pub fn par_map<T, R>(items: &[T], f: impl Fn(&T) -> R) -> Vec<R> {
    items.iter().map(f).collect()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<R>>> =
        items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let n = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(items.len())
        .max(1);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = f(&items[i]);
                *out[i].lock().unwrap() = Some(r);
            });
        }
    });
    out.into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

impl PostPipelines {
    pub fn recreate(&mut self, device: &wgpu::Device) {
        let PassPipelines(
            [down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post],
        ) = PassPipelines::new(
            device,
            &self.module,
            &self.pipeline_layout,
            self.bloom_format,
            self.output_format,
        );
        (
            self.down4,
            self.down13,
            self.prefilter13,
            self.up_tent,
            self.up_box,
            self.up_final,
            self.composite,
            self.no_post,
        ) = (
            down4,
            down13,
            prefilter13,
            up_tent,
            up_box,
            up_final,
            composite,
            no_post,
        );
        let compute = &mut self.compute;
        [compute.down4, compute.up_tent, compute.up_box] =
            ComputePipelines::pipelines(device, &self.module, &compute.pipeline_layout);
    }

    pub fn new(
        device: &wgpu::Device,
        bloom_format: wgpu::TextureFormat,
        output_format: wgpu::TextureFormat,
    ) -> PostPipelines {
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex(1),
                tex(2),
                tex(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex(5),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/post.wgsl").into()),
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post bilinear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let PassPipelines(
            [down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post],
        ) = PassPipelines::new(device, &module, &pl, bloom_format, output_format);
        let compute = ComputePipelines::new(device, &module);
        PostPipelines {
            down4,
            down13,
            prefilter13,
            up_tent,
            up_box,
            up_final,
            composite,
            no_post,
            layout,
            sampler,
            bloom_format,
            output_format,
            module,
            pipeline_layout: pl,
            compute,
        }
    }
}

pub fn target(
    device: &wgpu::Device,
    label: &str,
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// A level written by a compute dispatch.
fn level_target(device: &wgpu::Device, label: &str, w: u32, h: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w.max(1),
                height: h.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LEVEL_FORMAT,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

struct Step {
    kind: u8,
    group: wgpu::BindGroup,
    /// usize::MAX: the external output.
    target: usize,
    compute: bool,
}

struct Chain {
    targets: Vec<wgpu::TextureView>,
    steps: Vec<Step>,
    params: wgpu::Buffer,
}

const PASS_DOWN4: u8 = 0;
const PASS_DOWN13: u8 = 1;
const PASS_PREFILTER13: u8 = 2;
const PASS_UP_TENT: u8 = 3;
const PASS_UP_BOX: u8 = 4;
const PASS_UP_FINAL: u8 = 5;
const PASS_COMPOSITE: u8 = 6;
const PASS_NO_POST: u8 = 7;

impl Chain {
    fn run(
        &self,
        enc: &mut wgpu::CommandEncoder,
        pp: &PostPipelines,
        output: Option<&wgpu::TextureView>,
    ) {
        let mut steps = self.steps.iter().peekable();
        while let Some(s) = steps.next() {
            if s.compute {
                let compute = &pp.compute;
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("post levels"),
                    timestamp_writes: None,
                });
                let mut s = s;
                loop {
                    pass.set_pipeline(match s.kind {
                        PASS_DOWN4 => &compute.down4,
                        PASS_UP_BOX => &compute.up_box,
                        _ => &compute.up_tent,
                    });
                    pass.set_bind_group(0, &s.group, &[]);
                    let t = self.targets[s.target].texture();
                    pass.dispatch_workgroups(t.width().div_ceil(8), t.height().div_ceil(8), 1);
                    match steps.next_if(|n| n.compute) {
                        Some(n) => s = n,
                        None => break,
                    }
                }
                continue;
            }
            let view = if s.target == usize::MAX {
                output.expect("output")
            } else {
                &self.targets[s.target]
            };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(match s.kind {
                PASS_DOWN4 => &pp.down4,
                PASS_DOWN13 => &pp.down13,
                PASS_PREFILTER13 => &pp.prefilter13,
                PASS_UP_TENT => &pp.up_tent,
                PASS_UP_BOX => &pp.up_box,
                PASS_UP_FINAL => &pp.up_final,
                PASS_NO_POST => &pp.no_post,
                _ => &pp.composite,
            });
            pass.set_bind_group(0, &s.group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn group(
    device: &wgpu::Device,
    pp: &PostPipelines,
    params: &wgpu::Buffer,
    slot: u64,
    sources: [&wgpu::TextureView; 3],
    noise: &wgpu::TextureView,
) -> wgpu::BindGroup {
    group_of(device, pp, &pp.layout, params, slot, sources, (5, noise))
}

/// A compute step's group: `level` is its storage target.
fn level_group(
    device: &wgpu::Device,
    pp: &PostPipelines,
    params: &wgpu::Buffer,
    slot: u64,
    sources: [&wgpu::TextureView; 3],
    level: &wgpu::TextureView,
) -> wgpu::BindGroup {
    group_of(
        device,
        pp,
        &pp.compute.layout,
        params,
        slot,
        sources,
        (6, level),
    )
}

fn group_of(
    device: &wgpu::Device,
    pp: &PostPipelines,
    layout: &wgpu::BindGroupLayout,
    params: &wgpu::Buffer,
    slot: u64,
    [a, b, c]: [&wgpu::TextureView; 3],
    last: (u32, &wgpu::TextureView),
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post pass"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: params,
                    offset: slot * STRIDE,
                    size: wgpu::BufferSize::new(std::mem::size_of::<PassParams>() as u64),
                }),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(a),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(b),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(c),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&pp.sampler),
            },
            wgpu::BindGroupEntry {
                binding: last.0,
                resource: wgpu::BindingResource::TextureView(last.1),
            },
        ],
    })
}

fn write_params(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    params: &[PassParams],
) -> wgpu::Buffer {
    let mut bytes = vec![0u8; params.len().max(1) * STRIDE as usize];
    for (i, p) in params.iter().enumerate() {
        bytes[i * STRIDE as usize..i * STRIDE as usize + std::mem::size_of::<PassParams>()]
            .copy_from_slice(bytemuck::bytes_of(p));
    }
    crate::gpu::create_buffer_init(
        device,
        queue,
        &wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        },
    )
}

/// Per level a down target and (above level 0) an up target, interleaved.
struct PyramidTargets {
    targets: Vec<wgpu::TextureView>,
    /// Per target: a `level_target`, written by a compute dispatch.
    compute: Vec<bool>,
    down: Vec<usize>,
    up: Vec<usize>,
}

/// Levels no larger than `compute_max` are `level_target`s.
fn pyramid_targets(
    device: &wgpu::Device,
    labels: [&str; 2],
    b0w: u32,
    b0h: u32,
    n: usize,
    format: wgpu::TextureFormat,
    compute_max: u32,
) -> PyramidTargets {
    let mut pyramid = PyramidTargets {
        targets: Vec::new(),
        compute: Vec::new(),
        down: Vec::new(),
        up: Vec::new(),
    };
    for i in 0..n {
        let (w, h) = ((b0w >> i).max(1), (b0h >> i).max(1));
        let compute = w.max(h) <= compute_max;
        let make = |label| {
            if compute {
                level_target(device, label, w, h)
            } else {
                target(device, label, w, h, format)
            }
        };
        pyramid.down.push(pyramid.targets.len());
        pyramid.targets.push(make(labels[0]));
        pyramid.compute.push(compute);
        pyramid.up.push(if i > 0 {
            pyramid.targets.push(make(labels[1]));
            pyramid.compute.push(compute);
            pyramid.targets.len() - 1
        } else {
            usize::MAX
        });
    }
    pyramid
}
