use super::builder::Builder;
use crate::assets::TextureData;
use crate::pack::{PackWriter, Texture, TextureFormat, TextureLevel};
use crate::{class, ObjRef, Value};

type Decoder = fn(&[u8], usize, usize, &mut [u32]) -> Result<(), &'static str>;

/// ETC / EAC / ASTC, which desktop WebGPU lacks: decoded to BGRA8.
fn mobile_decoder(format: i64) -> Option<Decoder> {
    use texture2ddecoder as d;
    Some(match format {
        34 => d::decode_etc1 as Decoder,
        45 => d::decode_etc2_rgb,
        46 => d::decode_etc2_rgba1,
        47 => d::decode_etc2_rgba8,
        41 => d::decode_eacr,
        43 => d::decode_eacrg,
        48 | 54 => |data, w, h, out| d::decode_astc(data, w, h, 4, 4, out),
        49 | 55 => |data, w, h, out| d::decode_astc(data, w, h, 5, 5, out),
        50 | 56 => |data, w, h, out| d::decode_astc(data, w, h, 6, 6, out),
        51 | 57 => |data, w, h, out| d::decode_astc(data, w, h, 8, 8, out),
        52 | 58 => |data, w, h, out| d::decode_astc(data, w, h, 10, 10, out),
        53 | 59 => |data, w, h, out| d::decode_astc(data, w, h, 12, 12, out),
        _ => return None,
    })
}

fn half_level(px: &[u32], w: u32, h: u32) -> (Vec<u32>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let mut out = Vec::with_capacity((nw * nh) as usize);
    for y in 0..nh {
        for x in 0..nw {
            let mut sum = [0u32; 4];
            let mut n = 0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (sx, sy) = (x * 2 + dx, y * 2 + dy);
                if sx < w && sy < h {
                    for (s, c) in sum.iter_mut().zip(px[(sy * w + sx) as usize].to_le_bytes()) {
                        *s += c as u32;
                    }
                    n += 1;
                }
            }
            out.push(u32::from_le_bytes(sum.map(|s| (s / n) as u8)));
        }
    }
    (out, nw, nh)
}

fn bgra_bytes(px: &[u32]) -> Vec<u8> {
    px.iter().flat_map(|p| p.to_le_bytes()).collect()
}

