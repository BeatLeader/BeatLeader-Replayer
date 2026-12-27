use super::*;
use crate::vivify::bindings::LightTextures;
use bsr_vivify::pack::{AddLight, AddShadow};

pub(in crate::vivify) const ADD_FACE: u8 = 32;
pub(in crate::vivify) const PROBE_ADD_FACE: u8 = 128;

fn add_light_index(face: u8) -> Option<usize> {
    let n = MAX_PIXEL_LIGHTS as u8;
    match face {
        f if (ADD_FACE..ADD_FACE + n).contains(&f) => Some((f - ADD_FACE) as usize),
        f if (PROBE_ADD_FACE..PROBE_ADD_FACE + 6 * n).contains(&f) => {
            Some(((f - PROBE_ADD_FACE) % n) as usize)
        }
        _ => None,
    }
}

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

#[derive(Default)]
pub(in crate::vivify) struct AddDraws {
    pub(in crate::vivify) kinds: HashMap<usize, (AddLight, AddShadow)>,
    bound: HashMap<(usize, u8), (Option<usize>, u64)>,
    pub(in crate::vivify) soft: Option<(wgpu::Texture, wgpu::TextureView, wgpu::Sampler)>,
}

/// CalculateLightMatrix; a directional cookie's is T(0.5, 0.5, 0) · S(1 / cookie size) · local.
fn world_to_light(l: &PixelLight) -> Mat4 {
    let local = Mat4::from_rotation_translation(l.rotation, l.position).inverse();
    match l.kind {
        AddLight::Directional => Mat4::IDENTITY,
        AddLight::DirectionalCookie => {
            Mat4::from_translation(Vec3::new(0.5, 0.5, 0.0))
                * Mat4::from_scale(Vec3::splat(1.0 / l.cookie_size))
                * local
        }
        AddLight::Point => Mat4::from_scale(Vec3::splat(1.0 / l.range)) * local,
        AddLight::Spot => {
            let w = 2.0 * (l.spot_angle.min(179.0) * 0.5).to_radians().tan();
            Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::new(0.0, 0.0, 1.0, w), Vec4::ZERO)
                * Mat4::from_scale(Vec3::splat(1.0 / l.range))
                * local
        }
    }
}

/// `_WorldSpaceLightPos0`: a directional light's (-forward, 0), another's (position, 1).
pub(in crate::vivify) fn light_position(l: &PixelLight) -> [f32; 4] {
    if l.kind.directional() {
        (-(l.rotation * Vec3::Z)).extend(0.0).to_array()
    } else {
        l.position.extend(1.0).to_array()
    }
}

impl VivifyRenderer {
    pub(in crate::vivify) fn update_add_lights(&mut self) {
        self.add_lit.clear();
        if self.vertex_lights.pixel_count == 0 || self.add_draws.is_empty() {
            return;
        }
        let pixel = &self.vertex_lights.pixel[..self.vertex_lights.pixel_count];
        for &di in &self.add_draws {
            let Some(&(light, shadow)) = self.adds.kinds.get(&di) else {
                continue;
            };
            let mask = self.object_lights.get(di).map_or(0, |o| o.pixel);
            let receives = self.receives_shadows(di);
            let lit: Vec<u8> = (0..pixel.len() as u8)
                .filter(|&k| {
                    let p = &pixel[k as usize];
                    let s = if receives { p.shadow } else { AddShadow::None };
                    mask & (1 << k) != 0 && p.kind == light && s == shadow
                })
                .collect();
            if !lit.is_empty() {
                self.add_lit.insert(di, lit);
            }
        }
    }

    fn receives_shadows(&self, di: usize) -> bool {
        let d = &self.draws[di];
        d.renderer == usize::MAX
            || self.instances[d.instance].nodes[d.node]
                .renderers
                .get(d.renderer)
                .is_none_or(|r| r.receive_shadows)
    }

