//! Unity's light halos (Light.m_DrawHalo): HaloManager draws them in each forward camera after the
//! opaque queues and the skybox, before the transparent queues.

use super::*;
use crate::env::{gamma_to_linear, linear_to_gamma};
use lights::linear_light_color;
use pipelines::{color_writes, ztest};

/// Hidden/Internal-Halo: Blend OneMinusDstColor One, ColorMask RGB, ZTest LEqual, ZWrite Off, Cull
/// Off; the falloff texture is alpha-only.
const HALO_WGSL: &str = "
@group(0) @binding(0) var falloff: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
struct V { @builtin(position) p: vec4<f32>, @location(0) color: vec4<f32>, @location(1) uv: vec2<f32> };
@vertex fn vs(@location(0) clip: vec4<f32>, @location(1) color: vec4<f32>, @location(2) uv: vec2<f32>) -> V {
    return V(clip, color, uv);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> {
    let a = textureSample(falloff, smp, v.uv).r;
    return vec4(a * v.color.rgb, a);
}
";

/// The GameCore scene's RenderSettings.m_HaloStrength.
const HALO_STRENGTH: f32 = 0.5;
/// GetHaloVertexPositions: the centre vertex toward the camera by this part of the size.
const CENTRE_LIFT: f32 = 0.333;
/// The fan's outer vertices, from (-1, 0) around; their falloff UV is (0.5 + x / 2, 0.5 + y / 2).
const RING: [(f32, f32); 8] = [
    (-1.0, 0.0),
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (1.0, 0.0),
    (1.0, 1.0),
    (0.0, 1.0),
    (-1.0, 1.0),
];
const FALLOFF_SIZE: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct HaloVertex {
    clip: [f32; 4],
    color: [u8; 4],
    uv: [f32; 2],
}

#[derive(Default)]
pub(super) struct Halos {
    /// (samples, pipeline)
    pipeline: Option<(u32, wgpu::RenderPipeline)>,
    group: Option<(wgpu::BindGroupLayout, wgpu::BindGroup)>,
    vertices: Option<wgpu::Buffer>,
    count: u32,
}

/// Light::SetupHalo: the linear colour back to gamma, times LinearToGammaSpace(haloStrength), as
/// RGBA32; the size is the range (a rectangle's or disc's larger side) times the strength.
fn halo_setup(l: &pack::Light, strength: f32) -> ([u8; 4], f32) {
    let lin = linear_light_color(l);
    let k = linear_to_gamma(strength);
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let color = [
        byte(linear_to_gamma(lin[0]) * k),
        byte(linear_to_gamma(lin[1]) * k),
        byte(linear_to_gamma(lin[2]) * k),
        byte(l.color[3] * l.intensity * k),
    ];
    let extent = match l.kind {
        3 | 4 => l.area_size[0].max(l.area_size[1]),
        _ => l.range,
    };
    (color, extent * strength)
}

/// RenderHalos skips a halo within its size of the camera; RenderGeometryJob fades it within twice
/// its size in 8-bit steps, then linearizes the bytes.
fn halo_color(c: [u8; 4], view_z: f32, size: f32) -> Option<[u8; 4]> {
    if view_z > -size {
        return None;
    }
    let mut c = c;
    if view_z > -2.0 * size {
        let n = ((-view_z * 255.0) / size - 255.0 + 0.5) as u32 + 1;
        c = c.map(|b| ((b as u32 * n) >> 8) as u8);
    }
    let lin = |b: u8| (gamma_to_linear(b as f32 / 255.0).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let out = [lin(c[0]), lin(c[1]), lin(c[2]), c[3]];
    (out[..3] != [0; 3]).then_some(out)
}

/// The strip's eight triangles (outer, centre, next outer) around a square of half-size `size`.
fn push_fan(out: &mut Vec<HaloVertex>, proj: &Mat4, p: Vec3, size: f32, color: [u8; 4]) {
    let clip = |x: f32, y: f32, z: f32| (*proj * Vec4::new(x, y, z, 1.0)).to_array();
    let centre = HaloVertex {
        clip: clip(p.x, p.y, p.z + size * CENTRE_LIFT),
        color,
        uv: [0.5, 0.5],
    };
    let ring = RING.map(|(x, y)| HaloVertex {
        clip: clip(p.x + x * size, p.y + y * size, p.z),
        color,
        uv: [0.5 + 0.5 * x, 0.5 + 0.5 * y],
    });
    for i in 0..RING.len() {
        out.extend([ring[i], centre, ring[(i + 1) % RING.len()]]);
    }
}

/// GenerateBuiltinTextures' UnityHalo: 1 - r² over the 64 x 64 texels.
fn falloff_texels() -> Vec<u8> {
    let half = FALLOFF_SIZE as f32 / 2.0;
    (0..FALLOFF_SIZE * FALLOFF_SIZE)
        .map(|i| {
            let d = |t: usize| (t as f32 - half + 0.5) / half;
            let (x, y) = (d(i % FALLOFF_SIZE), d(i / FALLOFF_SIZE));
            ((1.0 - (x * x + y * y).min(1.0)) * 255.0 + 0.5) as u8
        })
        .collect()
}

impl VivifyRenderer {
    fn halo_strength(&self, time: f32) -> f32 {
        match self
            .show
            .value(&Target::RenderSettings, "haloStrength", time)
        {
            Some(PropValue::V(v)) => v[0],
            _ => HALO_STRENGTH,
        }
    }

    fn halo_vertices(&self, inp: &FrameInputs, time: f32) -> Vec<HaloVertex> {
        let mut out = Vec::new();
        let lights: Vec<(usize, usize, usize)> = self
            .instances
            .iter()
            .enumerate()
            .filter(|&(ii, _)| self.active.get(ii).copied().unwrap_or(false))
            .flat_map(|(ii, inst)| {
                inst.nodes.iter().enumerate().flat_map(move |(ni, n)| {
                    n.lights
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| l.draw_halo)
                        .map(move |(li, _)| (ii, ni, li))
                })
            })
            .filter(|&(ii, ni, _)| {
                let inst = &self.instances[ii];
                inst.active.get(ni).copied().unwrap_or(false)
                    && (self.main_layers >> inst.nodes[ni].layer.min(31)) & 1 != 0
            })
            .collect();
        if lights.is_empty() {
            return out;
        }
        let culled = self.culled_prefabs(time);
        let strength = self.halo_strength(time);
        // the converted programs' projection with Unity's render-texture flip undone
        let proj = Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0)) * d3d_projection(inp.proj_gl);
        for (ii, ni, li) in lights {
            if culled.get(ii).copied().unwrap_or(false) {
                continue;
            }
            let inst = &self.instances[ii];
            let l = inst.light(ni, li);
            if !l.enabled {
                continue;
            }
            let (color, size) = halo_setup(&l, strength);
            let p = (inp.view_rh * inst.world[ni].w_axis).truncate();
            if let Some(color) = halo_color(color, p.z, size) {
                push_fan(&mut out, &proj, p, size, color);
            }
        }
        out
    }

    /// The main camera's halos.
    pub(super) fn prepare_halos(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inp: &FrameInputs,
        time: f32,
    ) {
        let verts = self.halo_vertices(inp, time);
        self.halos.count = verts.len() as u32;
        if verts.is_empty() {
            return;
        }
        self.ensure_halo_pipeline(device, queue);
        let bytes: &[u8] = bytemuck::cast_slice(&verts);
        let h = &mut self.halos;
        if h.vertices
            .as_ref()
            .is_none_or(|b| b.size() < bytes.len() as u64)
        {
            h.vertices = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vivify halos"),
                size: (bytes.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(b) = &h.vertices {
            queue.write_buffer(b, 0, bytes);
        }
    }

    fn ensure_halo_pipeline(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.halos.group.is_none() {
            let size = wgpu::Extent3d {
                width: FALLOFF_SIZE as u32,
                height: FALLOFF_SIZE as u32,
                depth_or_array_layers: 1,
            };
            let tex = device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("vivify UnityHalo"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &falloff_texels(),
            );
            let view = tex.create_view(&Default::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vivify UnityHalo"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vivify halos"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vivify halos"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            });
            self.halos.group = Some((layout, group));
        }
        if self
            .halos
            .pipeline
            .as_ref()
            .is_some_and(|p| p.0 == self.samples)
        {
            return;
        }
        let Some((layout, _)) = &self.halos.group else {
            return;
        };
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vivify halos"),
            source: wgpu::ShaderSource::Wgsl(HALO_WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vivify halos"),
            bind_group_layouts: &[Some(layout)],
            ..Default::default()
        });
        let blend = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDst,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vivify halos"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<HaloVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x4,
                        1 => Unorm8x4,
                        2 => Float32x2
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: self.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(ztest(4)),
                stencil: wgpu::StencilState::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: self.samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: self.scene_format,
                    blend: Some(wgpu::BlendState {
                        color: blend,
                        alpha: blend,
                    }),
                    write_mask: color_writes(14),
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.halos.pipeline = Some((self.samples, pipeline));
    }

    /// HaloManager::RenderHalos, after the opaque queues.
    pub fn encode_halos<'p>(&'p self, pass: &mut wgpu::RenderPass<'p>) {
        let h = &self.halos;
        let (Some((samples, pipeline)), Some((_, group)), Some(vertices)) =
            (&h.pipeline, &h.group, &h.vertices)
        else {
            return;
        };
        if h.count == 0 || *samples != self.samples {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.set_vertex_buffer(
            0,
            vertices.slice(..h.count as u64 * std::mem::size_of::<HaloVertex>() as u64),
        );
        pass.draw(0..h.count, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falloff_edges() {
        let t = falloff_texels();
        assert_eq!(t[32 * FALLOFF_SIZE + 31], 255);
        // the square's edge keeps the outer texel's 8: Unity's halos end in a hard edge
        assert_eq!(t[32 * FALLOFF_SIZE], 8);
        assert_eq!(t[0], 0);
    }

    #[test]
    fn halo_setup_and_fade() {
        let light = pack::Light {
            kind: 2,
            enabled: true,
            color: [0.392, 1.0, 1.0, 1.0],
            intensity: 1.0,
            range: 150.0,
            spot_angle: 30.0,
            render_mode: 0,
            shadows: 0,
            culling_mask: u32::MAX,
            shadow_strength: 1.0,
            shadow_bias: 0.05,
            shadow_normal_bias: 0.4,
            shadow_near_plane: 0.2,
            shadow_custom_resolution: -1,
            draw_halo: true,
            area_size: [1.0; 2],
            cookie: None,
            cookie_size: 10.0,
        };
        let (c, size) = halo_setup(&light, HALO_STRENGTH);
        assert_eq!(size, 75.0);
        // LinearToGammaSpace(0.5) = 0.7354
        assert_eq!(c[1], 188);
        assert_eq!(halo_color(c, -70.0, size), None);
        let far = halo_color(c, -200.0, size).unwrap();
        // GammaToLinearSpace(188 / 255) = 0.5
        assert_eq!(far[1], 128);
        let near = halo_color(c, -112.5, size).unwrap();
        assert!(near[1] < far[1] && near[1] > 0);
    }
}
