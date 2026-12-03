//! The game's bloom chains (PyramidBloomRendererSO over Hidden/PostProcessing/Bloom) and the MainEffect composite:
//! [`FogChain`] blurs BloomPrePassRendererSO's light buffer into `_BloomPrePassTexture` (512² main view, 256² mirror);
//! [`ScreenChain`] is PyramidBloomMainEffectSO's screen bloom and the Hidden/MainEffect composite.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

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

/// PyramidBloomRendererSO.RenderBloom's level count and _SampleScale for the level-0 size.
fn pyramid(b0w: u32, b0h: u32, radius: f32) -> (usize, f32) {
    let num = (b0w.max(b0h) as f32).log2() + radius.min(10.0) - 10.0;
    ((num.floor() as i32).clamp(1, 16) as usize, 0.5 + (num - num.floor()))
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
    /// NoPostProcessMainEffectSO (the Bloom off): the scene copied to the output.
    no_post: wgpu::RenderPipeline,
    pub sampler: wgpu::Sampler,
    pub bloom_format: wgpu::TextureFormat,
    output_format: wgpu::TextureFormat,
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
}

struct PassPipelines([wgpu::RenderPipeline; 8]);

impl PassPipelines {
    fn new(device: &wgpu::Device, module: &wgpu::ShaderModule, pl: &wgpu::PipelineLayout, bloom_format: wgpu::TextureFormat, output_format: wgpu::TextureFormat) -> PassPipelines {
        let make = |entry: &str, format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(pl),
                vertex: wgpu::VertexState { module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState { module, entry_point: Some(entry), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
                multiview_mask: None,
                cache: None,
            })
        };
        let entries = [("fs_down4", bloom_format), ("fs_down13", bloom_format), ("fs_prefilter13", bloom_format), ("fs_up_tent", bloom_format), ("fs_up_box", bloom_format), ("fs_up_final", bloom_format), ("fs_composite", output_format), ("fs_no_post", output_format)];
        let mut made = par_map(&entries, |&(e, f)| make(e, f)).into_iter();
        PassPipelines(std::array::from_fn(|_| made.next().unwrap()))
    }
}

/// `f` over `items` in order, on worker threads natively (pipeline compiles); sequential on wasm, where the browser
/// compiles asynchronously instead.
#[cfg(target_arch = "wasm32")]
pub fn par_map<T, R>(items: &[T], f: impl Fn(&T) -> R) -> Vec<R> {
    items.iter().map(f).collect()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let out: Vec<std::sync::Mutex<Option<R>>> = items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(items.len()).max(1);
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
    out.into_iter().map(|m| m.into_inner().unwrap().unwrap()).collect()
}

impl PostPipelines {
    /// Creates the pipelines again (how the asynchronous startup compiles are taken over).
    pub fn recreate(&mut self, device: &wgpu::Device) {
        let PassPipelines([down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post]) = PassPipelines::new(device, &self.module, &self.pipeline_layout, self.bloom_format, self.output_format);
        (self.down4, self.down13, self.prefilter13, self.up_tent, self.up_box, self.up_final, self.composite, self.no_post) = (down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post);
    }

    pub fn new(device: &wgpu::Device, bloom_format: wgpu::TextureFormat, output_format: wgpu::TextureFormat) -> PostPipelines {
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                tex(1),
                tex(2),
                tex(3),
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                tex(5),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("post"), bind_group_layouts: &[Some(&layout)], ..Default::default() });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("post"), source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post.wgsl").into()) });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post bilinear clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let PassPipelines([down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post]) = PassPipelines::new(device, &module, &pl, bloom_format, output_format);
        PostPipelines { down4, down13, prefilter13, up_tent, up_box, up_final, composite, no_post, layout, sampler, bloom_format, output_format, module, pipeline_layout: pl }
    }
}

