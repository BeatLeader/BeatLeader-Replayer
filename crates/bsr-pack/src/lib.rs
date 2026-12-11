//! `.bsenv` packs: JSON tables plus raw GPU sections, in Unity's space and texel row order.

pub mod bcn;
mod read;
mod texture;
mod write;

pub use read::{pack_len, section_table, sections, Pack, PackError, Section};
pub use texture::{
    f16_bits, fallback_level, LevelLayout, PackTextures, TexelFeature, TexelFeatures, TexelFormat,
    Texture, TextureLevel,
};
pub use write::Writer;

use serde::{Deserialize, Serialize};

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

/// position @0, normal @12, tangent @24, color @40, uv0 @44, uv1 @52 (lightmap), uv2 @60.
pub const VERTEX_STRIDE: usize = 68;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meta {
    /// Exporter stem ("thefirst").
    pub env: String,
    /// Unity scene name.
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
    /// The exporter's glTF extras, unchanged.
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
    /// The materials.json entry, unchanged.
    pub entry: Option<serde_json::Value>,
    /// The exporter's mapFile sidecar.
    pub main_texture: Option<u32>,
    /// The entry's `tex:<slot>` params.
    #[serde(default)]
    pub textures: std::collections::BTreeMap<String, u32>,
    /// glTF fallback for materials without an entry.
    pub base_color: [f32; 4],
    pub double_sided: bool,
}
