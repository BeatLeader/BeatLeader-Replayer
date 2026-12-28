use serde::{Deserialize, Serialize};

use super::Blob;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TextureDimension {
    D2,
    D2Array,
    D3,
    Cube,
    CubeArray,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureSlot {
    pub name: String,
    pub dim: TextureDimension,
    pub shadow: bool,
    pub texture_binding: u32,
    pub sampler_binding: u32,
    /// 'f', or 'u' / 'i' sampled as integers
    pub kind: char,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<String>,
}

impl TextureSlot {
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let one = self.layers.is_empty().then_some(self.name.as_str());
        one.into_iter()
            .chain(self.layers.iter().map(String::as_str))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub name: String,
    pub offset: u32,
    /// 'f', 'i', 'u', 'b'
    pub kind: char,
    /// per element (1-4; 16 for mat4)
    pub components: u32,
    /// 1 when not an array
    pub count: u32,
    pub stride: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub name: String,
    pub binding: u32,
    pub size: u32,
    pub members: Vec<Member>,
    pub vertex: bool,
    pub fragment: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VertexInput {
    pub name: String,
    pub location: u32,
    pub components: u32,
    pub kind: char,
}

/// Unity's packed sampler state: bits 0-1 filter (point / linear / trilinear), 2-3, 4-5, 6-7 the U
/// / V / W wrap (repeat / clamp / mirror / mirror once), bit 8 comparison.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplerSlot {
    pub binding: u32,
    pub packed: u32,
    pub comparison: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reflection {
    pub blocks: Vec<Block>,
    pub textures: Vec<TextureSlot>,
    pub inputs: Vec<VertexInput>,
    /// (location, components)
    pub outputs: Vec<(u32, u32)>,
    /// bound after the texture slots
    #[serde(default)]
    pub samplers: Vec<SamplerSlot>,
    /// D3D conventions (the projection flipped for a render texture, reversed Z,
    /// `_ProjectionParams.x` = -1); false: GL conventions
    #[serde(default)]
    pub d3d: bool,
    /// a geometry or tessellation stage: the vertex module pulls the mesh from storage buffers
    #[serde(default)]
    pub geometry: Option<GeometryProgram>,
    /// a sampler reading an unfilterable texture (the camera's depth texture) is bound
    /// non-filtering
    #[serde(default)]
    pub sampled: Vec<(u32, u32)>,
}

pub const GEOMETRY_WORKGROUP: u32 = 64;

/// The compute pre-pass runs the vertex program on each input primitive's `primitive_vertices`
/// vertices and the geometry program once per primitive, recording into `out_binding`: 4 header
/// words (first index, primitive count, base vertex, 0), then `record_words` u32 per primitive (the
/// emitted count, each vertex's strip position, its output registers). The draw reads
/// `vertices_per_triangle` vertices per input primitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryProgram {
    pub vertices_per_triangle: u32,
    pub vertex_binding: u32,
    pub index_binding: u32,
    pub out_binding: u32,
    pub draw_binding: u32,
    pub primitive_vertices: u32,
    pub record_words: u32,
    /// tessellation: `count`, `scan` and `emit` run per draw over the patches; the records are
    /// triangles
    #[serde(default)]
    pub tess: Option<Tessellation>,
    /// no pre-pass: the draw's vertex module runs the vertex and geometry programs per output
    /// vertex, keeping the one that is its triangle corner; the buffer holds the 4 header words
    /// only
    #[serde(default)]
    pub inline: bool,
}

/// `header_words` u32 (0 first index, 1 patch count P, 2 base vertex, 3 capacity in triangle slots,
/// 4 slots drawn, 5 slots needed, 8-11 the indirect draw arguments), then P counts, P offsets, P x
/// `patch_words` saved hull outputs, then the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tessellation {
    pub patch_words: u32,
    pub header_words: u32,
    pub scan_workgroup: u32,
}

impl GeometryProgram {
    pub fn tess_words(&self, patches: u32, capacity: u32) -> u64 {
        let t = self.tess.unwrap_or(Tessellation {
            patch_words: 0,
            header_words: 8,
            scan_workgroup: 256,
        });
        t.header_words as u64
            + patches as u64 * (2 + t.patch_words as u64)
            + capacity as u64 * self.record_words as u64
    }
}

#[derive(Debug, Clone)]
pub struct Converted {
    pub vertex_wgsl: String,
    pub fragment_wgsl: String,
    pub compute_wgsl: String,
    pub reflection: Reflection,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Program {
    pub shader: String,
    pub vertex: Blob,
    pub fragment: Blob,
    #[serde(default)]
    pub compute: Option<Blob>,
    pub reflection: Reflection,
}