pub fn target(device: &wgpu::Device, label: &str, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// RGB111110Float bits -> f32 (6/6/5 mantissa bits, 5-bit exponent with bias 15).
pub fn decode_r11g11b10(v: u32) -> [f32; 3] {
    let f = |bits: u32, mbits: u32| -> f32 {
        let m = bits & ((1 << mbits) - 1);
        let e = bits >> mbits;
        if e == 0 {
            m as f32 / (1u32 << mbits) as f32 * 2f32.powi(-14)
        } else if e == 31 {
            f32::INFINITY
        } else {
            2f32.powi(e as i32 - 15) * (1.0 + m as f32 / (1u32 << mbits) as f32)
        }
    };
    [f(v & 0x7ff, 6), f((v >> 11) & 0x7ff, 6), f(v >> 22, 5)]
}

/// Reads back a bloom-format texture (debugging), rows top first.
pub fn read_bloom(device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView, format: wgpu::TextureFormat) -> (u32, u32, Vec<[f32; 3]>) {
    let tex = view.texture();
    let (w, h) = (tex.width(), tex.height());
    let bpp = if format == wgpu::TextureFormat::Rg11b10Ufloat { 4 } else { 8 };
    let row = (w * bpp).div_ceil(256) * 256;
    let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("bloom readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, tex.size());
    queue.submit(Some(enc.finish()));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = (y * row + x * bpp) as usize;
            if bpp == 4 {
                out.push(decode_r11g11b10(u32::from_le_bytes(data[at..at + 4].try_into().unwrap())));
            } else {
                let hf = |i: usize| half_to_f32(u16::from_le_bytes(data[at + i * 2..at + i * 2 + 2].try_into().unwrap()));
                out.push([hf(0), hf(1), hf(2)]);
            }
        }
    }
    (w, h, out)
}

fn half_to_f32(h: u16) -> f32 {
    let s = if h >> 15 == 1 { -1.0 } else { 1.0 };
    let e = ((h >> 10) & 0x1f) as i32;
    let m = (h & 0x3ff) as f32;
    s * if e == 0 { m / 1024.0 * 2f32.powi(-14) } else if e == 31 { f32::INFINITY } else { 2f32.powi(e - 15) * (1.0 + m / 1024.0) }
}

/// A fullscreen pass.
struct Step {
    kind: u8,
    group: wgpu::BindGroup,
    /// usize::MAX: the external output.
    target: usize,
}

/// Fullscreen steps into owned targets (or an external output).
struct Chain {
    targets: Vec<wgpu::TextureView>,
    steps: Vec<Step>,
    params: wgpu::Buffer,
}

const K_DOWN4: u8 = 0;
const K_DOWN13: u8 = 1;
const K_PREFILTER13: u8 = 2;
const K_UP_TENT: u8 = 3;
const K_UP_BOX: u8 = 4;
const K_UP_FINAL: u8 = 5;
const K_COMPOSITE: u8 = 6;
const K_NO_POST: u8 = 7;

impl Chain {
    fn run(&self, enc: &mut wgpu::CommandEncoder, pp: &PostPipelines, output: Option<&wgpu::TextureView>) {
        for s in &self.steps {
            let view = if s.target == usize::MAX { output.expect("output") } else { &self.targets[s.target] };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("post"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(match s.kind {
                K_DOWN4 => &pp.down4,
                K_DOWN13 => &pp.down13,
                K_PREFILTER13 => &pp.prefilter13,
                K_UP_TENT => &pp.up_tent,
                K_UP_BOX => &pp.up_box,
                K_UP_FINAL => &pp.up_final,
                K_NO_POST => &pp.no_post,
                _ => &pp.composite,
            });
            pass.set_bind_group(0, &s.group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

fn group(device: &wgpu::Device, pp: &PostPipelines, params: &wgpu::Buffer, slot: u64, a: &wgpu::TextureView, b: &wgpu::TextureView, c: &wgpu::TextureView, noise: &wgpu::TextureView) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post pass"),
        layout: &pp.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: params, offset: slot * STRIDE, size: wgpu::BufferSize::new(std::mem::size_of::<PassParams>() as u64) }) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(a) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(b) },
            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(c) },
            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&pp.sampler) },
            wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(noise) },
        ],
    })
}

