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
    #[serde(rename = "astc-4x4-unorm")]
    Astc4x4Unorm,
    #[serde(rename = "astc-4x4-unorm-srgb")]
    Astc4x4UnormSrgb,
}

/// The optional WebGPU feature a format needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexelFeature {
    TextureCompressionBc,
    TextureCompressionAstc,
    Float32Filterable,
}

/// The features of a device that decide how a pack's textures upload.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TexelFeatures {
    pub bc: bool,
    pub astc: bool,
    pub float32_filterable: bool,
}

impl TexelFeatures {
    pub fn has(self, feature: TexelFeature) -> bool {
        match feature {
            TexelFeature::TextureCompressionBc => self.bc,
            TexelFeature::TextureCompressionAstc => self.astc,
            TexelFeature::Float32Filterable => self.float32_filterable,
        }
    }

    /// The pack build to load: devices with BC keep the game's own blocks.
    pub fn pack_textures(self) -> PackTextures {
        if !self.bc && self.astc {
            PackTextures::Astc
        } else {
            PackTextures::Bc
        }
    }
}

/// The builds of an environment pack: as exported, or with its BC textures re-encoded as ASTC 4x4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PackTextures {
    #[default]
    Bc,
    Astc,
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
            Bc3RgbaUnorm | Bc3RgbaUnormSrgb | Bc5RgUnorm | Bc7RgbaUnorm | Bc7RgbaUnormSrgb
            | Astc4x4Unorm | Astc4x4UnormSrgb => (4, 16),
        }
    }

    pub fn is_compressed(self) -> bool {
        self.block().0 > 1
    }

    pub fn feature(self) -> Option<TexelFeature> {
        use TexelFormat::*;
        match self {
            Bc1RgbaUnorm | Bc1RgbaUnormSrgb | Bc3RgbaUnorm | Bc3RgbaUnormSrgb | Bc4RUnorm
            | Bc5RgUnorm | Bc7RgbaUnorm | Bc7RgbaUnormSrgb => {
                Some(TexelFeature::TextureCompressionBc)
            }
            Astc4x4Unorm | Astc4x4UnormSrgb => Some(TexelFeature::TextureCompressionAstc),
            R32Float | Rg32Float => Some(TexelFeature::Float32Filterable),
            Rgba8Unorm | Rgba8UnormSrgb | R8Unorm | R16Float | Rg16Float => None,
        }
    }

    /// Whether a device without [`TexelFormat::feature`] uploads it as [`TexelFormat::fallback`].
    pub fn has_fallback(self) -> bool {
        self.fallback() != self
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
            Astc4x4Unorm => "astc-4x4-unorm",
            Astc4x4UnormSrgb => "astc-4x4-unorm-srgb",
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

#[cfg(test)]
mod tests {
    use super::*;
    use TexelFormat::*;

    const ALL: [TexelFormat; 17] = [
        Rgba8Unorm,
        Rgba8UnormSrgb,
        R8Unorm,
        R16Float,
        Rg16Float,
        R32Float,
        Rg32Float,
        Bc1RgbaUnorm,
        Bc1RgbaUnormSrgb,
        Bc3RgbaUnorm,
        Bc3RgbaUnormSrgb,
        Bc4RUnorm,
        Bc5RgUnorm,
        Bc7RgbaUnorm,
        Bc7RgbaUnormSrgb,
        Astc4x4Unorm,
        Astc4x4UnormSrgb,
    ];

    #[test]
    fn serialized_as_the_webgpu_names() {
        for f in ALL {
            let json = serde_json::to_value(f).unwrap();
            assert_eq!(json, f.webgpu_name());
            assert_eq!(serde_json::from_value::<TexelFormat>(json).unwrap(), f);
        }
        assert_eq!(Astc4x4Unorm.webgpu_name(), "astc-4x4-unorm");
        assert_eq!(Astc4x4UnormSrgb.webgpu_name(), "astc-4x4-unorm-srgb");
    }

    #[test]
    fn astc_4x4_levels_are_whole_16_byte_blocks() {
        for f in [Astc4x4Unorm, Astc4x4UnormSrgb] {
            assert!(f.is_compressed());
            assert_eq!(f.level_size(1, 1), 16);
            assert_eq!(f.level_size(9, 5), 3 * 2 * 16);
            assert_eq!(f.level_size(2048, 1024), 2048 * 1024);
            assert_eq!(
                LevelLayout::new(f, 2, 1),
                LevelLayout {
                    bytes_per_row: 16,
                    rows_per_image: 1,
                    extent_width: 4,
                    extent_height: 4,
                }
            );
        }
    }

    #[test]
    fn astc_needs_its_feature_and_has_no_fallback() {
        for f in ALL {
            let feature = f.feature();
            match f {
                Astc4x4Unorm | Astc4x4UnormSrgb => {
                    assert_eq!(feature, Some(TexelFeature::TextureCompressionAstc));
                    assert!(!f.has_fallback());
                    assert_eq!(fallback_level(f, &[0; 16], 4, 4), None);
                }
                f if f.is_compressed() => {
                    assert_eq!(feature, Some(TexelFeature::TextureCompressionBc));
                    assert!(f.has_fallback());
                    assert!(!f.fallback().is_compressed());
                    let (to, rgba) = fallback_level(f, &[0; 16], 4, 4).unwrap();
                    assert_eq!((to, rgba.len()), (f.fallback(), 64));
                }
                R32Float | Rg32Float => {
                    assert_eq!(feature, Some(TexelFeature::Float32Filterable));
                    assert!(f.has_fallback());
                }
                _ => assert_eq!((feature, f.has_fallback()), (None, false)),
            }
        }
    }

    #[test]
    fn only_devices_without_bc_load_astc_builds() {
        let pick = |bc, astc| {
            TexelFeatures {
                bc,
                astc,
                float32_filterable: true,
            }
            .pack_textures()
        };
        assert_eq!(pick(true, true), PackTextures::Bc);
        assert_eq!(pick(true, false), PackTextures::Bc);
        assert_eq!(pick(false, false), PackTextures::Bc);
        assert_eq!(pick(false, true), PackTextures::Astc);
    }
}
