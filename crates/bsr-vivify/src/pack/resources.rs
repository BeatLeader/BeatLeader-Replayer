use serde::{Deserialize, Serialize};

use super::Blob;

/// position, normal, tangent, color, uv0..uv7 (f32 each)
pub const VERTEX_STRIDE: u64 = 184;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skin {
    /// per vertex 4 bone indices (u32 LE) then 4 weights (f32 LE; unused influences 0)
    pub vertices: Blob,
    /// per bone 16 f32 LE, column-major
    pub bind_poses: Blob,
    pub bones: u32,
    /// the most influences any vertex has (1, 2 or 4)
    pub influences: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mesh {
    pub name: String,
    pub vertex_count: u32,
    pub vertices: Blob,
    /// u32
    pub indices: Blob,
    /// (first index, index count, base vertex) of the triangle and point submeshes
    pub submeshes: Vec<(u32, u32, i32)>,
    /// a point list, drawn only by a point-input geometry program
    #[serde(default)]
    pub points: Vec<bool>,
    #[serde(default)]
    pub skin: Option<Skin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TextureFormat {
    Bc1,
    Bc3,
    Bc4,
    Bc5,
    Bc7,
    Rgba8,
    Bgra8,
    R8,
    Rg8,
    Rgba16f,
    /// unsigned (BC6H_UF16)
    Bc6h,
}

impl TextureFormat {
    pub fn block_compressed(self) -> bool {
        matches!(
            self,
            TextureFormat::Bc1
                | TextureFormat::Bc3
                | TextureFormat::Bc4
                | TextureFormat::Bc5
                | TextureFormat::Bc6h
                | TextureFormat::Bc7
        )
    }
}

const GREY_UNORM: f32 = 127.0 / 255.0;

/// A 2D texture property's default as it samples; a linear player's builtin white, black, red
/// and grey textures are sRGB.
pub fn builtin_texture(default: &str) -> Option<[f32; 4]> {
    let grey = super::srgb_to_linear(GREY_UNORM);
    Some(match default {
        "white" => [1.0; 4],
        "black" => [0.0; 4],
        "red" => [1.0, 0.0, 0.0, 0.0],
        "gray" | "grey" => [grey, grey, grey, GREY_UNORM],
        "linearGray" | "linearGrey" => [GREY_UNORM; 4],
        "bump" => [GREY_UNORM, GREY_UNORM, 1.0, 1.0],
        _ => return None,
    })
}

/// One level of one face as `write_texture` takes it (block rows for BC).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureLevel {
    /// the cubemap face or Texture2DArray slice
    pub face: u32,
    pub level: u32,
    /// block-aligned for BC
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: u32,
    pub rows: u32,
    pub data: Blob,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub faces: u32,
    /// a Texture2DArray's slice count (`faces` 1); 0 for any other texture
    pub layers: u32,
    /// a Texture3D's depth (`faces` 1, each level one blob of its slices); 0 for any other texture
    #[serde(default)]
    pub depth: u32,
    pub mips: u32,
    pub format: TextureFormat,
    pub srgb: bool,
    /// FilterMode (0 point, 1 bilinear, 2 trilinear), TextureWrapMode (0 repeat, 1 clamp, 2 / 3
    /// mirror)
    pub filter: i64,
    pub wrap_u: i64,
    pub wrap_v: i64,
    #[serde(default)]
    pub wrap_w: i64,
    pub aniso: i64,
    pub levels: Vec<TextureLevel>,
    /// a RenderTexture: no levels
    #[serde(default)]
    pub render_target: Option<RenderTexture>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderTexture {
    /// a GraphicsFormat
    pub color_format: i64,
    pub depth_bits: u32,
    pub samples: u32,
    #[serde(default)]
    pub video: Option<usize>,
}

/// The encoded file as the bundle stores it (WebM / MP4 for a video element).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoClip {
    pub name: String,
    pub data: Blob,
    pub container: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: f64,
    pub frame_count: u64,
    pub srgb: bool,
}
