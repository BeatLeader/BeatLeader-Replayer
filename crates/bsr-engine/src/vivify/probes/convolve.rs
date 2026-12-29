use super::*;

/// Unity's Hidden/CubeBlur + CubeCopy; directions from CubemapGPUConvolution's face corner table
pub(super) const CONVOLVE_WGSL: &str = "
struct Conv { face: u32, size: f32, level: f32, texel: f32, scale: f32, p0: f32, p1: f32, p2: f32 }
@group(0) @binding(0) var<uniform> conv: Conv;
@group(0) @binding(1) var src: texture_cube<f32>;
@group(0) @binding(2) var smp: sampler;
var<private> corners: array<vec3<f32>, 18> = array<vec3<f32>, 18>(
    vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(1.0, 1.0, -1.0), vec3<f32>(1.0, -1.0, 1.0),
    vec3<f32>(-1.0, 1.0, -1.0), vec3<f32>(-1.0, 1.0, 1.0), vec3<f32>(-1.0, -1.0, -1.0),
    vec3<f32>(-1.0, 1.0, -1.0), vec3<f32>(1.0, 1.0, -1.0), vec3<f32>(-1.0, 1.0, 1.0),
    vec3<f32>(-1.0, -1.0, 1.0), vec3<f32>(1.0, -1.0, 1.0), vec3<f32>(-1.0, -1.0, -1.0),
    vec3<f32>(-1.0, 1.0, 1.0), vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(-1.0, -1.0, 1.0),
    vec3<f32>(1.0, 1.0, -1.0), vec3<f32>(-1.0, 1.0, -1.0), vec3<f32>(1.0, -1.0, -1.0),
);
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
fn face_dir(p: vec2<f32>) -> vec3<f32> {
    let uv = p / conv.size;
    let c0 = corners[conv.face * 3u];
    return c0 + (corners[conv.face * 3u + 1u] - c0) * uv.x + (corners[conv.face * 3u + 2u] - c0) * uv.y;
}
// off the face: clamped, then pushed along the face normal by the overshoot (onto the next face)
fn tap(q: vec3<f32>, n: vec3<f32>) -> vec4<f32> {
    let c = clamp(q, vec3<f32>(-1.0), vec3<f32>(1.0));
    let o = abs(q - c);
    let d = c - max(max(o.x, o.y), o.z) * n;
    return max(textureSampleLevel(src, smp, d, conv.level), vec4<f32>(0.0));
}
// 6 x 6 taps 0.5 / 1.5 / 2.5 texels off the centre, weights exp(-(k x scale x cos^3)^2), k 1 / 3 / 5
@fragment fn blur(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let v = face_dir(p.xy);
    let n = select(vec3<f32>(0.0), v, abs(v) == vec3<f32>(1.0));
    let t = (vec3<f32>(1.0) - abs(n)) * v;
    let c = 1.0 / sqrt(dot(t, t) + 1.0);
    let k = vec3<f32>(1.0, 3.0, 5.0) * (c * (c * c) * conv.scale);
    let g = exp(-(k * k));
    let a = n.zxy * conv.texel;
    let b = n.yzx * conv.texel;
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var i = 0; i < 6; i++) {
        for (var j = 0; j < 6; j++) {
            let w = g[abs(i * 2 - 5) / 2] * g[abs(j * 2 - 5) / 2];
            sum += w * tap(v + (f32(i) - 2.5) * a + (f32(j) - 2.5) * b, n);
            total += w;
        }
    }
    return sum / total;
}
@fragment fn copy(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return textureSampleLevel(src, smp, face_dir(p.xy), conv.level);
}
";

const STEP_BYTES: u64 = 32;

/// CubemapGPUConvolution samples its temp with point filtering while it blurs, trilinear at the end
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Source {
    Probe,
    TempPoint,
    TempTrilinear,
}

const PROBE: usize = 0;
const TEMP: usize = 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ConvStep {
    Draw {
        blur: bool,
        target: usize,
        mip: u32,
        face: u32,
        source: Source,
        level: f32,
        texel: f32,
    },
    /// CubeCopy at the source's own level samples that level's texel centres: a plain copy
    Copy { from: usize, mip: u32 },
}

