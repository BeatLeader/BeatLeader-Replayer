use crate::bcn;
use serde::{Deserialize, Serialize};

/// Serialized as the WebGPU `GPUTextureFormat` name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TexelFormat {
    #[serde(rename = "rgba8unorm")]
    Rgba8Unorm,
    #[serde(rename = "rgba8unorm-srgb")]
    Rgba8UnormSrgb,
    #[serde(rename = "r8unorm")]
    R8Unorm,
    #[serde(rename = "r16float")]
    R16Float,
    #[serde(rename = "rg16float")]
    Rg16Float,
    #[serde(rename = "r32float")]
    R32Float,
    #[serde(rename = "rg32float")]
    Rg32Float,
    #[serde(rename = "bc1-rgba-unorm")]
    Bc1RgbaUnorm,
    #[serde(rename = "bc1-rgba-unorm-srgb")]
    Bc1RgbaUnormSrgb,
    #[serde(rename = "bc3-rgba-unorm")]
    Bc3RgbaUnorm,
    #[serde(rename = "bc3-rgba-unorm-srgb")]
    Bc3RgbaUnormSrgb,
    #[serde(rename = "bc4-r-unorm")]
    Bc4RUnorm,
    #[serde(rename = "bc5-rg-unorm")]
    Bc5RgUnorm,
    #[serde(rename = "bc7-rgba-unorm")]
    Bc7RgbaUnorm,
    #[serde(rename = "bc7-rgba-unorm-srgb")]
    Bc7RgbaUnormSrgb,
}

impl TexelFormat {
    /// Block edge and bytes per block (1 and bytes per texel when uncompressed).
    pub fn block(self) -> (u32, u32) {
        use TexelFormat::*;
        match self {
            R8Unorm => (1, 1),
            R16Float => (1, 2),
            Rgba8Unorm | Rgba8UnormSrgb | Rg16Float | R32Float => (1, 4),
            Rg32Float => (1, 8),
            Bc1RgbaUnorm | Bc1RgbaUnormSrgb | Bc4RUnorm => (4, 8),
            Bc3RgbaUnorm | Bc3RgbaUnormSrgb | Bc5RgUnorm | Bc7RgbaUnorm | Bc7RgbaUnormSrgb => {
                (4, 16)
            }
        }
    }

    pub fn is_compressed(self) -> bool {
        self.block().0 > 1
    }

    pub fn webgpu_name(self) -> &'static str {
        use TexelFormat::*;
        match self {
            Rgba8Unorm => "rgba8unorm",
            Rgba8UnormSrgb => "rgba8unorm-srgb",
            R8Unorm => "r8unorm",
            R16Float => "r16float",
            Rg16Float => "rg16float",
            R32Float => "r32float",
            Rg32Float => "rg32float",
            Bc1RgbaUnorm => "bc1-rgba-unorm",
            Bc1RgbaUnormSrgb => "bc1-rgba-unorm-srgb",
            Bc3RgbaUnorm => "bc3-rgba-unorm",
            Bc3RgbaUnormSrgb => "bc3-rgba-unorm-srgb",
            Bc4RUnorm => "bc4-r-unorm",
            Bc5RgUnorm => "bc5-rg-unorm",
            Bc7RgbaUnorm => "bc7-rgba-unorm",
            Bc7RgbaUnormSrgb => "bc7-rgba-unorm-srgb",
        }
    }

    /// Whole blocks for block formats.
    pub fn level_size(self, width: u32, height: u32) -> u64 {
        let (dim, bytes) = self.block();
        width.div_ceil(dim) as u64 * height.div_ceil(dim) as u64 * bytes as u64
    }

    /// The format [`fallback_level`] uploads instead.
    pub fn fallback(self) -> TexelFormat {
        use TexelFormat::*;
        match self {
            Bc1RgbaUnorm | Bc3RgbaUnorm | Bc4RUnorm | Bc5RgUnorm | Bc7RgbaUnorm => Rgba8Unorm,
            Bc1RgbaUnormSrgb | Bc3RgbaUnormSrgb | Bc7RgbaUnormSrgb => Rgba8UnormSrgb,
            R32Float => R16Float,
            Rg32Float => Rg16Float,
            f => f,
        }
    }
}

/// A `write_texture` layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelLayout {
    /// Per row of blocks.
    pub bytes_per_row: u32,
    pub rows_per_image: u32,
    /// Rounded up to whole blocks (a 2x2 BC mip copies as one 4x4 block).
    pub extent_width: u32,
    pub extent_height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextureLevel {
    /// Into the texel section.
    pub offset: u64,
    pub size: u64,
    /// In texels.
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Texture {
    /// The textures.json key.
    pub file: String,
    pub format: TexelFormat,
    /// Unity storage row order, level 0 first; the stored chain only.
    pub levels: Vec<TextureLevel>,
    /// False: RGBA8 decoded from the PNG sidecars.
    pub game_data: bool,
    pub srgb: bool,
    /// Unity sampler state: filter point / bilinear / trilinear, wrap repeat / clamp / mirror /
    /// once.
    pub filter: u32,
    pub aniso: u32,
    pub mip_bias: f32,
    pub wrap_u: u32,
    pub wrap_v: u32,
    /// Unity TextureFormat (DXT5, RGBA32, ...).
    pub source_format: Option<String>,
    /// 6: a cubemap, faces back to back per level (+X, -X, +Y, -Y, +Z, -Z).
    #[serde(default = "one")]
    pub faces: u32,
}

fn one() -> u32 {
    1
}

impl LevelLayout {
    /// For a [`fallback_level`] upload, pass the fallback format.
    pub fn new(format: TexelFormat, width: u32, height: u32) -> LevelLayout {
        let (dim, bytes) = format.block();
        let (bw, bh) = (width.div_ceil(dim), height.div_ceil(dim));
        LevelLayout {
            bytes_per_row: bw * bytes,
            rows_per_image: bh,
            extent_width: bw * dim,
            extent_height: bh * dim,
        }
    }
}

impl Texture {
    pub fn level_layout(&self, level: &TextureLevel) -> LevelLayout {
        LevelLayout::new(self.format, level.width, level.height)
    }
}

/// Without `texture-compression-bc` / `float32-filterable`; None when not needed.
pub fn fallback_level(
    format: TexelFormat,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Option<(TexelFormat, Vec<u8>)> {
    let to = format.fallback();
    if to == format {
        return None;
    }
    let data = match format {
        TexelFormat::R32Float | TexelFormat::Rg32Float => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| f16_bits(f32::from_le_bytes(*c)).to_le_bytes())
            .collect(),
        f => bcn::decode(f, bytes, width, height)?,
    };
    Some((to, data))
}

/// Rounded to nearest even; overflow -> infinity, NaN stays NaN.
pub fn f16_bits(f: f32) -> u16 {
    let x = f.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32;
    let man = x & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    let round = |v: u32, shift: u32| -> u32 {
        let (q, rem, half) = (v >> shift, v & ((1 << shift) - 1), 1 << (shift - 1));
        if rem > half || (rem == half && q & 1 == 1) {
            q + 1
        } else {
            q
        }
    };
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        // subnormal: value = mm * 2^-24
        return sign | round(man | 0x80_0000, (14 - e) as u32) as u16;
    }
    // a mantissa carry rolls into the exponent (up to infinity), as rounding should
    sign | round(((e as u32) << 23) | man, 13) as u16
}