fn write_params(device: &wgpu::Device, label: &str, params: &[PassParams]) -> wgpu::Buffer {
    let mut bytes = vec![0u8; params.len().max(1) * STRIDE as usize];
    for (i, p) in params.iter().enumerate() {
        bytes[i * STRIDE as usize..i * STRIDE as usize + std::mem::size_of::<PassParams>()].copy_from_slice(bytemuck::bytes_of(p));
    }
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: &bytes, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST })
}

/// The `n` pyramid levels' targets: per level a down target and (above level 0) an up target, interleaved.
fn pyramid_targets(device: &wgpu::Device, labels: [&str; 2], b0w: u32, b0h: u32, n: usize, format: wgpu::TextureFormat) -> (Vec<wgpu::TextureView>, Vec<usize>, Vec<usize>) {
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

/// The bloom pre-pass buffer and its blur into the published fog texture.
pub struct FogChain {
    /// RGB111110Float, cleared black.
    pub light: wgpu::TextureView,
    /// The AfterBlur passes draw onto it.
    pub published: wgpu::TextureView,
    pub size: u32,
    chain: Chain,
    /// The upsample passes' parameter slots (their `b`: auto exposure limit, legacy) and the values written.
    up_slots: Vec<u64>,
    exposure: (f32, bool),
}

impl FogChain {
    /// BloomFogSO.SetParams' autoExposureLimit / legacyAutoExposure (Chroma's FogAnimatorV2 changes them).
    pub fn set_auto_exposure(&mut self, queue: &wgpu::Queue, limit: f32, legacy: bool) {
        if self.exposure == (limit, legacy) {
            return;
        }
        self.exposure = (limit, legacy);
        let b = [limit, if legacy { 1.0 } else { 0.0 }, 0.0, 0.0];
        for &s in &self.up_slots {
            queue.write_buffer(&self.chain.params, s * STRIDE + std::mem::offset_of!(PassParams, b) as u64, bytemuck::bytes_of(&b));
        }
    }

    /// BloomPrePass{HD,LD}BloomTextureEffect; `box_up`: the LD effect's UpsampleBox for the intermediate upsamples.
    pub fn new(device: &wgpu::Device, pp: &PostPipelines, size: u32, box_up: bool, auto_exposure_limit: f32, legacy: bool, noise: &wgpu::TextureView) -> FogChain {
        let format = pp.bloom_format;
        let light = target(device, "bloom pre-pass light buffer", size, size, format);
        let published = target(device, "bloom pre-pass texture", size, size, format);
        // _radius, _intensity
        let (radius, intensity) = (10.0f32, 0.75f32);
        // downsampleOnFirstPass: level 0 is half the source
        let b0 = (size >> 1).max(1);
        let (n, sample_scale) = pyramid(b0, b0, radius);
        let (mut targets, down, up) = pyramid_targets(device, ["fog down", "fog up"], b0, b0, n, format);
        let published_idx = targets.len();
        targets.push(published.clone());
        let mut params = Vec::new();
        // kind, src (MAX: light), bloom, global, dst
        let mut plan: Vec<(u8, usize, usize, usize, usize)> = Vec::new();
        let mut sw = size;
        for i in 0..n {
            params.push(PassParams { texel: [1.0 / sw as f32, 1.0 / sw as f32, 0.0, 0.0], ..Default::default() });
            plan.push((K_DOWN4, if i == 0 { usize::MAX } else { down[i - 1] }, 0, 0, down[i]));
            sw = (b0 >> i).max(1);
        }
        let mut source = down[n - 1];
        let mut source_w = (b0 >> (n - 1)).max(1);
        if n >= 2 {
            for k in (0..n - 1).rev() {
                // non-uniform weights: _pyramidWeightsParam 1, _downBloomIntensityOffset 1, then
                // _finalUpsampleBrightness 0.25 / _firstUpsampleBrightness 1.2
                let mut csrc = ((intensity * (k as f32 + 1.0)) / (n as f32 - 1.0)).powf(1.0).min(1.0);
                let mut cdst = (1.0 + 1.0 - csrc).min(1.0);
                let bright = if k == 0 { 0.25 } else if k == n - 2 { 1.2 } else { 1.0 };
                csrc *= bright;
                cdst *= bright;
                let kind = if k == 0 { K_UP_FINAL } else if box_up { K_UP_BOX } else { K_UP_TENT };
                params.push(PassParams {
                    texel: [1.0 / source_w as f32, 1.0 / source_w as f32, 0.0, 0.0],
                    a: [sample_scale, csrc, cdst, 0.0],
                    b: [auto_exposure_limit, if legacy { 1.0 } else { 0.0 }, 0.0, 0.0],
                    ..Default::default()
                });
                let dst = if k == 0 { published_idx } else { up[k] };
                plan.push((kind, source, down[k], down[n - 1], dst));
                source = dst;
                source_w = if k == 0 { size } else { (b0 >> k).max(1) };
            }
        }
        let buf = write_params(device, "post params", &params);
        let mut steps = Vec::new();
        let mut up_slots = Vec::new();
        for (i, (kind, src, bloom, global, dst)) in plan.into_iter().enumerate() {
            let a = if src == usize::MAX { &light } else { &targets[src] };
            // the downsamples read one texture (the others bind a stand-in, never their own target)
            let (b, c) = if kind == K_DOWN4 { (noise, noise) } else { (&targets[bloom], &targets[global]) };
            let g = group(device, pp, &buf, i as u64, a, b, c, noise);
            if kind != K_DOWN4 {
                up_slots.push(i as u64);
            }
            steps.push(Step { kind, group: g, target: dst });
        }
        FogChain { light, published, size, chain: Chain { targets, steps, params: buf }, up_slots, exposure: (auto_exposure_limit, legacy) }
    }

    pub fn blur(&self, enc: &mut wgpu::CommandEncoder, pp: &PostPipelines) {
        self.chain.run(enc, pp, None);
    }
}

/// PyramidBloomMainEffectSO + Hidden/MainEffect for one frame size.
pub struct ScreenChain {
    pub width: u32,
    pub height: u32,
    chain: Chain,
    composite_slot: u64,
    no_post: Chain,
}

pub struct CompositeFrame {
    /// _GlobalRandomValue (the dither).
    pub random: f32,
}

impl ScreenChain {
    /// PyramidBloomMainEffect: _bloomRadius 5, _bloomTextureWidth 928, final pass plain tent.
    pub fn new(device: &wgpu::Device, pp: &PostPipelines, scene: &wgpu::TextureView, width: u32, height: u32, noise: &wgpu::TextureView, noise_size: u32) -> ScreenChain {
        let format = pp.bloom_format;
        let b0w = 928u32;
        let b0h = ((928.0 * height as f64) / width.max(1) as f64).floor().max(1.0) as u32;
        let (n, sample_scale) = pyramid(b0w, b0h, 5.0);
        let (mut targets, down, up) = pyramid_targets(device, ["bloom down", "bloom up"], b0w, b0h, n, format);
        // RenderBloom's dest, level-0 sized
        let published = targets.len();
        targets.push(target(device, "bloom texture", b0w, b0h, format));
        let mut params = Vec::new();
        let mut plan: Vec<(u8, usize, usize, usize)> = Vec::new();
        let (mut sw, mut sh) = (width, height);
        for i in 0..n {
            // _alphaWeights 4
            params.push(PassParams { texel: [1.0 / sw as f32, 1.0 / sh as f32, 0.0, 0.0], a: [0.0, 0.0, 0.0, 4.0], ..Default::default() });
            plan.push((if i == 0 { K_PREFILTER13 } else { K_DOWN13 }, if i == 0 { usize::MAX } else { down[i - 1] }, 0, down[i]));
            sw = (b0w >> i).max(1);
            sh = (b0h >> i).max(1);
        }
        let mut source = down[n - 1];
        let (mut source_w, mut source_h) = ((b0w >> (n - 1)).max(1), (b0h >> (n - 1)).max(1));
        if n >= 2 {
            for k in (0..n - 1).rev() {
                // uniform weights: _CombineSrc = _bloomIntensity, _CombineDst = 1
                params.push(PassParams { texel: [1.0 / source_w as f32, 1.0 / source_h as f32, 0.0, 0.0], a: [sample_scale, 1.0, 1.0, 0.0], ..Default::default() });
                let dst = if k == 0 { published } else { up[k] };
                plan.push((K_UP_TENT, source, down[k], dst));
                source = dst;
                source_w = if k == 0 { b0w } else { (b0w >> k).max(1) };
                source_h = if k == 0 { b0h } else { (b0h >> k).max(1) };
            }
        } else {
            plan.push((K_UP_TENT, down[0], down[0], published));
            params.push(PassParams { texel: [1.0 / b0w as f32, 1.0 / b0h as f32, 0.0, 0.0], a: [sample_scale, 0.0, 1.0, 0.0], ..Default::default() });
        }
        let composite_slot = params.len() as u64;
        params.push(Self::composite_params(width, height, noise_size, 0.0));
        let buf = write_params(device, "screen bloom params", &params);
        let mut steps = Vec::new();
        for (i, (kind, src, bloom, dst)) in plan.into_iter().enumerate() {
            let a = if src == usize::MAX { scene } else { &targets[src] };
            let b = if kind == K_UP_TENT { &targets[bloom] } else { noise };
            let g = group(device, pp, &buf, i as u64, a, b, noise, noise);
            steps.push(Step { kind, group: g, target: dst });
        }
        let g = group(device, pp, &buf, composite_slot, scene, &targets[published], &targets[published], noise);
        steps.push(Step { kind: K_COMPOSITE, group: g, target: usize::MAX });
        let no_post_group = group(device, pp, &buf, composite_slot, scene, noise, noise, noise);
        let no_post = Chain { targets: Vec::new(), steps: vec![Step { kind: K_NO_POST, group: no_post_group, target: usize::MAX }], params: buf.clone() };
        ScreenChain { width, height, chain: Chain { targets, steps, params: buf }, composite_slot, no_post }
    }

    /// NoPostProcessMainEffectSO's frame (the Bloom off); `keep_alpha`: the scene's alpha (a Vivify Blit chain reads
    /// `output`), else 1.
    pub fn run_no_post(&self, enc: &mut wgpu::CommandEncoder, queue: &wgpu::Queue, pp: &PostPipelines, output: &wgpu::TextureView, keep_alpha: bool) {
        let at = self.composite_slot * STRIDE + std::mem::offset_of!(PassParams, d) as u64 + 8;
        queue.write_buffer(&self.chain.params, at, bytemuck::bytes_of(&(keep_alpha as u32 as f32)));
        self.no_post.run(enc, pp, Some(output));
    }

    fn composite_params(width: u32, height: u32, noise_size: u32, random: f32) -> PassParams {
        PassParams {
            texel: [1.0 / width as f32, 1.0 / height as f32, 0.0, 0.0],
            a: [0.0; 4],
            // _bloomBlendFactor 0.3, _BaseColorBoost 1
            b: [0.0, 0.0, 0.3, 1.0],
            // _BaseColorBoostThreshold 0, _GlobalRandomValue, _GlobalBlueNoiseParams = camera px / noise size
            c: [0.0, random, width as f32 / noise_size as f32, height as f32 / noise_size as f32],
            d: [width as f32, height as f32, 0.0, 0.0],
        }
    }

    /// The screen bloom and the composite; `keep_alpha`: the scene's alpha (Hidden/MainEffect's own: a Vivify Blit
    /// chain reads `output`), else 1.
    pub fn run(&self, enc: &mut wgpu::CommandEncoder, queue: &wgpu::Queue, pp: &PostPipelines, output: &wgpu::TextureView, frame: &CompositeFrame, noise_size: u32, keep_alpha: bool) {
        let mut p = Self::composite_params(self.width, self.height, noise_size, frame.random);
        p.d[2] = keep_alpha as u32 as f32;
        queue.write_buffer(&self.chain.params, self.composite_slot * STRIDE, bytemuck::bytes_of(&p));
        self.chain.run(enc, pp, Some(output));
    }
}

/// The BloomPrePassLine _MainTex (32² linear, 6 mips, trilinear, clamp): level 0 alpha = MASK_X[x]·maskY(y)/255
/// (within ±1 of the asset's dithered texels); mips are Unity border mip maps (box average, outer ring 0). Row 0 = v 0
/// = the FillMeshData from-point.
pub fn line_mask(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    const MASK_X: [u32; 32] = [0, 0, 11, 27, 44, 65, 87, 109, 134, 156, 180, 201, 219, 236, 250, 255, 255, 255, 250, 236, 220, 201, 180, 157, 134, 110, 87, 64, 44, 27, 11, 0];
    let mask_y = |y: usize| match y {
        0 | 31 => 0u32,
        1 => 186,
        30 => 134,
        _ => 255,
    };
    let mut alpha0 = [0u32; 32 * 32];
    for y in 0..32 {
        for x in 0..32 {
            alpha0[y * 32 + x] = ((MASK_X[x] * mask_y(y)) as f64 / 255.0).round() as u32;
        }
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("BloomPrePassLine"),
        size: wgpu::Extent3d { width: 32, height: 32, depth_or_array_layers: 1 },
        mip_level_count: 6,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut size = 32usize;
    let mut k = 1usize;
    for mip in 0..6 {
        let mut data = vec![0u8; size * size * 4];
        for y in 0..size {
            for x in 0..size {
                let a = if k == 1 {
                    alpha0[y * 32 + x]
                } else if x > 0 && y > 0 && x < size - 1 && y < size - 1 {
                    let mut s = 0;
                    for yy in y * k..(y + 1) * k {
                        for xx in x * k..(x + 1) * k {
                            s += alpha0[yy * 32 + xx];
                        }
                    }
                    (s as f64 / (k * k) as f64).round() as u32
                } else {
                    0
                };
                let i = (y * size + x) * 4;
                data[i] = 255;
                data[i + 1] = 255;
                data[i + 2] = 255;
                data[i + 3] = a as u8;
            }
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: mip, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            &data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size as u32 * 4), rows_per_image: Some(size as u32) },
            wgpu::Extent3d { width: size as u32, height: size as u32, depth_or_array_layers: 1 },
        );
        size >>= 1;
        k <<= 1;
    }
    tex.create_view(&Default::default())
}