/// CubemapGPUConvolution's remap: (mip / 6)^1.9 x 2 x size, a power-of-two search from 2^8
pub(super) fn remap_level(size: u32, at: f32, mip_size: u32) -> f32 {
    if mip_size <= 1 {
        return 7.0;
    }
    let v = (f64::from(at.powf(1.9)) * (2.0 * f64::from(size))) as f32;
    let (mut k, mut lo) = (7i32, 256.0f32);
    if lo > v {
        let mut c = 0x80u32;
        loop {
            c = c.rotate_right(1);
            k -= 1;
            lo = c.rotate_left(1) as i32 as f32;
            if lo <= v {
                break;
            }
        }
    }
    let hi = (1u32 << ((k + 2) as u32 & 31)) as i32 as f32;
    k as f32 + (v - lo) / (hi - lo)
}

/// ReflectionProbeJob: each mip blurs the one above (odd mips in the temp), then takes the chain's remap level
pub(super) fn convolution_steps(size: u32) -> Vec<ConvStep> {
    let mut steps = Vec::new();
    let blur = |steps: &mut Vec<ConvStep>, mip: u32, texel: f32| {
        let (target, source) = if mip & 1 == 1 {
            (TEMP, Source::Probe)
        } else {
            (PROBE, Source::TempPoint)
        };
        for face in 0..6 {
            steps.push(ConvStep::Draw {
                blur: true,
                target,
                mip,
                face,
                source,
                level: mip as f32 - 1.0,
                texel,
            });
        }
    };
    let half = size >> 1;
    if half == 0 {
        return steps;
    }
    blur(&mut steps, 1, 1.0 / half as f32);
    steps.push(ConvStep::Copy { from: TEMP, mip: 1 });
    let (mut texel, mut s, mut mip) = (1.0 / half as f32, half, 1u32);
    while s > 0 {
        if mip >= 2 {
            blur(&mut steps, mip, texel);
        }
        mip += 1;
        texel *= 2.0;
        s >>= 1;
    }
    let mips = mip;
    for m in 0..mips {
        if m < 2 || m & 1 == 0 {
            steps.push(ConvStep::Copy {
                from: PROBE,
                mip: m,
            });
        }
    }
    let sixth = f32::from_bits(0x3e2a_aaab);
    let (mut at, mut s) = (sixth, half);
    for m in 1..mips {
        let level = remap_level(size, at, s);
        for face in 0..6 {
            steps.push(ConvStep::Draw {
                blur: false,
                target: PROBE,
                mip: m,
                face,
                source: Source::TempTrilinear,
                level,
                texel: 0.0,
            });
        }
        at += sixth;
        s >>= 1;
    }
    steps
}

pub(in crate::vivify) struct Convolution {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    pipelines: HashMap<(wgpu::TextureFormat, bool), wgpu::RenderPipeline>,
    point: wgpu::Sampler,
    /// Unity's probe render textures with mips: trilinear, clamped
    pub(super) trilinear: wgpu::Sampler,
}

impl Convolution {
    pub(super) fn new(device: &wgpu::Device) -> Convolution {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify probe convolution"),
            source: wgpu::ShaderSource::Wgsl(CONVOLVE_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vivify probe convolution"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(STEP_BYTES),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify probe convolution"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let point = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify probe point"),
            ..Default::default()
        });
        let trilinear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vivify probe trilinear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Convolution {
            layout,
            pipeline_layout,
            module,
            pipelines: HashMap::new(),
            point,
            trilinear,
        }
    }

    pub(super) fn ensure_pipelines(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        for blur in [true, false] {
            if self.pipelines.contains_key(&(format, blur)) {
                continue;
            }
            let p = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vivify probe convolution"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.module,
                    entry_point: Some(if blur { "blur" } else { "copy" }),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            self.pipelines.insert((format, blur), p);
        }
    }
}

pub(in crate::vivify) struct ProbeChain {
    temp: wgpu::Texture,
    targets: [Vec<wgpu::TextureView>; 2],
    groups: [wgpu::BindGroup; 3],
    steps: Vec<ConvStep>,
    stride: u32,
}

