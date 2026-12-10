//! PyramidBloomRendererSO over Hidden/PostProcessing/Bloom: [`FogChain`] blurs
//! BloomPrePassRendererSO's light buffer into `_BloomPrePassTexture`; [`ScreenChain`] is
//! PyramidBloomMainEffectSO's screen bloom and the Hidden/MainEffect composite.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

mod fog;
mod readback;
mod screen;
mod textures;

pub use fog::FogChain;
pub use readback::{decode_r11g11b10, read_bloom};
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
}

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

struct Step {
    kind: u8,
    group: wgpu::BindGroup,
    /// usize::MAX: the external output.
    target: usize,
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
        for s in &self.steps {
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
    a: &wgpu::TextureView,
    b: &wgpu::TextureView,
    c: &wgpu::TextureView,
    noise: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post pass"),
        layout: &pp.layout,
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
                binding: 5,
                resource: wgpu::BindingResource::TextureView(noise),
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
fn pyramid_targets(
    device: &wgpu::Device,
    labels: [&str; 2],
    b0w: u32,
    b0h: u32,
    n: usize,
    format: wgpu::TextureFormat,
) -> (Vec<wgpu::TextureView>, Vec<usize>, Vec<usize>) {
    let mut targets = Vec::new();
    let mut down = Vec::new();
    let mut up = Vec::new();
    for i in 0..n {
        let (w, h) = ((b0w >> i).max(1), (b0h >> i).max(1));
        down.push(targets.len());
        targets.push(target(device, labels[0], w, h, format));
        up.push(if i > 0 {
            targets.push(target(device, labels[1], w, h, format));
            targets.len() - 1
        } else {
            usize::MAX
        });
    }
    (targets, down, up)
}