/// Unity's layout kept: face after face, each with its mip chain, row 0 = the bottom.
pub fn texture_levels(t: &TextureData, w: &mut PackWriter) -> Result<Texture, String> {
    let (width, height) = (t.width.max(1), t.height.max(1));
    let block4 = width % 4 == 0 && height % 4 == 0;
    let texture = |faces, layers, mips, format, srgb, levels| Texture {
        name: t.name.clone(),
        width,
        height,
        faces,
        layers,
        depth: t.depth,
        mips,
        format,
        srgb,
        filter: t.filter,
        wrap_u: t.wrap_u,
        wrap_v: t.wrap_v,
        wrap_w: t.wrap_w,
        aniso: t.aniso,
        levels,
        render_target: None,
    };
    let name = crate::assets::texture_format_name(t.format);
    if t.depth > 0 && (mobile_decoder(t.format).is_some() || matches!(t.format, 28 | 29 | 64 | 65))
    {
        return Err(format!("Texture3D in {name} not uploaded"));
    }
    if let Some(decode) = mobile_decoder(t.format) {
        let (faces, mips) = (t.faces.max(1), t.mip_count.max(1));
        let face_bytes: usize = (0..mips).map(|l| t.level_size(l).unwrap_or(0)).sum();
        let mut levels = Vec::new();
        for face in 0..faces {
            let mut off = face as usize * face_bytes;
            for level in 0..mips {
                let size = t.level_size(level).ok_or("no level size")?;
                let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
                let data = t.data.get(off..off + size).ok_or("texture data short")?;
                off += size;
                let mut px = vec![0u32; (lw * lh) as usize];
                decode(data, lw as usize, lh as usize, &mut px)
                    .map_err(|e| format!("{name}: {e}"))?;
                levels.push(TextureLevel {
                    face,
                    level,
                    width: lw,
                    height: lh,
                    bytes_per_row: lw * 4,
                    rows: lh,
                    data: w.blob(&bgra_bytes(&px)),
                });
            }
        }
        let (faces, layers) = if t.array { (1, faces) } else { (faces, 0) };
        return Ok(texture(
            faces,
            layers,
            mips,
            TextureFormat::Bgra8,
            t.srgb,
            levels,
        ));
    }
    // ETC_RGB4Crunched / ETC2_RGBA8Crunched: the decoder reads the first level; the smaller ones
    // are box-filtered
    if matches!(t.format, 64 | 65) {
        if t.faces.max(1) != 1 || t.array {
            return Err(format!("{name} with {} faces", t.faces));
        }
        let mut px = vec![0u32; (width * height) as usize];
        texture2ddecoder::decode_unity_crunch(&t.data, width as usize, height as usize, &mut px)
            .map_err(|e| format!("{name}: {e}"))?;
        let mips = t.mip_count.max(1);
        let (mut lw, mut lh) = (width, height);
        let mut levels = Vec::new();
        for level in 0..mips {
            levels.push(TextureLevel {
                face: 0,
                level,
                width: lw,
                height: lh,
                bytes_per_row: lw * 4,
                rows: lh,
                data: w.blob(&bgra_bytes(&px)),
            });
            (px, lw, lh) = half_level(&px, lw, lh);
        }
        return Ok(texture(1, 0, mips, TextureFormat::Bgra8, t.srgb, levels));
    }
    // DXT1Crunched / DXT5Crunched: the image data is a .crn file
    if matches!(t.format, 28 | 29) {
        if !block4 {
            return Err(format!(
                "crunched {width} x {height}: not a multiple of 4 (BC upload)"
            ));
        }
        let d = crate::assets::crunch::decode(&t.data)?;
        let h = &d.header;
        if (h.width, h.height) != (width, height) || h.faces != t.faces.max(1) {
            return Err(format!(
                "crunched {}x{}x{} vs the texture's {width}x{height}x{}",
                h.width, h.height, h.faces, t.faces
            ));
        }
        let format = if d.block_bytes == 8 {
            TextureFormat::Bc1
        } else {
            TextureFormat::Bc3
        };
        let mut levels = Vec::new();
        for face in 0..h.faces {
            for level in 0..h.levels {
                let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
                let (bx, by) = (lw.div_ceil(4), lh.div_ceil(4));
                let data = w.blob(&d.levels[level as usize][face as usize]);
                levels.push(TextureLevel {
                    face,
                    level,
                    width: bx * 4,
                    height: by * 4,
                    bytes_per_row: bx * d.block_bytes,
                    rows: by,
                    data,
                });
            }
        }
        return Ok(texture(h.faces, 0, h.levels, format, t.srgb, levels));
    }
    type Conv = Option<fn(&[u8]) -> Vec<u8>>;
    let (format, convert): (TextureFormat, Conv) = match t.format {
        10 if block4 => (TextureFormat::Bc1, None),
        12 if block4 => (TextureFormat::Bc3, None),
        25 if block4 => (TextureFormat::Bc7, None),
        26 if block4 => (TextureFormat::Bc4, None),
        27 if block4 => (TextureFormat::Bc5, None),
        24 if block4 => (TextureFormat::Bc6h, None),
        4 => (TextureFormat::Rgba8, None),
        3 => (
            TextureFormat::Rgba8,
            Some(|d: &[u8]| {
                d.chunks_exact(3)
                    .flat_map(|c| [c[0], c[1], c[2], 255])
                    .collect()
            }),
        ),
        5 => (
            TextureFormat::Rgba8,
            Some(|d: &[u8]| {
                d.chunks_exact(4)
                    .flat_map(|c| [c[1], c[2], c[3], c[0]])
                    .collect()
            }),
        ),
        14 => (TextureFormat::Bgra8, None),
        7 => (
            TextureFormat::Rgba8,
            Some(|d: &[u8]| {
                let unorm =
                    |x: u16, max: u16| ((x as u32 * 255 + max as u32 / 2) / max as u32) as u8;
                d.chunks_exact(2)
                    .flat_map(|c| {
                        let p = u16::from_le_bytes([c[0], c[1]]);
                        [
                            unorm(p >> 11, 31),
                            unorm((p >> 5) & 63, 63),
                            unorm(p & 31, 31),
                            255,
                        ]
                    })
                    .collect()
            }),
        ),
        // A8_UNORM samples (0, 0, 0, a)
        1 => (
            TextureFormat::Rgba8,
            Some(|d: &[u8]| d.iter().flat_map(|&a| [0, 0, 0, a]).collect()),
        ),
        63 => (TextureFormat::R8, None),
        62 => (TextureFormat::Rg8, None),
        17 => (TextureFormat::Rgba16f, None),
        f => {
            return Err(format!(
                "format {} not uploaded",
                crate::assets::texture_format_name(f)
            ))
        }
    };
    let faces = t.faces.max(1);
    let mips = t.mip_count.max(1);
    let slices = |level: u32| (t.depth >> level).max(1) as usize;
    let face_bytes: usize = (0..mips)
        .map(|l| t.level_size(l).unwrap_or(0) * slices(l))
        .sum();
    let mut levels = Vec::new();
    for face in 0..faces {
        let mut off = face as usize * face_bytes;
        for level in 0..mips {
            let size = t.level_size(level).ok_or("no level size")? * slices(level);
            let (lw, lh) = ((width >> level).max(1), (height >> level).max(1));
            let data = t.data.get(off..off + size).ok_or("texture data short")?;
            off += size;
            let converted = convert.map(|c| c(data));
            let bytes = converted.as_deref().unwrap_or(data);
            let (bpr, rows, ew, eh) = if format.block_compressed() {
                let bs = if matches!(format, TextureFormat::Bc1 | TextureFormat::Bc4) {
                    8
                } else {
                    16
                };
                (
                    lw.div_ceil(4) * bs,
                    lh.div_ceil(4),
                    lw.div_ceil(4) * 4,
                    lh.div_ceil(4) * 4,
                )
            } else {
                let bpp = match format {
                    TextureFormat::R8 => 1,
                    TextureFormat::Rg8 => 2,
                    TextureFormat::Rgba16f => 8,
                    _ => 4,
                };
                (lw * bpp, lh, lw, lh)
            };
            levels.push(TextureLevel {
                face,
                level,
                width: ew,
                height: eh,
                bytes_per_row: bpr,
                rows,
                data: w.blob(bytes),
            });
        }
    }
    let (faces, layers) = if t.array { (1, faces) } else { (faces, 0) };
    let srgb = t.srgb
        && matches!(
            format,
            TextureFormat::Bc1
                | TextureFormat::Bc3
                | TextureFormat::Bc7
                | TextureFormat::Rgba8
                | TextureFormat::Bgra8
        );
    Ok(texture(faces, layers, mips, format, srgb, levels))
}