/// Unity's realtime probe and its temp have the full mip chain
pub(super) fn probe_mips(size: u32) -> u32 {
    32 - size.leading_zeros()
}

fn face_targets(tex: &wgpu::Texture, mips: u32) -> Vec<wgpu::TextureView> {
    (0..mips)
        .flat_map(|m| {
            (0..6).map(move |f| {
                tex.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_mip_level: m,
                    mip_level_count: Some(1),
                    base_array_layer: f,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
        })
        .collect()
}

pub(super) fn build_chain(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    conv: &Convolution,
    (tex, cube): (&wgpu::Texture, &wgpu::TextureView),
    size: u32,
    format: wgpu::TextureFormat,
) -> ProbeChain {
    let mips = probe_mips(size);
    let temp = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vivify reflection probe temp"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let temp_cube = temp.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });
    let steps = convolution_steps(size);
    let align = device.limits().min_uniform_buffer_offset_alignment.max(1) as u64;
    let stride = STEP_BYTES.next_multiple_of(align);
    let mut data = vec![0u8; (stride * steps.len().max(1) as u64) as usize];
    for (i, s) in steps.iter().enumerate() {
        if let ConvStep::Draw {
            mip,
            face,
            level,
            texel,
            ..
        } = *s
        {
            let at = i * stride as usize;
            let vals: [u32; 8] = [
                face,
                ((size >> mip).max(1) as f32).to_bits(),
                level.to_bits(),
                texel.to_bits(),
                1.0f32.to_bits(),
                0,
                0,
                0,
            ];
            data[at..at + 32].copy_from_slice(bytemuck::cast_slice(&vals));
        }
    }
    let params = crate::gpu::create_buffer_init(
        device,
        queue,
        &wgpu::util::BufferInitDescriptor {
            label: Some("vivify probe convolution"),
            contents: &data,
            usage: wgpu::BufferUsages::UNIFORM,
        },
    );
    let group = |view: &wgpu::TextureView, sampler: &wgpu::Sampler| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vivify probe convolution"),
            layout: &conv.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &params,
                        offset: 0,
                        size: wgpu::BufferSize::new(STEP_BYTES),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    };
    let groups = [
        group(cube, &conv.trilinear),
        group(&temp_cube, &conv.point),
        group(&temp_cube, &conv.trilinear),
    ];
    let targets = [face_targets(tex, mips), face_targets(&temp, mips)];
    ProbeChain {
        temp,
        targets,
        groups,
        steps,
        stride: stride as u32,
    }
}

pub(super) fn encode_chain(
    enc: &mut wgpu::CommandEncoder,
    conv: &Convolution,
    chain: &ProbeChain,
    tex: &wgpu::Texture,
    size: u32,
    format: wgpu::TextureFormat,
) {
    for (i, s) in chain.steps.iter().enumerate() {
        match *s {
            ConvStep::Draw {
                blur,
                target,
                mip,
                face,
                source,
                ..
            } => {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vivify probe convolution"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &chain.targets[target][(mip * 6 + face) as usize],
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&conv.pipelines[&(format, blur)]);
                pass.set_bind_group(
                    0,
                    &chain.groups[source as usize],
                    &[i as u32 * chain.stride],
                );
                pass.draw(0..3, 0..1);
            }
            ConvStep::Copy { from, mip } => {
                let (src, dst) = if from == PROBE {
                    (tex, &chain.temp)
                } else {
                    (&chain.temp, tex)
                };
                let s = (size >> mip).max(1);
                enc.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: src,
                        mip_level: mip,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: dst,
                        mip_level: mip,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: s,
                        height: s,
                        depth_or_array_layers: 6,
                    },
                );
            }
        }
    }
}

impl VivifyRenderer {
    pub(super) fn convolve_probe(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        k: usize,
    ) {
        let (Some(conv), g) = (&self.probe_conv, &mut self.probes[k]) else {
            return;
        };
        let Some((tex, cube)) = &g.cube else {
            return;
        };
        let (size, format) = (g.size, g.format);
        let chain = g
            .chain
            .get_or_insert_with(|| build_chain(device, queue, conv, (tex, cube), size, format));
        encode_chain(enc, conv, chain, tex, size, format);
    }
}
