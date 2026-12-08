use super::*;

/// The mod's intended glow; Theater 0.3.0 on 1.44.1 shows none (cause not established).
pub(super) const GLOW: bool = true;

/// CustomBloomPrePass.BLOOM_BOOST_BASE_FACTOR and GetBloomBoost's attenuation threshold.
pub(super) const GLOW_BASE: f64 = 0.045;

pub(super) const GLOW_THRESHOLD: f32 = 0.3;

/// KawaseBlurRendererSO.GetBlurKernel.
pub(super) const KERNEL127: [i32; 10] = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10];

pub(super) const KERNEL35: [i32; 5] = [0, 1, 2, 2, 3];

pub(super) const GLOW_SECOND_ALPHA: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct GlowView {
    pub view_proj: Mat4,
    pub eye: Vec3,
    pub forward: Vec3,
    pub fov_y: f32,
    pub size: u32,
    pub format: wgpu::TextureFormat,
}

/// CustomBloomPrePass.GetBloomBoost.
pub fn glow_boost(
    size: (f32, f32),
    center: Vec3,
    eye: Vec3,
    forward: Vec3,
    fov_y: f32,
    intensity: f32,
) -> f32 {
    let to = center - eye;
    let area = (size.0 * size.1) as f64;
    let mut boost = (GLOW_BASE / (area.sqrt() / to.length() as f64).sqrt()) as f32;
    boost *= (intensity as f64).sqrt() as f32;
    // Vector3.Angle: 0 for a zero vector
    let den = (to.length_squared() as f64 * forward.length_squared() as f64).sqrt();
    let angle = if den < 1e-15 {
        0.0
    } else {
        ((to.dot(forward) as f64 / den)
            .clamp(-1.0, 1.0)
            .acos()
            .to_degrees()) as f32
    };
    let attenuation = (angle / (fov_y / 2.0)).max(GLOW_THRESHOLD);
    boost /= attenuation + (1.0 - GLOW_THRESHOLD);
    boost * fov_y / 100.0
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct KawaseParams {
    pub(super) texel: [f32; 4],
    pub(super) p: [f32; 4],
}

pub(super) const PASS_KAWASE: u8 = 0;

pub(super) const PASS_KAWASE_GAMMA: u8 = 1;

pub(super) const PASS_KAWASE_GAMMA_ADD: u8 = 2;

pub(super) const PASS_BLIT_ADD: u8 = 3;

pub(super) const GLOW_SOURCE: usize = 0;

pub(super) const GLOW_PING: usize = 1;

pub(super) const GLOW_PONG: usize = 2;

pub(super) const GLOW_FIRST_BLUR: usize = 3;

pub(super) const GLOW_RESULT: usize = 4;

pub(super) fn blur_chain(
    plan: &mut Vec<(u8, usize, usize, f32, u8)>,
    mut from: usize,
    kernel: &[i32],
    target: usize,
    last_kind: u8,
    boost: u8,
) {
    for (i, &k) in kernel.iter().enumerate() {
        let last = i + 1 == kernel.len();
        let to = if last {
            target
        } else if from == GLOW_PING {
            GLOW_PONG
        } else {
            GLOW_PING
        };
        plan.push((
            if last { last_kind } else { PASS_KAWASE },
            from,
            to,
            k as f32 + 0.5,
            boost,
        ));
        from = to;
    }
}

/// CustomBloomPrePass.DoubleBlur as KawaseBlurRendererSO.Blur runs it, then the BlitAdd onto the
/// published texture (`usize::MAX`): per pass (kind, source, target, kernel offset, boost: 0 none /
/// 1 boost0 / 2 boost1).
pub(super) fn glow_plan() -> Vec<(u8, usize, usize, f32, u8)> {
    let shared = KERNEL127
        .iter()
        .zip(KERNEL35.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut plan = Vec::new();
    blur_chain(
        &mut plan,
        GLOW_SOURCE,
        &KERNEL127[..shared],
        GLOW_FIRST_BLUR,
        PASS_KAWASE_GAMMA,
        0,
    );
    blur_chain(
        &mut plan,
        GLOW_FIRST_BLUR,
        &KERNEL127[shared..],
        GLOW_RESULT,
        PASS_KAWASE_GAMMA,
        1,
    );
    blur_chain(
        &mut plan,
        GLOW_FIRST_BLUR,
        &KERNEL35[shared..],
        GLOW_RESULT,
        PASS_KAWASE_GAMMA_ADD,
        2,
    );
    plan.push((PASS_BLIT_ADD, GLOW_RESULT, usize::MAX, 0.0, 0));
    plan
}

pub(super) struct Glow {
    pub(super) format: wgpu::TextureFormat,
    pub(super) size: u32,
    pub(super) screen_pipeline: wgpu::RenderPipeline,
    pub(super) pipelines: [wgpu::RenderPipeline; 4],
    pub(super) uniforms: wgpu::Buffer,
    pub(super) screen_group: wgpu::BindGroup,
    pub(super) targets: Vec<wgpu::TextureView>,
    /// Target usize::MAX: the published texture.
    pub(super) passes: Vec<(u8, wgpu::BindGroup, usize)>,
}

impl Cinema {
    pub(super) fn create_glow(
        device: &wgpu::Device,
        g: &Gpu,
        format: wgpu::TextureFormat,
        size: u32,
    ) -> Glow {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cinema glow"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/cinema.wgsl").into()),
        });
        let buffers = [Some(SCREEN_LAYOUT)];
        let pl_screen = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema glow screen"),
            bind_group_layouts: &[Some(&g.layout), Some(&g.video_layout)],
            ..Default::default()
        });
        // no depth (GetTemporary depth 0)
        let soft = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let screen_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cinema glow screen"),
            layout: Some(&pl_screen),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_screen"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: soft,
                        alpha: soft,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let [texture_entry, sampler_entry] = texture_sampler_entries(6, 7);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cinema glow pass"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<KawaseParams>() as u64,
                        ),
                    },
                    count: None,
                },
                texture_entry,
                sampler_entry,
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cinema glow pass"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        // Blend One Zero (KawaseBlur, KawaseBlurGamma), SrcAlpha One (KawaseBlurAddGamma, BlitAdd)
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let make = |entry: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_full"),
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
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let added = Some(wgpu::BlendState {
            color: add,
            alpha: add,
        });
        let pipelines = [
            make("fs_kawase", None),
            make("fs_kawase_gamma", None),
            make("fs_kawase_gamma", added),
            make("fs_blit_add", added),
        ];
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cinema glow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let half = (size >> 1).max(1);
        let targets: Vec<wgpu::TextureView> = [size, half, half, half, half]
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                crate::post::target(
                    device,
                    [
                        "cinema glow screen",
                        "cinema glow a",
                        "cinema glow b",
                        "cinema glow t",
                        "cinema glow o",
                    ][i],
                    s,
                    s,
                    format,
                )
            })
            .collect();
        let plan = glow_plan();
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cinema glow uniforms"),
            size: (1 + plan.len() as u64) * UNIFORM_SLOT,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cinema glow screen"),
            layout: &g.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &uniforms,
                    offset: 0,
                    size: wgpu::BufferSize::new(UNIFORM_SIZE),
                }),
            }],
        });
        let passes = plan
            .iter()
            .enumerate()
            .map(|(i, &(kind, from, to, _, _))| {
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("cinema glow pass"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &uniforms,
                                offset: (1 + i as u64) * UNIFORM_SLOT,
                                size: wgpu::BufferSize::new(
                                    std::mem::size_of::<KawaseParams>() as u64
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::TextureView(&targets[from]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                    ],
                });
                (kind, group, to)
            })
            .collect();
        Glow {
            format,
            size,
            screen_pipeline,
            pipelines,
            uniforms,
            screen_group,
            targets,
            passes,
        }
    }

    /// CustomBloomPrePass.ApplyBloomEffect.
    pub fn encode_glow(&self, encoder: &mut wgpu::CommandEncoder, published: &wgpu::TextureView) {
        let (Some(gl), true) = (&self.glow, self.glow_on) else {
            return;
        };
        let Some((_, m, v)) = self.shows() else {
            return;
        };
        let Some(((first, count), _)) = m.ranges.first().copied() else {
            return;
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema glow screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &gl.targets[GLOW_SOURCE],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&gl.screen_pipeline);
            pass.set_bind_group(0, &gl.screen_group, &[0]);
            pass.set_bind_group(1, &v.group, &[]);
            pass.set_vertex_buffer(0, m.buffer.slice(..));
            pass.draw(first..first + count, 0..1);
        }
        for (kind, group, to) in &gl.passes {
            let view = if *to == usize::MAX {
                published
            } else {
                &gl.targets[*to]
            };
            let load = if *kind == PASS_KAWASE_GAMMA_ADD || *kind == PASS_BLIT_ADD {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(wgpu::Color::BLACK)
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cinema glow blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&gl.pipelines[*kind as usize]);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