pub fn render_texture(rt: &Value) -> (Texture, Option<String>) {
    let cf = rt.int("m_ColorFormat");
    let (format, srgb, note) = match cf {
        8 => (TextureFormat::Rgba8, rt.int("m_SRGB") != 0, None),
        4 => (TextureFormat::Rgba8, true, None),
        48 => (TextureFormat::Rgba16f, false, None),
        // R32G32B32A32_SFloat: WebGPU's core filters no 32-bit float
        52 => (TextureFormat::Rgba16f, false, Some(format!("GraphicsFormat {cf} drawn as R16G16B16A16_SFloat"))),
        // R16G16B16A16_SNorm: WebGPU has no 16-bit normalized formats (the camera's copy is
        // clamped)
        28 => (TextureFormat::Rgba16f, false, Some(format!("GraphicsFormat {cf} (R16G16B16A16_SNorm) drawn as R16G16B16A16_SFloat, clamped to [-1, 1]"))),
        f => (TextureFormat::Rgba8, rt.int("m_SRGB") != 0, Some(format!("GraphicsFormat {f} drawn as R8G8B8A8"))),
    };
    let ts = rt.get("m_TextureSettings");
    let setting = |k: &str, d: i64| ts.and_then(|s| s.get(k)).map_or(d, |v| v.as_i64());
    let tex = Texture {
        name: rt
            .get("m_Name")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string(),
        width: rt.int("m_Width").max(1) as u32,
        height: rt.int("m_Height").max(1) as u32,
        faces: 1,
        layers: 0,
        depth: 0,
        mips: 1,
        format,
        srgb,
        filter: setting("m_FilterMode", 1),
        wrap_u: setting("m_WrapU", 1),
        wrap_v: setting("m_WrapV", 1),
        wrap_w: setting("m_WrapW", 1),
        aniso: setting("m_Aniso", 0),
        levels: Vec::new(),
        render_target: Some(crate::pack::RenderTexture {
            color_format: cf,
            depth_bits: match (rt.get("m_DepthFormat"), rt.int("m_DepthStencilFormat")) {
                (Some(_), _) => match rt.int("m_DepthFormat") {
                    0 => 0,
                    1 => 16,
                    _ => 24,
                },
                // Unity 2021.2+ GraphicsFormat: 90 D16, 91 D24, 92 D24S8, 93 D32F, 94 D32FS8
                (None, 90) => 16,
                (None, 91 | 92) => 24,
                (None, 93 | 94) => 32,
                (None, _) => 0,
            },
            samples: rt.int("m_AntiAliasing").max(1) as u32,
            video: None,
        }),
    };
    (tex, note)
}

