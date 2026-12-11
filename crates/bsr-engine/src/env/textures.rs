use super::*;

/// UnityPlayer's CreateMipMap for Texture2D.Apply(updateMipmaps): each level an 8-bit fixed-point
/// bilinear scale of the ENCODED bytes, in Unity row order (row 0 = the bottom row decides an odd
/// size's phase). `rgba`: rows top first.
pub fn runtime_mip_chain(rgba: &[u8], w: u32, h: u32) -> Vec<(Vec<u8>, u32, u32)> {
    let row = (w * 4) as usize;
    let mut base = Vec::with_capacity(row * h as usize);
    for y in (0..h as usize).rev() {
        base.extend_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    let mut levels = vec![(base, w, h)];
    loop {
        let (src, w, h) = levels.last().unwrap();
        let (w, h) = (*w, *h);
        if w <= 1 && h <= 1 {
            break;
        }
        let (dw, dh) = ((w >> 1).max(1), (h >> 1).max(1));
        let sx: u32 = if dw < w {
            ((w as u64 * 65536) / dw as u64) as u32
        } else {
            0
        };
        let sy: u32 = if dh < h {
            ((h as u64 * 65536) / dh as u64) as u32
        } else {
            0
        };
        let x0: u32 = if dw < w {
            (sx >> 1).wrapping_sub(0x8000)
        } else {
            0
        };
        let y0: u32 = if dh < h {
            (sy >> 1).wrapping_sub(0x8000)
        } else {
            0
        };
        let mut out = vec![0u8; (dw * dh * 4) as usize];
        for y in 0..dh {
            let v = y0.wrapping_add(y.wrapping_mul(sy));
            let r = v >> 16;
            let r1 = if r + 1 < h { r + 1 } else { r };
            let fy = (v & 0xffff) >> 8;
            for x in 0..dw {
                let u = x0.wrapping_add(x.wrapping_mul(sx));
                let i = u >> 16;
                let fx = (u >> 8) & 255;
                let i1 = if x < dw - 1 || i < w - 1 { i + 1 } else { i };
                let (a, b, c, d) = (
                    ((r * w + i) * 4) as usize,
                    ((r * w + i1) * 4) as usize,
                    ((r1 * w + i) * 4) as usize,
                    ((r1 * w + i1) * 4) as usize,
                );
                let o = ((y * dw + x) * 4) as usize;
                for k in 0..4 {
                    let h0 = (src[a + k] as u32 * (256 - fx) + src[b + k] as u32 * fx) >> 8;
                    let h1 = (src[c + k] as u32 * (256 - fx) + src[d + k] as u32 * fx) >> 8;
                    out[o + k] = ((h0 * (256 - fy) + h1 * fy) >> 8) as u8;
                }
            }
        }
        levels.push((out, dw, dh));
    }
    levels
}

pub(super) fn texture_format(f: TexelFormat) -> wgpu::TextureFormat {
    use wgpu::TextureFormat as W;
    use TexelFormat::*;
    match f {
        Rgba8Unorm => W::Rgba8Unorm,
        Rgba8UnormSrgb => W::Rgba8UnormSrgb,
        R8Unorm => W::R8Unorm,
        R16Float => W::R16Float,
        Rg16Float => W::Rg16Float,
        R32Float => W::R32Float,
        Rg32Float => W::Rg32Float,
        Bc1RgbaUnorm => W::Bc1RgbaUnorm,
        Bc1RgbaUnormSrgb => W::Bc1RgbaUnormSrgb,
        Bc3RgbaUnorm => W::Bc3RgbaUnorm,
        Bc3RgbaUnormSrgb => W::Bc3RgbaUnormSrgb,
        Bc4RUnorm => W::Bc4RUnorm,
        Bc5RgUnorm => W::Bc5RgUnorm,
        Bc7RgbaUnorm => W::Bc7RgbaUnorm,
        Bc7RgbaUnormSrgb => W::Bc7RgbaUnormSrgb,
        Astc4x4Unorm => W::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::Unorm,
        },
        Astc4x4UnormSrgb => W::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        },
    }
}

