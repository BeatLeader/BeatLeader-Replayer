use super::*;

pub(in crate::vivify) const ADD_FACE: u8 = 32;

/// Unity's builtin LightAttenuation (1024 x 1 R16): 1 / (1 + 25 s) faded to 0 over s in [0.64, 1],
/// read at s = |light-space position|².
fn falloff_texels() -> Vec<f32> {
    let n = 1024;
    (0..n)
        .map(|i| {
            if i >= n - 1 {
                return 0.0;
            }
            let s = i as f32 / n as f32;
            let a = 1.0 / (1.0 + 25.0 * s);
            let a = if s < 0.64 {
                a
            } else if s > 1.0 {
                0.0
            } else {
                a * (1.0 - (s - 0.64) / 0.36)
            };
            ((a * 65535.0 + 0.5) as u32).min(65535) as f32 / 65535.0
        })
        .collect()
}

pub(in crate::vivify) fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mant = b & 0x7f_ffff;
    if v == 0.0 || exp < -10 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    if exp <= 0 {
        let m = mant | 0x80_0000;
        let shift = (14 - exp) as u32;
        return sign | (((m >> shift) + ((m >> (shift - 1)) & 1)) as u16);
    }
    sign | ((((exp as u32) << 10) | (mant >> 13)) + ((mant >> 12) & 1)) as u16
}

pub(in crate::vivify) fn f16_value(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = ((h >> 10) & 0x1f) as i32;
    let mant = (h & 0x3ff) as f32;
    sign * match exp {
        0 => mant * (2.0f32).powi(-24),
        31 => {
            if mant == 0.0 {
                f32::INFINITY
            } else {
                f32::NAN
            }
        }
        _ => (1.0 + mant / 1024.0) * (2.0f32).powi(exp - 15),
    }
}

/// WebGPU core has no R16Unorm; halves keep the 16-bit values within 2.5e-4.
pub(in crate::vivify) fn make_falloff(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let texels: Vec<u16> = falloff_texels()
        .iter()
        .flat_map(|&v| [f16_bits(v); 4])
        .collect();
    let t = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("vivify UnityAttenuation"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(&texels),
    );
    let v = t.create_view(&Default::default());
    let s = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vivify UnityAttenuation"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (t, v, s)
}

impl VivifyRenderer {
    /// Unity's per-object light culling, approximated by bounding spheres.
    pub(in crate::vivify) fn update_add_lights(&mut self) {
        self.add_lit.clear();
        let n = self.vertex_lights.pixel_count;
        if n == 0 || self.add_draws.is_empty() {
            return;
        }
        for &di in &self.add_draws {
            let d = &self.draws[di];
            let Some(w) = self.instances[d.instance].world.get(d.node) else {
                continue;
            };
            let center = w.w_axis.truncate();
            let scale = w
                .x_axis
                .truncate()
                .length()
                .max(w.y_axis.truncate().length())
                .max(w.z_axis.truncate().length());
            let r = self.meshes.get(d.mesh).map_or(0.0, |m| m.radius) * scale;
            let lit: Vec<u8> = (0..n)
                .filter(|&k| {
                    let p = self.vertex_lights.pixel[k];
                    (Vec3::new(p[0], p[1], p[2]) - center).length() < p[3] + r
                })
                .map(|k| k as u8)
                .collect();
            if !lit.is_empty() {
                self.add_lit.insert(di, lit);
            }
        }
    }

    pub(in crate::vivify) fn fill_add_lights(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inp: &FrameInputs,
        size: [u32; 2],
    ) {
        if self.add_lit.is_empty() {
            return;
        }
        let mut jobs: Vec<(usize, u8)> = self
            .add_lit
            .iter()
            .flat_map(|(&di, ks)| ks.iter().map(move |&k| (di, k)))
            .collect();
        jobs.sort();
        for &(di, k) in &jobs {
            self.ensure_probe_group(device, di, ADD_FACE + k);
        }
        let mut lighting = Lighting {
            light: self.light,
            ambient: self.ambient,
            vertex: self.vertex_lights,
            named: self.named_texels(),
            shadow: self.shadow_values(),
            world_to_light: Mat4::IDENTITY,
        };
        let fv = FrameValues::new(inp);
        let mut arena = std::mem::take(&mut self.arena);
        let mut overrides: Vec<&Override> = Vec::new();
        for &(di, k) in &jobs {
            let p = self.vertex_lights.pixel[k as usize];
            lighting.light = Some(([p[0], p[1], p[2], 1.0], [p[4], p[5], p[6], p[7]]));
            lighting.world_to_light = Mat4::from_scale(Vec3::splat(1.0 / p[3].max(1e-4)))
                * Mat4::from_translation(-Vec3::new(p[0], p[1], p[2]));
            let d = &self.draws[di];
            let inst = &self.instances[d.instance];
            let object = match d.skin {
                Some(s) => inst.world[self.skinned[s].root.unwrap_or(d.node)],
                None => inst.world[d.node],
            };
            let d3d = self.pack.tables.programs[d.program].reflection.d3d;
            overrides.clear();
            self.object_values(d, &mut overrides);
            let mut object_inv = None;
            let Some((regions, _)) = self.probe_groups.get(&(di, ADD_FACE + k)) else {
                continue;
            };
            let spec = self.spec_boxes(di);
            for (b, r) in d.blocks.iter().zip(regions) {
                fill_plan(
                    &self.plans[b.plan],
                    arena.bytes(*r),
                    &fv,
                    inp,
                    d3d,
                    size,
                    object,
                    &mut object_inv,
                    &lighting,
                    &self.dynamic_values,
                    if b.shared.is_some() { &[] } else { &overrides },
                    &spec,
                );
            }
        }
        drop(overrides);
        arena.upload(queue);
        self.arena = arena;
    }
}
