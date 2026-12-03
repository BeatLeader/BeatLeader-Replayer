//! `.bsenv` environment packs: a header with a section table, JSON sections for the tables and raw sections for the
//! GPU data (one vertex buffer, one index buffer, texel data), so loading is a fetch plus GPU uploads.
//!
//! Everything is in Unity's own space (left-handed, +Z forward): original winding, Unity UVs (v = 0 at the bottom)
//! and texel rows in Unity's storage order (row 0 at the bottom), so a Unity UV reads the texel the game reads.
//! Textures carry the game's own GPU data where the exporter wrote it; [`fallback_level`] serves devices without
//! `texture-compression-bc` / `float32-filterable`.

use serde::{Deserialize, Serialize};

pub mod bcn;

pub const MAGIC: [u8; 8] = *b"BSENV\0\0\0";
pub const VERSION: u32 = 2;

pub mod tag {
    pub const META: [u8; 4] = *b"META";
    pub const NODES: [u8; 4] = *b"NODE";
    pub const MESHES: [u8; 4] = *b"MESH";
    pub const MATERIALS: [u8; 4] = *b"MATL";
    pub const TEXTURES: [u8; 4] = *b"TEXR";
    pub const ENV_DATA: [u8; 4] = *b"XTRA";
    pub const VERTICES: [u8; 4] = *b"VTX ";
    pub const INDICES: [u8; 4] = *b"IDX ";
    pub const TEXELS: [u8; 4] = *b"TEXD";
}

/// position f32x3 @0, normal f32x3 @12, tangent f32x4 @24 (w = handedness), color unorm8x4 @40, uv0 f32x2 @44,
/// uv1 f32x2 @52 (Unity uv2: lightmap uv), uv2 f32x2 @60 (Unity uv3).
pub const VERTEX_STRIDE: usize = 68;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meta {
    /// Exporter stem ("thefirst").
    pub env: String,
    /// Unity scene name ("DefaultEnvironment").
    pub scene: Option<String>,
    pub source: String,
    pub vertex_count: u32,
    pub index_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub name: String,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub mesh: Option<u32>,
    /// The exporter's per-node component data (glTF extras), unchanged.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub extras: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Primitive {
    /// Indices are relative to it.
    pub base_vertex: u32,
    pub vertex_count: u32,
    /// In u16 indices.
    pub first_index: u32,
    pub index_count: u32,
    pub material: Option<u32>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mesh {
    pub name: String,
    pub primitives: Vec<Primitive>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Material {
    /// The materials.json key.
    pub name: String,
    /// The exporter's materials.json entry, unchanged.
    pub entry: Option<serde_json::Value>,
    /// The exporter's mapFile sidecar.
    pub main_texture: Option<u32>,
    /// The entry's `tex:<slot>` params (scale/offset stay in the entry).
    #[serde(default)]
    pub textures: std::collections::BTreeMap<String, u32>,
    /// glTF fallback values for materials without an entry.
    pub base_color: [f32; 4],
    pub double_sided: bool,
}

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
    /// Block edge in texels (1 for uncompressed formats) and bytes per block (per texel).
    pub fn block(self) -> (u32, u32) {
        use TexelFormat::*;
        match self {
            R8Unorm => (1, 1),
            R16Float => (1, 2),
            Rgba8Unorm | Rgba8UnormSrgb | Rg16Float | R32Float => (1, 4),
            Rg32Float => (1, 8),
            Bc1RgbaUnorm | Bc1RgbaUnormSrgb | Bc4RUnorm => (4, 8),
            Bc3RgbaUnorm | Bc3RgbaUnormSrgb | Bc5RgUnorm | Bc7RgbaUnorm | Bc7RgbaUnormSrgb => (4, 16),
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
    /// Per row of blocks (texels for uncompressed formats).
    pub bytes_per_row: u32,
    pub rows_per_image: u32,
    /// The copy extent: rounded up to whole blocks (a 2x2 BC mip copies as one 4x4 block).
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
    /// Tightly packed rows of texels (or 4x4 blocks) in Unity storage row order, level 0 first. The stored chain
    /// only: a texture the game samples without mips has one level.
    pub levels: Vec<TextureLevel>,
    /// The game's stored data; false: RGBA8 decoded from the PNG sidecars.
    pub game_data: bool,
    /// `format` is the sRGB variant.
    pub srgb: bool,
    /// Unity sampler state: filter 0 point / 1 bilinear / 2 trilinear; wrap 0 repeat / 1 clamp / 2 mirror /
    /// 3 mirror-once.
    pub filter: u32,
    pub aniso: u32,
    pub mip_bias: f32,
    pub wrap_u: u32,
    pub wrap_v: u32,
    /// The game's Unity TextureFormat (DXT5, RGBA32, ...).
    pub source_format: Option<String>,
    /// 1: 2D; 6: cubemap, each level holding its faces back to back in D3D/WebGPU layer order (+X, -X, +Y, -Y, +Z, -Z).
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
        LevelLayout { bytes_per_row: bw * bytes, rows_per_image: bh, extent_width: bw * dim, extent_height: bh * dim }
    }
}

impl Texture {
    pub fn level_layout(&self, level: &TextureLevel) -> LevelLayout {
        LevelLayout::new(self.format, level.width, level.height)
    }
}

/// A level for a device without `texture-compression-bc` (blocks decoded to RGBA8) or `float32-filterable` (32-bit
/// floats rounded to 16-bit); None when the format needs no fallback.
pub fn fallback_level(format: TexelFormat, bytes: &[u8], width: u32, height: u32) -> Option<(TexelFormat, Vec<u8>)> {
    let to = format.fallback();
    if to == format {
        return None;
    }
    let data = match format {
        TexelFormat::R32Float | TexelFormat::Rg32Float => bytes.chunks_exact(4).flat_map(|c| f16_bits(f32::from_le_bytes(c.try_into().unwrap())).to_le_bytes()).collect(),
        f => bcn::decode(f, bytes, width, height)?,
    };
    Some((to, data))
}

/// IEEE binary16 bits, rounded to nearest even (overflow -> infinity, NaN stays NaN).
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
        // subnormal: value = m * 2^(exp - 150) = mm * 2^-24
        return sign | round(man | 0x80_0000, (14 - e) as u32) as u16;
    }
    // a mantissa carry rolls into the exponent (up to infinity), as rounding should
    sign | round(((e as u32) << 23) | man, 13) as u16
}