/// _GlobalBlueNoiseTex (128² R8 linear, point, repeat).
pub fn blue_noise(device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::TextureView, u32) {
    let data = include_bytes!("shaders/blue_noise.r8");
    let tex = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("BlueNoise"),
            size: wgpu::Extent3d { width: 128, height: 128, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        data,
    );
    (tex.create_view(&Default::default()), 128)
}

/// BloomPrePassBackgroundColorsGradient.EvaluateColor into its 128x1 sRGB texture (linear: false: the sampler decodes).
pub fn gradient_texture(device: &wgpu::Device, queue: &wgpu::Queue, elements: &[([f32; 4], f32, f32)]) -> wgpu::TextureView {
    const W: usize = 128;
    let eval = |t: f32| -> [f32; 3] {
        if elements.is_empty() {
            return [0.0; 3];
        }
        for n in (0..elements.len().saturating_sub(1)).rev() {
            let (a, start, exp) = elements[n];
            if t >= start {
                let (b, start2, _) = elements[n + 1];
                let span = start2 - start;
                let f = if span > 0.0 { ((t - start) / span).powf(exp) } else { 0.0 };
                return [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
            }
        }
        let l = elements[elements.len() - 1].0;
        [l[0], l[1], l[2]]
    };
    let mut data = vec![0u8; W * 4];
    for i in 0..W {
        let c = eval(i as f32 / (W - 1) as f32);
        for k in 0..3 {
            data[i * 4 + k] = (c[k] * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        data[i * 4 + 3] = 255;
    }
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("sky gradient"),
                size: wgpu::Extent3d { width: W as u32, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
        )
        .create_view(&Default::default())
}