pub(super) fn sampler_for(
    device: &wgpu::Device,
    t: &Texture,
    cache: &mut HashMap<(u32, u32, u32, u32), wgpu::Sampler>,
) -> wgpu::Sampler {
    let key = (t.filter, t.wrap_u, t.wrap_v, t.aniso.min(16));
    cache
        .entry(key)
        .or_insert_with(|| {
            let wrap = |w: u32| match w {
                0 => wgpu::AddressMode::Repeat,
                1 => wgpu::AddressMode::ClampToEdge,
                // Unity Mirror; MirrorOnce has no WebGPU equivalent
                _ => wgpu::AddressMode::MirrorRepeat,
            };
            let (mag, min, mip) = match t.filter {
                0 => (
                    wgpu::FilterMode::Nearest,
                    wgpu::FilterMode::Nearest,
                    wgpu::MipmapFilterMode::Nearest,
                ),
                1 => (
                    wgpu::FilterMode::Linear,
                    wgpu::FilterMode::Linear,
                    wgpu::MipmapFilterMode::Nearest,
                ),
                _ => (
                    wgpu::FilterMode::Linear,
                    wgpu::FilterMode::Linear,
                    wgpu::MipmapFilterMode::Linear,
                ),
            };
            let aniso = if t.filter == 2 && t.aniso > 1 {
                t.aniso.min(16) as u16
            } else {
                1
            };
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("env sampler"),
                address_mode_u: wrap(t.wrap_u),
                address_mode_v: wrap(t.wrap_v),
                mag_filter: mag,
                min_filter: min,
                mipmap_filter: mip,
                anisotropy_clamp: aniso,
                ..Default::default()
            })
        })
        .clone()
}

pub(super) fn texel_fallback(t: &bsr_pack::Texture, features: TexelFeatures) -> bool {
    t.format.feature().is_some_and(|f| !features.has(f))
}

/// A texture this device can neither upload nor decode (an ASTC build on a device without ASTC).
pub(crate) fn unsupported_texture<'p>(
    pack: &'p Pack,
    features: TexelFeatures,
) -> Option<&'p Texture> {
    pack.textures
        .iter()
        .find(|t| texel_fallback(t, features) && !t.format.has_fallback())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TexelUpload {
    pub(super) texture: usize,
    pub(super) level: usize,
}

impl EnvScene {
    /// Returns the section offset of the first level still to write, None once all are written.
    pub fn upload_texels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        upload: &mut TexelUpload,
        texels: &[u8],
        base: u64,
    ) -> Option<u64> {
        let features = crate::gpu::texel_features(device);
        while let Some(t) = self.texture_records.get(upload.texture) {
            let fallback = texel_fallback(t, features);
            let tex = &self._textures[upload.texture];
            while let Some(level) = t.levels.get(upload.level) {
                if level.offset < base || level.offset + level.size > base + texels.len() as u64 {
                    return Some(level.offset);
                }
                if !crate::shared_assets::upload(device, tex, upload.level as u32) {
                    upload.level += 1;
                    continue;
                }
                let start = (level.offset - base) as usize;
                let bytes = &texels[start..start + level.size as usize];
                let decoded;
                let (data, layout) = if fallback {
                    let (f, d) =
                        bsr_pack::fallback_level(t.format, bytes, level.width, level.height)
                            .expect("fallback decode");
                    decoded = d;
                    (&decoded[..], LevelLayout::new(f, level.width, level.height))
                } else {
                    (bytes, t.level_layout(level))
                };
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: tex,
                        mip_level: upload.level as u32,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(layout.bytes_per_row),
                        rows_per_image: Some(layout.rows_per_image),
                    },
                    // block formats: a level below 4x4 is one whole block; cubes: the six faces at
                    // once
                    wgpu::Extent3d {
                        width: layout.extent_width,
                        height: layout.extent_height,
                        depth_or_array_layers: t.faces.max(1),
                    },
                );
                crate::gpu::staged(queue, data.len());
                upload.level += 1;
            }
            upload.texture += 1;
            upload.level = 0;
        }
        None
    }
}