    /// `_LightTexture0`: a point light's attenuation, a spot's cookie or Unity's Soft.
    pub(in crate::vivify) fn add_light_textures(&self, di: usize, face: u8) -> LightTextures<'_> {
        let (Some(k), Some(&(light, shadow))) = (add_light_index(face), self.adds.kinds.get(&di))
        else {
            return LightTextures::default();
        };
        let cookie = self.vertex_lights.pixel[k]
            .cookie
            .and_then(|c| self.textures.get(c)?.as_ref())
            .filter(|g| g.dim == TextureDimension::D2)
            .map(|g| (&g.view, &g.sampler));
        let cookie = match light {
            AddLight::Point => self.falloff.as_ref().map(|(_, v, s)| (v, s)),
            AddLight::Spot => cookie.or(self.adds.soft.as_ref().map(|(_, v, s)| (v, s))),
            AddLight::DirectionalCookie => cookie,
            AddLight::Directional => None,
        };
        LightTextures {
            cookie,
            shadow: (shadow != AddShadow::None)
                .then(|| self.local_shadows.binding(k))
                .flatten(),
        }
    }

    pub(in crate::vivify) fn rebind_add_face(
        &mut self,
        device: &wgpu::Device,
        di: usize,
        k: u8,
        face: u8,
    ) {
        let shadowed = self
            .adds
            .kinds
            .get(&di)
            .is_some_and(|a| a.1 != AddShadow::None);
        let want = (
            self.vertex_lights.pixel[k as usize].cookie,
            if shadowed {
                self.local_shadows.generation(k as usize)
            } else {
                0
            },
        );
        let built = self.probe_groups.contains_key(&(di, face));
        self.ensure_probe_group(device, di, face);
        if self.adds.bound.insert((di, face), want) == Some(want) || !built {
            return;
        }
        if let Some(regions) = self.probe_groups.get(&(di, face)).map(|e| e.0.clone()) {
            let group = self.probe_face_group(device, di, &regions, face, false);
            self.probe_groups.insert((di, face), (regions, group));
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
        let mut jobs: Vec<(usize, u8, u8)> = self
            .add_lit
            .iter()
            .flat_map(|(&di, ks)| ks.iter().map(move |&k| (di, k, ADD_FACE + k)))
            .collect();
        jobs.sort();
        for &(di, k, face) in &jobs {
            self.rebind_add_face(device, di, k, face);
        }
        self.fill_add_jobs(queue, &jobs, inp, size);
    }

    pub(in crate::vivify) fn fill_add_jobs(
        &mut self,
        queue: &wgpu::Queue,
        jobs: &[(usize, u8, u8)],
        inp: &FrameInputs,
        size: [u32; 2],
    ) {
        if jobs.is_empty() {
            return;
        }
        let mut lighting = self.lighting();
        let base = (
            lighting.shadow,
            lighting.world_to_shadow,
            lighting.shadow_offsets,
        );
        let fv = FrameValues::new(inp);
        let mut arena = std::mem::take(&mut self.arena);
        let mut overrides: Vec<&Override> = Vec::new();
        for &(di, k, face) in jobs {
            let p = self.vertex_lights.pixel[k as usize];
            lighting.light = Some((light_position(&p), p.color));
            lighting.world_to_light = world_to_light(&p);
            (
                lighting.shadow,
                lighting.world_to_shadow,
                lighting.shadow_offsets,
            ) = base;
            let shadowed = self
                .adds
                .kinds
                .get(&di)
                .is_some_and(|a| a.1 != AddShadow::None);
            if let Some(v) = self.local_shadows.values[k as usize].filter(|_| shadowed) {
                lighting.shadow[1] = v.data;
                lighting.shadow[2] = v.fade;
                lighting.shadow[3] = v.position_range;
                lighting.shadow[4] = v.projection_params;
                lighting.world_to_shadow = v.world_to_shadow;
                lighting.shadow_offsets = v.offsets;
            }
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
            let Some((regions, _)) = self.probe_groups.get(&(di, face)) else {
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