#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub tag: [u8; 4],
    pub offset: u64,
    pub len: u64,
}

#[derive(Debug)]
pub enum PackError {
    Magic,
    Version(u32),
    Truncated,
    Missing([u8; 4]),
    Json([u8; 4], String),
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackError::Magic => write!(f, "not a .bsenv pack"),
            PackError::Version(v) => write!(f, "pack version {v}, expected {VERSION}"),
            PackError::Truncated => write!(f, "pack truncated"),
            PackError::Missing(t) => write!(f, "pack has no {} section", String::from_utf8_lossy(t)),
            PackError::Json(t, e) => write!(f, "pack section {}: {e}", String::from_utf8_lossy(t)),
        }
    }
}

impl std::error::Error for PackError {}

/// A pack read in place: tables parsed, bulk sections borrowed.
pub struct Pack<'a> {
    pub meta: Meta,
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// lighting.json, light-id tables, ...
    pub env_data: serde_json::Value,
    pub vertices: &'a [u8],
    pub indices: &'a [u8],
    pub texels: &'a [u8],
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, PackError> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or(PackError::Truncated)
}

fn u64_at(b: &[u8], at: usize) -> Result<u64, PackError> {
    b.get(at..at + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap())).ok_or(PackError::Truncated)
}

pub fn sections(bytes: &[u8]) -> Result<Vec<Section>, PackError> {
    let table = section_table(bytes)?.ok_or(PackError::Truncated)?;
    if table.iter().any(|s| s.offset.checked_add(s.len).map_or(true, |end| end > bytes.len() as u64)) {
        return Err(PackError::Truncated);
    }
    Ok(table)
}

/// For a pack that may still be arriving: None until the table is in; sections may reach past the bytes given.
pub fn section_table(bytes: &[u8]) -> Result<Option<Vec<Section>>, PackError> {
    let n = bytes.len().min(8);
    if bytes[..n] != MAGIC[..n] {
        return Err(PackError::Magic);
    }
    if bytes.len() < 16 {
        return Ok(None);
    }
    let version = u32_at(bytes, 8)?;
    if version != VERSION {
        return Err(PackError::Version(version));
    }
    let count = u32_at(bytes, 12)? as usize;
    if bytes.len() < 16 + count * 24 {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = 16 + i * 24;
        let tag: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
        let offset = u64_at(bytes, at + 8)?;
        let len = u64_at(bytes, at + 16)?;
        if offset.checked_add(len).is_none() {
            return Err(PackError::Truncated);
        }
        out.push(Section { tag, offset, len });
    }
    Ok(Some(out))
}

/// None until the table is in.
pub fn pack_len(bytes: &[u8]) -> Result<Option<u64>, PackError> {
    Ok(section_table(bytes)?.map(|t| t.iter().map(|s| s.offset + s.len).max().unwrap_or(16)))
}