impl<'a> Builder<'a> {
    pub(super) fn texture(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.texture_index.get(&r) {
            return *i;
        }
        let c = self.win.class_of(r);
        // a CustomRenderTexture without an update material is a plain RenderTexture
        let plain_crt = c == class::CUSTOM_RENDER_TEXTURE
            && self.win.read(r).is_ok_and(|v| {
                v.get("m_Material")
                    .and_then(|p| self.win.resolve(r.0, p))
                    .is_none()
            });
        let result = if c == class::RENDER_TEXTURE || plain_crt {
            match self.win.read(r) {
                Ok(v) => {
                    let (t, note) = render_texture(&v);
                    if let Some(n) = note {
                        self.out
                            .log
                            .push(format!("render texture {:?}: {n}", t.name));
                    }
                    self.out.stats.render_textures += 1;
                    self.out.textures.push(t);
                    Some(self.out.textures.len() - 1)
                }
                Err(e) => {
                    self.out.log.push(format!("texture {r:?}: {e}"));
                    None
                }
            }
        } else if c != class::TEXTURE_2D
            && c != class::CUBEMAP
            && c != class::TEXTURE_2D_ARRAY
            && c != class::TEXTURE_3D
        {
            self.out.log.push(format!(
                "texture {r:?}: class {} not drawn yet",
                class::name(c)
            ));
            None
        } else {
            let t0 = (self.now)();
            let loaded = TextureData::load(self.win, r).map_err(|e| e.to_string());
            let crunched = loaded.as_ref().is_ok_and(|t| matches!(t.format, 28 | 29));
            let levels = loaded.and_then(|t| {
                texture_levels(&t, &mut self.writer).map_err(|e| format!("{}: {e}", t.name))
            });
            if crunched {
                self.crunch_ms += (self.now)() - t0;
                self.out.stats.crunched += 1;
            }
            match levels {
                Ok(t) => {
                    self.out.stats.texture_bytes +=
                        t.levels.iter().map(|l| l.data.len as usize).sum::<usize>();
                    self.out.textures.push(t);
                    Some(self.out.textures.len() - 1)
                }
                Err(e) => {
                    self.out.log.push(format!("texture {r:?}: {e}"));
                    None
                }
            }
        };
        self.texture_index.insert(r, result);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture3d_rgb565_levels() {
        let texel = |p: u16| p.to_le_bytes();
        let mut data = Vec::new();
        for p in [0xf800, 0x07e0, 0x001f, 0x8410, 0, 0, 0, 0xffff, 0x8410] {
            data.extend_from_slice(&texel(p));
        }
        let t = TextureData {
            name: "volume".into(),
            width: 2,
            height: 2,
            format: 7,
            mip_count: 2,
            srgb: false,
            filter: 1,
            wrap_u: 0,
            wrap_v: 1,
            aniso: 1,
            faces: 1,
            array: false,
            depth: 2,
            wrap_w: 2,
            data,
        };
        let mut w = PackWriter::default();
        let out = texture_levels(&t, &mut w).unwrap();
        assert_eq!((out.depth, out.layers, out.faces, out.wrap_w), (2, 0, 1, 2));
        assert_eq!(out.format, TextureFormat::Rgba8);
        let bytes = |l: &TextureLevel| &w.data[l.data.offset as usize..][..l.data.len as usize];
        let level0 = bytes(&out.levels[0]);
        assert_eq!(level0.len(), 2 * 2 * 2 * 4);
        assert_eq!(
            &level0[..16],
            &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 132, 130, 132, 255]
        );
        assert_eq!(&level0[28..], &[255, 255, 255, 255]);
        assert_eq!(bytes(&out.levels[1]), &[132, 130, 132, 255]);
    }
}