impl<'a> Pack<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Pack<'a>, PackError> {
        let table = sections(bytes)?;
        Pack::from_table(bytes, &table)
    }

    /// A pack still arriving: None until every section but the texel data (the last and largest) is in; `texels` is
    /// then the prefix received so far.
    pub fn read_partial(bytes: &'a [u8]) -> Result<Option<Pack<'a>>, PackError> {
        let Some(table) = section_table(bytes)? else { return Ok(None) };
        if table.iter().any(|s| s.tag != tag::TEXELS && s.offset + s.len > bytes.len() as u64) {
            return Ok(None);
        }
        Pack::from_table(bytes, &table).map(Some)
    }

    /// The texel section is cut at the end of `bytes`.
    fn from_table(bytes: &'a [u8], table: &[Section]) -> Result<Pack<'a>, PackError> {
        let find = |t: [u8; 4]| table.iter().find(|s| s.tag == t).ok_or(PackError::Missing(t));
        let raw = |t: [u8; 4]| -> Result<&'a [u8], PackError> {
            let s = find(t)?;
            bytes.get(s.offset as usize..(s.offset + s.len) as usize).ok_or(PackError::Truncated)
        };
        fn json<T: serde::de::DeserializeOwned>(t: [u8; 4], b: &[u8]) -> Result<T, PackError> {
            serde_json::from_slice(b).map_err(|e| PackError::Json(t, e.to_string()))
        }
        let texels = find(tag::TEXELS)?;
        let (start, end) = (texels.offset.min(bytes.len() as u64) as usize, (texels.offset + texels.len).min(bytes.len() as u64) as usize);
        Ok(Pack {
            meta: json(tag::META, raw(tag::META)?)?,
            nodes: json(tag::NODES, raw(tag::NODES)?)?,
            meshes: json(tag::MESHES, raw(tag::MESHES)?)?,
            materials: json(tag::MATERIALS, raw(tag::MATERIALS)?)?,
            textures: json(tag::TEXTURES, raw(tag::TEXTURES)?)?,
            env_data: json(tag::ENV_DATA, raw(tag::ENV_DATA)?)?,
            vertices: raw(tag::VERTICES)?,
            indices: raw(tag::INDICES)?,
            texels: &bytes[start..end],
        })
    }

    pub fn level_bytes(&self, level: &TextureLevel) -> &'a [u8] {
        let start = level.offset as usize;
        &self.texels[start..start + level.size as usize]
    }
}

/// Sections are appended in order, aligned to 16 bytes.
#[derive(Default)]
pub struct Writer {
    sections: Vec<([u8; 4], Vec<u8>)>,
}

impl Writer {
    pub fn raw(&mut self, tag: [u8; 4], bytes: Vec<u8>) {
        self.sections.push((tag, bytes));
    }

    pub fn json<T: Serialize>(&mut self, tag: [u8; 4], value: &T) {
        self.sections.push((tag, serde_json::to_vec(value).expect("pack json")));
    }

    pub fn finish(self) -> Vec<u8> {
        let header = 16 + self.sections.len() * 24;
        let align = |v: usize| (v + 15) & !15;
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u32).to_le_bytes());
        let mut offset = align(header);
        let mut table = Vec::new();
        for (tag, bytes) in &self.sections {
            table.extend_from_slice(tag);
            table.extend_from_slice(&0u32.to_le_bytes());
            table.extend_from_slice(&(offset as u64).to_le_bytes());
            table.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            offset = align(offset + bytes.len());
        }
        out.extend_from_slice(&table);
        for (_, bytes) in &self.sections {
            out.resize(align(out.len()), 0);
            out.extend_from_slice(bytes);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_pack() -> Vec<u8> {
        let mut w = Writer::default();
        w.json(tag::META, &Meta { env: "t".into(), scene: None, source: "s".into(), vertex_count: 1, index_count: 3 });
        w.json(tag::NODES, &Vec::<Node>::new());
        w.json(tag::MESHES, &Vec::<Mesh>::new());
        w.json(tag::MATERIALS, &Vec::<Material>::new());
        w.json(tag::TEXTURES, &Vec::<Texture>::new());
        w.json(tag::ENV_DATA, &serde_json::json!({"lighting": {}}));
        w.raw(tag::VERTICES, vec![7; VERTEX_STRIDE]);
        w.raw(tag::INDICES, vec![1, 0, 2, 0, 3, 0]);
        w.raw(tag::TEXELS, (0..100u8).collect());
        w.finish()
    }

    #[test]
    fn partial_reads_follow_the_bytes() {
        let bytes = small_pack();
        let whole = Pack::read(&bytes).unwrap();
        assert_eq!(pack_len(&bytes).unwrap(), Some(bytes.len() as u64));
        let texel_start = bytes.len() - 100;
        for n in 0..=bytes.len() {
            let p = &bytes[..n];
            assert!(pack_len(p).unwrap().is_none() == (n < 16 + 9 * 24), "table at {n}");
            match Pack::read_partial(p).unwrap() {
                None => assert!(n < texel_start, "tables in at {n}"),
                Some(pack) => {
                    assert!(n >= texel_start - 15);
                    assert_eq!(pack.texels, &whole.texels[..n.saturating_sub(texel_start)]);
                    assert_eq!(pack.vertices, whole.vertices);
                    assert_eq!(pack.indices, whole.indices);
                    assert_eq!(pack.meta.index_count, 3);
                }
            }
        }
        assert_eq!(Pack::read_partial(&bytes).unwrap().unwrap().texels, whole.texels);
        assert!(Pack::read(&bytes[..bytes.len() - 1]).is_err());
        assert!(matches!(section_table(b"BSX"), Err(PackError::Magic)));
        assert!(matches!(section_table(b"BSENV\0\0\0\x02\0\0"), Ok(None)));
    }
}
